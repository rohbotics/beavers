use logger::{
    application::{DesktopSession, SessionOptions},
    contest::*,
    core::*,
};
use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("logger-contest-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn db(&self) -> PathBuf {
        self.0.join("log.sqlite")
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn contact(
    config: &ContestConfig,
    call: &str,
    received: &[(&str, &str)],
    mode: RadioMode,
    seconds: i64,
) -> EffectiveContact {
    let id = ContactId::new();
    let rev = RevisionId::new();
    let mut sent = BTreeMap::from([
        ("operator".into(), config.operators[0].clone()),
        ("logger".into(), config.logger.clone()),
    ]);
    match config.contest {
        Contest::Pota => unreachable!("contest reference fixture"),
        Contest::FieldDay => {
            sent.insert("class".into(), config.category.clone());
            sent.insert("section".into(), config.location.clone());
        }
        Contest::Cqp => {
            sent.insert("serial".into(), "001".into());
            sent.insert("location".into(), config.location.clone());
        }
    }
    EffectiveContact {
        identity: ContactIdentity {
            id,
            session_id: SessionId::new(),
            owner_station_id: StationId::new(),
            initial_revision_id: rev,
        },
        selected_revision: rev,
        heads: vec![rev],
        resolver_version: RESOLVER_VERSION,
        snapshot: Some(ContactSnapshot {
            occurred_at: match config.contest {
                Contest::FieldDay => fd_start(),
                Contest::Cqp => cqp_start(),
                Contest::Pota => unreachable!("contest reference fixture"),
            } + chrono::Duration::seconds(seconds),
            callsign: call.into(),
            sent,
            received: received
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            frequency: FrequencyHz::new(if mode == RadioMode::Cw {
                14_030_000
            } else {
                14_250_000
            })
            .unwrap(),
            band: Band::new("20m").unwrap(),
            radio_mode: mode,
            attribution: Attribution {
                radio_operator: None,
                logger: None,
            },
            notes: String::new(),
            uncertain: false,
            excluded: false,
        }),
    }
}
fn report() -> SubmissionReport {
    SubmissionReport {
        participants: 1,
        attest_rules: true,
        ..Default::default()
    }
}
fn configured(mut config: ContestConfig) -> ContestConfig {
    config.name = "Test Operator".into();
    config.email = "test@example.com".into();
    config.address = "1 Radio Street, Test CA 94000 USA".into();
    config
}
fn ready(session: &mut DesktopSession) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        session.tick();
        assert!(!session.retry_available(), "{:?}", session.error);
        if !session.locked() && !session.score_pending() {
            return;
        }
        assert!(Instant::now() < deadline, "{:?}", session.error);
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn duplicate_preview_tracks_commits_while_the_full_score_is_pending() {
    let dir = Directory::new();
    let mut session = DesktopSession::open(
        &dir.db(),
        SessionOptions {
            config: Some(ContestConfig::field_day("K6TEST", "1D", "SCV")),
            ..SessionOptions::default()
        },
    )
    .unwrap();
    let frequency = FrequencyHz::new(14_250_000).unwrap();
    let draft = Draft {
        callsign: "W1AW".into(),
        received: Exchange::from([
            ("class".into(), "2A".into()),
            ("section".into(), "CT".into()),
        ]),
        ..Draft::default()
    };
    let wait_for_count = |session: &mut DesktopSession, count| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while session.contacts.len() != count {
            session.tick();
            assert!(!session.retry_available(), "{:?}", session.error);
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(session.score_pending());
        assert!(!session.locked());
    };

    session.set_entry(draft.clone());
    session.submit(frequency, RadioMode::Usb);
    wait_for_count(&mut session, 1);
    session.set_entry(draft);
    assert!(session.duplicate_preview(frequency, RadioMode::Usb));

    session.begin_correction(session.contacts[0].identity.id);
    assert!(!session.duplicate_preview(frequency, RadioMode::Usb));
    session.delete();
    wait_for_count(&mut session, 0);
    assert!(!session.duplicate_preview(frequency, RadioMode::Usb));

    session.undo_delete();
    wait_for_count(&mut session, 1);
    assert!(session.duplicate_preview(frequency, RadioMode::Usb));
    ready(&mut session);
    assert_eq!(session.score.counted_qsos, 1);
    assert!(session.duplicate_preview(frequency, RadioMode::Usb));
}

#[test]
fn field_day_rules_power_boundaries_modes_duplicates_and_bonus_order() {
    let mut config = ContestConfig::field_day("W6TEST", "1E", "SCV");
    config.power_source = PowerSource::BatteryRenewable;
    config.power_watts = 5;
    config.validate().unwrap();
    let phone = contact(
        &config,
        "W1AW",
        &[("class", "2A"), ("section", "CT")],
        RadioMode::Usb,
        0,
    );
    let duplicate = contact(
        &config,
        "W1AW",
        &[("class", "2A"), ("section", "CT")],
        RadioMode::Lsb,
        1,
    );
    let cw = contact(
        &config,
        "W1AW",
        &[("class", "2A"), ("section", "CT")],
        RadioMode::Cw,
        2,
    );
    let digital = contact(
        &config,
        "W1AW",
        &[("class", "2A"), ("section", "DX")],
        RadioMode::Data,
        3,
    );
    let mut r = report();
    r.bonuses.push(BonusClaim {
        code: "web".into(),
        quantity: 1,
        evidence: String::new(),
    });
    let scored = score(
        &config,
        &[phone.clone(), duplicate.clone(), cw, digital],
        &r,
    );
    assert_eq!(
        (
            scored.counted_qsos,
            scored.points,
            scored.multipliers,
            scored.bonus_points,
            scored.claimed
        ),
        (3, 5, 5, 50, 75)
    );
    assert!(scored.duplicates.contains(&duplicate.identity.id));
    assert!(!scored.blocked(), "{}", scored.review_text());
    config.power_source = PowerSource::Generator;
    assert_eq!(config.power_multiplier(), 2);
    config.power_watts = 100;
    assert_eq!(config.power_multiplier(), 2);
    config.power_watts = 101;
    assert!(config.validate().is_err());
    config.category = "1A".into();
    config.power_watts = 500;
    assert_eq!(config.power_multiplier(), 1);
    config.validate().unwrap();
    config.power_watts = 501;
    assert!(config.validate().is_err());
    let mut invalid = phone;
    invalid
        .snapshot
        .as_mut()
        .unwrap()
        .received
        .insert("section".into(), "ON".into());
    assert!(score(&config, &[invalid], &report()).blocked());
}
#[test]
fn field_day_dates_exclusions_uncertainty_and_bonus_evidence() {
    let config = ContestConfig::field_day("W6TEST", "1D", "SCV");
    let mut q = contact(
        &config,
        "W1AW",
        &[("class", "2A"), ("section", "CT")],
        RadioMode::Usb,
        0,
    );
    q.snapshot.as_mut().unwrap().occurred_at = fd_end();
    let outside = score(&config, &[q.clone()], &report());
    assert_eq!(outside.points, 1);
    assert!(!outside.blocked());
    assert!(outside
        .issues
        .iter()
        .any(|i| i.message.contains("contest dates") && !i.blocking));
    q.snapshot.as_mut().unwrap().occurred_at = fd_start();
    q.snapshot.as_mut().unwrap().uncertain = true;
    assert!(score(&config, &[q.clone()], &report()).blocked());
    q.snapshot.as_mut().unwrap().excluded = true;
    let s = score(&config, &[q], &report());
    assert_eq!(s.points, 0);
    assert!(!s.blocked());
    let mut r = report();
    r.bonuses.push(BonusClaim {
        code: "media".into(),
        quantity: 1,
        evidence: String::new(),
    });
    let s = score(&config, &[], &r);
    assert_eq!(s.bonus_points, 0);
    assert!(s
        .issues
        .iter()
        .any(|i| i.message == "Add evidence for Media coverage."));
    assert!(s.blocked());
    r.bonuses[0].evidence = "newspaper.pdf".into();
    assert_eq!(score(&config, &[], &r).bonus_points, 100);
    r.bonuses.push(r.bonuses[0].clone());
    assert!(score(&config, &[], &r).blocked());
}
#[test]
fn cqp_2026_phone_points_county_lines_recontacts_and_inside_outside_scoring() {
    assert_eq!(COUNTIES.len(), 58);
    assert_eq!(regions().len(), 64);
    let outside = ContestConfig::cqp("W1TEST", "CT");
    outside.validate().unwrap();
    let first = contact(
        &outside,
        "K6TEST",
        &[("serial", "0007"), ("location", "ALAM/SCLA")],
        RadioMode::Usb,
        0,
    );
    let repeat = contact(
        &outside,
        "K6TEST",
        &[("serial", "8"), ("location", "SCLA")],
        RadioMode::Lsb,
        1,
    );
    let new_county = contact(
        &outside,
        "K6TEST",
        &[("serial", "9"), ("location", "CCOS")],
        RadioMode::Usb,
        2,
    );
    let cw = contact(
        &outside,
        "K6TEST",
        &[("serial", "10"), ("location", "SCLA")],
        RadioMode::Cw,
        3,
    );
    let s = score(
        &outside,
        &[first, repeat.clone(), new_county, cw],
        &report(),
    );
    assert_eq!(
        (s.counted_qsos, s.points, s.multipliers, s.claimed),
        (4, 12, 3, 36)
    );
    assert!(s.duplicates.contains(&repeat.identity.id));
    let invalid = contact(
        &outside,
        "W2TEST",
        &[("serial", "001"), ("location", "NY")],
        RadioMode::Usb,
        5,
    );
    assert_eq!(score(&outside, &[invalid], &report()).points, 0);
    let inside = ContestConfig::cqp("K6TEST", "SCLA");
    let us = contact(
        &inside,
        "W1TEST",
        &[("serial", "001"), ("location", "CT")],
        RadioMode::Usb,
        0,
    );
    let ca = contact(
        &inside,
        "N6ABC",
        &[("serial", "1"), ("location", "ALAM")],
        RadioMode::Cw,
        1,
    );
    let dx = contact(
        &inside,
        "G4ABC",
        &[("serial", "1"), ("location", "DX")],
        RadioMode::Usb,
        2,
    );
    let s = score(&inside, &[us, ca, dx], &report());
    assert_eq!((s.points, s.multipliers, s.claimed), (9, 2, 18));
}
#[test]
fn cqp_multiplier_cap_and_categories_are_not_assumed_from_callsign() {
    let config = ContestConfig::cqp("W1TEST", "SCLA");
    assert!(config.is_ca());
    let contacts: Vec<_> = regions()
        .iter()
        .enumerate()
        .filter(|(_, r)| **r != "DX")
        .map(|(i, region)| {
            contact(
                &config,
                &format!("K{i}TEST"),
                &[
                    ("serial", "1"),
                    ("location", if *region == "CA" { "SCLA" } else { region }),
                ],
                RadioMode::Cw,
                i as i64,
            )
        })
        .collect();
    let s = score(&config, &contacts, &report());
    assert_eq!(s.multipliers, 58);
    assert_eq!(s.points, 63 * 3);
    let mut single = config.clone();
    single.logger = "N6ABC".into();
    assert!(single.validate().is_err());
    let mut ms = config;
    ms.category = "MS".into();
    ms.operators.push("N6ABC".into());
    ms.validate().unwrap();
    let mut q = contact(
        &ms,
        "W1AW",
        &[("serial", "1"), ("location", "CT")],
        RadioMode::Usb,
        0,
    );
    let mut other = contact(
        &ms,
        "W2AW",
        &[("serial", "2"), ("location", "NY")],
        RadioMode::Cw,
        599,
    );
    other
        .snapshot
        .as_mut()
        .unwrap()
        .sent
        .insert("operator".into(), "N6ABC".into());
    assert!(score(&ms, &[q.clone(), other.clone()], &report())
        .issues
        .iter()
        .any(|i| i.message.contains("10-minute")));
    other.snapshot.as_mut().unwrap().occurred_at = cqp_start() + chrono::Duration::seconds(600);
    assert!(!score(&ms, &[q.clone(), other], &report()).blocked());
    q.snapshot.as_mut().unwrap().radio_mode = RadioMode::Data;
    assert_eq!(score(&ms, &[q], &report()).points, 0);
}
#[test]
fn cqp_serial_reservation_abandon_correction_delete_restore_and_restart() {
    let dir = Directory::new();
    let config = ContestConfig::cqp("K6TEST", "SCLA");
    let mut session = DesktopSession::open(
        &dir.db(),
        SessionOptions {
            config: Some(config),
            ..Default::default()
        },
    )
    .unwrap();
    ready(&mut session);
    assert_eq!(session.entry().sent["serial"], "1");
    let mut draft = session.entry().clone();
    draft.callsign = "W1AW".into();
    draft.received = Exchange::from([
        ("serial".into(), "0007".into()),
        ("location".into(), "CT".into()),
    ]);
    session.set_entry(draft);
    session.submit(FrequencyHz::new(14_250_000).unwrap(), RadioMode::Usb);
    ready(&mut session);
    assert_eq!(session.contacts.len(), 1);
    assert_eq!(session.score.claimed, 3);
    assert_eq!(session.entry().sent["serial"], "2");
    let contact = session.contacts[0].identity.id;
    let saved = session.contacts[0].snapshot.clone().unwrap();
    assert_eq!(saved.sent["serial"], "1");
    assert!(saved.attribution.logger.is_some());
    session.clear();
    ready(&mut session);
    assert_eq!(session.entry().sent["serial"], "3");
    session.begin_correction(contact);
    let mut draft = session.entry().clone();
    draft.received.insert("serial".into(), "0008".into());
    session.set_entry(draft);
    session.submit(FrequencyHz::new(14_260_000).unwrap(), RadioMode::Cw);
    ready(&mut session);
    assert_eq!(
        session.contacts[0].snapshot.as_ref().unwrap().sent["serial"],
        "1"
    );
    assert_eq!(
        session.contacts[0].snapshot.as_ref().unwrap().frequency,
        saved.frequency
    );
    assert_eq!(session.entry().sent["serial"], "3");
    session.begin_correction(contact);
    session.delete();
    ready(&mut session);
    assert_eq!(session.score.claimed, 0);
    session.undo_delete();
    ready(&mut session);
    assert_eq!(session.score.claimed, 3);
    session.flush().unwrap();
    drop(session);
    let mut reopened = DesktopSession::open(&dir.db(), SessionOptions::default()).unwrap();
    ready(&mut reopened);
    assert_eq!(reopened.entry().sent["serial"], "3");
    let db = rusqlite::Connection::open(dir.db()).unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM serial_allocations", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        3
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM serial_abandons", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
}
#[test]
fn exports_match_contest_columns_preserve_leading_zeros_and_require_review() {
    let config = configured(ContestConfig::cqp("W1TEST", "CT"));
    let q = contact(
        &config,
        "K6TEST",
        &[("serial", "0007"), ("location", "ALAM/SCLA")],
        RadioMode::Usb,
        0,
    );
    assert!(export_bundle(
        &config,
        std::slice::from_ref(&q),
        &SubmissionReport::default()
    )
    .is_err());
    let files = export_bundle(&config, std::slice::from_ref(&q), &report()).unwrap();
    let log = String::from_utf8(
        files
            .iter()
            .find(|f| f.name == "cqp.log")
            .unwrap()
            .bytes
            .clone(),
    )
    .unwrap();
    assert!(log.starts_with("START-OF-LOG: 3.0\n"));
    assert!(log.ends_with("END-OF-LOG:\n"));
    assert!(log.contains("CLAIMED-SCORE: 12\n"));
    let lines: Vec<_> = log
        .lines()
        .filter(|s| s.starts_with("QSO:"))
        .map(|s| s.split_whitespace().collect::<Vec<_>>())
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(
        &lines[0][1..],
        [
            "14250",
            "PH",
            "2026-10-03",
            "1600",
            "W1TEST",
            "001",
            "CT",
            "K6TEST",
            "0007",
            "ALAM"
        ]
    );
    assert_eq!(lines[1][10], "SCLA");
    let adi = String::from_utf8(
        files
            .iter()
            .find(|f| f.name == "contacts.adi")
            .unwrap()
            .bytes
            .clone(),
    )
    .unwrap();
    assert!(adi.contains("<SRX:4>0007"));
    let fd = configured(ContestConfig::field_day("W6TEST", "1D", "SCV"));
    let q = contact(
        &fd,
        "W1AW",
        &[("class", "2A"), ("section", "CT")],
        RadioMode::Usb,
        0,
    );
    let files = export_bundle(&fd, &[q], &report()).unwrap();
    assert!(files.iter().any(|f| f.name == "field-day-dupe-sheet.tsv"));
    assert!(!files.iter().any(|f| f.name.ends_with(".log")));
    assert!(export_bundle(&fd, &[], &report()).is_ok());
}
#[test]
fn adif_raw_snapshot_is_ascii_framed_and_lossless_for_notes_and_exchange() {
    let config = ContestConfig::cqp("K6TEST", "SCLA");
    let mut q = contact(
        &config,
        "W1AW",
        &[("serial", "0007"), ("location", "CT")],
        RadioMode::Usb,
        0,
    );
    q.snapshot.as_mut().unwrap().notes = "copié <EOR> 🛰".into();
    let adi = adif(&config, &[q.clone()]).unwrap();
    assert!(adi.is_ascii());
    let marker = "<APP_LOGGER_SNAPSHOT:";
    let rest = adi.split_once(marker).unwrap().1;
    let (length, rest) = rest.split_once('>').unwrap();
    let length: usize = length.parse().unwrap();
    let recovered: ContactSnapshot = serde_json::from_str(&rest[..length]).unwrap();
    assert_eq!(recovered, q.snapshot.unwrap());
}
#[test]
fn session_switching_retains_draft_and_pins_definition() {
    let dir = Directory::new();
    let first = ContestConfig::field_day("W6TEST", "1D", "SCV");
    let mut session = DesktopSession::open(
        &dir.db(),
        SessionOptions {
            config: Some(first),
            ..Default::default()
        },
    )
    .unwrap();
    let original = session.definition.id;
    let mut draft = session.entry().clone();
    draft.callsign = "PARKED".into();
    session.set_entry(draft);
    let cqp = ContestConfig::cqp("K6TEST", "SCLA");
    session.request_new_session(cqp).unwrap();
    ready(&mut session);
    assert!(session.is_cqp());
    assert_eq!(session.entry().sent["serial"], "1");
    session.request_switch(original).unwrap();
    ready(&mut session);
    assert_eq!(session.entry().callsign, "PARKED");
    assert!(!session.is_cqp());
}

#[test]
fn serial_checkpoint_cannot_discard_an_issued_exchange_and_retries_are_idempotent() {
    let dir = Directory::new();
    let core = LoggingCore::open(dir.db()).unwrap();
    let config = ContestConfig::cqp("K6TEST", "SCLA");
    let definition = core
        .create_session(config.session().unwrap())
        .unwrap()
        .wait()
        .unwrap();
    let workspace = Workspace {
        format_version: FORMAT_VERSION,
        id: WorkspaceId::new(),
        session_id: definition.id,
        generation: 0,
        state: WorkspaceState::New {
            draft: Draft::default(),
        },
    };
    let allocation = AllocationId::new();
    let update = WorkspaceUpdate {
        expected_generation: None,
        workspace: workspace.clone(),
    };
    let first = core
        .reserve_serial(allocation, update.clone())
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(first.number, 1);
    assert_eq!(
        core.reserve_serial(allocation, update)
            .unwrap()
            .wait()
            .unwrap()
            .number,
        1
    );
    let mut cleared = workspace.clone();
    cleared.generation = 1;
    let transition = WorkspaceUpdate {
        expected_generation: Some(0),
        workspace: cleared.clone(),
    };
    assert!(core.checkpoint(transition.clone()).unwrap().wait().is_err());
    core.abandon_serial(allocation, transition.clone())
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(
        core.abandon_serial(allocation, transition)
            .unwrap()
            .wait()
            .unwrap(),
        cleared
    );
    cleared.generation = 2;
    let second = core
        .reserve_serial(
            AllocationId::new(),
            WorkspaceUpdate {
                expected_generation: Some(1),
                workspace: cleared,
            },
        )
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(second.number, 2);
    assert_eq!(core.verify().unwrap().wait().unwrap(), 0);
}
#[test]
fn cqp_next_draft_survives_save_and_serial_reservation() {
    let dir = Directory::new();
    let mut session = DesktopSession::open(
        &dir.db(),
        SessionOptions {
            config: Some(ContestConfig::cqp("K6TEST", "SCLA")),
            ..Default::default()
        },
    )
    .unwrap();
    ready(&mut session);
    let mut draft = session.entry().clone();
    draft.callsign = "W1AW".into();
    draft.received = Exchange::from([
        ("serial".into(), "3".into()),
        ("location".into(), "CT".into()),
    ]);
    session.set_entry(draft);
    let frequency = FrequencyHz::new(14_250_000).unwrap();
    session.submit(frequency, RadioMode::Usb);
    assert!(session.draft_enabled());
    assert!(session.locked());
    assert!(!session.sent_exchange().contains_key("serial"));
    let mut next = session.entry().clone();
    next.callsign = "K7NEXT".into();
    session.set_entry(next);
    session.submit(frequency, RadioMode::Usb);
    let deadline = Instant::now() + Duration::from_secs(5);
    while session.contacts.is_empty() {
        session.tick();
        assert!(!session.retry_available(), "{:?}", session.error);
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(session.draft_enabled());
    assert!(session.locked());
    assert!(!session.sent_exchange().contains_key("serial"));
    let mut next = session.entry().clone();
    next.received.insert("serial".into(), "9".into());
    session.set_entry(next);
    ready(&mut session);
    assert_eq!(session.contacts.len(), 1);
    assert_eq!(
        session.contacts[0].snapshot.as_ref().unwrap().callsign,
        "W1AW"
    );
    assert_eq!(session.entry().callsign, "K7NEXT");
    assert_eq!(session.entry().received["serial"], "9");
    assert_eq!(session.sent_exchange()["serial"], "2");
    session.flush().unwrap();
    drop(session);
    let reopened = DesktopSession::open(&dir.db(), SessionOptions::default()).unwrap();
    assert_eq!(reopened.entry().callsign, "K7NEXT");
    assert_eq!(reopened.entry().received["serial"], "9");
    assert_eq!(reopened.sent_exchange()["serial"], "2");
}

#[test]
fn cqp_failed_contact_commit_does_not_consume_or_advance_the_sent_serial() {
    let dir = Directory::new();
    let config = ContestConfig::cqp("K6TEST", "SCLA");
    let mut session = DesktopSession::open(
        &dir.db(),
        SessionOptions {
            config: Some(config),
            ..Default::default()
        },
    )
    .unwrap();
    ready(&mut session);
    let db = rusqlite::Connection::open(dir.db()).unwrap();
    db.execute_batch("CREATE TRIGGER fail_cqp BEFORE INSERT ON request_receipts BEGIN SELECT RAISE(ABORT,'injected save failure'); END;").unwrap();
    let mut draft = session.entry().clone();
    draft.callsign = "W1AW".into();
    draft.received = Exchange::from([
        ("serial".into(), "0007".into()),
        ("location".into(), "CT".into()),
    ]);
    session.set_entry(draft);
    session.submit(FrequencyHz::new(14_250_000).unwrap(), RadioMode::Usb);
    let deadline = Instant::now() + Duration::from_secs(5);
    while !session.retry_available() {
        session.tick();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(session.contacts.is_empty());
    assert!(!session.sent_exchange().contains_key("serial"));
    assert_eq!(
        db.query_row("SELECT count(*) FROM serial_uses", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    db.execute_batch("DROP TRIGGER fail_cqp").unwrap();
    session.retry();
    ready(&mut session);
    assert_eq!(session.contacts.len(), 1);
    assert_eq!(session.entry().sent["serial"], "2");
    session.flush().unwrap();
    drop(session);
    let core = LoggingCore::open(dir.db()).unwrap();
    assert_eq!(core.verify().unwrap().wait().unwrap(), 1);
}
#[test]
fn older_prototype_files_and_backups_are_refused_without_modification() {
    let dir = Directory::new();
    for version in [1, 2] {
        let path = dir.0.join(format!("old-{version}.sqlite"));
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE contacts(id TEXT PRIMARY KEY,payload BLOB);")
            .unwrap();
        db.pragma_update(None, "user_version", version).unwrap();
        drop(db);
        let before = fs::read(&path).unwrap();
        assert!(matches!(
            LoggingCore::open(&path),
            Err(CoreError::Unsupported(_))
        ));
        assert_eq!(fs::read(&path).unwrap(), before);
        let destination = dir.0.join(format!("restore-{version}.sqlite"));
        assert!(matches!(
            LoggingCore::restore_backup(&path, &destination),
            Err(CoreError::Unsupported(_))
        ));
        assert!(!destination.exists());
        assert_eq!(fs::read(&path).unwrap(), before);
    }
}
#[test]
fn cqp_off_times_are_explicit_and_incomplete_contacts_remain_in_export() {
    let config = configured(ContestConfig::cqp("K6TEST", "SCLA"));
    let a = contact(
        &config,
        "W1AW",
        &[("serial", "1"), ("location", "CT")],
        RadioMode::Usb,
        0,
    );
    let b = contact(
        &config,
        "W2AW",
        &[("serial", "2"), ("location", "NY")],
        RadioMode::Cw,
        25 * 3600,
    );
    let mut r = report();
    assert!(score(&config, &[a.clone(), b.clone()], &r).blocked());
    r.off_times.push((
        cqp_start() + chrono::Duration::hours(1),
        cqp_start() + chrono::Duration::hours(2),
    ));
    assert!(!score(&config, &[a, b], &r).blocked());
    let incomplete = contact(&config, "W3AW", &[("location", "CT")], RadioMode::Usb, 10);
    let files = export_bundle(&config, &[incomplete], &report()).unwrap();
    let log = String::from_utf8(
        files
            .iter()
            .find(|f| f.name == "cqp.log")
            .unwrap()
            .bytes
            .clone(),
    )
    .unwrap();
    assert!(log
        .lines()
        .any(|l| l.starts_with("QSO:") && l.contains("W3AW")));
}

#[test]
fn cqp_cw_phone_segment_boundary_and_160m_exception() {
    let config = ContestConfig::cqp("K6TEST", "SCLA");
    let mut q = contact(
        &config,
        "W1AW",
        &[("serial", "1"), ("location", "CT")],
        RadioMode::Cw,
        0,
    );
    q.snapshot.as_mut().unwrap().frequency = FrequencyHz::new(14_149_999).unwrap();
    assert_eq!(score(&config, &[q.clone()], &report()).points, 3);
    q.snapshot.as_mut().unwrap().frequency = FrequencyHz::new(14_150_000).unwrap();
    assert_eq!(score(&config, &[q.clone()], &report()).points, 0);
    q.snapshot.as_mut().unwrap().frequency = FrequencyHz::new(1_945_000).unwrap();
    q.snapshot.as_mut().unwrap().band = Band::new("160m").unwrap();
    assert_eq!(score(&config, &[q], &report()).points, 3);
}

#[test]
fn cqp_demo_seeds_once_and_resumes_durable_serials() {
    let dir = Directory::new();
    let options = || SessionOptions {
        demo: true,
        demo_contest: Some(Contest::Cqp),
        ..Default::default()
    };
    let mut session = DesktopSession::open(&dir.db(), options()).unwrap();
    assert!(session.is_cqp());
    assert_eq!(session.contacts.len(), 5);
    assert_eq!(session.score.points, 15);
    assert_eq!(session.score.duplicates.len(), 1);
    let mut serials: Vec<_> = session
        .contacts
        .iter()
        .map(|c| c.snapshot.as_ref().unwrap().sent["serial"].clone())
        .collect();
    serials.sort();
    assert_eq!(serials, ["1", "2", "3", "4", "5"]);
    ready(&mut session);
    assert_eq!(session.entry().sent["serial"], "6");
    session.flush().unwrap();
    let id = session.definition.id;
    drop(session);
    let mut reopened = DesktopSession::open(&dir.db(), options()).unwrap();
    ready(&mut reopened);
    assert_eq!(reopened.definition.id, id);
    assert_eq!(reopened.contacts.len(), 5);
    assert_eq!(reopened.entry().sent["serial"], "6");
    reopened.flush().unwrap();
    drop(reopened);
    LoggingCore::open(dir.db())
        .unwrap()
        .verify()
        .unwrap()
        .wait()
        .unwrap();
}

#[test]
fn date_warnings_do_not_require_a_mode_or_prevent_scoring_and_export() {
    for mut config in [
        configured(ContestConfig::field_day("K6TEST", "1D", "SCV")),
        configured(ContestConfig::cqp("K6TEST", "SCLA")),
    ] {
        let received = if config.contest == Contest::FieldDay {
            vec![("class", "2A"), ("section", "CT")]
        } else {
            vec![("serial", "0007"), ("location", "CT")]
        };
        let mut q = contact(&config, "W1AW", &received, RadioMode::Usb, 0);
        let timestamp = q.snapshot.as_ref().unwrap().occurred_at + chrono::Duration::days(40);
        q.snapshot.as_mut().unwrap().occurred_at = timestamp;
        let mut review = report();
        if config.contest == Contest::FieldDay {
            config.operating_start = timestamp;
            config.validate().unwrap();
        } else {
            review.off_times.push((
                timestamp + chrono::Duration::hours(1),
                timestamp + chrono::Duration::minutes(75),
            ));
        }
        let result = score(&config, &[q.clone()], &review);
        assert!(result.points > 0);
        assert!(!result.blocked(), "{:?}", result.issues);
        assert!(result
            .issues
            .iter()
            .any(|i| i.message.contains("contest dates") && !i.blocking));
        let files = export_bundle(&config, &[q.clone()], &review).unwrap();
        assert!(files.iter().any(|f| f.name == "contacts.adi"));
        if config.contest == Contest::Cqp {
            let cabrillo = files.iter().find(|f| f.name == "cqp.log").unwrap();
            assert!(String::from_utf8_lossy(&cabrillo.bytes)
                .contains(&timestamp.format("%Y-%m-%d").to_string()));
            assert!(result
                .issues
                .iter()
                .any(|i| i.contact_id.is_none() && !i.blocking));
        }
        assert_eq!(q.snapshot.as_ref().unwrap().occurred_at, timestamp);
        assert!(!config.session().unwrap().name.contains("practice"));
        assert!(serde_json::to_value(&config)
            .unwrap()
            .get("practice")
            .is_none());
    }
}

#[test]
fn legacy_practice_field_is_ignored_when_loading_contest_definitions() {
    let config = configured(ContestConfig::cqp("K6TEST", "SCLA"));
    for flag in [false, true] {
        let mut legacy = config.session().unwrap();
        let mut value = serde_json::to_value(&config).unwrap();
        value["practice"] = serde_json::json!(flag);
        legacy.definition = serde_json::to_vec(&value).unwrap();
        let decoded = ContestConfig::from_session(&legacy).unwrap().unwrap();
        assert_eq!(decoded, config);
        let q = contact(
            &decoded,
            "W1AW",
            &[("serial", "7"), ("location", "CT")],
            RadioMode::Usb,
            0,
        );
        export_bundle(&decoded, &[q], &report()).unwrap();
    }
}

#[test]
fn lua_packages_match_native_rules_across_mutations_and_replay() {
    let modes = [
        RadioMode::Usb,
        RadioMode::Lsb,
        RadioMode::Cw,
        RadioMode::Data,
        RadioMode::Other("FM".into()),
        RadioMode::Other("FT8".into()),
        RadioMode::Other("CW".into()),
        RadioMode::Other("unknown".into()),
    ];
    for config in [
        ContestConfig::field_day("W6TEST", "1D", "SCV"),
        ContestConfig::cqp("W6TEST", "SCLA"),
        ContestConfig::cqp("W1TEST", "CT"),
    ] {
        let exchange = if config.contest == Contest::FieldDay {
            vec![("class", "2A"), ("section", "CT")]
        } else {
            vec![("serial", "0007"), ("location", "SCLA/SMAT")]
        };
        let mut contacts = Vec::new();
        for (index, mode) in modes.iter().enumerate() {
            let q = contact(&config, "K1TEST", &exchange, mode.clone(), index as i64);
            contacts.push(q);
        }
        for mutation in 0..15 {
            let mut q = contact(&config, "W1AW", &exchange, RadioMode::Usb, mutation);
            let snapshot = q.snapshot.as_mut().unwrap();
            match mutation {
                0 => snapshot.callsign = "?".into(),
                1 => snapshot.uncertain = true,
                2 => snapshot.excluded = true,
                3 => snapshot.received.clear(),
                4 => snapshot.sent.clear(),
                5 => snapshot.band = Band::new("40m").unwrap(),
                6 => snapshot.callsign = config.callsign.clone(),
                7 => snapshot.occurred_at += chrono::Duration::days(4),
                8 => {
                    snapshot.received.insert("location".into(), "CA".into());
                }
                9 => {
                    snapshot
                        .received
                        .insert("serial".into(), "18446744073709551616".into());
                }
                10 => q.heads.push(RevisionId::new()),
                11 => q.snapshot = None,
                12 => {
                    snapshot
                        .received
                        .insert("location".into(), "SCLA/SCLA".into());
                }
                13 => snapshot.occurred_at += chrono::Duration::nanoseconds(1),
                _ => {}
            }
            if let Some(q) = &q.snapshot {
                assert_eq!(
                    contact_issues(&config, q),
                    contact_issues_native(&config, q),
                    "mutation {mutation}"
                );
            }
            contacts.push(q);
        }
        let expected = score_native(&config, &contacts, &report());
        let actual = score(&config, &contacts, &report());
        assert_eq!(actual, expected, "{:?}", config.contest);
        contacts.reverse();
        assert_eq!(score(&config, &contacts, &report()), expected);
        contacts.pop();
        assert_eq!(
            score(&config, &contacts, &report()),
            score_native(&config, &contacts, &report())
        );
    }
}
#[test]
fn lua_setup_and_bonus_rules_match_native_boundaries() {
    for category in ["1A", "2B", "1C", "1D", "1E", "1F", "0A", "100A", "bad"] {
        for source in [
            PowerSource::Commercial,
            PowerSource::Generator,
            PowerSource::BatteryRenewable,
        ] {
            for watts in [0, 1, 5, 6, 100, 101, 500, 501, 1501] {
                let mut config = ContestConfig::field_day("W6TEST", category, "SCV");
                config.power_source = source;
                config.power_watts = watts;
                assert_eq!(
                    config.validate().err().map(|e| e.to_string()),
                    config.validate_native().err().map(|e| e.to_string()),
                    "{category} {source:?} {watts}"
                );
                if config.validate_native().is_ok() {
                    for code in [
                        "emergency",
                        "media",
                        "public",
                        "table",
                        "sm-message",
                        "messages",
                        "alternate",
                        "bulletin",
                        "education",
                        "official",
                        "agency",
                        "web",
                        "youth",
                        "social",
                        "safety",
                        "responsibility",
                        "unknown",
                    ] {
                        for quantity in [0, 1, 2, 21] {
                            let mut r = report();
                            r.bonuses.push(BonusClaim {
                                code: code.into(),
                                quantity,
                                evidence: if quantity == 1 {
                                    "proof".into()
                                } else {
                                    String::new()
                                },
                            });
                            assert_eq!(
                                score(&config, &[], &r),
                                score_native(&config, &[], &r),
                                "{category} {code} {quantity}"
                            );
                        }
                    }
                }
            }
        }
    }
}
#[test]
fn retained_packages_and_native_definitions_reopen_without_rewriting() {
    let mut native = ContestConfig::field_day("W6TEST", "1D", "SCV");
    native.package = None;
    let definition = native.session().unwrap();
    assert_eq!(definition.engine_version, LEGACY_ENGINE_VERSION);
    assert!(ContestConfig::from_session(&definition)
        .unwrap()
        .unwrap()
        .package
        .is_none());
    let config = ContestConfig::cqp("W6TEST", "SCLA");
    let definition = config.session().unwrap();
    assert_eq!(definition.engine_version, ENGINE_VERSION);
    let mut wire: serde_json::Value = serde_json::from_slice(&definition.definition).unwrap();
    assert_eq!(wire["definition_version"], 1);
    assert_eq!(wire["station"]["callsign"], config.callsign);
    assert_eq!(
        wire["activity"]["package"]["id"],
        config.package.as_ref().unwrap().id
    );
    assert_eq!(wire["settings"]["location"], config.location);
    wire["definition_version"] = serde_json::json!(2);
    let mut future = definition.clone();
    future.definition = canonical_bytes(&wire).unwrap();
    assert!(matches!(
        ContestConfig::from_session(&future),
        Err(CoreError::Unsupported(_))
    ));
    let restored = ContestConfig::from_session(&definition).unwrap().unwrap();
    assert_eq!(restored, config);
    let mut api_one = config.clone();
    let package = config.package.as_ref().unwrap();
    api_one.package = Some(
        logger::activity::PackageSnapshot::new(
            package.id.clone(),
            package.source.replacen("api_version=2", "api_version=1", 1),
            package.data.clone(),
        )
        .unwrap(),
    );
    let mut api_one_definition = api_one.session().unwrap();
    api_one_definition.definition = canonical_bytes(&api_one).unwrap();
    assert_eq!(
        api_one_definition.engine_version,
        logger::activity::RUNTIME_VERSION
    );
    let api_one_loaded = ContestConfig::from_session(&api_one_definition)
        .unwrap()
        .unwrap();
    assert_eq!(api_one_loaded, api_one);
    assert_eq!(
        score(&api_one_loaded, &[], &report()),
        score(&restored, &[], &report())
    );
    let mut altered = definition.clone();
    let mut settings = serde_json::to_value(&config).unwrap();
    settings["package"]["source"] =
        serde_json::json!(format!("{} ", config.package.as_ref().unwrap().source));
    altered.definition = canonical_bytes(&settings).unwrap();
    assert!(ContestConfig::from_session(&altered).is_err());
    altered = definition;
    altered.engine_version = LEGACY_ENGINE_VERSION.into();
    assert!(ContestConfig::from_session(&altered).is_err());
}
#[test]
fn evaluation_failure_is_explicit_and_never_a_native_fallback() {
    let mut config = ContestConfig::cqp("W6TEST", "SCLA");
    let old = config.package.take().unwrap();
    let source = old.source.replace(
        "evaluate=function(input,d) return evaluate(input,d,validate,contact_checks,finish) end",
        "evaluate=function() error('fixture failure') end",
    );
    assert_ne!(old.source, source);
    config.package = Some(old.with_source(source).unwrap());
    let evaluated = score(&config, &[], &report());
    assert!(evaluated
        .evaluation_error
        .as_ref()
        .unwrap()
        .contains("fixture failure"));
    assert!(evaluated.blocked());
}

#[test]
fn lua_export_mappings_match_native_files() {
    for mut config in [
        configured(ContestConfig::field_day("W6TEST", "1D", "SCV")),
        configured(ContestConfig::cqp("W6TEST", "SCLA")),
    ] {
        let received = if config.contest == Contest::FieldDay {
            vec![("class", "2A"), ("section", "CT")]
        } else {
            vec![("serial", "0007"), ("location", "SCLA/SMAT")]
        };
        let contacts = vec![contact(&config, "W1AW", &received, RadioMode::Cw, 0)];
        let lua = export_bundle(&config, &contacts, &report()).unwrap();
        config.package = None;
        let native = export_bundle(&config, &contacts, &report()).unwrap();
        for file in lua {
            // The manifest deliberately records different exact engine/package inputs.
            if file.name.contains("manifest") || file.name.ends_with(".json") {
                continue;
            }
            let other = native.iter().find(|f| f.name == file.name).unwrap();
            assert_eq!(file.bytes, other.bytes, "{}", file.name);
        }
    }
}
#[test]
#[ignore = "performance measurement; run cargo test --release --test contests lua_full_log_benchmark -- --ignored --nocapture"]
fn lua_full_log_benchmark() {
    for config in [
        ContestConfig::field_day("W6TEST", "1D", "SCV"),
        ContestConfig::cqp("W6TEST", "SCLA"),
    ] {
        let exchange = if config.contest == Contest::FieldDay {
            vec![("class", "2A"), ("section", "CT")]
        } else {
            vec![("serial", "0007"), ("location", "CT")]
        };
        let contacts: Vec<_> = (0..5000)
            .map(|n| contact(&config, &format!("W{n}AW"), &exchange, RadioMode::Cw, n))
            .collect();
        let start = Instant::now();
        let actual = score(&config, &contacts, &report());
        let elapsed = start.elapsed();
        assert!(
            actual.evaluation_error.is_none(),
            "{:?}",
            actual.evaluation_error
        );
        assert_eq!(actual, score_native(&config, &contacts, &report()));
        eprintln!("{:?}: 5000 contacts in {elapsed:?}", config.contest);
    }
}

#[test]
fn failed_lua_evaluation_preserves_commits_and_reopens_the_exact_package() {
    let dir = Directory::new();
    let mut config = ContestConfig::field_day("W6TEST", "1D", "SCV");
    let package = config.package.take().unwrap();
    let source = package.source.replace(
        "evaluate=function(input,d) return evaluate(input,d,validate,contact_checks,finish) end",
        "evaluate=function() error('fixture unavailable') end",
    );
    config.package = Some(package.with_source(source).unwrap());
    let expected = config.package.clone();
    let mut session = DesktopSession::open(&dir.db(), SessionOptions::default()).unwrap();
    session.request_new_session(config).unwrap();
    ready(&mut session);
    assert!(session.score.evaluation_error.is_some());
    let mut draft = session.entry().clone();
    draft.callsign = "W1AW".into();
    draft.received.insert("class".into(), "2A".into());
    draft.received.insert("section".into(), "CT".into());
    session.set_entry(draft);
    session.submit(FrequencyHz::new(14_250_000).unwrap(), RadioMode::Usb);
    ready(&mut session);
    assert_eq!(session.contacts.len(), 1);
    assert!(session.error.is_none());
    session.flush().unwrap();
    drop(session);
    let reopened = DesktopSession::open(&dir.db(), SessionOptions::default()).unwrap();
    assert_eq!(reopened.contacts.len(), 1);
    assert_eq!(reopened.config.as_ref().unwrap().package, expected);
    assert!(reopened.score.evaluation_error.is_some());
}

#[test]
fn lua_cqp_setup_off_times_and_unicode_normalization_match_native() {
    for category in ["SO", "SOA", "MS", "other"] {
        for location in ["SCLA", "CT", "CA", "DX", "bad"] {
            for operators in [
                vec!["W1TEST"],
                vec!["W1TEST", "W2TEST"],
                vec!["W1TEST", "W1TEST"],
                vec![],
            ] {
                let mut c = ContestConfig::cqp("W1TEST", location);
                c.category = category.into();
                c.operators = operators.into_iter().map(String::from).collect();
                assert_eq!(
                    c.validate().err().map(|e| e.to_string()),
                    c.validate_native().err().map(|e| e.to_string())
                );
            }
        }
    }
    let c = ContestConfig::cqp("W1TEST", "SCLA");
    let qs = vec![
        contact(
            &c,
            "Wß1AW",
            &[("serial", "0007"), ("location", "\u{a0}CT\u{a0}")],
            RadioMode::Other("\u{a0}FM\u{a0}".into()),
            0,
        ),
        contact(
            &c,
            "K2TEST",
            &[("serial", "8"), ("location", "CT")],
            RadioMode::Cw,
            26 * 3600,
        ),
    ];
    for ranges in [
        vec![],
        vec![(100, 1000)],
        vec![(100, 500)],
        vec![(100, 1000), (500, 1800)],
        vec![(-3600, 0)],
        vec![(0, 1800)],
    ] {
        let mut r = report();
        r.off_times = ranges
            .into_iter()
            .map(|(a, b)| {
                (
                    cqp_start() + chrono::Duration::seconds(a),
                    cqp_start() + chrono::Duration::seconds(b),
                )
            })
            .collect();
        assert_eq!(score(&c, &qs, &r), score_native(&c, &qs, &r));
    }
    let c = ContestConfig::field_day("W1TEST", "+1D", "SCV");
    assert_eq!(c.validate().is_ok(), c.validate_native().is_ok());
    let qs = vec![contact(
        &c,
        "Wß1AW",
        &[("class", "\u{a0}+2A\u{a0}"), ("section", "\u{a0}CT\u{a0}")],
        RadioMode::Other("\u{a0}FM\u{a0}".into()),
        0,
    )];
    let mut r = report();
    r.bonuses.push(BonusClaim {
        code: "media".into(),
        quantity: 1,
        evidence: "\u{a0}".into(),
    });
    assert_eq!(score(&c, &qs, &r), score_native(&c, &qs, &r));
}

#[test]
fn competitive_packages_cannot_silently_drop_their_score() {
    let mut c = ContestConfig::cqp("W1TEST", "SCLA");
    let p = c.package.take().unwrap();
    let source = p.source.replace("evaluate=function(input,d) return evaluate(input,d,validate,contact_checks,finish) end","evaluate=function(input,d) local result=evaluate(input,d,validate,contact_checks,finish);result.score=nil;return result end");
    assert_ne!(source, p.source);
    c.package = Some(p.with_source(source).unwrap());
    assert!(score(&c, &[], &report())
        .evaluation_error
        .as_ref()
        .is_some_and(|e| e.contains("no score")));
    assert!(export_bundle(&c, &[], &report())
        .unwrap_err()
        .to_string()
        .contains("no score"));
}
