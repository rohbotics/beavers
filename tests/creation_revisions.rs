//! Production regression coverage for creation-as-revision storage.
use chrono::Utc;
use logger::{
    contest::{self, ContestConfig},
    core::*,
};
use rusqlite::{params, Connection};
use std::{collections::BTreeMap, fs, path::PathBuf};
struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("logger-creation-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }
    fn file(&self) -> PathBuf {
        self.0.join("log.sqlite")
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn snapshot() -> ContactSnapshot {
    ContactSnapshot {
        occurred_at: contest::cqp_start(),
        callsign: "W1AW".into(),
        sent: BTreeMap::new(),
        received: BTreeMap::new(),
        frequency: FrequencyHz::new(14_250_000).unwrap(),
        band: Band::new("20m").unwrap(),
        radio_mode: RadioMode::Usb,
        attribution: Attribution {
            radio_operator: None,
            logger: None,
        },
        notes: "original ☃ <EOR>".into(),
        uncertain: false,
        excluded: false,
    }
}
fn root(session: SessionId, owner: StationId) -> ContactRevision {
    ContactRevision {
        format_version: FORMAT_VERSION,
        id: RevisionId::new(),
        contact_id: ContactId::new(),
        author_station_id: owner,
        author_operator_id: None,
        created_at: Utc::now(),
        parents: vec![],
        change: RevisionOperation::Create {
            session_id: session,
            owner_station_id: owner,
            snapshot: snapshot(),
        },
    }
}
fn child(
    root: &ContactRevision,
    author: StationId,
    mut parents: Vec<RevisionId>,
    change: RevisionOperation,
) -> ContactRevision {
    parents.sort();
    ContactRevision {
        id: RevisionId::new(),
        author_station_id: author,
        parents,
        change,
        ..root.clone()
    }
}
fn request(root: &ContactRevision) -> WriteRequest {
    WriteRequest {
        request_id: RequestId::new(),
        revision_id: root.id,
        created_at: root.created_at,
        author_operator_id: None,
        change: ContactChange::Create {
            identity: root.creation_identity().unwrap(),
            snapshot: root.change.snapshot().unwrap().clone(),
        },
        workspace: None,
    }
}
fn insert(db: &Connection, revision: &ContactRevision) {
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
    db.execute(
        "INSERT INTO revisions VALUES (?1,?2,?3,?4,?5,?6)",
        params![
            revision.id.to_string(),
            revision.contact_id.to_string(),
            kind,
            session,
            owner,
            canonical_bytes(revision).unwrap()
        ],
    )
    .unwrap();
    for p in &revision.parents {
        db.execute(
            "INSERT INTO revision_parents VALUES (?1,?2,?3)",
            params![
                revision.contact_id.to_string(),
                revision.id.to_string(),
                p.to_string()
            ],
        )
        .unwrap();
    }
    db.execute(
        "INSERT INTO local_journal(object_kind,object_id) VALUES ('revision',?1)",
        [revision.id.to_string()],
    )
    .unwrap();
}
fn permutations<T: Clone>(items: &[T]) -> Vec<Vec<T>> {
    if items.is_empty() {
        return vec![vec![]];
    }
    let mut out = vec![];
    for i in 0..items.len() {
        let mut rest = items.to_vec();
        let first = rest.remove(i);
        for mut tail in permutations(&rest) {
            tail.insert(0, first.clone());
            out.push(tail);
        }
    }
    out
}

#[test]
fn creation_is_the_only_identity_source_and_one_journal_object() {
    let dir = Directory::new();
    let core = LoggingCore::open(dir.file()).unwrap();
    let owner = core.identity().unwrap().wait().unwrap().station_id;
    let s = core
        .create_session(ContestConfig::cqp("K6TEST", "SCLA").session().unwrap())
        .unwrap()
        .wait()
        .unwrap();
    let creation = root(s.id, owner);
    let req = request(&creation);
    let saved = core.write(req.clone()).unwrap().wait().unwrap();
    assert_eq!(
        saved.contact.identity,
        creation.creation_identity().unwrap()
    );
    assert_eq!(
        core.history(creation.contact_id).unwrap().wait().unwrap(),
        vec![creation.clone()]
    );
    assert_eq!(core.write(req).unwrap().wait().unwrap(), saved);
    core.shutdown().unwrap();
    let db = Connection::open(dir.file()).unwrap();
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM sqlite_master WHERE name='contacts'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM local_journal", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        2
    );
    let bytes: Vec<u8> = db
        .query_row(
            "SELECT payload FROM revisions WHERE kind='create'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(bytes, canonical_bytes(&creation).unwrap());
    let mut duplicate = creation.clone();
    duplicate.id = RevisionId::new();
    assert!(db
        .execute(
            "INSERT INTO revisions VALUES (?1,?2,'create',?3,?4,?5)",
            params![
                duplicate.id.to_string(),
                duplicate.contact_id.to_string(),
                s.id.to_string(),
                owner.to_string(),
                canonical_bytes(&duplicate).unwrap()
            ]
        )
        .is_err());
    assert!(db
        .execute(
            "UPDATE revisions SET owner_station_id=?1",
            [StationId::new().to_string()]
        )
        .is_err());
    assert!(db.execute("DELETE FROM revisions", []).is_err());
}

#[test]
fn complete_branching_batches_rebuild_identically_in_all_orders() {
    let s = ContestConfig::cqp("K6TEST", "SCLA").session().unwrap();
    let owner = StationId::new();
    let other = StationId::new();
    let creation = root(s.id, owner);
    let a = child(
        &creation,
        owner,
        vec![creation.id],
        RevisionOperation::Set {
            snapshot: snapshot(),
        },
    );
    let b = child(
        &creation,
        other,
        vec![creation.id],
        RevisionOperation::Delete,
    );
    let merge = child(
        &creation,
        other,
        vec![a.id, b.id],
        RevisionOperation::Set {
            snapshot: snapshot(),
        },
    );
    let history = vec![creation.clone(), a.clone(), b.clone(), merge];
    let expected = resolve(&history).unwrap();
    assert!(resolve(&[creation.clone(), a, b]).unwrap().conflicted());
    for order in permutations(&history) {
        let dir = Directory::new();
        let core = LoggingCore::open(dir.file()).unwrap();
        core.create_session(s.clone()).unwrap().wait().unwrap();
        core.shutdown().unwrap();
        let mut db = Connection::open(dir.file()).unwrap();
        db.pragma_update(None, "foreign_keys", "ON").unwrap();
        let tx = db.transaction().unwrap();
        for r in &order {
            insert(&tx, r);
        }
        tx.commit().unwrap();
        drop(db);
        let core = LoggingCore::open(dir.file()).unwrap();
        assert_eq!(core.rebuild_projections().unwrap().wait().unwrap(), 1);
        assert_eq!(
            core.contact(creation.contact_id).unwrap().wait().unwrap(),
            expected
        );
        assert_eq!(core.verify().unwrap().wait().unwrap(), 1);
        core.shutdown().unwrap();
    }
}

#[test]
fn verifier_and_rebuild_do_not_hide_histories_without_creation() {
    let dir = Directory::new();
    let core = LoggingCore::open(dir.file()).unwrap();
    let s = core
        .create_session(ContestConfig::cqp("K6TEST", "SCLA").session().unwrap())
        .unwrap()
        .wait()
        .unwrap();
    core.shutdown().unwrap();
    let creation = root(s.id, StationId::new());
    let mut a = child(
        &creation,
        creation.author_station_id,
        vec![RevisionId::new()],
        RevisionOperation::Delete,
    );
    let b = child(
        &creation,
        creation.author_station_id,
        vec![a.id],
        RevisionOperation::Delete,
    );
    a.parents = vec![b.id];
    let mut db = Connection::open(dir.file()).unwrap();
    db.pragma_update(None, "foreign_keys", "ON").unwrap();
    let tx = db.transaction().unwrap();
    insert(&tx, &a);
    insert(&tx, &b);
    tx.commit().unwrap();
    drop(db);
    let core = LoggingCore::open(dir.file()).unwrap();
    assert!(core.verify().unwrap().wait().is_err());
    assert!(core.rebuild_projections().unwrap().wait().is_err());
    core.shutdown().unwrap();
}

#[test]
fn creation_metadata_indexes_and_payload_must_agree() {
    let dir = Directory::new();
    let core = LoggingCore::open(dir.file()).unwrap();
    let s = core
        .create_session(ContestConfig::cqp("K6TEST", "SCLA").session().unwrap())
        .unwrap()
        .wait()
        .unwrap();
    core.shutdown().unwrap();
    let creation = root(s.id, StationId::new());
    let mut db = Connection::open(dir.file()).unwrap();
    let tx = db.transaction().unwrap();
    insert(&tx, &creation);
    tx.commit().unwrap();
    db.execute_batch("DROP TRIGGER immutable_revision_update")
        .unwrap();
    db.execute(
        "UPDATE revisions SET owner_station_id=?1",
        [StationId::new().to_string()],
    )
    .unwrap();
    drop(db);
    let core = LoggingCore::open(dir.file()).unwrap();
    assert!(matches!(
        core.verify().unwrap().wait(),
        Err(CoreError::Integrity(_))
    ));
    assert!(core.rebuild_projections().unwrap().wait().is_err());
    core.shutdown().unwrap();
}

#[test]
fn create_cannot_be_redefined_as_an_edit_or_authored_by_another_owner() {
    let s = SessionId::new();
    let owner = StationId::new();
    let creation = root(s, owner);
    let mut wrong = creation.clone();
    wrong.author_station_id = StationId::new();
    assert!(resolve(&[wrong]).is_err());
    let mut wrong = creation.clone();
    wrong.parents = vec![RevisionId::new()];
    assert!(resolve(&[wrong]).is_err());
    let mut second = root(SessionId::new(), StationId::new());
    second.contact_id = creation.contact_id;
    assert!(resolve(&[creation.clone(), second]).is_err());
    let mut value = serde_json::to_value(child(
        &creation,
        owner,
        vec![creation.id],
        RevisionOperation::Set {
            snapshot: snapshot(),
        },
    ))
    .unwrap();
    value["change"]["owner_station_id"] = serde_json::json!(StationId::new());
    assert!(serde_json::from_value::<ContactRevision>(value).is_err());
}

#[test]
fn initial_snapshot_supports_correction_recovery_and_delete_undo() {
    use logger::application::{DesktopSession, SessionOptions};
    let dir = Directory::new();
    let config = ContestConfig::field_day("K6TEST", "1D", "SCV");
    let mut app = DesktopSession::open(
        &dir.file(),
        SessionOptions {
            config: Some(config),
            ..Default::default()
        },
    )
    .unwrap();
    let mut draft = app.entry().clone();
    draft.callsign = "W1AW".into();
    draft.received = BTreeMap::from([
        ("class".into(), "2A".into()),
        ("section".into(), "CT".into()),
    ]);
    app.set_entry(draft);
    app.submit(FrequencyHz::new(14_250_000).unwrap(), RadioMode::Usb);
    app.flush().unwrap();
    let id = app.contacts[0].identity.id;
    app.begin_correction(id);
    app.flush().unwrap();
    drop(app);
    let mut app = DesktopSession::open(&dir.file(), SessionOptions::default()).unwrap();
    assert_eq!(app.original().unwrap().callsign, "W1AW");
    app.delete();
    app.flush().unwrap();
    drop(app);
    let mut app = DesktopSession::open(&dir.file(), SessionOptions::default()).unwrap();
    assert_eq!(app.deleted.len(), 1);
    app.undo_delete();
    app.flush().unwrap();
    assert_eq!(app.contacts[0].identity.id, id);
}

#[test]
fn serial_use_references_creation_and_survives_projection_rebuild() {
    use logger::application::{DesktopSession, SessionOptions};
    let dir = Directory::new();
    let mut app = DesktopSession::open(
        &dir.file(),
        SessionOptions {
            demo: true,
            demo_contest: Some(contest::Contest::Cqp),
            ..Default::default()
        },
    )
    .unwrap();
    app.flush().unwrap();
    drop(app);
    let db = Connection::open(dir.file()).unwrap();
    let count:i64=db.query_row("SELECT count(*) FROM serial_uses u JOIN revisions r ON r.id=u.creation_revision_id WHERE r.kind='create'",[],|r|r.get(0)).unwrap();
    assert_eq!(count, 5);
    let before: Vec<(String, String)> = {
        let mut stmt = db
            .prepare(
                "SELECT allocation_id,creation_revision_id FROM serial_uses ORDER BY allocation_id",
            )
            .unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<std::result::Result<_, _>>()
            .unwrap()
    };
    drop(db);
    let core = LoggingCore::open(dir.file()).unwrap();
    assert_eq!(core.rebuild_projections().unwrap().wait().unwrap(), 5);
    assert_eq!(core.verify().unwrap().wait().unwrap(), 5);
    core.shutdown().unwrap();
    let db = Connection::open(dir.file()).unwrap();
    let mut stmt = db
        .prepare(
            "SELECT allocation_id,creation_revision_id FROM serial_uses ORDER BY allocation_id",
        )
        .unwrap();
    let after: Vec<(String, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<std::result::Result<_, _>>()
        .unwrap();
    assert_eq!(before, after);
}

#[test]
fn inherited_allocation_cannot_change_and_deleted_history_sets_serial_highwater() {
    let dir = Directory::new();
    let core = LoggingCore::open(dir.file()).unwrap();
    let owner = core.identity().unwrap().wait().unwrap().station_id;
    let s = core
        .create_session(ContestConfig::cqp("K6TEST", "SCLA").session().unwrap())
        .unwrap()
        .wait()
        .unwrap();
    core.shutdown().unwrap();
    let mut creation = root(s.id, owner);
    if let RevisionOperation::Create { snapshot, .. } = &mut creation.change {
        snapshot.sent.insert("serial".into(), "55".into());
        snapshot
            .sent
            .insert("_serial_allocation".into(), AllocationId::new().to_string());
    }
    let mut db = Connection::open(dir.file()).unwrap();
    // An older database has the same source schema and no serial projection.
    db.execute_batch("DROP TRIGGER record_historical_serial; DROP TABLE serial_high_water;")
        .unwrap();
    let tx = db.transaction().unwrap();
    insert(&tx, &creation);
    tx.commit().unwrap();
    drop(db);
    let core = LoggingCore::open(dir.file()).unwrap();
    let db = Connection::open(dir.file()).unwrap();
    let projected: i64 = db
        .query_row("SELECT number FROM serial_high_water", [], |row| row.get(0))
        .unwrap();
    assert_eq!(projected, 55);
    drop(db);
    core.rebuild_projections().unwrap().wait().unwrap();
    let req = |snapshot: ContactSnapshot| WriteRequest {
        request_id: RequestId::new(),
        revision_id: RevisionId::new(),
        created_at: Utc::now(),
        author_operator_id: None,
        change: ContactChange::Correct {
            contact_id: creation.contact_id,
            base_revision: creation.id,
            snapshot,
        },
        workspace: None,
    };
    let mut changed = creation.change.snapshot().unwrap().clone();
    changed.sent.remove("_serial_allocation");
    assert!(core.write(req(changed)).unwrap().wait().is_err());
    let mut changed = creation.change.snapshot().unwrap().clone();
    changed.sent.insert("serial".into(), "56".into());
    assert!(core.write(req(changed)).unwrap().wait().is_err());
    let corrected = core
        .write(req(creation.change.snapshot().unwrap().clone()))
        .unwrap()
        .wait()
        .unwrap();
    core.write(WriteRequest {
        request_id: RequestId::new(),
        revision_id: RevisionId::new(),
        created_at: Utc::now(),
        author_operator_id: None,
        change: ContactChange::Delete {
            contact_id: creation.contact_id,
            base_revision: corrected.contact.selected_revision,
        },
        workspace: None,
    })
    .unwrap()
    .wait()
    .unwrap();
    let reservation = core
        .reserve_serial(
            AllocationId::new(),
            WorkspaceUpdate {
                expected_generation: None,
                workspace: Workspace {
                    format_version: FORMAT_VERSION,
                    id: WorkspaceId::new(),
                    session_id: s.id,
                    generation: 0,
                    state: WorkspaceState::New {
                        draft: Draft::default(),
                    },
                },
            },
        )
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(reservation.number, 56);
    assert_eq!(core.verify().unwrap().wait().unwrap(), 1);
    core.shutdown().unwrap();

    let backup = dir.0.join("backup.sqlite");
    let restored = dir.0.join("restored.sqlite");
    // A restored log must keep both the historical floor and the allocation ledger.
    let core = LoggingCore::open(dir.file()).unwrap();
    core.backup(&backup).unwrap().wait().unwrap();
    core.shutdown().unwrap();
    LoggingCore::restore_backup(&backup, &restored).unwrap();
    let core = LoggingCore::open(&restored).unwrap();
    let next = core
        .reserve_serial(
            AllocationId::new(),
            WorkspaceUpdate {
                expected_generation: None,
                workspace: Workspace {
                    id: WorkspaceId::new(),
                    generation: 0,
                    state: WorkspaceState::New {
                        draft: Draft::default(),
                    },
                    ..reservation.workspace
                },
            },
        )
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(next.number, 57);
    assert_eq!(core.verify().unwrap().wait().unwrap(), 1);
}
