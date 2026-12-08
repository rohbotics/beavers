use super::{
    storage::{checkpoint, decode, encode, payload, Store},
    *,
};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use std::collections::{BTreeMap, BTreeSet};

const HISTORICAL_SERIALS: &str = "
    SELECT c.session_id, c.owner_station_id,
           MAX(CAST(json_extract(r.payload, '$.change.snapshot.sent.serial') AS INTEGER))
    FROM revisions c JOIN revisions r ON r.contact_id = c.contact_id
    WHERE c.kind = 'create'
      AND json_extract(r.payload, '$.change.snapshot.sent.serial') != ''
      AND json_extract(r.payload, '$.change.snapshot.sent.serial') NOT GLOB '*[^0-9]*'
    GROUP BY c.session_id, c.owner_station_id";

pub(super) fn initialize_serial_high_water(connection: &mut Connection) -> Result<()> {
    let exists = |db: &Connection| -> Result<bool> {
        Ok(db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='serial_high_water')",
            [],
            |r| r.get(0),
        )?)
    };
    if exists(connection)? {
        return Ok(());
    }
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if !exists(&tx)? {
        tx.execute_batch(include_str!("serial_high_water.sql"))?;
        rebuild_serial_high_water(&tx)?;
    }
    tx.commit()?;
    Ok(())
}

pub(super) fn rebuild_serial_high_water(connection: &Connection) -> Result<()> {
    connection.execute("DELETE FROM serial_high_water", [])?;
    connection.execute(
        &format!("INSERT INTO serial_high_water {HISTORICAL_SERIALS}"),
        [],
    )?;
    Ok(())
}

