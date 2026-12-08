use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use serde::{de::DeserializeOwned, Serialize};
use uuid::Uuid;

use super::*;

pub type Result<T> = std::result::Result<T, CoreError>;

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("invalid data: {0}")]
    Invalid(String),
    #[error("not found: {0}")]
    NotFound(&'static str),
    #[error("unsupported schema, format, or resolver: {0}")]
    Unsupported(String),
    #[error("immutable ID reused with different content")]
    ImmutableCollision,
    #[error("request ID reused with a different command")]
    RequestCollision,
    #[error("stale revision; current revision is {current}")]
    StaleRevision { current: RevisionId },
    #[error("stale workspace generation; current is {current:?}")]
    StaleWorkspace { current: Option<u64> },
    #[error("projection mismatch for contact {0}")]
    ProjectionMismatch(ContactId),
    #[error("database integrity error: {0}")]
    Integrity(String),
    #[error("database is busy: {0}")]
    Busy(rusqlite::Error),
    #[error("database or disk is full: {0}")]
    Full(rusqlite::Error),
    #[error("storage I/O failure: {0}")]
    StorageIo(rusqlite::Error),
    #[error("storage error: {0}")]
    Sqlite(rusqlite::Error),
    #[error("encoding error: {0}")]
    Encoding(#[from] serde_json::Error),
    #[error("filesystem error: {0}")]
    Io(#[from] std::io::Error),
    #[error("this database is already open in another desktop instance")]
    DesktopInUse,
    #[error("logging worker queue is full; retry later")]
    QueueFull,
    #[error("logging worker stopped")]
    WorkerStopped,
    #[error("logging worker panicked")]
    WorkerPanicked,
}

impl From<rusqlite::Error> for CoreError {
    fn from(error: rusqlite::Error) -> Self {
        use rusqlite::ErrorCode;
        match error.sqlite_error_code() {
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => Self::Busy(error),
            Some(ErrorCode::DiskFull) => Self::Full(error),
            Some(ErrorCode::SystemIoFailure | ErrorCode::CannotOpen) => Self::StorageIo(error),
            _ => Self::Sqlite(error),
        }
    }
}

const SCHEMA: &str = include_str!("schema.sql");
const SCHEMA_VERSION: u32 = 3;
const MAX_PAYLOAD: usize = 4 * 1024 * 1024;

pub(super) struct Store {
    pub connection: Connection,
}

pub(super) fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    let bytes = canonical_bytes(value)?;
    if bytes.len() > MAX_PAYLOAD {
        return Err(CoreError::Invalid("payload exceeds 4 MiB".into()));
    }
    Ok(bytes)
}
pub(super) fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    Ok(serde_json::from_slice(bytes)?)
}
pub(super) fn payload<T: DeserializeOwned>(
    connection: &Connection,
    sql: &str,
    id: String,
) -> Result<T> {
    let bytes: Option<Vec<u8>> = connection.query_row(sql, [id], |r| r.get(0)).optional()?;
    decode(&bytes.ok_or(CoreError::NotFound("record"))?)
}
pub(super) fn payloads<T: DeserializeOwned>(
    connection: &Connection,
    sql: &str,
    id: Option<String>,
) -> Result<Vec<T>> {
    let mut statement = connection.prepare(sql)?;
    let rows = statement.query_map(rusqlite::params_from_iter(id), |r| r.get::<_, Vec<u8>>(0))?;
    rows.map(|row| decode(&row?)).collect()
}
fn journal(connection: &Connection, kind: &str, id: String) -> Result<()> {
    connection.execute(
        "INSERT INTO local_journal(object_kind,object_id) VALUES (?1,?2)",
        params![kind, id],
    )?;
    Ok(())
}
fn validate_session(session: &SessionDefinition) -> Result<()> {
    if session.format_version != FORMAT_VERSION || session.resolver_version != RESOLVER_VERSION {
        return Err(CoreError::Unsupported("session versions".into()));
    }
    if session.name.trim().is_empty() {
        return Err(CoreError::Invalid("session name is empty".into()));
    }
    Ok(())
}
fn validate_snapshot(snapshot: &ContactSnapshot) -> Result<()> {
    if snapshot.callsign.trim().is_empty() {
        return Err(CoreError::Invalid("callsign is empty".into()));
    }
    // No contest rules here. Unusual copied values must remain recordable.
    if snapshot
        .sent
        .keys()
        .chain(snapshot.received.keys())
        .any(|key| key.trim().is_empty())
    {
        return Err(CoreError::Invalid("empty semantic exchange field".into()));
    }
    Ok(())
}

