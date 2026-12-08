use chrono::{TimeZone, Utc};
use logger::{
    activity::{ActivityEngine, EvaluationInput, LuaEngine},
    application::{DesktopSession, SessionOptions},
    contest::*,
    core::*,
};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
fn config() -> ContestConfig {
    let mut c = ContestConfig::pota("K6TEST", "US-0005");
    c.station_region = "CA".into();
    c
}
fn q(c: &ContestConfig, call: &str, day: u32, mode: RadioMode, other: &str) -> EffectiveContact {
    let revision = RevisionId::new();
    EffectiveContact {
        identity: ContactIdentity {
            id: ContactId::new(),
            session_id: SessionId::new(),
            owner_station_id: StationId::new(),
            initial_revision_id: revision,
        },
        selected_revision: revision,
        heads: vec![revision],
        resolver_version: RESOLVER_VERSION,
        snapshot: Some(ContactSnapshot {
            occurred_at: Utc.with_ymd_and_hms(2026, 7, day, 23, 59, 59).unwrap(),
            callsign: call.into(),
            sent: BTreeMap::from([
                ("park".into(), c.location.clone()),
                ("station_region".into(), c.station_region.clone()),
                ("operator".into(), c.operators[0].clone()),
                ("logger".into(), c.logger.clone()),
                ("rst_sent".into(), "59".into()),
            ]),
            received: if other.is_empty() {
                BTreeMap::new()
            } else {
                BTreeMap::from([("their_park".into(), other.into())])
            },
            frequency: FrequencyHz::new(14_250_000).unwrap(),
            band: Band::new("20m").unwrap(),
            radio_mode: mode,
            attribution: Attribution {
                radio_operator: None,
                logger: None,
            },
            notes: "café <EOR>".into(),
            uncertain: false,
            excluded: false,
        }),
    }
}
fn report() -> SubmissionReport {
    SubmissionReport {
        attest_rules: true,
        ..Default::default()
    }
}
#[test]
fn activation_has_no_score_or_required_exchange_and_threshold_is_per_utc_day() {
    let c = config();
    c.validate().unwrap();
    let d = lua::describe(&c).unwrap();
    assert!(!d.serial_required);
    assert!(d.received_fields.iter().all(|f| !f.required));
    let mut contacts: Vec<_> = (0..10)
        .map(|n| q(&c, &format!("W{n}AW"), 1, RadioMode::Usb, ""))
        .collect();
    contacts.push(q(&c, "W9AW", 2, RadioMode::Usb, ""));
    let evaluation = lua::evaluate(&c, &contacts, &report()).unwrap();
    assert!(evaluation.score.is_none());
    assert_eq!(
        evaluation
            .progress
            .iter()
            .map(|p| (p.key.as_str(), p.current, p.target))
            .collect::<Vec<_>>(),
        vec![("2026-07-01", 10, 10), ("2026-07-02", 1, 10)]
    );
    assert!(
        export_bundle(&c, &contacts[10..], &report()).is_ok(),
        "fewer than ten contacts can be uploaded"
    );
    contacts.reverse();
    assert_eq!(evaluation, lua::evaluate(&c, &contacts, &report()).unwrap());
}
#[test]
fn duplicates_use_specific_modes_utc_day_and_other_park_and_are_retained_in_export() {
    let c = config();
    let contacts = vec![
        q(&c, "W1AW", 1, RadioMode::Usb, ""),
        q(&c, "W1AW", 1, RadioMode::Lsb, ""),
        q(&c, "W1AW", 1, RadioMode::Cw, ""),
        q(&c, "W1AW", 1, RadioMode::Other("FT8".into()), ""),
        q(&c, "W1AW", 1, RadioMode::Other("FT4".into()), ""),
        q(&c, "W1AW", 1, RadioMode::Usb, "US-0006"),
        q(&c, "W1AW", 2, RadioMode::Usb, ""),
    ];
    let s = score(&c, &contacts, &report());
    assert!(s.evaluation_error.is_none(), "{:?}", s.evaluation_error);
    assert_eq!(s.duplicates.len(), 1);
    assert_eq!(s.progress[0].current, 5);
    assert_eq!(s.progress[1].current, 1);
    let files = export_bundle(&c, &contacts, &report()).unwrap();
    let adi = String::from_utf8(
        files
            .iter()
            .find(|f| f.name == "activation.adi")
            .unwrap()
            .bytes
            .clone(),
    )
    .unwrap();
    assert_eq!(records(&adi).len(), 7);
    assert!(adi.contains("<MODE:4>MFSK"));
    assert!(adi.contains("<SUBMODE:3>FT8"));
    assert!(adi.contains("<SUBMODE:3>FT4"));
}
#[test]
fn adif_maps_station_operator_park_to_park_reports_and_expands_remote_references() {
    let mut c = config();
    c.callsign = "K6CLUB".into();
    let mut contact = q(&c, "W1AW/P", 1, RadioMode::Usb, "US-0006, CA-0008");
    let snapshot = contact.snapshot.as_mut().unwrap();
    snapshot.received.insert("rst_received".into(), "57".into());
    let files = export_bundle(&c, &[contact.clone()], &report()).unwrap();
    let adi = String::from_utf8(
        files
            .iter()
            .find(|f| f.name == "activation.adi")
            .unwrap()
            .bytes
            .clone(),
    )
    .unwrap();
    for text in [
        "<STATION_CALLSIGN:6>K6CLUB",
        "<OPERATOR:6>K6TEST",
        "<CALL:6>W1AW/P",
        "<MY_SIG:4>POTA",
        "<MY_SIG_INFO:7>US-0005",
        "<MY_STATE:2>CA",
        "<SIG:4>POTA",
        "<SIG_INFO:7>US-0006",
        "<SIG_INFO:7>CA-0008",
        "<RST_SENT:2>59",
        "<RST_RCVD:2>57",
        "<MODE:3>SSB",
        "<QSO_DATE:8>20260701",
        "<TIME_ON:6>235959",
    ] {
        assert!(adi.contains(text), "missing {text}: {adi}");
    }
    assert_eq!(records(&adi).len(), 2);
    assert!(!adi.contains("CONTEST_ID"));
    assert!(!adi.contains("CLAIMED-SCORE"));
    assert!(adi.is_ascii());
    assert_eq!(score(&c, &[contact], &report()).progress[0].current, 2);
}
#[test]
fn invalid_park_generic_data_self_contacts_and_future_dates_block_upload_not_source() {
    for reference in ["", "US-12", "US-0005,US-0006", "not a park"] {
        assert!(ContestConfig::pota("K6TEST", reference).validate().is_err());
    }
    let c = config();
    for mut contact in [
        q(&c, "K6TEST", 1, RadioMode::Usb, ""),
        q(&c, "W1AW", 1, RadioMode::Data, ""),
        q(&c, "W1AW", 1, RadioMode::Usb, "US-12"),
        q(&c, "?", 1, RadioMode::Usb, ""),
    ] {
        assert!(export_bundle(&c, &[contact.clone()], &report()).is_err());
        contact.snapshot.as_mut().unwrap().excluded = true;
        assert!(export_bundle(&c, &[contact], &report()).is_ok());
    }
    let mut future = q(&c, "W1AW", 1, RadioMode::Usb, "");
    future.snapshot.as_mut().unwrap().occurred_at = Utc::now() + chrono::Duration::days(2);
    assert!(export_bundle(&c, &[future], &report()).is_err());
}
#[test]
fn warc_bands_work_for_pota_and_remain_invalid_for_existing_contest_packages() {
    for (name, hz) in [
        ("30m", 10_120_000),
        ("17m", 18_100_000),
        ("12m", 24_920_000),
    ] {
        let c = config();
        let mut contact = q(&c, "W1AW", 1, RadioMode::Cw, "");
        let s = contact.snapshot.as_mut().unwrap();
        s.frequency = FrequencyHz::new(hz).unwrap();
        s.band = Band::new(name).unwrap();
        assert_eq!(band_for(s.frequency), Some(name));
        assert!(export_bundle(&c, &[contact.clone()], &report()).is_ok());
        let fd = ContestConfig::field_day("K6TEST", "1D", "SCV");
        assert!(
            contact_issues_native(&fd, contact.snapshot.as_ref().unwrap())
                .contains(&ContactIssue::FrequencyBand)
        );
    }
}
#[test]
fn pure_engine_uses_explicit_validation_date_and_works_without_competitive_metrics() {
    let c = config();
    let contacts = vec![q(&c, "W1AW", 1, RadioMode::Usb, "")];
    let mut settings = serde_json::to_value(&c).unwrap();
    settings.as_object_mut().unwrap().remove("package");
    let input = EvaluationInput::from_effective(
        settings,
        &contacts,
        serde_json::json!({"as_of_utc":"2026-06-30"}),
    );
    let result = LuaEngine::default()
        .evaluate(c.package.as_ref().unwrap(), &input)
        .unwrap();
    assert!(result.score.is_none());
    assert!(result
        .issues
        .iter()
        .any(|i| i.code == "pota.future" && i.blocks_export));
}
fn ready(s: &mut DesktopSession) {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        s.tick();
        assert!(!s.retry_available(), "{:?}", s.error);
        if !s.locked() && !s.score_pending() {
            break;
        }
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(1));
    }
}
#[test]
fn activation_commits_without_reports_corrects_optional_fields_and_reopens_exact_package() {
    let directory = std::env::temp_dir().join(format!("logger-pota-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("log.sqlite");
    logger::parks::CatalogStore::beside(&path)
        .import_csv(include_bytes!("fixtures/pota-parks.csv"))
        .unwrap();
    let mut s = DesktopSession::open(&path, SessionOptions::default()).unwrap();
    s.request_new_session(config()).unwrap();
    ready(&mut s);
    let package = s.config.as_ref().unwrap().package.clone();
    let mut draft = s.entry().clone();
    draft.callsign = "W1AW".into();
    draft.sent.insert("rst_sent".into(), "59".into());
    draft.received.insert("their_park".into(), "US-0006".into());
    s.set_entry(draft);
    s.submit(FrequencyHz::new(18_100_000).unwrap(), RadioMode::Usb);
    ready(&mut s);
    assert_eq!(s.contacts.len(), 1);
    assert!(
        s.score.evaluation_error.is_none(),
        "{:?}",
        s.score.evaluation_error
    );
    let id = s.contacts[0].identity.id;
    s.begin_correction(id);
    let mut draft = s.entry().clone();
    draft.sent.remove("rst_sent");
    draft.received.clear();
    s.set_entry(draft);
    s.submit(FrequencyHz::new(18_100_000).unwrap(), RadioMode::Usb);
    ready(&mut s);
    let snapshot = s.contacts[0].snapshot.as_ref().unwrap();
    assert!(!snapshot.sent.contains_key("rst_sent"));
    assert!(!snapshot.received.contains_key("their_park"));
    assert_eq!(snapshot.sent["park"], "US-0005");
    s.flush().unwrap();
    drop(s);
    let reopened = DesktopSession::open(&path, SessionOptions::default()).unwrap();
    assert_eq!(reopened.contacts.len(), 1);
    assert_eq!(reopened.config.as_ref().unwrap().package, package);
    drop(reopened);
    std::fs::remove_dir_all(directory).unwrap();
}

fn records(text: &str) -> Vec<BTreeMap<String, String>> {
    let mut rest = text;
    let mut records = Vec::new();
    let mut row = BTreeMap::new();
    while let Some(start) = rest.find('<') {
        rest = &rest[start + 1..];
        let end = rest.find('>').unwrap();
        let tag = &rest[..end];
        rest = &rest[end + 1..];
        if tag == "EOH" {
            row.clear();
            continue;
        }
        if tag == "EOR" {
            records.push(std::mem::take(&mut row));
            continue;
        }
        let (name, length) = tag.split_once(':').unwrap();
        let length: usize = length.parse().unwrap();
        assert!(rest.len() >= length);
        row.insert(name.into(), rest[..length].into());
        rest = &rest[length..];
    }
    assert!(row.is_empty());
    records
}
