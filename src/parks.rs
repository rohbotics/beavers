//! Disposable POTA reference cache. Never part of contact history or Lua state.
use chrono::Utc;
use rusqlite::{params, Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
};

pub const SOURCE: &str = "https://pota.app/all_parks_ext.csv";
const APPLICATION_ID: i32 = 0x504f5441;
const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_ROWS: usize = 500_000;

#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
    #[error("{0}")]
    Invalid(String),
    #[error("Park catalog storage: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("Park catalog file: {0}")]
    Io(#[from] std::io::Error),
    #[error("Park catalog encoding: {0}")]
    Json(#[from] serde_json::Error),
}
pub type Result<T> = std::result::Result<T, CatalogError>;
fn invalid(message: impl Into<String>) -> CatalogError {
    CatalogError::Invalid(message.into())
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Park {
    pub reference: String,
    pub name: String,
    pub active: bool,
    pub locations: Vec<String>,
    pub location_description: String,
    pub entity: String,
    pub latitude: String,
    pub longitude: String,
    pub grid: String,
}
impl Park {
    pub fn location_codes(&self) -> Vec<String> {
        self.locations
            .iter()
            .map(|c| subdivision(c).to_string())
            .collect()
    }
}
pub fn subdivision(code: &str) -> &str {
    code.split_once('-').map_or(code, |(_, part)| part)
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogVersion {
    pub sha256: String,
    pub source: String,
    pub imported_at: String,
    pub records: usize,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParkSnapshot {
    pub park: Park,
    pub catalog: CatalogVersion,
    /// Full catalog location code, e.g. US-CA; the ADIF value is CA.
    pub selected_location: String,
}
impl ParkSnapshot {
    pub fn validate(&self, reference: &str, region: &str) -> Result<()> {
        if self.park.reference != reference || self.park.name.trim().is_empty() || !self.park.active
        {
            return Err(invalid("Select an active park from the park list."));
        }
        if self.catalog.sha256.len() != 64
            || !self.catalog.sha256.bytes().all(|b| b.is_ascii_hexdigit())
            || self.catalog.source.is_empty()
            || self.catalog.records == 0
        {
            return Err(invalid("The saved park catalog version is invalid."));
        }
        if !self.park.locations.is_empty() {
            if !self.park.locations.contains(&self.selected_location)
                || subdivision(&self.selected_location) != region
            {
                return Err(invalid(
                    "Choose the state/province where the station will operate.",
                ));
            }
        } else if !self.selected_location.is_empty() {
            return Err(invalid(
                "The selected location is not in this park snapshot.",
            ));
        }
        Ok(())
    }
}
/// Opening a desktop log does not create a cache file or start a network request.
#[derive(Clone, Debug)]
pub struct CatalogStore {
    path: PathBuf,
}
impl CatalogStore {
    pub fn beside(database: &Path) -> Self {
        Self::at(database.with_file_name("pota-parks.sqlite"))
    }
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    fn reader(&self) -> Result<Option<Connection>> {
        if !self.path.exists() {
            return Ok(None);
        }
        let db = Connection::open_with_flags(&self.path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.busy_timeout(std::time::Duration::from_millis(100))?;
        let app: i32 = db.query_row("PRAGMA application_id", [], |r| r.get(0))?;
        let tables: i64 = db.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'",
            [],
            |r| r.get(0),
        )?;
        if app == 0 && tables == 0 {
            return Ok(None);
        }
        verify_database(&db)?;
        Ok(Some(db))
    }
    pub fn version(&self) -> Result<Option<CatalogVersion>> {
        self.reader()?.map(|db| read_version(&db)).transpose()
    }
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<Park>> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let Some(db) = self.reader()? else {
            return Ok(Vec::new());
        };
        let limit = limit.min(20) as i64;
        let reference = query.to_ascii_uppercase();
        // An exact reference is shown even if inactive, with its status visible.
        let exact: Option<String> = db
            .query_row(
                "SELECT record FROM parks WHERE reference=?1",
                [&reference],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(record) = exact {
            return Ok(vec![serde_json::from_str(&record)?]);
        }
        let tokens: Vec<_> = query
            .split(|c: char| !c.is_alphanumeric())
            .filter(|s| !s.is_empty())
            .collect();
        if tokens.is_empty() {
            return Ok(Vec::new());
        }
        let expression = tokens
            .iter()
            .map(|token| format!("\"{}\"*", token.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" AND ");
        let mut statement=db.prepare("SELECT p.record FROM park_search s JOIN parks p ON p.rowid=s.rowid WHERE park_search MATCH ?1 ORDER BY p.active DESC, bm25(park_search), p.reference LIMIT ?2")?;
        let records = statement
            .query_map(params![expression, limit], |r| r.get::<_, String>(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        records
            .into_iter()
            .map(|s| serde_json::from_str(&s).map_err(CatalogError::from))
            .collect()
    }
    pub fn snapshot(&self, reference: &str, region: &str) -> Result<ParkSnapshot> {
        let mut db = self.reader()?.ok_or_else(|| {
            invalid("Download or import the park list before creating a POTA log.")
        })?;
        let transaction = db.transaction()?;
        let version = read_version(&transaction)?;
        let record: String = transaction
            .query_row(
                "SELECT record FROM parks WHERE reference=?1",
                [reference.trim().to_ascii_uppercase()],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| {
                invalid(
                    "Park not found in the cached list. Choose a search result or update the list.",
                )
            })?;
        let park: Park = serde_json::from_str(&record)?;
        let selected_location = if park.locations.len() == 1 && region.trim().is_empty() {
            park.locations[0].clone()
        } else {
            park.locations
                .iter()
                .find(|code| {
                    subdivision(code).eq_ignore_ascii_case(region.trim())
                        || code.eq_ignore_ascii_case(region.trim())
                })
                .cloned()
                .unwrap_or_default()
        };
        let snapshot = ParkSnapshot {
            park,
            catalog: version,
            selected_location,
        };
        let actual_region = if region.trim().is_empty() && snapshot.park.locations.len() == 1 {
            subdivision(&snapshot.selected_location).to_string()
        } else {
            subdivision(region.trim()).to_ascii_uppercase()
        };
        snapshot.validate(&snapshot.park.reference, &actual_region)?;
        transaction.commit()?;
        Ok(snapshot)
    }
    pub fn import_file(&self, path: &Path) -> Result<CatalogVersion> {
        let mut bytes = Vec::new();
        std::fs::File::open(path)?
            .take((MAX_BYTES + 1) as u64)
            .read_to_end(&mut bytes)?;
        self.import_csv(&bytes)
    }
    pub fn import_csv(&self, bytes: &[u8]) -> Result<CatalogVersion> {
        if bytes.len() > MAX_BYTES {
            return Err(invalid("Park list exceeds 64 MiB."));
        }
        let text =
            std::str::from_utf8(bytes).map_err(|_| invalid("Park list must be UTF-8 CSV."))?;
        let mut records = CsvRecords::new(text);
        let header = records
            .next()
            .ok_or_else(|| invalid("Park list is empty."))??;
        let header: Vec<_> = header
            .into_iter()
            .map(|s| s.trim().trim_start_matches('\u{feff}').to_ascii_lowercase())
            .collect();
        let column = |names: &[&str]| {
            names
                .iter()
                .find_map(|name| header.iter().position(|h| h == name))
        };
        let reference = column(&["reference"])
            .ok_or_else(|| invalid("CSV is missing the reference column."))?;
        let name = column(&["name"]).ok_or_else(|| invalid("CSV is missing the name column."))?;
        let active = column(&["active"])
            .ok_or_else(|| invalid("Use the extended POTA CSV with an active column."))?;
        let location = column(&["locationdesc", "location", "locations"]);
        let entity = column(&["entityname", "entity", "entityid"]);
        let lat = column(&["latitude"]);
        let lon = column(&["longitude"]);
        let grid = column(&["grid"]);
        if let Some(parent) = self.path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let mut db = Connection::open(&self.path)?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        let app: i32 = db.query_row("PRAGMA application_id", [], |r| r.get(0))?;
        let tables: i64 = db.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'",
            [],
            |r| r.get(0),
        )?;
        if app != APPLICATION_ID && (app != 0 || tables != 0) {
            return Err(invalid(
                "The park cache path contains a different database.",
            ));
        }
        if app == APPLICATION_ID {
            verify_database(&db)?;
        }
        db.pragma_update(None, "journal_mode", "WAL")?;
        let tx = db.transaction()?;
        tx.execute_batch("CREATE TABLE IF NOT EXISTS catalog_version (singleton INTEGER PRIMARY KEY CHECK(singleton=1), record TEXT NOT NULL); CREATE TABLE IF NOT EXISTS parks(reference TEXT PRIMARY KEY, record TEXT NOT NULL, active INTEGER NOT NULL); CREATE VIRTUAL TABLE IF NOT EXISTS park_search USING fts5(reference,name,location,entity,tokenize='unicode61 remove_diacritics 2'); DELETE FROM park_search; DELETE FROM parks;")?;
        let mut count = 0;
        {
            let mut insert =
                tx.prepare("INSERT INTO parks(reference,record,active) VALUES(?1,?2,?3)")?;
            let mut index=tx.prepare("INSERT INTO park_search(rowid,reference,name,location,entity) VALUES(?1,?2,?3,?4,?5)")?;
            for row in records {
                let row = row?;
                if row.len() == 1 && row[0].trim().is_empty() {
                    continue;
                }
                if row.len() != header.len() {
                    return Err(invalid(format!(
                        "Park CSV row {} has the wrong number of columns.",
                        count + 2
                    )));
                }
                let get = |i: Option<usize>| i.map_or("", |i| row[i].trim()).to_string();
                let reference = row[reference].trim().to_ascii_uppercase();
                let name = row[name].trim().to_string();
                if !valid_reference(&reference) || name.is_empty() {
                    return Err(invalid(format!(
                        "Invalid park record at CSV row {}.",
                        count + 2
                    )));
                }
                let active = match row[active].trim().to_ascii_lowercase().as_str() {
                    "1" | "true" | "yes" => true,
                    "0" | "false" | "no" => false,
                    _ => return Err(invalid("Invalid active flag in park list.")),
                };
                let location_description = get(location);
                let locations: BTreeSet<_> = location_description
                    .split([',', ';'])
                    .map(str::trim)
                    .filter(|s| {
                        s.contains('-')
                            && s.bytes()
                                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'-')
                    })
                    .map(String::from)
                    .collect();
                let park = Park {
                    reference,
                    name,
                    active,
                    locations: locations.into_iter().collect(),
                    location_description,
                    entity: get(entity),
                    latitude: get(lat),
                    longitude: get(lon),
                    grid: get(grid),
                };
                insert
                    .execute(params![
                        park.reference,
                        serde_json::to_string(&park)?,
                        park.active
                    ])
                    .map_err(|e| match e {
                        rusqlite::Error::SqliteFailure(ref err, _)
                            if err.code == rusqlite::ErrorCode::ConstraintViolation =>
                        {
                            invalid("Duplicate park reference in CSV.")
                        }
                        _ => e.into(),
                    })?;
                let rowid = tx.last_insert_rowid();
                index.execute(params![
                    rowid,
                    park.reference,
                    park.name,
                    park.location_description,
                    park.entity
                ])?;
                count += 1;
                if count > MAX_ROWS {
                    return Err(invalid("Park list contains too many records."));
                }
            }
        }
        if count == 0 {
            return Err(invalid("Park list contains no records."));
        }
        let version = CatalogVersion {
            sha256: format!("{:x}", Sha256::digest(bytes)),
            source: SOURCE.into(),
            imported_at: Utc::now().to_rfc3339(),
            records: count,
        };
        tx.execute(
            "INSERT OR REPLACE INTO catalog_version VALUES(1,?1)",
            [serde_json::to_string(&version)?],
        )?;
        tx.pragma_update(None, "application_id", APPLICATION_ID)?;
        tx.pragma_update(None, "user_version", 1)?;
        tx.commit()?;
        Ok(version)
    }
    /// Fetch and parse entirely on a worker. The existing catalog is untouched on
    /// HTTP, CSV or transaction failure. This prototype uses the platform curl.
    pub fn refresh(&self) -> mpsc::Receiver<Result<CatalogVersion>> {
        let (send, receive) = mpsc::channel();
        let store = self.clone();
        std::thread::spawn(move || {
            let _ = send.send(download().and_then(|bytes| store.import_csv(&bytes)));
        });
        receive
    }
}
use rusqlite::OptionalExtension;
fn verify_database(db: &Connection) -> Result<()> {
    let app: i32 = db.query_row("PRAGMA application_id", [], |r| r.get(0))?;
    let version: i32 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if app != APPLICATION_ID || version != 1 {
        return Err(invalid(
            "Unsupported park catalog cache. Import the park list into a new cache.",
        ));
    }
    Ok(())
}
fn read_version(db: &Connection) -> Result<CatalogVersion> {
    let text: String = db.query_row(
        "SELECT record FROM catalog_version WHERE singleton=1",
        [],
        |r| r.get(0),
    )?;
    Ok(serde_json::from_str(&text)?)
}
pub fn valid_reference(text: &str) -> bool {
    let Some((prefix, number)) = text.split_once('-') else {
        return false;
    };
    !prefix.is_empty()
        && prefix.as_bytes()[0].is_ascii_uppercase()
        && prefix
            .bytes()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        && number.len() >= 4
        && number.bytes().all(|c| c.is_ascii_digit())
}
fn download() -> Result<Vec<u8>> {
    let mut child = Command::new("curl")
        .args([
            "--fail",
            "--location",
            "--silent",
            "--show-error",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "10",
            "--max-time",
            "45",
            "--max-filesize",
            "67108864",
            SOURCE,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            invalid(format!(
                "Couldn't start the park download ({e}). Install curl or import the CSV file."
            ))
        })?;
    let mut read = || -> std::io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        child
            .stdout
            .take()
            .unwrap()
            .take((MAX_BYTES + 1) as u64)
            .read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    let bytes = match read() {
        Ok(bytes) if bytes.len() <= MAX_BYTES => bytes,
        Ok(_) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(invalid("Downloaded park list exceeds 64 MiB."));
        }
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e.into());
        }
    };
    if !child.wait()?.success() {
        return Err(invalid("Couldn't download the park list. Check the connection and retry. The previous list is unchanged."));
    }
    Ok(bytes)
}

/// Small strict RFC-4180 reader over a size-bounded download.
/// Handles quoted commas, escaped quotes, embedded newlines, CRLF and UTF-8.
struct CsvRecords<'a> {
    bytes: &'a [u8],
    position: usize,
    failed: bool,
}
impl<'a> CsvRecords<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            bytes: text.trim_start_matches('\u{feff}').as_bytes(),
            position: 0,
            failed: false,
        }
    }
}
impl Iterator for CsvRecords<'_> {
    type Item = Result<Vec<String>>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.position >= self.bytes.len() || self.failed {
            return None;
        }
        let mut parse = || -> Result<Vec<String>> {
            let mut fields = Vec::new();
            loop {
                let mut field = Vec::new();
                if self.bytes.get(self.position) == Some(&b'"') {
                    self.position += 1;
                    loop {
                        let byte = *self
                            .bytes
                            .get(self.position)
                            .ok_or_else(|| invalid("Unterminated quoted CSV field."))?;
                        self.position += 1;
                        if byte == b'"' {
                            if self.bytes.get(self.position) == Some(&b'"') {
                                field.push(b'"');
                                self.position += 1;
                            } else {
                                break;
                            }
                        } else {
                            field.push(byte)
                        }
                        if field.len() > 4096 {
                            return Err(invalid("Park CSV field exceeds 4096 bytes."));
                        }
                    }
                    if self
                        .bytes
                        .get(self.position)
                        .is_some_and(|b| !b",\r\n".contains(b))
                    {
                        return Err(invalid("Unexpected text after a quoted CSV field."));
                    }
                } else {
                    while let Some(&b) = self.bytes.get(self.position) {
                        if b",\r\n".contains(&b) {
                            break;
                        }
                        if b == b'"' {
                            return Err(invalid("Unexpected quote in CSV field."));
                        }
                        field.push(b);
                        self.position += 1;
                        if field.len() > 4096 {
                            return Err(invalid("Park CSV field exceeds 4096 bytes."));
                        }
                    }
                }
                fields.push(
                    String::from_utf8(field).map_err(|_| invalid("Invalid UTF-8 CSV field."))?,
                );
                if fields.len() > 128 {
                    return Err(invalid("Too many park CSV columns."));
                }
                match self.bytes.get(self.position) {
                    Some(b',') => self.position += 1,
                    Some(b'\r') => {
                        self.position += 1;
                        if self.bytes.get(self.position) == Some(&b'\n') {
                            self.position += 1
                        }
                        return Ok(fields);
                    }
                    Some(b'\n') => {
                        self.position += 1;
                        return Ok(fields);
                    }
                    None => return Ok(fields),
                    _ => unreachable!(),
                }
            }
        };
        let result = parse();
        self.failed = result.is_err();
        Some(result)
    }
}