/// Immutable contact metadata is read from the sole creation revision.
pub(super) fn contact_identity(connection: &Connection, id: ContactId) -> Result<ContactIdentity> {
    let root: ContactRevision = payload(
        connection,
        "SELECT payload FROM revisions WHERE contact_id=?1 AND kind='create'",
        id.to_string(),
    )?;
    let identity = root
        .creation_identity()
        .ok_or_else(|| CoreError::Integrity("creation index differs from payload".into()))?;
    if identity.id != id
        || root.format_version != FORMAT_VERSION
        || !root.parents.is_empty()
        || root.author_station_id != identity.owner_station_id
    {
        return Err(CoreError::Integrity("invalid creation revision".into()));
    }
    Ok(identity)
}
fn validate_schema(connection: &Connection) -> Result<()> {
    let version: u32 = connection.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if version != SCHEMA_VERSION {
        return Err(CoreError::Unsupported(format!("schema {version}; this prototype requires schema {SCHEMA_VERSION}. Start a fresh database with --database NEW_PATH; older prototype files are not converted")));
    }
    let recorded: String = connection.query_row(
        "SELECT migration_sql FROM schema_migrations WHERE version=?1",
        [SCHEMA_VERSION],
        |r| r.get(0),
    )?;
    if recorded != SCHEMA {
        return Err(CoreError::Integrity("schema definition mismatch".into()));
    }
    Ok(())
}
impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let mut connection = Connection::open(path)?;
        connection.busy_timeout(Duration::from_secs(2))?;
        connection.pragma_update(None, "foreign_keys", "ON")?;
        let version: u32 = connection.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version != 0 && version != SCHEMA_VERSION {
            validate_schema(&connection)?;
        }
        if version == 0 {
            let tables: u32 = connection.query_row("SELECT count(*) FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'", [], |r| r.get(0))?;
            if tables != 0 {
                return Err(CoreError::Unsupported("unrecognized database".into()));
            }
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(SCHEMA)?;
            tx.execute(
                "INSERT INTO schema_migrations VALUES (?1,?2)",
                params![SCHEMA_VERSION, SCHEMA],
            )?;
            let identity = LocalIdentity {
                station_id: StationId::new(),
                replica_id: ReplicaId::new(),
                incarnation: Uuid::new_v4(),
            };
            tx.execute(
                "INSERT INTO local_identity VALUES (1,?1)",
                [encode(&identity)?],
            )?;
            tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            tx.commit()?;
        }
        validate_schema(&connection)?;
        let journal_mode: String =
            connection.pragma_query_value(None, "journal_mode", |r| r.get(0))?;
        if journal_mode != "wal" {
            connection.pragma_update(None, "journal_mode", "WAL")?;
        }
        connection.pragma_update(None, "synchronous", "FULL")?;
        super::session::initialize_serial_high_water(&mut connection)?;
        let store = Self { connection };
        store.identity()?;
        for session in store.sessions()? {
            validate_session(&session)?;
        }
        Ok(store)
    }
    pub fn identity(&self) -> Result<LocalIdentity> {
        let bytes: Vec<u8> = self.connection.query_row(
            "SELECT payload FROM local_identity WHERE singleton=1",
            [],
            |r| r.get(0),
        )?;
        decode(&bytes)
    }
    pub fn create_session(&mut self, session: SessionDefinition) -> Result<SessionDefinition> {
        validate_session(&session)?;
        let bytes = encode(&session)?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing: Option<Vec<u8>> = tx
            .query_row(
                "SELECT payload FROM sessions WHERE id=?1",
                [session.id.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(existing) = existing {
            if existing != bytes {
                return Err(CoreError::ImmutableCollision);
            }
        } else {
            tx.execute(
                "INSERT INTO sessions VALUES (?1,?2)",
                params![session.id.to_string(), bytes],
            )?;
            journal(&tx, "session", session.id.to_string())?;
        }
        tx.commit()?;
        Ok(session)
    }
    pub fn sessions(&self) -> Result<Vec<SessionDefinition>> {
        payloads(
            &self.connection,
            "SELECT payload FROM sessions ORDER BY id",
            None,
        )
    }
    pub fn contact(&self, id: ContactId) -> Result<EffectiveContact> {
        payload(
            &self.connection,
            "SELECT payload FROM contact_projection WHERE contact_id=?1",
            id.to_string(),
        )
    }
    pub fn contacts(
        &self,
        session: SessionId,
        include_deleted: bool,
    ) -> Result<Vec<EffectiveContact>> {
        let _: SessionDefinition = payload(
            &self.connection,
            "SELECT payload FROM sessions WHERE id=?1",
            session.to_string(),
        )?;
        let sql = if include_deleted {
            "SELECT payload FROM contact_projection WHERE session_id=?1 ORDER BY occurred_at DESC,contact_id"
        } else {
            "SELECT payload FROM contact_projection WHERE session_id=?1 AND deleted=0 ORDER BY occurred_at DESC,contact_id"
        };
        payloads(&self.connection, sql, Some(session.to_string()))
    }
    pub fn history(&self, id: ContactId) -> Result<Vec<ContactRevision>> {
        contact_identity(&self.connection, id)?;
        payloads(
            &self.connection,
            "SELECT payload FROM revisions WHERE contact_id=?1 ORDER BY id",
            Some(id.to_string()),
        )
    }
    pub fn workspaces(&self, session: SessionId) -> Result<Vec<Workspace>> {
        let _: SessionDefinition = payload(
            &self.connection,
            "SELECT payload FROM sessions WHERE id=?1",
            session.to_string(),
        )?;
        payloads(
            &self.connection,
            "SELECT payload FROM draft_workspaces WHERE session_id=?1 ORDER BY id",
            Some(session.to_string()),
        )
    }
    pub fn checkpoint(&mut self, update: WorkspaceUpdate) -> Result<Workspace> {
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        checkpoint(&tx, &update)?;
        tx.commit()?;
        Ok(update.workspace)
    }
    pub fn write(&mut self, request: WriteRequest) -> Result<WriteResult> {
        let command = encode(&request)?;
        let author = self.identity()?.station_id;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let receipt: Option<(Vec<u8>, Vec<u8>)> = tx
            .query_row(
                "SELECT command,result FROM request_receipts WHERE request_id=?1",
                [request.request_id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((prior, result)) = receipt {
            if prior != command {
                return Err(CoreError::RequestCollision);
            }
            return decode(&result);
        }
        if let ContactChange::Create { snapshot, .. } = &request.change {
            if let Some(id) = snapshot.sent.get("_serial_allocation") {
                let update = request.workspace.as_ref().ok_or_else(|| {
                    CoreError::Invalid(
                        "saving a reserved serial requires an atomic workspace transition".into(),
                    )
                })?;
                let workspace: String = tx.query_row(
                    "SELECT workspace_id FROM serial_allocations WHERE id=?1",
                    [id],
                    |r| r.get(0),
                )?;
                if workspace != update.workspace.id.to_string()
                    || super::session::allocation_ids(&update.workspace.state).contains(&id)
                {
                    return Err(CoreError::Invalid(
                        "contact save must consume its serial reservation workspace".into(),
                    ));
                }
            }
        }
        let (identity, parents, change) = match &request.change {
            ContactChange::Create { identity, snapshot } => {
                validate_snapshot(snapshot)?;
                if identity.owner_station_id != author
                    || identity.initial_revision_id != request.revision_id
                {
                    return Err(CoreError::Invalid(
                        "creation owner or initial revision mismatch".into(),
                    ));
                }
                let session: SessionDefinition = payload(
                    &tx,
                    "SELECT payload FROM sessions WHERE id=?1",
                    identity.session_id.to_string(),
                )?;
                validate_session(&session)?;
                let exists: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM revisions WHERE contact_id=?1)",
                    [identity.id.to_string()],
                    |r| r.get(0),
                )?;
                if exists {
                    return Err(CoreError::ImmutableCollision);
                }
                (
                    identity.clone(),
                    vec![],
                    RevisionOperation::Create {
                        session_id: identity.session_id,
                        owner_station_id: identity.owner_station_id,
                        snapshot: snapshot.clone(),
                    },
                )
            }
            other => {
                let (id, base, change, restoring) = match other {
                    ContactChange::Correct {
                        contact_id,
                        base_revision,
                        snapshot,
                    } => (
                        *contact_id,
                        *base_revision,
                        RevisionOperation::Set {
                            snapshot: snapshot.clone(),
                        },
                        false,
                    ),
                    ContactChange::Delete {
                        contact_id,
                        base_revision,
                    } => (
                        *contact_id,
                        *base_revision,
                        RevisionOperation::Delete,
                        false,
                    ),
                    ContactChange::Restore {
                        contact_id,
                        deletion_revision,
                        snapshot,
                    } => (
                        *contact_id,
                        *deletion_revision,
                        RevisionOperation::Set {
                            snapshot: snapshot.clone(),
                        },
                        true,
                    ),
                    ContactChange::Create { .. } => unreachable!(),
                };
                let identity = contact_identity(&tx, id)?;
                let current: EffectiveContact = payload(
                    &tx,
                    "SELECT payload FROM contact_projection WHERE contact_id=?1",
                    id.to_string(),
                )?;
                if current.selected_revision != base || current.conflicted() {
                    return Err(CoreError::StaleRevision {
                        current: current.selected_revision,
                    });
                }
                if restoring != current.snapshot.is_none() {
                    return Err(CoreError::Invalid(
                        "restore requires a deletion; edit/delete requires a live contact".into(),
                    ));
                }
                if let Some(snapshot) = change.snapshot() {
                    validate_snapshot(snapshot)?;
                }
                (identity, vec![base], change)
            }
        };
        if let Some(update) = &request.workspace {
            if update.workspace.session_id != identity.session_id {
                return Err(CoreError::Invalid(
                    "workspace belongs to another session".into(),
                ));
            }
        }
        let revision = ContactRevision {
            format_version: FORMAT_VERSION,
            id: request.revision_id,
            contact_id: identity.id,
            author_station_id: author,
            author_operator_id: request.author_operator_id,
            created_at: request.created_at,
            parents,
            change,
        };
        let collision: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM revisions WHERE id=?1)",
            [revision.id.to_string()],
            |r| r.get(0),
        )?;
        if collision {
            return Err(CoreError::ImmutableCollision);
        }
        let (kind, session, owner) = match &revision.change {
            RevisionOperation::Create {
                session_id,
                owner_station_id,
                ..
            } => (
                "create",
                Some(session_id.to_string()),
                Some(owner_station_id.to_string()),
            ),
            RevisionOperation::Set { .. } => ("set", None, None),
            RevisionOperation::Delete => ("delete", None, None),
        };
        tx.execute(
            "INSERT INTO revisions VALUES (?1,?2,?3,?4,?5,?6)",
            params![
                revision.id.to_string(),
                identity.id.to_string(),
                kind,
                session,
                owner,
                encode(&revision)?
            ],
        )?;
        super::session::claim_serial(&tx, &identity, &revision)?;
        for parent in &revision.parents {
            tx.execute(
                "INSERT INTO revision_parents VALUES (?1,?2,?3)",
                params![
                    identity.id.to_string(),
                    revision.id.to_string(),
                    parent.to_string()
                ],
            )?;
        }
        journal(&tx, "revision", revision.id.to_string())?;
        let revisions = payloads(
            &tx,
            "SELECT payload FROM revisions WHERE contact_id=?1",
            Some(identity.id.to_string()),
        )?;
        let effective = resolve(&revisions)?;
        project(&tx, &effective)?;
        if let Some(update) = &request.workspace {
            checkpoint(&tx, update)?;
        }
        let result = WriteResult {
            request_id: request.request_id,
            contact: effective,
            workspace_generation: request.workspace.as_ref().map(|u| u.workspace.generation),
        };
        tx.execute(
            "INSERT INTO request_receipts VALUES (?1,?2,?3)",
            params![request.request_id.to_string(), command, encode(&result)?],
        )?;
        tx.commit()?;
        Ok(result)
    }
    pub fn rebuild(&mut self) -> Result<usize> {
        self.verify_internal(false)?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let creations: Vec<ContactRevision> = payloads(
            &tx,
            "SELECT payload FROM revisions WHERE kind='create' ORDER BY contact_id",
            None,
        )?;
        tx.execute("DELETE FROM projection_heads", [])?;
        tx.execute("DELETE FROM contact_projection", [])?;
        for creation in &creations {
            let history = payloads(
                &tx,
                "SELECT payload FROM revisions WHERE contact_id=?1",
                Some(creation.contact_id.to_string()),
            )?;
            project(&tx, &resolve(&history)?)?;
        }
        super::session::rebuild_serial_high_water(&tx)?;
        tx.commit()?;
        Ok(creations.len())
    }
    pub fn verify(&self) -> Result<usize> {
        self.verify_internal(true)
    }
    fn verify_internal(&self, check_projections: bool) -> Result<usize> {
        validate_schema(&self.connection)?;
        let integrity: String = self
            .connection
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        if integrity != "ok" {
            return Err(CoreError::Integrity(integrity));
        }
        let foreign_errors: u32 = self.connection.query_row(
            "SELECT count(*) FROM pragma_foreign_key_check",
            [],
            |r| r.get(0),
        )?;
        if foreign_errors != 0 {
            return Err(CoreError::Integrity("foreign key violations".into()));
        }
        for session in self.sessions()? {
            validate_session(&session)?;
        }
        self.verify_session_state()?;
        // Check canonical payloads against their indexed identity, not just their
        // deserialized values, so accidental source/index divergence is detected.
        for (table, key) in [("sessions", "id"), ("revisions", "id")] {
            let mut statement = self
                .connection
                .prepare(&format!("SELECT {key},payload FROM {table}"))?;
            let rows = statement.query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
            })?;
            for row in rows {
                let (id, bytes) = row?;
                let value: serde_json::Value = decode(&bytes)?;
                if canonical_bytes(&value)? != bytes || value["id"].as_str() != Some(id.as_str()) {
                    return Err(CoreError::Integrity(format!(
                        "invalid canonical identity in {table}"
                    )));
                }
                let fields: &[&str] = match table {
                    "revisions" => &["contact_id"],
                    _ => &[],
                };
                for field in fields {
                    let indexed: String = self.connection.query_row(
                        &format!("SELECT {field} FROM {table} WHERE id=?1"),
                        [&id],
                        |r| r.get(0),
                    )?;
                    if value[*field].as_str() != Some(indexed.as_str()) {
                        return Err(CoreError::Integrity(format!(
                            "{table} indexed membership differs from payload"
                        )));
                    }
                }
                if table == "revisions" {
                    let revision: ContactRevision = decode(&bytes)?;
                    if encode(&revision)? != bytes {
                        return Err(CoreError::Integrity(
                            "noncanonical revision representation".into(),
                        ));
                    }
                    let (kind, session, owner): (String, Option<String>, Option<String>) =
                        self.connection.query_row(
                            "SELECT kind,session_id,owner_station_id FROM revisions WHERE id=?1",
                            [&id],
                            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                        )?;
                    let expected = match revision.change {
                        RevisionOperation::Create {
                            session_id,
                            owner_station_id,
                            ..
                        } => (
                            "create",
                            Some(session_id.to_string()),
                            Some(owner_station_id.to_string()),
                        ),
                        RevisionOperation::Set { .. } => ("set", None, None),
                        RevisionOperation::Delete => ("delete", None, None),
                    };
                    if kind != expected.0 || session != expected.1 || owner != expected.2 {
                        return Err(CoreError::Integrity(
                            "revision creation indexes differ from payload".into(),
                        ));
                    }
                }
                let kind = match table {
                    "sessions" => "session",
                    _ => "revision",
                };
                let journaled: bool = self.connection.query_row("SELECT EXISTS(SELECT 1 FROM local_journal WHERE object_kind=?1 AND object_id=?2)", params![kind,id], |r| r.get(0))?;
                if !journaled {
                    return Err(CoreError::Integrity("missing journal entry".into()));
                }
            }
        }
        let orphaned: i64 = self.connection.query_row(
            "SELECT count(*) FROM local_journal j WHERE (j.object_kind='session' AND NOT EXISTS(SELECT 1 FROM sessions WHERE id=j.object_id)) OR (j.object_kind='revision' AND NOT EXISTS(SELECT 1 FROM revisions WHERE id=j.object_id))", [], |r| r.get(0),
        )?;
        if orphaned != 0 {
            return Err(CoreError::Integrity("orphaned journal entries".into()));
        }
        // Enumerate all source histories, including malformed ones without a Create.
        // Enumerating only creation rows would silently hide orphaned revisions.
        let all: Vec<ContactRevision> = payloads(
            &self.connection,
            "SELECT payload FROM revisions ORDER BY contact_id,id",
            None,
        )?;
        let mut histories = std::collections::BTreeMap::<ContactId, Vec<ContactRevision>>::new();
        for revision in all {
            histories
                .entry(revision.contact_id)
                .or_default()
                .push(revision);
        }
        for (contact_id, history) in &histories {
            for revision in history {
                if let Some(snapshot) = revision.change.snapshot() {
                    validate_snapshot(snapshot)?;
                }
                let mut stmt = self.connection.prepare(
                    "SELECT parent_id FROM revision_parents WHERE child_id=?1 ORDER BY parent_id",
                )?;
                let parents: Vec<String> = stmt
                    .query_map([revision.id.to_string()], |r| r.get(0))?
                    .collect::<std::result::Result<_, _>>()?;
                if parents
                    != revision
                        .parents
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                {
                    return Err(CoreError::Integrity(
                        "parent edges differ from revision payload".into(),
                    ));
                }
            }
            let expected = resolve(history)?;
            let identity = &expected.identity;
            if identity.id != *contact_id {
                return Err(CoreError::Integrity("history identity mismatch".into()));
            }
            if !check_projections {
                continue;
            }
            if expected != self.contact(identity.id)? {
                return Err(CoreError::ProjectionMismatch(identity.id));
            }
            type ProjectionIndex = (
                String,
                String,
                bool,
                Option<String>,
                Option<String>,
                Option<i64>,
                u32,
            );
            let indexed: ProjectionIndex = self.connection.query_row(
                "SELECT session_id,selected_revision,deleted,occurred_at,normalized_callsign,frequency_hz,resolver_version FROM contact_projection WHERE contact_id=?1",
                [identity.id.to_string()], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?)),
            )?;
            let snapshot = expected.snapshot.as_ref();
            let wanted = (
                identity.session_id.to_string(),
                expected.selected_revision.to_string(),
                snapshot.is_none(),
                snapshot.map(|q| {
                    q.occurred_at
                        .to_rfc3339_opts(chrono::SecondsFormat::Nanos, true)
                }),
                snapshot.map(|q| q.callsign.trim().to_uppercase()),
                snapshot.map(|q| q.frequency.get() as i64),
                RESOLVER_VERSION,
            );
            if indexed != wanted {
                return Err(CoreError::ProjectionMismatch(identity.id));
            }
            let mut stmt = self.connection.prepare(
                "SELECT revision_id FROM projection_heads WHERE contact_id=?1 ORDER BY revision_id",
            )?;
            let heads: Vec<String> = stmt
                .query_map([identity.id.to_string()], |r| r.get(0))?
                .collect::<std::result::Result<_, _>>()?;
            if heads
                != expected
                    .heads
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
            {
                return Err(CoreError::ProjectionMismatch(identity.id));
            }
        }
        if check_projections {
            super::session::verify_serial_high_water(&self.connection)?;
            let count: i64 =
                self.connection
                    .query_row("SELECT count(*) FROM contact_projection", [], |r| r.get(0))?;
            if count != histories.len() as i64 {
                return Err(CoreError::Integrity("extra contact projections".into()));
            }
        }
        Ok(histories.len())
    }
    pub fn backup(&self, destination: &Path) -> Result<()> {
        let staging = staging_path(destination);
        let reservation = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&staging)?;
        drop(reservation);
        let result = (|| {
            let mut target = Connection::open(&staging)?;
            let backup = rusqlite::backup::Backup::new(&self.connection, &mut target)?;
            backup.run_to_completion(128, Duration::from_millis(5), None)?;
            drop(backup);
            target.execute_batch("PRAGMA journal_mode=DELETE;")?;
            target.close().map_err(|(_, e)| e)?;
            fs::OpenOptions::new()
                .write(true)
                .open(&staging)?
                .sync_all()?;
            publish_staged(&staging, destination)?;
            sync_parent(destination)
        })();
        let _ = fs::remove_file(&staging);
        result
    }
}