pub(super) fn verify_serial_high_water(connection: &Connection) -> Result<()> {
    fn rows(connection: &Connection, sql: &str) -> Result<Vec<(String, String, i64)>> {
        let mut statement = connection.prepare(sql)?;
        let rows = statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
    let stored = rows(
        connection,
        "SELECT session_id,station_id,number FROM serial_high_water ORDER BY session_id,station_id",
    )?;
    let expected = rows(connection, &format!("{HISTORICAL_SERIALS} ORDER BY 1,2"))?;
    if stored != expected {
        return Err(CoreError::Integrity(
            "serial high-water projection mismatch".into(),
        ));
    }
    Ok(())
}

impl Store {
    pub fn create_desktop_session(
        &mut self,
        mut definition: SessionDefinition,
        names: Vec<String>,
    ) -> Result<SessionDefinition> {
        for name in names {
            let id: Option<String> = self
                .connection
                .query_row("SELECT id FROM people WHERE callsign=?1", [&name], |r| {
                    r.get(0)
                })
                .optional()?;
            let id = if let Some(id) = id {
                id
            } else {
                let id = OperatorId::new().to_string();
                self.connection
                    .execute("INSERT INTO people VALUES (?1,?2)", params![id, name])?;
                id
            };
            definition.station.insert(format!("operator:{name}"), id);
        }
        self.create_session(definition)
    }
    pub fn active_session(&self) -> Result<Option<SessionId>> {
        let id: Option<String> = self
            .connection
            .query_row(
                "SELECT active_session_id FROM desktop_state WHERE singleton=1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        id.map(|s| {
            s.parse::<uuid::Uuid>()
                .map(SessionId::from_uuid)
                .map_err(|e| CoreError::Integrity(e.to_string()))
        })
        .transpose()
    }
    pub fn session_data(&self, id: SessionId) -> Result<SessionData> {
        let definition: SessionDefinition = payload(
            &self.connection,
            "SELECT payload FROM sessions WHERE id=?1",
            id.to_string(),
        )?;
        let contacts = self.contacts(id, true)?;
        let workspaces = self.workspaces(id)?;
        let mut needed: BTreeSet<_> = contacts
            .iter()
            .filter(|c| c.snapshot.is_none())
            .map(|c| c.identity.id)
            .collect();
        for w in &workspaces {
            if let WorkspaceState::Correcting { contact_id, .. } = w.state {
                needed.insert(contact_id);
            }
        }
        let mut history = BTreeMap::new();
        for contact in needed {
            history.insert(contact, self.history(contact)?);
        }
        let report:Option<Vec<u8>>=self.connection.query_row("SELECT r.payload FROM report_heads h JOIN report_revisions r ON r.id=h.revision_id WHERE h.session_id=?1",[id.to_string()],|r|r.get(0)).optional()?;
        Ok(SessionData {
            definition,
            contacts,
            workspaces,
            history,
            report: report.unwrap_or_default(),
        })
    }
    pub fn set_active_session(&mut self, id: SessionId) -> Result<()> {
        self.connection.execute(
            "INSERT INTO desktop_state VALUES (1,?1)
             ON CONFLICT(singleton) DO UPDATE SET active_session_id=excluded.active_session_id",
            [id.to_string()],
        )?;
        Ok(())
    }
    pub fn reserve_serial(
        &mut self,
        id: AllocationId,
        mut update: WorkspaceUpdate,
    ) -> Result<SerialReservation> {
        let station = self.identity()?.station_id.to_string();
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing:Option<(String,String,String,i64)>=tx.query_row("SELECT session_id,station_id,workspace_id,number FROM serial_allocations WHERE id=?1",[id.to_string()],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?;
        let number = if let Some((session, author, workspace, number)) = existing {
            if session != update.workspace.session_id.to_string()
                || author != station
                || workspace != update.workspace.id.to_string()
            {
                return Err(CoreError::ImmutableCollision);
            }
            let current: Workspace = payload(
                &tx,
                "SELECT payload FROM draft_workspaces WHERE id=?1",
                workspace,
            )?;
            let active = match &current.state {
                WorkspaceState::New { draft } => draft
                    .sent
                    .get("_serial_allocation")
                    .is_some_and(|s| s == &id.to_string()),
                _ => false,
            };
            if !active {
                return Err(CoreError::Invalid(
                    "reservation is no longer the active exchange".into(),
                ));
            }
            return Ok(SerialReservation {
                id,
                number: number as u64,
                workspace: current,
            });
        } else {
            let number:i64=tx.query_row("SELECT COALESCE(MAX(number),0)+1 FROM serial_allocations WHERE session_id=?1 AND station_id=?2",params![update.workspace.session_id.to_string(),station],|r|r.get(0))?;
            let historical: i64 = tx
                .query_row(
                    "SELECT number FROM serial_high_water WHERE session_id=?1 AND station_id=?2",
                    params![update.workspace.session_id.to_string(), station],
                    |r| r.get(0),
                )
                .optional()?
                .unwrap_or(0);
            let number = number.max(historical.saturating_add(1));
            if number > 999999 {
                return Err(CoreError::Invalid("serial number space exhausted".into()));
            }
            tx.execute(
                "INSERT INTO serial_allocations VALUES (?1,?2,?3,?4,?5,?6)",
                params![
                    id.to_string(),
                    update.workspace.session_id.to_string(),
                    station,
                    update.workspace.id.to_string(),
                    number,
                    Utc::now().to_rfc3339()
                ],
            )?;
            number
        };
        let WorkspaceState::New { draft } = &mut update.workspace.state else {
            return Err(CoreError::Invalid(
                "allocate a serial only for a new exchange".into(),
            ));
        };
        if draft.sent.contains_key("_serial_allocation") {
            return Err(CoreError::Invalid(
                "abandon or complete the allocated exchange before reserving another".into(),
            ));
        }
        draft.sent.insert("serial".into(), number.to_string());
        draft
            .sent
            .insert("_serial_allocation".into(), id.to_string());
        checkpoint(&tx, &update)?;
        tx.commit()?;
        Ok(SerialReservation {
            id,
            number: number as u64,
            workspace: update.workspace,
        })
    }
    pub fn abandon_serial(
        &mut self,
        id: AllocationId,
        update: WorkspaceUpdate,
    ) -> Result<Workspace> {
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current: Workspace = payload(
            &tx,
            "SELECT payload FROM draft_workspaces WHERE id=?1",
            update.workspace.id.to_string(),
        )?;
        let done: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM serial_abandons WHERE allocation_id=?1)",
            [id.to_string()],
            |r| r.get(0),
        )?;
        if done && current == update.workspace {
            return Ok(current);
        }
        let (session, workspace): (String, String) = tx.query_row(
            "SELECT session_id,workspace_id FROM serial_allocations WHERE id=?1",
            [id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if session != current.session_id.to_string() || workspace != current.id.to_string() {
            return Err(CoreError::Invalid(
                "allocation/workspace membership mismatch".into(),
            ));
        }
        let active = match &current.state {
            WorkspaceState::New { draft } => draft
                .sent
                .get("_serial_allocation")
                .is_some_and(|s| s == &id.to_string()),
            _ => false,
        };
        if !active {
            return Err(CoreError::Invalid(
                "only the current exchange may be abandoned".into(),
            ));
        }
        if allocation_ids(&update.workspace.state).contains(&&id.to_string()) {
            return Err(CoreError::Invalid(
                "abandonment must remove the serial from the workspace".into(),
            ));
        }
        let used: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM serial_uses WHERE allocation_id=?1)",
            [id.to_string()],
            |r| r.get(0),
        )?;
        if used {
            return Err(CoreError::Invalid(
                "a logged serial cannot be abandoned".into(),
            ));
        }
        tx.execute(
            "INSERT INTO serial_abandons VALUES (?1,?2)",
            params![id.to_string(), Utc::now().to_rfc3339()],
        )?;
        checkpoint(&tx, &update)?;
        tx.commit()?;
        Ok(update.workspace)
    }
    pub fn save_report(
        &mut self,
        session: SessionId,
        id: RevisionId,
        bytes: Vec<u8>,
    ) -> Result<Vec<u8>> {
        let author = self.identity()?.station_id.to_string();
        let value: serde_json::Value = decode(&bytes)?;
        let bytes = encode(&value)?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing: Option<(String, Vec<u8>)> = tx
            .query_row(
                "SELECT session_id,payload FROM report_revisions WHERE id=?1",
                [id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((prior_session, prior)) = existing {
            if prior_session != session.to_string() || prior != bytes {
                return Err(CoreError::ImmutableCollision);
            }
        } else {
            tx.execute(
                "INSERT INTO report_revisions VALUES (?1,?2,?3,?4,?5)",
                params![
                    id.to_string(),
                    session.to_string(),
                    author,
                    Utc::now().to_rfc3339(),
                    bytes
                ],
            )?;
        }
        tx.execute("INSERT INTO report_heads VALUES (?1,?2) ON CONFLICT(session_id) DO UPDATE SET revision_id=excluded.revision_id",params![session.to_string(),id.to_string()])?;
        tx.commit()?;
        Ok(bytes)
    }
}

pub(super) fn claim_serial(
    connection: &Connection,
    identity: &ContactIdentity,
    revision: &ContactRevision,
) -> Result<()> {
    let Some(snapshot) = revision.change.snapshot() else {
        return Ok(());
    };
    let existing: Option<String> = connection
        .query_row(
            "SELECT allocation_id FROM serial_uses WHERE creation_revision_id=?1",
            [identity.initial_revision_id.to_string()],
            |r| r.get(0),
        )
        .optional()?;
    let allocation = snapshot.sent.get("_serial_allocation");
    if existing.as_ref().is_some_and(|old| Some(old) != allocation) {
        return Err(CoreError::Invalid(
            "a contact's transmitted serial allocation is immutable".into(),
        ));
    }
    if !matches!(revision.change, RevisionOperation::Create { .. }) {
        let initial: ContactRevision = payload(
            connection,
            "SELECT payload FROM revisions WHERE id=?1",
            identity.initial_revision_id.to_string(),
        )?;
        let original = initial
            .change
            .snapshot()
            .ok_or_else(|| CoreError::Integrity("creation has no snapshot".into()))?;
        if original.sent.get("_serial_allocation") != allocation
            || allocation.is_some() && original.sent.get("serial") != snapshot.sent.get("serial")
        {
            return Err(CoreError::Invalid(
                "cannot invent, drop or change a transmitted serial allocation".into(),
            ));
        }
    }
    let Some(allocation) = allocation else {
        return Ok(());
    };
    let record: Option<(String, String, i64)> = connection
        .query_row(
            "SELECT session_id,station_id,number FROM serial_allocations WHERE id=?1",
            [allocation],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((session, station, number)) = record else {
        if revision.parents.is_empty() {
            return Err(CoreError::NotFound("serial allocation"));
        }
        let initial: ContactRevision = payload(
            connection,
            "SELECT payload FROM revisions WHERE id=?1",
            identity.initial_revision_id.to_string(),
        )?;
        if let Some(original) = initial.change.snapshot() {
            if original.sent.get("_serial_allocation") == Some(allocation)
                && original.sent.get("serial") == snapshot.sent.get("serial")
            {
                return Ok(());
            }
        }
        return Err(CoreError::Invalid(
            "cannot invent or change an inherited serial allocation".into(),
        ));
    };
    if session != identity.session_id.to_string()
        || station != identity.owner_station_id.to_string()
        || snapshot.sent.get("serial") != Some(&number.to_string())
    {
        return Err(CoreError::Invalid(
            "serial allocation does not match the transmitted exchange".into(),
        ));
    }
    let abandoned: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM serial_abandons WHERE allocation_id=?1)",
        [allocation],
        |r| r.get(0),
    )?;
    if abandoned {
        return Err(CoreError::Invalid(
            "abandoned serial cannot be reused".into(),
        ));
    }
    let used: Option<String> = connection
        .query_row(
            "SELECT creation_revision_id FROM serial_uses WHERE allocation_id=?1",
            [allocation],
            |r| r.get(0),
        )
        .optional()?;
    match used {
        Some(root) if root != identity.initial_revision_id.to_string() => {
            return Err(CoreError::Invalid(
                "serial already belongs to another contact".into(),
            ))
        }
        Some(_) => {}
        None => {
            connection.execute(
                "INSERT INTO serial_uses VALUES (?1,?2)",
                params![allocation, identity.initial_revision_id.to_string()],
            )?;
        }
    }
    Ok(())
}

