//! Versioned, storage-independent activity package boundary.
//!
//! A package can describe a contest or a noncompetitive activity. It receives
//! facts, never mutable contact objects or a storage/serial-allocation handle.
mod runtime;
pub use runtime::LuaEngine;

use crate::core::{ContactId, EffectiveContact, RadioMode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Deref,
    sync::{Arc, OnceLock},
};

pub const API_VERSION: u32 = 1;
/// Changing these semantics requires another runtime identifier, not a silent upgrade.
pub const RUNTIME_VERSION: &str = "lua5.4.8-src548.1.2-mlua0.11.4-sys0.8.3-activity1";
pub const SETUP_API_VERSION: u32 = 2;
const FRESH_SETUP_RUNTIME_VERSION: &str = "lua5.4.8-src548.1.2-mlua0.11.4-sys0.8.3-activity2";
pub const SETUP_RUNTIME_VERSION: &str = "lua5.4.8-src548.1.2-mlua0.11.4-sys0.8.3-activity2-reuse";
pub const MAX_PACKAGE_BYTES: usize = 512 * 1024;
pub const MAX_INPUT_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, thiserror::Error)]
pub enum EngineError {
    #[error("Activity package is incompatible: {0}")]
    Incompatible(String),
    #[error("Activity package failed validation: {0}")]
    Invalid(String),
    #[error("Activity evaluation is unavailable: {0}")]
    Evaluation(String),
}
pub type Result<T> = std::result::Result<T, EngineError>;

/// Retain this entire value in the immutable log definition. A hash alone cannot
/// reopen a log offline once the installed package changes or disappears.
#[derive(Clone, Debug)]
pub struct PackageSnapshot(Arc<VerifiedPackage>);

#[derive(Debug)]
struct VerifiedPackage {
    wire: PackageContents,
    setup: OnceLock<Result<SetupTables>>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackageContents {
    pub api_version: u32,
    pub runtime_version: String,
    pub id: String,
    pub source: String,
    pub data: Value,
    pub sha256: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SetupTables {
    default: Value,
    #[serde(default)]
    per_handler: BTreeMap<String, Value>,
}

impl Deref for PackageSnapshot {
    type Target = PackageContents;

    fn deref(&self) -> &Self::Target {
        &self.0.wire
    }
}

impl PartialEq for PackageSnapshot {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0.wire == other.0.wire
    }
}

impl Eq for PackageSnapshot {}

impl Serialize for PackageSnapshot {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        self.0.wire.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for PackageSnapshot {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let wire = PackageContents::deserialize(deserializer)?;
        wire.validate_identity().map_err(serde::de::Error::custom)?;
        if wire.digest().map_err(serde::de::Error::custom)? != wire.sha256 {
            return Err(serde::de::Error::custom("package content hash mismatch"));
        }
        Ok(Self::verified(wire))
    }
}

impl PackageSnapshot {
    pub fn new(id: impl Into<String>, source: impl Into<String>, data: Value) -> Result<Self> {
        Self::build(API_VERSION, RUNTIME_VERSION, id.into(), source.into(), data)
    }

    pub fn new_with_setup(
        id: impl Into<String>,
        source: impl Into<String>,
        data: Value,
    ) -> Result<Self> {
        Self::build(
            SETUP_API_VERSION,
            SETUP_RUNTIME_VERSION,
            id.into(),
            source.into(),
            data,
        )
    }

    pub fn with_source(&self, source: impl Into<String>) -> Result<Self> {
        Self::build(
            self.api_version,
            &self.runtime_version,
            self.id.clone(),
            source.into(),
            self.data.clone(),
        )
    }

    fn build(
        api_version: u32,
        runtime: &str,
        id: String,
        source: String,
        data: Value,
    ) -> Result<Self> {
        let mut wire = PackageContents {
            api_version,
            runtime_version: runtime.into(),
            id,
            source,
            data,
            sha256: String::new(),
        };
        wire.validate_identity()?;
        wire.sha256 = wire.digest()?;
        Ok(Self::verified(wire))
    }