pub(super) fn checkpoint(connection: &Connection, update: &WorkspaceUpdate) -> Result<()> {
    let workspace = &update.workspace;
    if workspace.format_version != FORMAT_VERSION {
        return Err(CoreError::Unsupported("workspace format".into()));
    }
    let _: SessionDefinition = payload(
        connection,
        "SELECT payload FROM sessions WHERE id=?1",
        workspace.session_id.to_string(),
    )?;
    if workspace.generation > i64::MAX as u64 {
        return Err(CoreError::Invalid("workspace generation overflow".into()));
    }
    let current: Option<(String, i64)> = connection
        .query_row(
            "SELECT session_id,generation FROM draft_workspaces WHERE id=?1",
            [workspace.id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let current = current
        .map(|(session, generation)| {
            let generation = u64::try_from(generation)
                .map_err(|_| CoreError::Integrity("negative workspace generation".into()))?;
            Ok::<_, CoreError>((session, generation))
        })
        .transpose()?;
    if current.as_ref().map(|(_, generation)| *generation) != update.expected_generation {
        return Err(CoreError::StaleWorkspace {
            current: current.map(|(_, n)| n),
        });
    }
    if let Some((session, _)) = &current {
        if session != &workspace.session_id.to_string() {
            return Err(CoreError::Invalid("workspace session is immutable".into()));
        }
    }
    let next = match update.expected_generation {
        None => 0,
        Some(n) => n
            .checked_add(1)
            .ok_or_else(|| CoreError::Invalid("workspace generation overflow".into()))?,
    };
    if workspace.generation != next {
        return Err(CoreError::Invalid(
            "workspace generation must advance by one".into(),
        ));
    }
    if let WorkspaceState::Correcting {
        contact_id,
        base_revision,
        ..
    } = &workspace.state
    {
        let identity = contact_identity(connection, *contact_id)?;
        let revision: ContactRevision = payload(
            connection,
            "SELECT payload FROM revisions WHERE id=?1",
            base_revision.to_string(),
        )?;
        if identity.session_id != workspace.session_id || revision.contact_id != *contact_id {
            return Err(CoreError::Invalid(
                "correction workspace membership mismatch".into(),
            ));
        }
    }
    let prior: Option<Vec<u8>> = connection
        .query_row(
            "SELECT payload FROM draft_workspaces WHERE id=?1",
            [workspace.id.to_string()],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(prior) = prior {
        fn allocated(state: &WorkspaceState) -> Vec<&String> {
            match state {
                WorkspaceState::New { draft } => {
                    draft.sent.get("_serial_allocation").into_iter().collect()
                }
                WorkspaceState::Correcting { parked, edit, .. } => [parked, edit]
                    .into_iter()
                    .filter_map(|d| d.sent.get("_serial_allocation"))
                    .collect(),
            }
        }
        let prior: Workspace = decode(&prior)?;
        let retained = allocated(&workspace.state);
        for id in allocated(&prior.state) {
            if !retained.contains(&id) {
                let settled:bool=connection.query_row("SELECT EXISTS(SELECT 1 FROM serial_uses WHERE allocation_id=?1 UNION ALL SELECT 1 FROM serial_abandons WHERE allocation_id=?1)",[id],|r|r.get(0))?;
                if !settled {
                    return Err(CoreError::Invalid("complete or explicitly abandon the issued serial before clearing its draft".into()));
                }
            }
        }
    }
    connection.execute("INSERT INTO draft_workspaces VALUES (?1,?2,?3,?4) ON CONFLICT(id) DO UPDATE SET generation=excluded.generation,payload=excluded.payload", params![workspace.id.to_string(),workspace.session_id.to_string(),workspace.generation as i64,encode(workspace)?])?;
    Ok(())
}

fn project(connection: &Connection, contact: &EffectiveContact) -> Result<()> {
    let snapshot = contact.snapshot.as_ref();
    connection.execute("INSERT INTO contact_projection VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9) ON CONFLICT(contact_id) DO UPDATE SET selected_revision=excluded.selected_revision,deleted=excluded.deleted,occurred_at=excluded.occurred_at,normalized_callsign=excluded.normalized_callsign,frequency_hz=excluded.frequency_hz,resolver_version=excluded.resolver_version,payload=excluded.payload", params![contact.identity.id.to_string(),contact.identity.session_id.to_string(),contact.selected_revision.to_string(),snapshot.is_none(),snapshot.map(|q| q.occurred_at.to_rfc3339_opts(chrono::SecondsFormat::Nanos,true)),snapshot.map(|q| q.callsign.trim().to_uppercase()),snapshot.map(|q| q.frequency.get() as i64),RESOLVER_VERSION,encode(contact)?])?;
    connection.execute(
        "DELETE FROM projection_heads WHERE contact_id=?1",
        [contact.identity.id.to_string()],
    )?;
    for head in &contact.heads {
        connection.execute(
            "INSERT INTO projection_heads VALUES (?1,?2)",
            params![contact.identity.id.to_string(), head.to_string()],
        )?;
    }
    Ok(())
}

/// Offline replacement recovery into a NEW path. Existing databases are never
/// overwritten; callers retain the old database until recovery is verified.
pub(super) fn restore_backup(source: &Path, destination: &Path) -> Result<LocalIdentity> {
    if destination.exists() {
        return Err(CoreError::Invalid(
            "restore destination must not exist".into(),
        ));
    }
    // Read-only open: never upgrade or otherwise modify the source backup.
    let source_connection = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let version: u32 = source_connection.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if version != SCHEMA_VERSION {
        return Err(CoreError::Unsupported(format!(
            "backup schema {version}; only current prototype schema {SCHEMA_VERSION} is supported"
        )));
    }
    validate_schema(&source_connection)?;
    let mut staging_name = destination.as_os_str().to_os_string();
    staging_name.push(format!(".restore-{}", Uuid::new_v4()));
    let staging = PathBuf::from(staging_name);
    let result = (|| {
        let source_store = Store {
            connection: source_connection,
        };
        source_store.verify_internal(false)?;
        source_store.backup(&staging)?;
        let mut store = Store::open(&staging)?;
        let mut identity = store.identity()?;
        identity.replica_id = ReplicaId::new();
        identity.incarnation = Uuid::new_v4();
        store.connection.execute(
            "UPDATE local_identity SET payload=?1 WHERE singleton=1",
            [encode(&identity)?],
        )?;
        store.rebuild()?;
        store.verify()?;
        store
            .connection
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE); PRAGMA journal_mode=DELETE;")?;
        store.connection.close().map_err(|(_, e)| e)?;
        fs::OpenOptions::new()
            .write(true)
            .open(&staging)?
            .sync_all()?;
        // A hard link publishes atomically and refuses to overwrite a raced path.
        fs::hard_link(&staging, destination)?;
        fs::remove_file(&staging)?;
        sync_parent(destination)?;
        Ok(identity)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&staging);
    }
    result
}

pub(super) fn staging_path(destination: &Path) -> PathBuf {
    destination.with_file_name(format!(".logger-stage-{}", Uuid::new_v4()))
}

pub(super) fn publish_staged(staging: &Path, destination: &Path) -> std::io::Result<()> {
    #[cfg(any(
        target_os = "linux",
        target_os = "android",
        target_vendor = "apple",
        target_os = "redox"
    ))]
    {
        use rustix::fs::{renameat_with, RenameFlags, CWD};
        renameat_with(CWD, staging, CWD, destination, RenameFlags::NOREPLACE)?;
        Ok(())
    }
    #[cfg(windows)]
    {
        use std::{io, os::windows::ffi::OsStrExt};
        use windows_sys::Win32::Storage::FileSystem::MoveFileW;

        let wide_path = |path: &Path| -> io::Result<Vec<u16>> {
            let absolute = std::path::absolute(path)?;
            let mut wide: Vec<_> = absolute.as_os_str().encode_wide().collect();
            if wide.contains(&0) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "path contains NUL",
                ));
            }
            wide.push(0);
            Ok(wide)
        };
        let source = wide_path(staging)?;
        let target = wide_path(destination)?;
        // Both buffers are NUL-terminated and live for the duration of the call.
        if unsafe { MoveFileW(source.as_ptr(), target.as_ptr()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    #[cfg(not(any(
        target_os = "linux",
        target_os = "android",
        target_vendor = "apple",
        target_os = "redox",
        windows
    )))]
    {
        let _ = (staging, destination);
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "atomic publication is unavailable on this platform",
        ))
    }
}

pub(super) fn sync_parent(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        sync_directory(parent)?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

pub(super) fn sync_directory(path: &Path) -> Result<()> {
    #[cfg(unix)]
    fs::File::open(path)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}
