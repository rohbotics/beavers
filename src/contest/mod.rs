//! Pinned native contest rules. No storage or Slint dependencies.
mod contact_issue;
mod definition;
mod export;
pub mod lua;
use crate::core::*;
use chrono::{DateTime, TimeZone, Utc};
pub use contact_issue::ContactIssue;
pub use export::{adif, export_bundle, ExportFile};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const LEGACY_ENGINE_VERSION: &str = "native-2026.1";
pub const ENGINE_VERSION: &str = crate::activity::SETUP_RUNTIME_VERSION;
pub const FD_RULES: &str =
    "https://www.arrl.org/files/file/Field-Day/2026/2026-Field-Day-Rules.pdf";
pub const POTA_RULES: &str = "https://docs.pota.app/docs/rules.html";
pub const CQP_RULES: &str = "https://www.cqp.org/Rules.html";
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Contest {
    FieldDay,
    Cqp,
    Pota,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PowerSource {
    Commercial,
    Generator,
    BatteryRenewable,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContestConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<crate::activity::PackageSnapshot>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub station_region: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub park_snapshot: Option<crate::parks::ParkSnapshot>,
    pub contest: Contest,
    pub year: u32,
    pub rules_version: String,
    pub rules_source: String,
    pub callsign: String,
    /// FD class, e.g. 2A. CQP: SO, SOA, or MS (one radio).
    pub category: String,
    /// FD section; CQP county (CA) or state/province/DX (outside CA).
    pub location: String,
    pub power_watts: u32,
    pub power_source: PowerSource,
    pub operators: Vec<String>,
    pub logger: String,
    pub name: String,
    pub email: String,
    pub address: String,
    pub club: String,
    pub late_setup: bool,
    pub operating_start: DateTime<Utc>,
}
impl ContestConfig {
    pub fn field_day(callsign: &str, class: &str, section: &str) -> Self {
        Self {
            station_region: String::new(),
            park_snapshot: None,
            package: Some(lua::bundled(Contest::FieldDay)),
            contest: Contest::FieldDay,
            year: 2026,
            rules_version: "2026-04".into(),
            rules_source: FD_RULES.into(),
            callsign: norm(callsign),
            category: norm(class),
            location: norm(section),
            power_watts: 100,
            power_source: PowerSource::Commercial,
            operators: vec![norm(callsign)],
            logger: norm(callsign),
            name: String::new(),
            email: String::new(),
            address: String::new(),
            club: String::new(),
            late_setup: false,
            operating_start: fd_start(),
        }
    }
    pub fn cqp(callsign: &str, location: &str) -> Self {
        Self {
            package: Some(lua::bundled(Contest::Cqp)),
            contest: Contest::Cqp,
            rules_version: "2026-07-19".into(),
            rules_source: CQP_RULES.into(),
            location: norm(location),
            category: "SO".into(),
            operating_start: cqp_start(),
            ..Self::field_day(callsign, "1D", "SCV")
        }
    }
    pub fn pota(callsign: &str, park: &str) -> Self {
        Self {
            contest: Contest::Pota,
            package: Some(lua::bundled(Contest::Pota)),
            rules_version: "2026-11-12".into(),
            rules_source: POTA_RULES.into(),
            location: norm(park),
            category: "ACTIVATOR".into(),
            ..Self::field_day(callsign, "1D", "SCV")
        }
    }
    pub fn title(&self) -> &'static str {
        match self.contest {
            Contest::Pota => "POTA activation",
            Contest::FieldDay => "Field Day 2026",
            Contest::Cqp => "California QSO Party 2026",
        }
    }
    pub fn is_ca(&self) -> bool {
        county(&self.location).is_some()
    }
    pub fn validate(&self) -> Result<()> {
        if let Some(snapshot) = &self.park_snapshot {
            if self.contest != Contest::Pota {
                return Err(CoreError::Invalid(
                    "Park snapshot belongs to a POTA activity.".into(),
                ));
            }
            snapshot
                .validate(&self.location, &self.station_region)
                .map_err(|e| CoreError::Invalid(e.to_string()))?;
        }
        if self.package.is_some() {
            lua::validate(self)
        } else {
            self.validate_native()
        }
    }
    pub fn validate_native(&self) -> Result<()> {
        if self.contest == Contest::Pota {
            return Err(CoreError::Unsupported(
                "POTA requires its Lua activity package.".into(),
            ));
        }
        if self.year != 2026
            || match self.contest {
                Contest::FieldDay => {
                    self.rules_version != "2026-04" || self.rules_source != FD_RULES
                }
                Contest::Pota => true,
                Contest::Cqp => {
                    self.rules_version != "2026-07-19" || self.rules_source != CQP_RULES
                }
            }
        {
            return Err(CoreError::Unsupported(
                "Only 2026 rules are available.".into(),
            ));
        }
        if !valid_call(&self.callsign) {
            return Err(CoreError::Invalid("Enter a valid station callsign.".into()));
        }
        if self.operators.is_empty()
            || self.operators.iter().any(|c| !valid_call(c))
            || !valid_call(&self.logger)
        {
            return Err(CoreError::Invalid(
                "Enter valid operator and logger callsigns.".into(),
            ));
        }
        if self.operators.iter().collect::<BTreeSet<_>>().len() != self.operators.len() {
            return Err(CoreError::Invalid(
                "Each operator should be listed once.".into(),
            ));
        }
        if self.power_watts == 0 || self.power_watts > 1500 {
            return Err(CoreError::Invalid("Enter power from 1 to 1500 W.".into()));
        }
        for (field, text) in [
            ("Name", &self.name),
            ("Email", &self.email),
            ("Postal address", &self.address),
            ("Club", &self.club),
        ] {
            if text.contains(['\r', '\n']) {
                return Err(CoreError::Invalid(format!("{field}: use a single line.")));
            }
            if self.contest == Contest::Cqp && !text.is_ascii() {
                return Err(CoreError::Invalid(format!(
                    "{field}: Cabrillo requires ASCII characters."
                )));
            }
        }
        match self.contest {
            Contest::Pota => unreachable!(),
            Contest::FieldDay => {
                let (tx, class) = fd_class(&self.category).ok_or_else(|| {
                    CoreError::Invalid("Enter a Field Day class, such as 2A.".into())
                })?;
                if self.location != "DX" && crate::sections::name(&self.location) == "Unknown" {
                    return Err(CoreError::Invalid(
                        "Choose a valid Field Day section.".into(),
                    ));
                }
                let limit = if ['D', 'E', 'F'].contains(&class) {
                    100
                } else {
                    500
                };
                if self.power_watts > limit {
                    return Err(CoreError::Invalid(format!(
                        "Class {class} allows up to {limit} W."
                    )));
                }
                if class == 'D' && self.power_source != PowerSource::Commercial {
                    return Err(CoreError::Invalid(
                        "Use class E for emergency home power; class D uses mains power.".into(),
                    ));
                }
                if class == 'E' && self.power_source == PowerSource::Commercial {
                    return Err(CoreError::Invalid(
                        "Class E requires emergency power.".into(),
                    ));
                }
                if class == 'B' && self.operators.len() > 2 {
                    return Err(CoreError::Invalid(
                        "Class B allows two participants at most, including the logger.".into(),
                    ));
                }
                if class == 'B'
                    && self
                        .operators
                        .iter()
                        .chain(std::iter::once(&self.logger))
                        .collect::<BTreeSet<_>>()
                        .len()
                        > 2
                {
                    return Err(CoreError::Invalid(
                        "Class B allows two participants at most, including the logger.".into(),
                    ));
                }
                if tx == 0 {
                    return Err(CoreError::Invalid("Enter at least one transmitter.".into()));
                }
            }
            Contest::Cqp => {
                if !["SO", "SOA", "MS"].contains(&self.category.as_str()) {
                    return Err(CoreError::Unsupported(
                        "Choose SO, SOA or MS. Only one fixed station/radio is supported.".into(),
                    ));
                }
                if !self.is_ca()
                    && (!regions().contains(&self.location.as_str()) || self.location == "CA")
                {
                    return Err(CoreError::Invalid(
                        "Enter a CA county code, state, province or DX.".into(),
                    ));
                }
                if self.category != "MS"
                    && (self.operators.len() != 1 || self.logger != self.operators[0])
                {
                    return Err(CoreError::Invalid(
                        "For SO/SOA, the operator and logger must be the same person.".into(),
                    ));
                }
                if self.category == "MS" && self.operators.iter().collect::<BTreeSet<_>>().len() < 2
                {
                    return Err(CoreError::Invalid(
                        "MS requires at least two operators.".into(),
                    ));
                }
            }
        }
        Ok(())
    }
    pub fn session(&self) -> Result<SessionDefinition> {
        if self.contest == Contest::Pota && self.park_snapshot.is_none() {
            return Err(CoreError::Invalid(
                "Select a park from the cached list before creating a POTA log.".into(),
            ));
        }
        self.validate()?;
        let mut station = BTreeMap::from([("callsign".into(), self.callsign.clone())]);
        if self.contest == Contest::Pota {
            station.insert("park".into(), self.location.clone());
            station.insert("station_region".into(), self.station_region.clone());
        } else if self.contest == Contest::FieldDay {
            station.insert("class".into(), self.category.clone());
            station.insert("section".into(), self.location.clone());
        } else {
            station.insert("location".into(), self.location.clone());
        }
        Ok(SessionDefinition {
            id: SessionId::new(),
            name: if self.contest == Contest::Pota {
                format!("POTA · {} · {}", self.callsign, self.location)
            } else {
                format!("{} · {}", self.title(), self.callsign)
            },
            definition: definition::encode(self)?,
            station,
            format_version: FORMAT_VERSION,
            resolver_version: RESOLVER_VERSION,
            engine_version: self.engine_version().into(),
        })
    }
    pub fn from_session(session: &SessionDefinition) -> Result<Option<Self>> {
        if session.definition == b"logger.field-day-entry.v1"
            || session.definition == crate::application::GENERAL_DEFINITION
        {
            return Ok(None);
        }
        let config = definition::decode(&session.definition)?;
        if session.engine_version != config.engine_version() {
            return Err(CoreError::Unsupported("contest engine version".into()));
        }
        if let Some(package) = &config.package {
            let expected_id = match config.contest {
                Contest::FieldDay => "arrl.field-day.2026",
                Contest::Cqp => "cqp.2026",
                Contest::Pota => "pota.activator.2026-11",
            };
            if package.id != expected_id {
                return Err(CoreError::Invalid(
                    "Contest package identity mismatch.".into(),
                ));
            }
        }
        config.validate()?;
        Ok(Some(config))
    }
    pub(super) fn engine_version(&self) -> &str {
        self.package
            .as_ref()
            .map_or(LEGACY_ENGINE_VERSION, |package| &package.runtime_version)
    }
    pub fn power_multiplier(&self) -> u64 {
        if self.power_watts <= 5 && self.power_source == PowerSource::BatteryRenewable {
            5
        } else if self.power_watts <= 100 {
            2
        } else {
            1
        }
    }
}
pub fn norm(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_uppercase()
}
pub fn valid_call(s: &str) -> bool {
    s.len() >= 3
        && s.len() <= 13
        && s.bytes().any(|b| b.is_ascii_digit())
        && s.bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'/')
}
pub fn fd_class(s: &str) -> Option<(u32, char)> {
    let class = s.chars().last()?;
    if !('A'..='F').contains(&class) {
        return None;
    }
    let n = s[..s.len() - 1].parse::<u32>().ok()?;
    (n > 0 && n <= 99).then_some((n, class))
}
pub fn mode_group(mode: &RadioMode) -> Option<&'static str> {
    match mode {
        RadioMode::Usb | RadioMode::Lsb => Some("PH"),
        RadioMode::Cw => Some("CW"),
        RadioMode::Data => Some("DG"),
        RadioMode::Other(value) => match norm(value).as_str() {
            "FM" | "AM" => Some("PH"),
            "FT8" | "FT4" | "RTTY" | "PSK31" => Some("DG"),
            _ => None,
        },
    }
}
pub fn fd_start() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 6, 27, 18, 0, 0).unwrap()
}
pub fn fd_end() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 6, 28, 21, 0, 0).unwrap()
}
pub fn cqp_start() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 10, 3, 16, 0, 0).unwrap()
}
pub fn cqp_end() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 10, 4, 22, 0, 0).unwrap()
}
pub const HF_BANDS: &[(&str, u64, u64)] = &[
    ("160m", 1_800_000, 2_000_000),
    ("80m", 3_500_000, 4_000_000),
    ("40m", 7_000_000, 7_300_000),
    ("20m", 14_000_000, 14_350_000),
    ("15m", 21_000_000, 21_450_000),
    ("10m", 28_000_000, 29_700_000),
];
pub const WARC_BANDS: &[(&str, u64, u64)] = &[
    ("30m", 10_100_000, 10_150_000),
    ("17m", 18_068_000, 18_168_000),
    ("12m", 24_890_000, 24_990_000),
];
pub fn band_for(hz: FrequencyHz) -> Option<&'static str> {
    legacy_band_for(hz).or_else(|| {
        WARC_BANDS
            .iter()
            .find(|(_, lo, hi)| (*lo..=*hi).contains(&hz.get()))
            .map(|(b, _, _)| *b)
    })
}
fn legacy_band_for(hz: FrequencyHz) -> Option<&'static str> {
    HF_BANDS
        .iter()
        .chain(
            [
                ("6m", 50_000_000, 54_000_000),
                ("2m", 144_000_000, 148_000_000),
                ("1.25m", 222_000_000, 225_000_000),
                ("70cm", 420_000_000, 450_000_000),
                ("33cm", 902_000_000, 928_000_000),
                ("23cm", 1_240_000_000, 1_300_000_000),
            ]
            .iter(),
        )
        .find(|(_, lo, hi)| (*lo..=*hi).contains(&hz.get()))
        .map(|(b, _, _)| *b)
}
pub fn county(code: &str) -> Option<&'static str> {
    COUNTIES
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, name)| *name)
}
pub const COUNTIES: &[(&str, &str)] = &[
    ("ALAM", "Alameda"),
    ("ALPI", "Alpine"),
    ("AMAD", "Amador"),
    ("BUTT", "Butte"),
    ("CALA", "Calaveras"),
    ("COLU", "Colusa"),
    ("CCOS", "Contra Costa"),
    ("DELN", "Del Norte"),
    ("ELDO", "El Dorado"),
    ("FRES", "Fresno"),
    ("GLEN", "Glenn"),
    ("HUMB", "Humboldt"),
    ("IMPE", "Imperial"),
    ("INYO", "Inyo"),
    ("KERN", "Kern"),
    ("KING", "Kings"),
    ("LAKE", "Lake"),
    ("LASS", "Lassen"),
    ("LANG", "Los Angeles"),
    ("MADE", "Madera"),
    ("MARN", "Marin"),
    ("MARP", "Mariposa"),
    ("MEND", "Mendocino"),
    ("MERC", "Merced"),
    ("MODO", "Modoc"),
    ("MONO", "Mono"),
    ("MONT", "Monterey"),
    ("NAPA", "Napa"),
    ("NEVA", "Nevada"),
    ("ORAN", "Orange"),
    ("PLAC", "Placer"),
    ("PLUM", "Plumas"),
    ("RIVE", "Riverside"),
    ("SACR", "Sacramento"),
    ("SBEN", "San Benito"),
    ("SBER", "San Bernardino"),
    ("SDIE", "San Diego"),
    ("SFRA", "San Francisco"),
    ("SJOA", "San Joaquin"),
    ("SLUI", "San Luis Obispo"),
    ("SMAT", "San Mateo"),
    ("SBAR", "Santa Barbara"),
    ("SCLA", "Santa Clara"),
    ("SCRU", "Santa Cruz"),
    ("SHAS", "Shasta"),
    ("SIER", "Sierra"),
    ("SISK", "Siskiyou"),
    ("SOLA", "Solano"),
    ("SONO", "Sonoma"),
    ("STAN", "Stanislaus"),
    ("SUTT", "Sutter"),
    ("TEHA", "Tehama"),
    ("TRIN", "Trinity"),
    ("TULA", "Tulare"),
    ("TUOL", "Tuolumne"),
    ("VENT", "Ventura"),
    ("YOLO", "Yolo"),
    ("YUBA", "Yuba"),
];
pub fn regions() -> Vec<&'static str> {
    "AL AK AZ AR CA CO CT DE FL GA HI ID IL IN IA KS KY LA ME MD MA MI MN MS MO MT NE NV NH NJ NM NY NC ND OH OK OR PA RI SC SD TN TX UT VT VA WA WV WI WY AB BC MB NB NL NT NS NU ON PE QC SK YT DX".split_whitespace().collect()
}
pub fn locations(text: &str) -> Vec<String> {
    text.split(['/', '+', ','])
        .map(norm)
        .filter(|s| !s.is_empty())
        .collect()
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubmissionReport {
    pub bonuses: Vec<BonusClaim>,
    pub participants: u32,
    pub off_times: Vec<(DateTime<Utc>, DateTime<Utc>)>,
    pub attest_rules: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub club: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BonusClaim {
    pub code: String,
    pub quantity: u32,
    pub evidence: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewIssue {
    pub contact_id: Option<ContactId>,
    pub message: String,
    pub blocking: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Score {
    pub progress: Vec<crate::activity::Progress>,
    pub evaluation_error: Option<String>,
    pub counted_qsos: u64,
    pub points: u64,
    pub multipliers: u64,
    pub bonus_points: u64,
    pub claimed: u64,
    pub duplicates: BTreeSet<ContactId>,
    pub multiplier_keys: BTreeSet<String>,
    pub worked: BTreeMap<Vec<String>, BTreeSet<ContactId>>,
    pub issues: Vec<ReviewIssue>,
    pub by_band_mode: BTreeMap<(String, String), u64>,
}
impl Score {
    pub fn blocked(&self) -> bool {
        self.issues.iter().any(|i| i.blocking)
    }
    pub fn review_text(&self) -> String {
        if self.issues.is_empty() {
            "No contact issues found. Check log details and bonus evidence before exporting.".into()
        } else {
            self.issues
                .iter()
                .map(|i| {
                    format!(
                        "{}{}: {}",
                        if i.blocking { "Check " } else { "Note · " },
                        i.contact_id
                            .map(|id| id.to_string())
                            .unwrap_or_else(|| "Log".into()),
                        i.message
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
    }
}
fn get<'a>(q: &'a ContactSnapshot, key: &str) -> &'a str {
    q.received.get(key).map_or("", String::as_str)
}
pub fn validate_contact(config: &ContestConfig, q: &ContactSnapshot) -> Vec<String> {
    if config.contest == Contest::Pota {
        return lua::inspect(config, q)
            .map(|xs| xs.into_iter().map(|i| i.message).collect())
            .unwrap_or_else(|e| vec![e.to_string()]);
    }
    contact_issues(config, q)
        .into_iter()
        .map(|issue| issue.message().to_owned())
        .collect()
}
pub fn contact_issues(config: &ContestConfig, q: &ContactSnapshot) -> Vec<ContactIssue> {
    if config.package.is_some() {
        return lua::contact_issues(config, q)
            .unwrap_or_else(|_| vec![ContactIssue::EngineUnavailable]);
    }
    contact_issues_native(config, q)
}
pub fn contact_issues_native(config: &ContestConfig, q: &ContactSnapshot) -> Vec<ContactIssue> {
    if config.contest == Contest::Pota {
        return vec![ContactIssue::EngineUnavailable];
    }
    let mut issues = Vec::new();
    if !valid_call(&norm(&q.callsign)) {
        issues.push(ContactIssue::InvalidCallsign);
    }
    if norm(&q.callsign) == config.callsign {
        issues.push(ContactIssue::SelfContact);
    }
    if q.uncertain {
        issues.push(ContactIssue::UncertainCopy);
    }
    if mode_group(&q.radio_mode).is_none() {
        issues.push(ContactIssue::UnsupportedMode);
    }
    if legacy_band_for(q.frequency) != Some(q.band.as_str()) {
        issues.push(ContactIssue::FrequencyBand);
    }
    let start = match config.contest {
        Contest::FieldDay => fd_start(),
        Contest::Cqp => cqp_start(),
        Contest::Pota => unreachable!(),
    };
    let end = match config.contest {
        Contest::FieldDay => fd_end(),
        Contest::Cqp => cqp_end(),
        Contest::Pota => unreachable!(),
    };
    if q.occurred_at < start || q.occurred_at >= end {
        issues.push(ContactIssue::EventDates);
    }
    match config.contest {
        Contest::Pota => unreachable!(),
        Contest::FieldDay => {
            if fd_class(&norm(get(q, "class"))).is_none() {
                issues.push(ContactIssue::ReceivedClass);
            }
            let section = norm(get(q, "section"));
            if section != "DX"
                && (section.is_empty() || crate::sections::name(&section) == "Unknown")
            {
                issues.push(ContactIssue::ReceivedSection);
            }
            if q.sent.get("class") != Some(&config.category)
                || q.sent.get("section") != Some(&config.location)
            {
                issues.push(ContactIssue::SentExchange);
            }
            let duration = if config.late_setup { 27 } else { 24 };
            if q.occurred_at < config.operating_start
                || q.occurred_at >= config.operating_start + chrono::Duration::hours(duration)
            {
                issues.push(ContactIssue::OperatingTimes);
            }
        }
        Contest::Cqp => {
            if !HF_BANDS.iter().any(|(b, _, _)| *b == q.band.as_str()) {
                issues.push(ContactIssue::CqpBand);
            }
            if q.radio_mode == RadioMode::Cw && us_cqp_location(config) {
                let phone_start = match q.band.as_str() {
                    "80m" => Some(3_600_000),
                    "40m" => Some(7_125_000),
                    "20m" => Some(14_150_000),
                    "15m" => Some(21_200_000),
                    "10m" => Some(28_300_000),
                    _ => None,
                };
                if phone_start.is_some_and(|start| q.frequency.get() >= start) {
                    issues.push(ContactIssue::CwPhoneSegment);
                }
            }
            if !matches!(
                q.radio_mode,
                RadioMode::Usb | RadioMode::Lsb | RadioMode::Cw
            ) {
                issues.push(ContactIssue::CqpMode);
            }
            if !positive_serial(get(q, "serial")) {
                issues.push(ContactIssue::ReceivedSerial);
            }
            if !positive_serial(q.sent.get("serial").map_or("", String::as_str)) {
                issues.push(ContactIssue::SentSerial);
            }
            let locs = locations(get(q, "location"));
            if locs.is_empty()
                || locs
                    .iter()
                    .any(|l| county(l).is_none() && !regions().contains(&l.as_str()))
                || (locs.len() > 1 && locs.iter().any(|l| county(l).is_none()))
                || locs.iter().collect::<BTreeSet<_>>().len() != locs.len()
            {
                issues.push(ContactIssue::ReceivedLocation);
            }
            if !config.is_ca() && !locs.iter().any(|l| county(l).is_some()) {
                issues.push(ContactIssue::NonCaContact);
            }
            if locs.contains(&"CA".into()) {
                issues.push(ContactIssue::CaCounty);
            }
            if q.sent.get("location") != Some(&config.location) {
                issues.push(ContactIssue::SentLocation);
            }
            if config.category != "MS"
                && (q.sent.get("operator") != Some(&config.operators[0])
                    || q.sent.get("logger") != q.sent.get("operator"))
            {
                issues.push(ContactIssue::SingleOperator);
            }
            if let Some(op) = q.sent.get("operator") {
                if !config.operators.contains(op) {
                    issues.push(ContactIssue::OperatorNotListed);
                }
            } else {
                issues.push(ContactIssue::MissingOperator);
            }
        }
    }
    issues
}
pub fn positive_serial(value: &str) -> bool {
    !value.is_empty()
        && value.bytes().all(|b| b.is_ascii_digit())
        && value.parse::<u64>().is_ok_and(|n| n > 0)
}
/// Deterministic chronological scoring. A later complete copy may earn credit
/// when an earlier attempt is incomplete; real duplicate contacts remain stored.
pub fn score(
    config: &ContestConfig,
    contacts: &[EffectiveContact],
    report: &SubmissionReport,
) -> Score {
    if config.package.is_some() {
        return lua::score(config, contacts, report).unwrap_or_else(|e| Score {
            evaluation_error: Some(e.to_string()),
            issues: vec![ReviewIssue {
                contact_id: None,
                message: e.to_string(),
                blocking: true,
            }],
            ..Score::default()
        });
    }
    score_native(config, contacts, report)
}
pub fn score_native(
    config: &ContestConfig,
    contacts: &[EffectiveContact],
    report: &SubmissionReport,
) -> Score {
    let mut out = Score::default();
    if let Err(error) = config.validate_native() {
        out.issues.push(ReviewIssue {
            contact_id: None,
            message: error.to_string(),
            blocking: true,
        });
        return out;
    }
    if config.contest == Contest::Cqp
        && !us_cqp_location(config)
        && contacts.iter().any(|c| {
            c.snapshot
                .as_ref()
                .is_some_and(|q| q.radio_mode == RadioMode::Cw)
        })
    {
        out.issues.push(ReviewIssue {
            contact_id: None,
            message: "Check local CW frequency limits. Only US limits are checked automatically."
                .into(),
            blocking: false,
        });
    }

    let mut seen = BTreeSet::new();
    let mut mults = BTreeSet::new();
    let mut qs: Vec<_> = contacts.iter().filter(|c| c.snapshot.is_some()).collect();
    qs.sort_by_key(|c| (c.snapshot.as_ref().unwrap().occurred_at, c.identity.id));
    let mut operators = BTreeSet::new();
    let mut last_op: Option<(&str, DateTime<Utc>)> = None;
    for contact in qs {
        let q = contact.snapshot.as_ref().unwrap();
        if contact.conflicted() {
            out.issues.push(ReviewIssue {
                contact_id: Some(contact.identity.id),
                message: "This contact has conflicting edits.".into(),
                blocking: true,
            });
            continue;
        }
        if q.excluded {
            out.issues.push(ReviewIssue {
                contact_id: Some(contact.identity.id),
                message: "Not scored by choice.".into(),
                blocking: false,
            });
            continue;
        }
        let issues = contact_issues_native(config, q);
        // Dates are advisory: operators can use any log for rehearsal and decide
        // which files to submit. Preserve the warnings without suppressing scoring.
        let non_scoring_issue = issues.iter().any(|issue| issue.blocks_score());
        for issue in issues {
            out.issues.push(ReviewIssue {
                contact_id: Some(contact.identity.id),
                blocking: issue.needs_review(),
                message: issue.message().to_owned(),
            });
        }
        if non_scoring_issue {
            continue;
        }
        let group = mode_group(&q.radio_mode).unwrap_or("?");
        let call = norm(&q.callsign);
        let locs = if config.contest == Contest::Cqp {
            locations(get(q, "location"))
        } else {
            vec![String::new()]
        };
        let mut counted = 0;
        for location in locs {
            // County-line/mobile stations may be worked again from a new county.
            let county_key = if config.contest == Contest::Cqp && county(&location).is_some() {
                location.clone()
            } else {
                String::new()
            };
            let key = vec![
                call.clone(),
                q.band.as_str().into(),
                group.into(),
                county_key,
            ];
            out.worked
                .entry(key.clone())
                .or_default()
                .insert(contact.identity.id);
            if !seen.insert(key) {
                continue;
            }
            counted += 1;
            if config.contest == Contest::Cqp {
                if config.is_ca() {
                    if county(&location).is_some() {
                        mults.insert("CA".into());
                    } else if location != "DX" {
                        mults.insert(location);
                    }
                } else {
                    mults.insert(location);
                }
            }
        }
        if counted == 0 {
            out.duplicates.insert(contact.identity.id);
            continue;
        }
        let points = match config.contest {
            Contest::FieldDay => {
                if group == "PH" {
                    1
                } else {
                    2
                }
            }
            Contest::Cqp => 3,
            Contest::Pota => unreachable!(),
        };
        out.counted_qsos += counted;
        out.points += points * counted;
        *out.by_band_mode
            .entry((q.band.as_str().into(), group.into()))
            .or_default() += counted;
        if config.contest == Contest::Cqp {
            if let Some(op) = q.sent.get("operator") {
                operators.insert(op.clone());
                if config.category == "MS" {
                    if let Some((previous, start)) = last_op {
                        if previous != op && q.occurred_at < start + chrono::Duration::minutes(10) {
                            out.issues.push(ReviewIssue {
                                contact_id: Some(contact.identity.id),
                                message: "MS operator changed before the 10-minute minimum.".into(),
                                blocking: true,
                            });
                        }
                    }
                    if last_op.is_none_or(|(previous, _)| previous != op) {
                        last_op = Some((op, q.occurred_at));
                    }
                }
            }
        }
    }
    match config.contest {
        Contest::Pota => unreachable!(),
        Contest::FieldDay => {
            out.multipliers = config.power_multiplier();
            out.bonus_points = bonus_points(config, report, &mut out.issues);
            out.claimed = out.points * out.multipliers + out.bonus_points;
        }
        Contest::Cqp => {
            if !report.bonuses.is_empty() {
                out.issues.push(ReviewIssue {
                    contact_id: None,
                    message: "CQP has no bonus points. Remove these claims.".into(),
                    blocking: true,
                });
            }
            out.multipliers = (mults.len() as u64).min(58);
            out.claimed = out.points * out.multipliers;
            if config.category == "MS" && operators.len() < 2 {
                out.issues.push(ReviewIssue {
                    contact_id: None,
                    message: "MS needs contacts logged by at least two operators.".into(),
                    blocking: true,
                });
            }
            if config.category != "MS" {
                validate_off_times(contacts, report, &mut out.issues);
            }
        }
    }
    out.multiplier_keys = mults;
    out
}
fn validate_off_times(
    contacts: &[EffectiveContact],
    report: &SubmissionReport,
    issues: &mut Vec<ReviewIssue>,
) {
    let mut ranges = report.off_times.clone();
    ranges.sort();
    let mut previous = None;
    for (start, end) in ranges {
        if end - start < chrono::Duration::minutes(15) || previous.is_some_and(|p| start < p) {
            issues.push(ReviewIssue {
                contact_id: None,
                message: "Off-times must not overlap and must last at least 15 minutes.".into(),
                blocking: true,
            });
            continue;
        }
        if start < cqp_start() || end > cqp_end() {
            issues.push(ReviewIssue {
                contact_id: None,
                message: "Off-time is outside the contest dates.".into(),
                blocking: false,
            });
        }
        if contacts.iter().any(|c| {
            c.snapshot
                .as_ref()
                .is_some_and(|q| !q.excluded && q.occurred_at >= start && q.occurred_at < end)
        }) {
            issues.push(ReviewIssue {
                contact_id: None,
                message: "A contact falls inside an off-time.".into(),
                blocking: true,
            });
        }
        previous = Some(end);
    }
    let first = contacts
        .iter()
        .filter_map(|c| c.snapshot.as_ref())
        .filter(|q| !q.excluded)
        .map(|q| q.occurred_at)
        .min();
    let last = contacts
        .iter()
        .filter_map(|c| c.snapshot.as_ref())
        .filter(|q| !q.excluded)
        .map(|q| q.occurred_at)
        .max();
    if let (Some(first), Some(last)) = (first, last) {
        let internal: chrono::Duration = report
            .off_times
            .iter()
            .map(|(a, b)| (*b).min(last) - (*a).max(first))
            .filter(|d| *d > chrono::Duration::zero())
            .sum();
        if last - first - internal > chrono::Duration::hours(24) {
            issues.push(ReviewIssue {
                contact_id: None,
                message: "Operating time exceeds 24 hours after off-times.".into(),
                blocking: true,
            });
        }
    }
}
/// Bonus amounts and eligibility from the 2026 rules. Evidence is operator
/// supplied; the program never manufactures proof or claims automatic upload.
fn bonus_points(
    config: &ContestConfig,
    report: &SubmissionReport,
    issues: &mut Vec<ReviewIssue>,
) -> u64 {
    let (_, class) = fd_class(&config.category).unwrap();
    let mut seen = BTreeSet::new();
    let mut total = 0;
    for claim in &report.bonuses {
        let (unit, cap, classes, proof) = match claim.code.as_str() {
            "emergency" => (
                100,
                fd_class(&config.category).unwrap().0.min(20),
                "ABCEF",
                false,
            ),
            "media" => (100, 1, "ABCDEF", true),
            "public" => (100, 1, "ABF", false),
            "table" => (100, 1, "ABF", false),
            "sm-message" => (100, 1, "ABCDEF", true),
            "messages" => (10, 10, "ABCDEF", true),
            "alternate" => (100, 1, "ABEF", true),
            "bulletin" => (100, 1, "ABCDEF", true),
            "education" => (100, 1, "ADEF", true),
            "official" => (100, 1, "ABCDEF", true),
            "agency" => (100, 1, "ABCDEF", true),
            "web" => (50, 1, "ABCDEF", false),
            "youth" => (
                20,
                if class == 'B' {
                    config.operators.len() as u32
                } else {
                    5
                },
                "ABCDEF",
                true,
            ),
            "social" => (100, 1, "ABCDEF", true),
            "safety" => (100, 1, "A", true),
            "responsibility" => (50, 1, "BCDEF", true),
            _ => {
                issues.push(ReviewIssue {
                    contact_id: None,
                    message: format!("Bonus {} isn't supported.", claim.code),
                    blocking: true,
                });
                continue;
            }
        };
        let label = bonus_label(&claim.code);
        let problem = if !seen.insert(&claim.code) {
            Some(format!("{label} is listed more than once."))
        } else if !classes.contains(class) {
            Some(format!("{label} isn't available for this class."))
        } else if claim.quantity == 0 || claim.quantity > cap {
            Some(format!("Check the quantity for {label}: enter 1 to {cap}."))
        } else if proof && claim.evidence.trim().is_empty() {
            Some(format!("Add evidence for {label}."))
        } else if claim.code == "emergency" && config.power_source == PowerSource::Commercial {
            Some("Emergency power requires a source other than mains power.".into())
        } else if claim.code == "education"
            && ['D', 'E'].contains(&class)
            && report.participants < 3
        {
            Some("Education activity requires at least three participants for class D/E.".into())
        } else if claim.code == "social" && report.participants < 2 {
            Some("Social media requires at least two participants.".into())
        } else {
            None
        };
        if let Some(message) = problem {
            issues.push(ReviewIssue {
                contact_id: None,
                message,
                blocking: true,
            });
            continue;
        }
        total += unit as u64 * claim.quantity as u64;
    }
    total
}
pub fn location_suggestions(query: &str) -> Vec<(&'static str, &'static str)> {
    let text = norm(query);
    if text.is_empty()
        || county(&text).is_some()
        || regions().contains(&text.as_str())
        || locations(&text).iter().all(|v| county(v).is_some())
    {
        return Vec::new();
    }
    COUNTIES
        .iter()
        .copied()
        .filter(|(code, name)| code.starts_with(&text) || norm(name).contains(&text))
        .take(6)
        .collect()
}

fn us_cqp_location(config: &ContestConfig) -> bool {
    config.is_ca()
        || regions()
            .iter()
            .take(50)
            .any(|code| *code == config.location)
}

pub fn bonus_label(code: &str) -> &str {
    match code {
        "emergency" => "Emergency power (per transmitter)",
        "media" => "Media coverage",
        "public" => "Public location",
        "table" => "Information table",
        "sm-message" => "Message to SM / SEC",
        "messages" => "Messages handled (max 10)",
        "alternate" => "Alternate power (5 contacts)",
        "bulletin" => "W1AW bulletin",
        "education" => "Education activity",
        "official" => "Elected official visit",
        "agency" => "Served agency visit",
        "web" => "Online entry",
        "youth" => "Youth operators",
        "social" => "Social media",
        "safety" => "Safety officer (class A)",
        "responsibility" => "Site responsibilities",
        _ => code,
    }
}