impl Store {
    pub(super) fn verify_session_state(&self) -> Result<()> {
        let mut stmt=self.connection.prepare("SELECT a.id,a.session_id,a.station_id,a.workspace_id,a.number,u.creation_revision_id,EXISTS(SELECT 1 FROM serial_abandons b WHERE b.allocation_id=a.id) FROM serial_allocations a LEFT JOIN serial_uses u ON u.allocation_id=a.id")?;
        type AllocationRow = (String, String, String, String, i64, Option<String>, bool);
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        })?;
        for row in rows {
            let (id, session, station, workspace, number, used, abandoned): AllocationRow = row?;
            for value in [&id, &session, &station, &workspace] {
                value
                    .parse::<uuid::Uuid>()
                    .map_err(|_| CoreError::Integrity("invalid serial ledger identity".into()))?;
            }
            if number <= 0 || number > 999999 || (used.is_some() && abandoned) {
                return Err(CoreError::Integrity(
                    "invalid serial allocation state".into(),
                ));
            }
            let w: Workspace = payload(
                &self.connection,
                "SELECT payload FROM draft_workspaces WHERE id=?1",
                workspace,
            )?;
            if w.session_id.to_string() != session {
                return Err(CoreError::Integrity(
                    "serial/workspace session mismatch".into(),
                ));
            }
            if let Some(creation_id) = used {
                let creation: ContactRevision = payload(
                    &self.connection,
                    "SELECT payload FROM revisions WHERE id=?1",
                    creation_id,
                )?;
                let identity = creation.creation_identity().ok_or_else(|| {
                    CoreError::Integrity("serial use must reference creation".into())
                })?;
                if identity.session_id.to_string() != session
                    || identity.owner_station_id.to_string() != station
                {
                    return Err(CoreError::Integrity(
                        "serial/contact ownership mismatch".into(),
                    ));
                }
                for revision in self.history(identity.id)? {
                    if let Some(q) = revision.change.snapshot() {
                        if q.sent.get("_serial_allocation") != Some(&id)
                            || q.sent.get("serial") != Some(&number.to_string())
                        {
                            return Err(CoreError::Integrity(
                                "contact revision disagrees with serial ledger".into(),
                            ));
                        }
                    }
                }
            } else if !abandoned {
                let referenced = match &w.state {
                    WorkspaceState::New { draft } => {
                        draft.sent.get("_serial_allocation") == Some(&id)
                    }
                    WorkspaceState::Correcting { parked, .. } => {
                        parked.sent.get("_serial_allocation") == Some(&id)
                    }
                };
                if !referenced {
                    return Err(CoreError::Integrity(
                        "issued serial lost its recoverable workspace".into(),
                    ));
                }
            }
        }
        let mut stmt = self
            .connection
            .prepare("SELECT id,author_station_id,payload FROM report_revisions")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Vec<u8>>(2)?,
            ))
        })?;
        for row in rows {
            let (id, author, bytes) = row?;
            id.parse::<uuid::Uuid>()
                .and_then(|_| author.parse::<uuid::Uuid>())
                .map_err(|_| CoreError::Integrity("invalid report identity".into()))?;
            let value: serde_json::Value = decode(&bytes)?;
            if encode(&value)? != bytes {
                return Err(CoreError::Integrity("noncanonical report payload".into()));
            }
        }
        let wrong_heads:bool=self.connection.query_row("SELECT EXISTS(SELECT 1 FROM report_heads h JOIN report_revisions r ON r.id=h.revision_id WHERE h.session_id!=r.session_id)",[],|r|r.get(0))?;
        if wrong_heads {
            return Err(CoreError::Integrity(
                "report head belongs to another session".into(),
            ));
        }
        Ok(())
    }
}

pub(super) fn allocation_ids(state: &WorkspaceState) -> Vec<&String> {
    match state {
        WorkspaceState::New { draft } => draft.sent.get("_serial_allocation").into_iter().collect(),
        WorkspaceState::Correcting { parked, edit, .. } => [parked, edit]
            .into_iter()
            .filter_map(|d| d.sent.get("_serial_allocation"))
            .collect(),
    }
}
