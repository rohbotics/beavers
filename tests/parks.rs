use logger::{
    application::{DesktopSession, SessionOptions},
    contest::ContestConfig,
    parks::*,
};
use std::path::PathBuf;
const CSV: &[u8] = include_bytes!("fixtures/pota-parks.csv");
struct Dir(PathBuf);
impl Dir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("logger-parks-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn store(&self) -> CatalogStore {
        CatalogStore::at(self.0.join("pota-parks.sqlite"))
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
#[test]
fn offline_lookup_name_prefix_accent_and_quoted_csv_are_indexed() {
    let dir = Dir::new();
    let store = dir.store();
    assert!(store.version().unwrap().is_none());
    assert!(!store.path().exists());
    let version = store.import_csv(CSV).unwrap();
    assert_eq!(version.records, 5);
    assert_eq!(version.source, SOURCE);
    for (query, reference) in [
        ("us-0005", "US-0005"),
        ("border", "US-0006"),
        ("Canadian", "CA-0008"),
        ("elan", "US-0100"),
        ("US-000", "US-0005"),
    ] {
        let matches = store.search(query, 5).unwrap();
        assert!(
            matches.iter().any(|p| p.reference == reference),
            "{query}: {matches:?}"
        );
    }
    let park = store.search("US-0100", 1).unwrap().pop().unwrap();
    assert_eq!(park.name, "Test \"River\", Élan\nSite");
    assert!(!store.search("US-0099", 1).unwrap()[0].active);
    assert!(store.search("* OR ", 5).is_ok());
    assert!(store.search("", 5).unwrap().is_empty());
    assert_eq!(
        CatalogStore::at(store.path()).version().unwrap().unwrap(),
        version
    );
}
#[test]
fn malformed_updates_are_atomic_and_do_not_replace_a_good_cache() {
    let dir = Dir::new();
    let store = dir.store();
    let version = store.import_csv(CSV).unwrap();
    for bad in [
        b"<html>Error</html>".as_slice(),
        b"reference,name,active\nUS-0005,One,1\nUS-0005,Two,1\n",
        b"reference,name,active\nUS-0005,One,1\nUS-0006,\"broken\n",
        b"reference,name,active\nUS-0005,Name,unknown\n",
        b"reference,name,active\n",
    ] {
        assert!(store.import_csv(bad).is_err());
        assert_eq!(store.version().unwrap().unwrap(), version);
        assert_eq!(
            store.search("US-0005", 1).unwrap()[0].name,
            "Test California Park"
        );
    }
}
#[test]
fn selected_snapshot_captures_version_and_location_and_survives_catalog_replacement() {
    let dir = Dir::new();
    let store = dir.store();
    let first = store.import_csv(CSV).unwrap();
    let snapshot = store.snapshot("US-0005", "").unwrap();
    assert_eq!(snapshot.catalog, first);
    assert_eq!(snapshot.selected_location, "US-CA");
    snapshot.validate("US-0005", "CA").unwrap();
    assert!(snapshot.validate("US-0006", "CA").is_err());
    assert!(store.snapshot("US-0099", "CA").is_err());
    assert!(store.snapshot("US-0006", "").is_err());
    assert!(store.snapshot("US-0006", "OR").is_err());
    assert_eq!(
        store.snapshot("US-0006", "NV").unwrap().selected_location,
        "US-NV"
    );
    assert_eq!(
        store.snapshot("CA-0008", "").unwrap().selected_location,
        "CA-AB"
    );
    let changed = String::from_utf8(CSV.to_vec())
        .unwrap()
        .replace("Test California Park,1", "Renamed Park,0");
    let next = store.import_csv(changed.as_bytes()).unwrap();
    assert_ne!(next.sha256, first.sha256);
    assert!(store.snapshot("US-0005", "CA").is_err());
    assert_eq!(snapshot.park.name, "Test California Park");
    snapshot.validate("US-0005", "CA").unwrap();
}
#[test]
fn bad_schema_and_unrelated_databases_are_never_overwritten() {
    let dir = Dir::new();
    let store = dir.store();
    let db = rusqlite::Connection::open(store.path()).unwrap();
    db.execute_batch("CREATE TABLE precious(value TEXT);INSERT INTO precious VALUES('keep');PRAGMA user_version=77;").unwrap();
    assert!(store.import_csv(CSV).is_err());
    assert_eq!(
        db.query_row("SELECT value FROM precious", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "keep"
    );
}
#[test]
fn new_pota_logs_require_catalog_selection_but_old_definitions_remain_readable() {
    let dir = Dir::new();
    let mut session =
        DesktopSession::open(&dir.0.join("log.sqlite"), SessionOptions::default()).unwrap();
    let c = ContestConfig::pota("W1AW", "US-0005");
    assert!(session.request_new_session(c.clone()).is_err());
    assert!(c.session().is_err());
    session.park_catalog.import_csv(CSV).unwrap();
    assert!(session
        .request_new_session(ContestConfig::pota("W1AW", "US-999999"))
        .is_err());
    assert!(session
        .request_new_session(ContestConfig::pota("W1AW", "US-0099"))
        .is_err());
    assert!(session.request_new_session(c).is_ok());
    session.flush().unwrap();
    let definition = session.definition.clone();
    let saved = session
        .config
        .as_ref()
        .unwrap()
        .park_snapshot
        .clone()
        .unwrap();
    assert_eq!(saved.park.name, "Test California Park");
    assert_eq!(session.config.as_ref().unwrap().station_region, "CA");
    drop(session);
    let changed = String::from_utf8(CSV.to_vec())
        .unwrap()
        .replace("Test California Park,1", "Renamed Park,0");
    dir.store().import_csv(changed.as_bytes()).unwrap();
    let reopened =
        DesktopSession::open(&dir.0.join("log.sqlite"), SessionOptions::default()).unwrap();
    assert_eq!(
        reopened
            .config
            .as_ref()
            .unwrap()
            .park_snapshot
            .as_ref()
            .unwrap(),
        &saved
    );
    drop(reopened);
    std::fs::remove_file(dir.store().path()).unwrap();
    let offline =
        DesktopSession::open(&dir.0.join("log.sqlite"), SessionOptions::default()).unwrap();
    assert_eq!(
        offline
            .config
            .as_ref()
            .unwrap()
            .park_snapshot
            .as_ref()
            .unwrap(),
        &saved
    );
    drop(offline);
    // Earlier prototype definitions predate snapshots and are not rewritten on read.
    let mut legacy = definition;
    let mut value =
        serde_json::to_value(ContestConfig::from_session(&legacy).unwrap().unwrap()).unwrap();
    value.as_object_mut().unwrap().remove("park_snapshot");
    legacy.definition = logger::core::canonical_bytes(&value).unwrap();
    assert!(ContestConfig::from_session(&legacy)
        .unwrap()
        .unwrap()
        .park_snapshot
        .is_none());
}

#[test]
fn csv_import_cli_seeds_cache_without_opening_the_logging_ui_or_database() {
    let dir = Dir::new();
    let path = dir.0.join("csv input.csv");
    std::fs::write(&path, CSV).unwrap();
    let database = dir.0.join("contacts.sqlite");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_beavers"))
        .arg("--database")
        .arg(&database)
        .arg("--import-pota-parks")
        .arg(&path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("Imported 5 parks"));
    assert!(!database.exists());
    assert_eq!(dir.store().version().unwrap().unwrap().records, 5);
}

#[test]
#[ignore = "catalog performance measurement"]
fn full_size_catalog_import_and_search() {
    let dir = Dir::new();
    let store = dir.store();
    let mut csv =
        "reference,name,active,entityId,locationDesc,latitude,longitude,grid\n".to_string();
    use std::fmt::Write;
    for i in 0..100_000 {
        writeln!(
            &mut csv,
            "US-{i:05},Sample National Park {i},1,291,US-CA,36.0,-120.0,DM06aa"
        )
        .unwrap();
    }
    let start = std::time::Instant::now();
    assert_eq!(store.import_csv(csv.as_bytes()).unwrap().records, 100_000);
    eprintln!("100k park import: {:?}", start.elapsed());
    for query in ["US-50123", "US-50", "National", "Park 50123"] {
        let start = std::time::Instant::now();
        assert!(!store.search(query, 5).unwrap().is_empty());
        eprintln!("{query}: {:?}", start.elapsed());
    }
}