    fn verified(wire: PackageContents) -> Self {
        Self(Arc::new(VerifiedPackage {
            wire,
            setup: OnceLock::new(),
        }))
    }
}

impl PackageContents {
    fn digest(&self) -> Result<String> {
        // Length framing and canonical JSON bind identity, code, dependency data
        // and runtime/API together, without ambiguous byte concatenations.
        let bytes = crate::core::canonical_bytes(&(
            self.api_version,
            &self.runtime_version,
            &self.id,
            &self.source,
            &self.data,
        ))
        .map_err(|e| EngineError::Invalid(e.to_string()))?;
        if bytes.len() > MAX_PACKAGE_BYTES {
            return Err(EngineError::Invalid("package exceeds 512 KiB".into()));
        }
        Ok(format!("{:x}", Sha256::digest(bytes)))
    }
    fn validate_identity(&self) -> Result<()> {
        if !matches!(
            (self.api_version, self.runtime_version.as_str()),
            (API_VERSION, RUNTIME_VERSION)
                | (SETUP_API_VERSION, SETUP_RUNTIME_VERSION)
                | (SETUP_API_VERSION, FRESH_SETUP_RUNTIME_VERSION)
        ) {
            return Err(EngineError::Incompatible("API or runtime version".into()));
        }
        if self.id.is_empty()
            || self.id.len() > 128
            || !self
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        {
            return Err(EngineError::Invalid("package ID".into()));
        }
        Ok(())
    }
}

/// The envelope is deliberately independent of ContestConfig/Contest variants.
/// Future POTA settings can use this contract without inventing contest scores.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActivityDefinition {
    pub package: PackageSnapshot,
    pub settings: Value,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldSpec {
    pub key: String,
    pub label: String,
    pub kind: FieldKind,
    pub required: bool,
    pub help: String,
    pub example: String,
    pub choices: Vec<Choice>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    Text,
    Integer,
    Choice,
    Boolean,
    Utc,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub value: String,
    pub label: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Description {
    pub title: String,
    pub setup_fields: Vec<FieldSpec>,
    pub sent_fields: Vec<FieldSpec>,
    pub received_fields: Vec<FieldSpec>,
    pub serial_required: bool,
    pub exports: Vec<ExportKind>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContactFacts {
    pub id: ContactId,
    pub occurred_at: i64,
    pub utc_date: String,
    pub occurred_at_nanos: u32,
    pub callsign: String,
    pub normalized_callsign: String,
    pub frequency_hz: u64,
    pub band: String,
    pub mode: String,
    pub mode_kind: String,
    pub normalized_mode: String,
    pub normalized_received: BTreeMap<String, String>,
    pub sent: BTreeMap<String, String>,
    pub received: BTreeMap<String, String>,
    pub notes: String,
    pub uncertain: bool,
    pub excluded: bool,
    pub conflicted: bool,
}
impl ContactFacts {
    pub fn from_effective(contact: &EffectiveContact) -> Option<Self> {
        let q = contact.snapshot.as_ref()?;
        Some(Self {
            id: contact.identity.id,
            occurred_at: q.occurred_at.timestamp(),
            utc_date: q.occurred_at.format("%Y-%m-%d").to_string(),
            occurred_at_nanos: q.occurred_at.timestamp_subsec_nanos(),
            callsign: q.callsign.clone(),
            normalized_callsign: normalized_text(&q.callsign),
            normalized_mode: normalized_text(match &q.radio_mode {
                RadioMode::Usb => "USB",
                RadioMode::Lsb => "LSB",
                RadioMode::Cw => "CW",
                RadioMode::Data => "Data",
                RadioMode::Other(v) => v,
            }),
            normalized_received: q
                .received
                .iter()
                .map(|(k, v)| (k.clone(), normalized_text(v)))
                .collect(),
            frequency_hz: q.frequency.get(),
            band: q.band.as_str().into(),
            mode_kind: match &q.radio_mode {
                RadioMode::Usb => "usb",
                RadioMode::Lsb => "lsb",
                RadioMode::Cw => "cw",
                RadioMode::Data => "data",
                RadioMode::Other(_) => "other",
            }
            .into(),
            mode: match &q.radio_mode {
                RadioMode::Usb => "USB",
                RadioMode::Lsb => "LSB",
                RadioMode::Cw => "CW",
                RadioMode::Data => "Data",
                RadioMode::Other(value) => value,
            }
            .into(),
            sent: q.sent.clone(),
            received: q.received.clone(),
            notes: q.notes.clone(),
            uncertain: q.uncertain,
            excluded: q.excluded,
            conflicted: contact.conflicted(),
        })
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Progress {
    pub key: String,
    pub label: String,
    pub current: u64,
    pub target: u64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvaluationInput {
    pub settings: Value,
    pub contacts: Vec<ContactFacts>,
    /// Activity-specific operator claims; not part of the contact history.
    pub report: Value,
}
impl EvaluationInput {
    pub fn from_effective(settings: Value, contacts: &[EffectiveContact], report: Value) -> Self {
        let mut facts: Vec<_> = contacts
            .iter()
            .filter_map(ContactFacts::from_effective)
            .collect();
        facts.sort_by_key(|q| (q.occurred_at, q.occurred_at_nanos, q.id));
        Self {
            settings,
            contacts: facts,
            report,
        }
    }
    pub(crate) fn ordered(&self) -> Result<Self> {
        let mut input = self.clone();
        input
            .contacts
            .sort_by_key(|q| (q.occurred_at, q.occurred_at_nanos, q.id));
        let mut seen = BTreeSet::new();
        if input.contacts.iter().any(|q| !seen.insert(q.id)) {
            return Err(EngineError::Invalid(
                "duplicate contact identity in evaluation input".into(),
            ));
        }
        Ok(input)
    }
}

/// Codes carry policy; copy is presentation. The three flags are deliberately
/// independent (e.g. uncertain copy needs review but can still earn points).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Issue {
    pub code: String,
    pub contact_id: Option<ContactId>,
    pub message: String,
    pub needs_review: bool,
    pub blocks_score: bool,
    pub blocks_export: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScoreTotals {
    pub credited_qsos: u64,
    pub points: u64,
    pub multiplier: u64,
    pub bonus: u64,
    pub total: u64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContactEvaluation {
    pub contact_id: ContactId,
    pub duplicate: bool,
    pub credits: u64,
    pub points: u64,
    pub duplicate_keys: Vec<Vec<String>>,
    pub multiplier_keys: Vec<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportKind {
    Adif,
    Cabrillo,
    Worksheet,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportPlan {
    pub kind: ExportKind,
    /// Structured mapping only. Rust validates/escapes fields and writes files.
    pub fields: BTreeMap<String, String>,
    pub rows: Vec<BTreeMap<String, String>>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Evaluation {
    #[serde(default)]
    pub progress: Vec<Progress>,
    pub score: Option<ScoreTotals>,
    pub contacts: Vec<ContactEvaluation>,
    pub issues: Vec<Issue>,
    pub exports: Vec<ExportPlan>,
}
impl Evaluation {
    pub(crate) fn validate(&self, input: &EvaluationInput) -> Result<()> {
        let known: BTreeSet<_> = input.contacts.iter().map(|q| q.id).collect();
        let mut seen = BTreeSet::new();
        if self.contacts.len() != known.len()
            || self
                .contacts
                .iter()
                .any(|q| !known.contains(&q.contact_id) || !seen.insert(q.contact_id))
            || self
                .issues
                .iter()
                .any(|i| i.contact_id.is_some_and(|id| !known.contains(&id)) || i.code.is_empty())
        {
            return Err(EngineError::Evaluation(
                "invalid contact identities or issue codes in output".into(),
            ));
        }
        if let Some(score) = &self.score {
            if score
                .points
                .checked_mul(score.multiplier)
                .and_then(|n| n.checked_add(score.bonus))
                != Some(score.total)
            {
                return Err(EngineError::Evaluation(
                    "score overflow or inconsistent total".into(),
                ));
            }
        }
        Ok(())
    }
}

pub trait ActivityEngine {
    fn describe(&self, package: &PackageSnapshot) -> Result<Description>;
    fn validate_settings(&self, definition: &ActivityDefinition) -> Result<Vec<Issue>>;
    fn inspect_contact(
        &self,
        definition: &ActivityDefinition,
        contact: &ContactFacts,
    ) -> Result<Vec<Issue>>;
    fn evaluate(&self, package: &PackageSnapshot, input: &EvaluationInput) -> Result<Evaluation>;
}

/// Text normalization is a fact alongside raw text, not a mutation of history.
pub fn normalized_text(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_uppercase()
}
