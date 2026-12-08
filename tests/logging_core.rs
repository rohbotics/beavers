use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use chrono::{TimeZone, Utc};
use logger::core::*;
use uuid::Uuid;

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("logger-core-{}", Uuid::new_v4()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn session() -> SessionDefinition {
    SessionDefinition {
        id: SessionId::new(),
        name: "Field Day log".into(),
        definition: b"exact definition\n".to_vec(),
        station: BTreeMap::from([("callsign".into(), "W1AW".into())]),
        format_version: FORMAT_VERSION,
        resolver_version: RESOLVER_VERSION,
        engine_version: "prototype-v1".into(),
    }
}
fn snapshot() -> ContactSnapshot {
    ContactSnapshot {
        occurred_at: Utc.with_ymd_and_hms(2026, 6, 27, 23, 59, 59).unwrap(),
        callsign: "k6abc/p".into(),
        sent: BTreeMap::from([("serial".into(), "001".into())]),
        received: BTreeMap::from([
            ("class".into(), "2A".into()),
            ("section".into(), "SCV".into()),
        ]),
        frequency: FrequencyHz::parse_mhz("14.250001").unwrap(),
        band: Band::new("20m").unwrap(),
        radio_mode: RadioMode::Usb,
        attribution: Attribution {
            radio_operator: Some(OperatorId::new()),
            logger: Some(OperatorId::new()),
        },
        notes: "uncertain copied text preserved".into(),
        uncertain: false,
        excluded: false,
    }
}
fn create(core: &LoggingCore, session: SessionId, snapshot: ContactSnapshot) -> WriteRequest {
    let revision = RevisionId::new();
    WriteRequest {
        request_id: RequestId::new(),
        revision_id: revision,
        created_at: Utc::now(),
        author_operator_id: None,
        change: ContactChange::Create {
            identity: ContactIdentity {
                id: ContactId::new(),
                session_id: session,
                owner_station_id: core.identity().unwrap().wait().unwrap().station_id,
                initial_revision_id: revision,
            },
            snapshot,
        },
        workspace: None,
    }
}
fn change(change: ContactChange) -> WriteRequest {
    WriteRequest {
        request_id: RequestId::new(),
        revision_id: RevisionId::new(),
        created_at: Utc::now(),
        author_operator_id: None,
        change,
        workspace: None,
    }
}
fn workspace(session: SessionId) -> Workspace {
    Workspace {
        format_version: FORMAT_VERSION,
        id: WorkspaceId::new(),
        session_id: session,
        generation: 0,
        state: WorkspaceState::New {
            draft: Draft {
                callsign: "K6ABC".into(),
                ..Default::default()
            },
        },
    }
}
fn open(path: &Path) -> LoggingCore {
    LoggingCore::open(path).unwrap()
}

#[test]
fn contact_lifecycle_survives_restart_and_rebuild() {
    let dir = Directory::new();
    let path = dir.path("log.sqlite");
    let core = open(&path);
    let session = core.create_session(session()).unwrap().wait().unwrap();
    let original = snapshot();
    let request = create(&core, session.id, original.clone());
    let saved = core.write(request.clone()).unwrap().wait().unwrap();
    assert_eq!(saved.contact.snapshot, Some(original.clone()));
    assert_eq!(core.write(request).unwrap().wait().unwrap(), saved);
    let id = saved.contact.identity.id;
    let mut corrected = original.clone();
    corrected.callsign = "K6XYZ".into();
    let edited = core
        .write(change(ContactChange::Correct {
            contact_id: id,
            base_revision: saved.contact.selected_revision,
            snapshot: corrected.clone(),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let stale = core
        .write(change(ContactChange::Delete {
            contact_id: id,
            base_revision: saved.contact.selected_revision,
        }))
        .unwrap()
        .wait();
    assert!(matches!(stale, Err(CoreError::StaleRevision { .. })));
    let deleted = core
        .write(change(ContactChange::Delete {
            contact_id: id,
            base_revision: edited.contact.selected_revision,
        }))
        .unwrap()
        .wait()
        .unwrap();
    assert!(deleted.contact.snapshot.is_none());
    assert!(core
        .contacts(session.id, false)
        .unwrap()
        .wait()
        .unwrap()
        .is_empty());
    let restored = core
        .write(change(ContactChange::Restore {
            contact_id: id,
            deletion_revision: deleted.contact.selected_revision,
            snapshot: corrected,
        }))
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(core.history(id).unwrap().wait().unwrap().len(), 4);
    assert_eq!(core.verify().unwrap().wait().unwrap(), 1);
    core.shutdown().unwrap();
    let core = open(&path);
    assert_eq!(core.contact(id).unwrap().wait().unwrap(), restored.contact);
    assert_eq!(core.rebuild_projections().unwrap().wait().unwrap(), 1);
    assert_eq!(core.verify().unwrap().wait().unwrap(), 1);
    assert_eq!(core.contact(id).unwrap().wait().unwrap(), restored.contact);
}

#[test]
fn request_and_immutable_collisions_do_not_create_partial_records() {
    let dir = Directory::new();
    let core = open(&dir.path("log.sqlite"));
    let session = core.create_session(session()).unwrap().wait().unwrap();
    let request = create(&core, session.id, snapshot());
    core.write(request.clone()).unwrap().wait().unwrap();
    let mut changed = request.clone();
    changed.created_at += chrono::Duration::seconds(1);
    assert!(matches!(
        core.write(changed).unwrap().wait(),
        Err(CoreError::RequestCollision)
    ));
    let mut collision = request.clone();
    collision.request_id = RequestId::new();
    assert!(matches!(
        core.write(collision).unwrap().wait(),
        Err(CoreError::ImmutableCollision)
    ));
    let mut different_contact = create(&core, session.id, snapshot());
    different_contact.revision_id = request.revision_id;
    if let ContactChange::Create { identity, .. } = &mut different_contact.change {
        identity.initial_revision_id = request.revision_id;
    }
    assert!(matches!(
        core.write(different_contact).unwrap().wait(),
        Err(CoreError::ImmutableCollision)
    ));
    assert_eq!(
        core.contacts(session.id, true)
            .unwrap()
            .wait()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(core.verify().unwrap().wait().unwrap(), 1);
    // Equal QSO content with independent identity is intentionally retained.
    core.write(create(&core, session.id, snapshot()))
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(
        core.contacts(session.id, true)
            .unwrap()
            .wait()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn workspace_cas_and_contact_consumption_are_atomic() {
    let dir = Directory::new();
    let path = dir.path("log.sqlite");
    let core = open(&path);
    let session = core.create_session(session()).unwrap().wait().unwrap();
    let draft = workspace(session.id);
    let initial = WorkspaceUpdate {
        expected_generation: None,
        workspace: draft.clone(),
    };
    core.checkpoint(initial.clone()).unwrap().wait().unwrap();
    assert!(matches!(
        core.checkpoint(initial).unwrap().wait(),
        Err(CoreError::StaleWorkspace { .. })
    ));
    let mut cleared = draft.clone();
    cleared.generation = 1;
    cleared.state = WorkspaceState::New {
        draft: Draft::default(),
    };
    let mut request = create(&core, session.id, snapshot());
    request.workspace = Some(WorkspaceUpdate {
        expected_generation: Some(99),
        workspace: cleared.clone(),
    });
    assert!(matches!(
        core.write(request.clone()).unwrap().wait(),
        Err(CoreError::StaleWorkspace { .. })
    ));
    assert!(core
        .contacts(session.id, true)
        .unwrap()
        .wait()
        .unwrap()
        .is_empty());
    assert_eq!(
        core.workspaces(session.id).unwrap().wait().unwrap(),
        vec![draft]
    );
    request.workspace.as_mut().unwrap().expected_generation = Some(0);
    let saved = core.write(request.clone()).unwrap().wait().unwrap();
    assert_eq!(saved.workspace_generation, Some(1));
    // A later draft must not be consumed by a retry of the committed command.
    let mut later = cleared.clone();
    later.generation = 2;
    later.state = WorkspaceState::New {
        draft: Draft {
            callsign: "NEXT".into(),
            ..Default::default()
        },
    };
    core.checkpoint(WorkspaceUpdate {
        expected_generation: Some(1),
        workspace: later.clone(),
    })
    .unwrap()
    .wait()
    .unwrap();
    assert_eq!(core.write(request).unwrap().wait().unwrap(), saved);
    core.shutdown().unwrap();
    let core = open(&path);
    assert_eq!(
        core.workspaces(session.id).unwrap().wait().unwrap(),
        vec![later]
    );
    assert_eq!(core.verify().unwrap().wait().unwrap(), 1);
}

#[test]
fn correction_workspace_preserves_parked_text_and_validates_membership() {
    let dir = Directory::new();
    let core = open(&dir.path("log.sqlite"));
    let session = core.create_session(session()).unwrap().wait().unwrap();
    let saved = core
        .write(create(&core, session.id, snapshot()))
        .unwrap()
        .wait()
        .unwrap();
    let parked = Draft {
        callsign: "NEXT".into(),
        received: BTreeMap::from([("serial".into(), "0007".into())]),
        ..Default::default()
    };
    let mut correction = workspace(session.id);
    correction.state = WorkspaceState::Correcting {
        contact_id: saved.contact.identity.id,
        base_revision: saved.contact.selected_revision,
        parked: parked.clone(),
        edit: Draft {
            callsign: "CORRECTION".into(),
            ..Default::default()
        },
    };
    core.checkpoint(WorkspaceUpdate {
        expected_generation: None,
        workspace: correction.clone(),
    })
    .unwrap()
    .wait()
    .unwrap();
    assert_eq!(
        core.workspaces(session.id).unwrap().wait().unwrap(),
        vec![correction.clone()]
    );
    let mut restored = correction.clone();
    restored.generation = 1;
    restored.state = WorkspaceState::New { draft: parked };
    let mut request = change(ContactChange::Delete {
        contact_id: saved.contact.identity.id,
        base_revision: saved.contact.selected_revision,
    });
    request.workspace = Some(WorkspaceUpdate {
        expected_generation: Some(0),
        workspace: restored.clone(),
    });
    core.write(request).unwrap().wait().unwrap();
    assert_eq!(
        core.workspaces(session.id).unwrap().wait().unwrap(),
        vec![restored]
    );
    let other = core
        .create_session(super_session())
        .unwrap()
        .wait()
        .unwrap();
    correction.id = WorkspaceId::new();
    correction.session_id = other.id;
    assert!(matches!(
        core.checkpoint(WorkspaceUpdate {
            expected_generation: None,
            workspace: correction
        })
        .unwrap()
        .wait(),
        Err(CoreError::Invalid(_))
    ));
}
fn super_session() -> SessionDefinition {
    session()
}

#[test]
fn backup_restore_preserves_history_and_changes_replica_incarnation() {
    let dir = Directory::new();
    let core = open(&dir.path("live.sqlite"));
    let session = core.create_session(session()).unwrap().wait().unwrap();
    let saved = core
        .write(create(&core, session.id, snapshot()))
        .unwrap()
        .wait()
        .unwrap();
    let identity = core.identity().unwrap().wait().unwrap();
    let backup = dir.path("backup.sqlite");
    core.backup(backup.clone()).unwrap().wait().unwrap();
    assert!(core.backup(backup.clone()).unwrap().wait().is_err());
    core.shutdown().unwrap();
    let restored = dir.path("restored.sqlite");
    let replacement = LoggingCore::restore_backup(&backup, &restored).unwrap();
    assert_eq!(replacement.station_id, identity.station_id);
    assert_ne!(replacement.replica_id, identity.replica_id);
    assert_ne!(replacement.incarnation, identity.incarnation);
    assert!(LoggingCore::restore_backup(&backup, &restored).is_err());
    let recovered = open(&restored);
    assert_eq!(
        recovered
            .contact(saved.contact.identity.id)
            .unwrap()
            .wait()
            .unwrap(),
        saved.contact
    );
    assert_eq!(recovered.verify().unwrap().wait().unwrap(), 1);
}

#[test]
fn future_schema_and_mutation_of_history_are_rejected() {
    let dir = Directory::new();
    let path = dir.path("log.sqlite");
    let core = open(&path);
    let session = core.create_session(session()).unwrap().wait().unwrap();
    core.shutdown().unwrap();
    let db = rusqlite::Connection::open(&path).unwrap();
    assert!(db
        .execute("DELETE FROM sessions WHERE id=?1", [session.id.to_string()])
        .is_err());
    db.pragma_update(None, "user_version", 999).unwrap();
    drop(db);
    assert!(matches!(
        LoggingCore::open(&path),
        Err(CoreError::Unsupported(_))
    ));
}

#[test]
fn indexed_projection_corruption_can_be_detected_and_rebuilt() {
    let dir = Directory::new();
    let path = dir.path("log.sqlite");
    let core = open(&path);
    let session = core.create_session(session()).unwrap().wait().unwrap();
    core.write(create(&core, session.id, snapshot()))
        .unwrap()
        .wait()
        .unwrap();
    core.shutdown().unwrap();
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute("DELETE FROM projection_heads", []).unwrap();
    drop(db);
    let core = open(&path);
    assert!(matches!(
        core.verify().unwrap().wait(),
        Err(CoreError::ProjectionMismatch(_))
    ));
    assert_eq!(core.rebuild_projections().unwrap().wait().unwrap(), 1);
    assert_eq!(core.verify().unwrap().wait().unwrap(), 1);
}

#[test]
fn crash_child() {
    let Ok(path) = std::env::var("LOGGER_CRASH_DB") else {
        return;
    };
    let core = open(Path::new(&path));
    let session = core.create_session(session()).unwrap().wait().unwrap();
    let request = create(&core, session.id, snapshot());
    fs::write(
        format!("{path}.request.json"),
        serde_json::to_vec(&request).unwrap(),
    )
    .unwrap();
    let pending = core.write(request).unwrap();
    // The completion exists but the caller has not consumed it. A barrier query
    // proves the worker finished the transaction before abrupt process exit.
    core.sessions().unwrap().wait().unwrap();
    std::mem::forget(pending);
    std::process::exit(0);
}

#[test]
fn committed_write_survives_process_exit_without_consuming_reply() {
    let dir = Directory::new();
    let path = dir.path("crash.sqlite");
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "crash_child", "--nocapture"])
        .env("LOGGER_CRASH_DB", &path)
        .status()
        .unwrap();
    assert!(status.success());
    let request: WriteRequest =
        serde_json::from_slice(&fs::read(format!("{}.request.json", path.display())).unwrap())
            .unwrap();
    let ContactChange::Create { identity, snapshot } = &request.change else {
        panic!("expected a creation request");
    };
    let core = open(&path);
    let contact = core.contact(identity.id).unwrap().wait().unwrap();
    assert_eq!(contact.selected_revision, request.revision_id);
    assert_eq!(contact.snapshot.as_ref(), Some(snapshot));

    let db =
        rusqlite::Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    let receipt_bytes: Vec<u8> = db
        .query_row(
            "SELECT result FROM request_receipts WHERE request_id = ?1",
            [request.request_id.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    let receipt: WriteResult = serde_json::from_slice(&receipt_bytes).unwrap();
    assert_eq!(receipt.contact, contact);
    drop(db);

    let result = core.write(request).unwrap().wait().unwrap();
    assert_eq!(result, receipt);
    assert_eq!(
        core.history(result.contact.identity.id)
            .unwrap()
            .wait()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(core.verify().unwrap().wait().unwrap(), 1);
}

#[test]
fn failed_session_switch_preserves_the_active_log() {
    use logger::application::{DesktopSession, SessionOptions};

    let dir = Directory::new();
    let path = dir.path("log.sqlite");
    let desktop = DesktopSession::open(&path, SessionOptions::default()).unwrap();
    let original = desktop.definition.clone();
    assert!(matches!(
        DesktopSession::open(&path, SessionOptions::default()),
        Err(CoreError::DesktopInUse)
    ));
    drop(desktop);

    let core = open(&path);
    let mut rejected = original.clone();
    rejected.id = SessionId::new();
    core.create_session(rejected.clone())
        .unwrap()
        .wait()
        .unwrap();
    for _ in 0..2 {
        core.checkpoint(WorkspaceUpdate {
            expected_generation: None,
            workspace: workspace(rejected.id),
        })
        .unwrap()
        .wait()
        .unwrap();
    }
    core.session_data(rejected.id).unwrap().wait().unwrap();
    assert_eq!(
        core.active_session().unwrap().wait().unwrap(),
        Some(original.id)
    );
    core.shutdown().unwrap();

    let mut desktop = DesktopSession::open(&path, SessionOptions::default()).unwrap();
    desktop.request_switch(rejected.id).unwrap();
    desktop.flush().unwrap();
    assert_eq!(desktop.definition.id, original.id);
    assert!(!desktop.locked());
    assert!(desktop
        .error
        .as_deref()
        .unwrap()
        .contains("multiple recovered workspaces"));
    drop(desktop);

    let desktop = DesktopSession::open(&path, SessionOptions::default()).unwrap();
    assert_eq!(desktop.definition.id, original.id);
}

#[test]
fn artifact_publication_preserves_existing_destinations_and_cleans_failed_staging() {
    let dir = Directory::new();
    let core = open(&dir.path("log.sqlite"));

    let backup = dir.path("backup.sqlite");
    fs::write(&backup, b"existing backup").unwrap();
    assert!(core.backup(&backup).unwrap().wait().is_err());
    assert_eq!(fs::read(&backup).unwrap(), b"existing backup");

    let existing_export = dir.path("existing-export");
    fs::create_dir(&existing_export).unwrap();
    let files = vec![("contacts.adi".into(), b"contacts".to_vec())];
    assert!(core
        .write_artifacts(existing_export.clone(), files.clone())
        .unwrap()
        .wait()
        .is_err());
    assert_eq!(fs::read_dir(&existing_export).unwrap().count(), 0);

    let export = dir.path("new-export");
    let duplicate_files = [files.clone(), files.clone()].concat();
    assert!(core
        .write_artifacts(export.clone(), duplicate_files)
        .unwrap()
        .wait()
        .is_err());
    assert!(!export.exists());
    assert!(!fs::read_dir(&dir.0).unwrap().any(|entry| entry
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with(".logger-stage-")));

    assert_eq!(
        core.write_artifacts(export.clone(), files)
            .unwrap()
            .wait()
            .unwrap(),
        export
    );
    assert_eq!(fs::read(export.join("contacts.adi")).unwrap(), b"contacts");
}

#[test]
fn failure_at_receipt_rolls_back_every_part_of_save() {
    let dir = Directory::new();
    let path = dir.path("log.sqlite");
    let core = open(&path);
    let session = core.create_session(session()).unwrap().wait().unwrap();
    let draft = workspace(session.id);
    core.checkpoint(WorkspaceUpdate {
        expected_generation: None,
        workspace: draft.clone(),
    })
    .unwrap()
    .wait()
    .unwrap();
    let mut request = create(&core, session.id, snapshot());
    let mut cleared = draft.clone();
    cleared.generation = 1;
    cleared.state = WorkspaceState::New {
        draft: Draft::default(),
    };
    request.workspace = Some(WorkspaceUpdate {
        expected_generation: Some(0),
        workspace: cleared,
    });
    core.shutdown().unwrap();
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch("CREATE TRIGGER fail_receipt BEFORE INSERT ON request_receipts BEGIN SELECT RAISE(ABORT,'injected storage failure'); END;").unwrap();
    drop(db);
    let core = open(&path);
    assert!(core.write(request.clone()).unwrap().wait().is_err());
    assert!(core
        .contacts(session.id, true)
        .unwrap()
        .wait()
        .unwrap()
        .is_empty());
    assert_eq!(
        core.workspaces(session.id).unwrap().wait().unwrap(),
        vec![draft]
    );
    assert_eq!(core.verify().unwrap().wait().unwrap(), 0);
    core.shutdown().unwrap();
    let db = rusqlite::Connection::open(&path).unwrap();
    for table in [
        "revisions",
        "revision_parents",
        "contact_projection",
        "projection_heads",
        "request_receipts",
    ] {
        let count: i64 = db
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0, "{table} was partially committed");
    }
    assert_eq!(
        db.query_row("SELECT count(*) FROM local_journal", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
    db.execute_batch("DROP TRIGGER fail_receipt").unwrap();
    drop(db);
    let core = open(&path);
    core.write(request).unwrap().wait().unwrap();
    assert_eq!(core.verify().unwrap().wait().unwrap(), 1);
}

#[test]
fn uncommitted_crash_child() {
    let Ok(path) = std::env::var("LOGGER_UNCOMMITTED_DB") else {
        return;
    };
    let core = open(Path::new(&path));
    let session = core.create_session(session()).unwrap().wait().unwrap();
    let request = create(&core, session.id, snapshot());
    let ContactChange::Create { identity, snapshot } = request.change else {
        unreachable!()
    };
    let revision = ContactRevision {
        format_version: FORMAT_VERSION,
        id: request.revision_id,
        contact_id: identity.id,
        author_station_id: identity.owner_station_id,
        author_operator_id: None,
        created_at: request.created_at,
        parents: vec![],
        change: RevisionOperation::Create {
            session_id: session.id,
            owner_station_id: identity.owner_station_id,
            snapshot,
        },
    };
    core.shutdown().unwrap();
    let mut db = rusqlite::Connection::open(path).unwrap();
    db.pragma_update(None, "foreign_keys", "ON").unwrap();
    let tx = db.transaction().unwrap();
    tx.execute(
        "INSERT INTO revisions VALUES (?1,?2,'create',?3,?4,?5)",
        rusqlite::params![
            revision.id.to_string(),
            identity.id.to_string(),
            session.id.to_string(),
            identity.owner_station_id.to_string(),
            canonical_bytes(&revision).unwrap()
        ],
    )
    .unwrap();
    std::process::exit(0);
}

#[test]
fn unfinished_transaction_disappears_after_process_exit() {
    let dir = Directory::new();
    let path = dir.path("uncommitted.sqlite");
    assert!(std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "uncommitted_crash_child", "--nocapture"])
        .env("LOGGER_UNCOMMITTED_DB", &path)
        .status()
        .unwrap()
        .success());
    let core = open(&path);
    assert_eq!(core.verify().unwrap().wait().unwrap(), 0);
}

#[test]
#[ignore = "explicit target-size workload; run in release mode on intended hardware"]
fn sizing_case_five_thousand_contacts_and_corrections() {
    let dir = Directory::new();
    let core = open(&dir.path("sizing.sqlite"));
    let session = core.create_session(session()).unwrap().wait().unwrap();
    let mut latencies = Vec::new();
    for i in 0..5000 {
        let mut qso = snapshot();
        qso.callsign = format!("K{i}TEST");
        let start = std::time::Instant::now();
        let saved = core
            .write(create(&core, session.id, qso.clone()))
            .unwrap()
            .wait()
            .unwrap();
        latencies.push(start.elapsed());
        qso.notes.push_str(" corrected");
        core.write(change(ContactChange::Correct {
            contact_id: saved.contact.identity.id,
            base_revision: saved.contact.selected_revision,
            snapshot: qso,
        }))
        .unwrap()
        .wait()
        .unwrap();
    }
    latencies.sort();
    eprintln!("save p95: {:?}", latencies[latencies.len() * 95 / 100]);
    let started = std::time::Instant::now();
    assert_eq!(core.rebuild_projections().unwrap().wait().unwrap(), 5000);
    eprintln!("projection rebuild: {:?}", started.elapsed());
    assert_eq!(core.verify().unwrap().wait().unwrap(), 5000);
}

#[test]
fn sqlite_integer_boundaries_preserve_frequency_and_reject_generation_overflow() {
    let dir = Directory::new();
    let core = open(&dir.path("integer-boundary.sqlite"));
    let session = core.create_session(session()).unwrap().wait().unwrap();
    let mut qso = snapshot();
    qso.frequency = FrequencyHz::new(i64::MAX as u64).unwrap();
    let saved = core
        .write(create(&core, session.id, qso.clone()))
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(saved.contact.snapshot, Some(qso));
    assert!(FrequencyHz::new(i64::MAX as u64 + 1).is_err());

    let draft = workspace(session.id);
    core.checkpoint(WorkspaceUpdate {
        expected_generation: None,
        workspace: draft.clone(),
    })
    .unwrap()
    .wait()
    .unwrap();
    let mut invalid = draft.clone();
    invalid.generation = i64::MAX as u64 + 1;
    assert!(matches!(
        core.checkpoint(WorkspaceUpdate {
            expected_generation: Some(0),
            workspace: invalid,
        })
        .unwrap()
        .wait(),
        Err(CoreError::Invalid(_))
    ));
    assert_eq!(
        core.workspaces(session.id).unwrap().wait().unwrap(),
        vec![draft]
    );
    assert_eq!(core.verify().unwrap().wait().unwrap(), 1);
}

#[test]
#[ignore = "explicit startup workload; run in release mode on intended hardware"]
fn startup_load_five_thousand_contacts_and_draft() {
    use std::time::Instant;

    const CONTACTS: usize = 5000;
    const REOPENS: usize = 30;
    let dir = Directory::new();
    let path = dir.path("startup.sqlite");
    let core = open(&path);
    let session = core.create_session(session()).unwrap().wait().unwrap();
    let mut last_contact = None;
    for i in 0..CONTACTS {
        let mut qso = snapshot();
        qso.callsign = format!("K{i}TEST");
        let saved = core
            .write(create(&core, session.id, qso.clone()))
            .unwrap()
            .wait()
            .unwrap();
        qso.notes.push_str(" corrected");
        let corrected = core
            .write(change(ContactChange::Correct {
                contact_id: saved.contact.identity.id,
                base_revision: saved.contact.selected_revision,
                snapshot: qso,
            }))
            .unwrap()
            .wait()
            .unwrap();
        last_contact = Some(corrected.contact);
    }
    let last_contact = last_contact.unwrap();
    let mut draft = workspace(session.id);
    draft.state = WorkspaceState::Correcting {
        contact_id: last_contact.identity.id,
        base_revision: last_contact.selected_revision,
        parked: Draft {
            callsign: "W1NEXT".into(),
            ..Default::default()
        },
        edit: Draft {
            callsign: "K4999TEST".into(),
            received: BTreeMap::from([("serial".into(), "0007".into())]),
            ..Default::default()
        },
    };
    core.checkpoint(WorkspaceUpdate {
        expected_generation: None,
        workspace: draft.clone(),
    })
    .unwrap()
    .wait()
    .unwrap();
    core.shutdown().unwrap();
    eprintln!(
        "startup fixture: {CONTACTS} contacts, {} revisions, 1 correction workspace, {} bytes",
        CONTACTS * 2,
        fs::metadata(&path).unwrap().len()
    );

    // Each sample creates a new worker and SQLite connection. The OS filesystem
    // cache is warm from fixture creation; this does not simulate a cold boot.
    // Do not verify/rebuild: measure the actual persisted-projection read path.
    let mut samples = Vec::with_capacity(REOPENS);
    for _ in 0..REOPENS {
        let start = Instant::now();
        let core = open(&path);
        let opened = start.elapsed();
        let phase = Instant::now();
        let identity = core.identity().unwrap().wait().unwrap();
        let sessions = core.sessions().unwrap().wait().unwrap();
        let metadata = phase.elapsed();
        let phase = Instant::now();
        let contacts = core.contacts(session.id, false).unwrap().wait().unwrap();
        let loaded = phase.elapsed();
        let phase = Instant::now();
        let workspaces = core.workspaces(session.id).unwrap().wait().unwrap();
        let recovered = phase.elapsed();
        let total = start.elapsed();
        samples.push([opened, metadata, loaded, recovered, total]);

        // Validate after timing. Full snapshots, including corrected values, have
        // been decoded and transferred to the caller, not merely counted in SQL.
        assert_eq!(sessions, vec![session.clone()]);
        assert_eq!(identity.station_id, last_contact.identity.owner_station_id);
        assert_eq!(contacts.len(), CONTACTS);
        assert!(contacts.iter().all(|q| q
            .snapshot
            .as_ref()
            .unwrap()
            .notes
            .ends_with(" corrected")));
        assert!(contacts.contains(&last_contact));
        assert_eq!(workspaces, vec![draft.clone()]);
        core.shutdown().unwrap();
    }
    for (column, label) in [
        "open",
        "identity + sessions",
        "load all contacts",
        "recover workspace",
        "total",
    ]
    .iter()
    .enumerate()
    {
        let mut times: Vec<_> = samples.iter().map(|sample| sample[column]).collect();
        times.sort();
        let p95 = (REOPENS * 95).div_ceil(100) - 1;
        eprintln!("startup {label}: first={:?}, median={:?}, p95={:?}, max={:?} ({REOPENS} reopens; OS cache warm)",
            samples[0][column], times[REOPENS / 2], times[p95], times[REOPENS - 1]);
    }
}
