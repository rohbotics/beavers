use chrono::{TimeZone, Utc};
use logger::core::*;
use std::collections::BTreeMap;
use uuid::Uuid;

fn revision(
    id: u128,
    contact: ContactId,
    author: StationId,
    parents: Vec<RevisionId>,
) -> ContactRevision {
    ContactRevision {
        format_version: FORMAT_VERSION,
        id: RevisionId::from_uuid(Uuid::from_u128(id)),
        contact_id: contact,
        author_station_id: author,
        author_operator_id: None,
        created_at: Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap(),
        parents,
        change: RevisionOperation::Delete,
    }
}
fn fixture() -> (ContactIdentity, ContactRevision, StationId) {
    let owner = StationId::new();
    let other = StationId::new();
    let identity = ContactIdentity {
        id: ContactId::new(),
        session_id: SessionId::new(),
        owner_station_id: owner,
        initial_revision_id: RevisionId::from_uuid(Uuid::from_u128(10)),
    };
    let mut root = revision(10, identity.id, owner, vec![]);
    root.change = RevisionOperation::Create {
        session_id: identity.session_id,
        owner_station_id: owner,
        snapshot: ContactSnapshot {
            occurred_at: root.created_at,
            callsign: "K6ABC".into(),
            sent: BTreeMap::from([("serial".into(), "001".into())]),
            received: BTreeMap::new(),
            frequency: FrequencyHz::new(14_250_000).unwrap(),
            band: Band::new("20m").unwrap(),
            radio_mode: RadioMode::Usb,
            attribution: Attribution {
                radio_operator: None,
                logger: None,
            },
            notes: String::new(),
            uncertain: false,
            excluded: false,
        },
    };
    (identity, root, other)
}
#[test]
fn exact_frequency_parsing_and_encoding() {
    assert_eq!(
        FrequencyHz::parse_mhz("14.250001").unwrap().get(),
        14_250_001
    );
    assert_eq!(FrequencyHz::parse_mhz(" 14.2 ").unwrap().get(), 14_200_000);
    for invalid in [
        "NaN",
        "-14",
        "0",
        "14.0000001",
        "1e2",
        "14.2.3",
        "999999999999999999999",
    ] {
        assert!(FrequencyHz::parse_mhz(invalid).is_err(), "{invalid}");
    }
    assert!(serde_json::from_str::<FrequencyHz>("0").is_err());
    let (_, root, _) = fixture();
    let bytes = canonical_bytes(&root).unwrap();
    assert_eq!(
        serde_json::from_slice::<ContactRevision>(&bytes).unwrap(),
        root
    );
    assert!(String::from_utf8(bytes).unwrap().contains("\"001\""));
    assert_eq!(
        canonical_bytes(&serde_json::json!({"b":1,"a":{"z":2,"c":3}})).unwrap(),
        br#"{"a":{"c":3,"z":2},"b":1}"#
    );
}
#[test]
fn descendants_owner_heads_and_multi_parent_resolution() {
    let (identity, root, other) = fixture();
    let nonowner = revision(1, identity.id, other, vec![root.id]);
    let owner = revision(20, identity.id, identity.owner_station_id, vec![root.id]);
    assert_eq!(
        resolve(&[root.clone(), nonowner.clone()])
            .unwrap()
            .selected_revision,
        nonowner.id
    );
    let branches = vec![root.clone(), nonowner.clone(), owner.clone()];
    let effective = resolve(&branches).unwrap();
    assert!(effective.conflicted());
    assert_eq!(effective.selected_revision, owner.id);
    assert!(effective.snapshot.is_none());
    let joined = revision(30, identity.id, other, vec![nonowner.id, owner.id]);
    let mut all = branches;
    all.push(joined.clone());
    let resolved = resolve(&all).unwrap();
    assert!(!resolved.conflicted());
    assert_eq!(resolved.selected_revision, joined.id);
    all.push(revision(40, identity.id, other, vec![root.id]));
    assert!(resolve(&all).unwrap().conflicted());
    all.reverse();
    assert_eq!(resolve(&all).unwrap().selected_revision, joined.id);
}
#[test]
fn owner_priority_does_not_pass_to_nonowner_descendants() {
    let (identity, root, other) = fixture();
    let a = revision(20, identity.id, other, vec![root.id]);
    let b = revision(1, identity.id, other, vec![root.id]);
    assert_eq!(
        resolve(&[root.clone(), a, b.clone()])
            .unwrap()
            .selected_revision,
        b.id
    );
    let a = revision(20, identity.id, identity.owner_station_id, vec![root.id]);
    let descendant = revision(30, identity.id, other, vec![a.id]);
    assert_eq!(
        resolve(&[root, a, b.clone(), descendant])
            .unwrap()
            .selected_revision,
        b.id
    );
}
#[test]
fn malformed_ancestry_is_rejected() {
    let (identity, root, other) = fixture();
    let missing = revision(2, identity.id, other, vec![RevisionId::new()]);
    assert!(resolve(&[root.clone(), missing]).is_err());
    let second_root = revision(2, identity.id, other, vec![]);
    assert!(resolve(&[root.clone(), second_root]).is_err());
    let a = revision(
        2,
        identity.id,
        other,
        vec![RevisionId::from_uuid(Uuid::from_u128(3))],
    );
    let b = revision(3, identity.id, other, vec![a.id]);
    assert!(resolve(&[root.clone(), a, b]).is_err());
    assert!(resolve(&[root.clone(), root.clone()]).is_err());
    let repeated = revision(2, identity.id, other, vec![root.id, root.id]);
    assert!(resolve(&[root, repeated]).is_err());
}
