use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const FORMAT_VERSION: u32 = 2;
pub const RESOLVER_VERSION: u32 = 2;

macro_rules! id {
    ($($name:ident),+ $(,)?) => {$(
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(Uuid);
        impl $name {
            pub fn new() -> Self { Self(Uuid::new_v4()) }
            pub fn from_uuid(value: Uuid) -> Self { Self(value) }
            pub fn as_uuid(&self) -> &Uuid { &self.0 }
        }
        impl Default for $name { fn default() -> Self { Self::new() } }
        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { self.0.fmt(f) }
        }
    )+};
}
id!(
    SessionId,
    ContactId,
    RevisionId,
    StationId,
    ReplicaId,
    OperatorId,
    RequestId,
    WorkspaceId,
    AllocationId
);

/// Hz, never a display string or an offset into a band graphic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u64", into = "u64")]
pub struct FrequencyHz(u64);
impl FrequencyHz {
    pub fn new(hz: u64) -> std::result::Result<Self, String> {
        if hz == 0 || hz > i64::MAX as u64 {
            return Err("frequency must be positive and fit SQLite INTEGER".into());
        }
        Ok(Self(hz))
    }
    pub fn get(self) -> u64 {
        self.0
    }
    /// Decimal MHz, up to six fractional digits. No floating-point conversion.
    pub fn parse_mhz(text: &str) -> std::result::Result<Self, String> {
        let text = text.trim();
        let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
        if whole.is_empty()
            || !whole.bytes().all(|b| b.is_ascii_digit())
            || fraction.len() > 6
            || !fraction.bytes().all(|b| b.is_ascii_digit())
        {
            return Err("expected decimal MHz with at most six fractional digits".into());
        }
        let whole: u64 = whole.parse().map_err(|_| "frequency overflow")?;
        let scale = 10_u64.pow(6 - fraction.len() as u32);
        let fraction: u64 = if fraction.is_empty() {
            0
        } else {
            fraction.parse().map_err(|_| "invalid MHz")?
        };
        let hz = whole
            .checked_mul(1_000_000)
            .and_then(|n| n.checked_add(fraction * scale))
            .ok_or("frequency overflow")?;
        Self::new(hz)
    }
}
impl TryFrom<u64> for FrequencyHz {
    type Error = String;
    fn try_from(n: u64) -> std::result::Result<Self, String> {
        Self::new(n)
    }
}
impl From<FrequencyHz> for u64 {
    fn from(n: FrequencyHz) -> Self {
        n.0
    }
}

/// Logged band designation, independent of a UI's currently supported bands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Band(String);
impl Band {
    pub fn new(value: impl Into<String>) -> std::result::Result<Self, String> {
        let value = value.into();
        if value.trim().is_empty() {
            return Err("band is empty".into());
        }
        Ok(Self(value))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl TryFrom<String> for Band {
    type Error = String;
    fn try_from(value: String) -> std::result::Result<Self, String> {
        Self::new(value)
    }
}
impl From<Band> for String {
    fn from(value: Band) -> Self {
        value.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RadioMode {
    Usb,
    Lsb,
    Cw,
    Data,
    Other(String),
}

/// Original copied text is authoritative. Normalized lookup values are derived.
pub type Exchange = BTreeMap<String, String>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attribution {
    pub radio_operator: Option<OperatorId>,
    pub logger: Option<OperatorId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactSnapshot {
    pub occurred_at: DateTime<Utc>,
    pub callsign: String,
    pub sent: Exchange,
    pub received: Exchange,
    pub frequency: FrequencyHz,
    pub band: Band,
    pub radio_mode: RadioMode,
    pub attribution: Attribution,
    pub notes: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub uncertain: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub excluded: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionDefinition {
    pub id: SessionId,
    pub name: String,
    /// Exact source bytes, even if its originating format is not JSON.
    pub definition: Vec<u8>,
    pub station: BTreeMap<String, String>,
    pub format_version: u32,
    pub resolver_version: u32,
    pub engine_version: String,
}

/// Read/command metadata derived from a validated Create revision, not a source record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactIdentity {
    pub id: ContactId,
    pub session_id: SessionId,
    pub owner_station_id: StationId,
    pub initial_revision_id: RevisionId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum RevisionOperation {
    Create {
        session_id: SessionId,
        owner_station_id: StationId,
        snapshot: ContactSnapshot,
    },
    Set {
        snapshot: ContactSnapshot,
    },
    Delete,
}
impl RevisionOperation {
    pub fn snapshot(&self) -> Option<&ContactSnapshot> {
        match self {
            Self::Create { snapshot, .. } | Self::Set { snapshot } => Some(snapshot),
            Self::Delete => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactRevision {
    pub format_version: u32,
    pub id: RevisionId,
    pub contact_id: ContactId,
    pub author_station_id: StationId,
    pub author_operator_id: Option<OperatorId>,
    pub created_at: DateTime<Utc>,
    pub parents: Vec<RevisionId>,
    pub change: RevisionOperation,
}

impl ContactRevision {
    /// Derived metadata, authoritative only on a validated creation revision.
    pub fn creation_identity(&self) -> Option<ContactIdentity> {
        match self.change {
            RevisionOperation::Create {
                session_id,
                owner_station_id,
                ..
            } => Some(ContactIdentity {
                id: self.contact_id,
                session_id,
                owner_station_id,
                initial_revision_id: self.id,
            }),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectiveContact {
    pub identity: ContactIdentity,
    pub selected_revision: RevisionId,
    pub heads: Vec<RevisionId>,
    pub snapshot: Option<ContactSnapshot>,
    pub resolver_version: u32,
}
impl EffectiveContact {
    pub fn conflicted(&self) -> bool {
        self.heads.len() > 1
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    pub callsign: String,
    pub received: Exchange,
    /// Explicitly confirmed values, distinct from search text in `received`.
    pub accepted: Exchange,
    pub sent: Exchange,
    pub notes: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub uncertain: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub excluded: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<Box<ContactContext>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub metadata: BTreeMap<String, String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactContext {
    pub occurred_at: DateTime<Utc>,
    pub frequency: FrequencyHz,
    pub radio_mode: RadioMode,
    pub band: Band,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WorkspaceState {
    New {
        draft: Draft,
    },
    Correcting {
        contact_id: ContactId,
        base_revision: RevisionId,
        parked: Draft,
        edit: Draft,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workspace {
    pub format_version: u32,
    pub id: WorkspaceId,
    pub session_id: SessionId,
    pub generation: u64,
    pub state: WorkspaceState,
}

/// Compare-and-set update. None requires a previously absent workspace;
/// otherwise the resulting generation must be expected + 1.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceUpdate {
    pub expected_generation: Option<u64>,
    pub workspace: Workspace,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ContactChange {
    Create {
        identity: ContactIdentity,
        snapshot: ContactSnapshot,
    },
    Correct {
        contact_id: ContactId,
        base_revision: RevisionId,
        snapshot: ContactSnapshot,
    },
    Delete {
        contact_id: ContactId,
        base_revision: RevisionId,
    },
    Restore {
        contact_id: ContactId,
        deletion_revision: RevisionId,
        snapshot: ContactSnapshot,
    },
}

/// IDs/timestamp are assigned once by the caller and retained on retry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WriteRequest {
    pub request_id: RequestId,
    pub revision_id: RevisionId,
    pub created_at: DateTime<Utc>,
    pub author_operator_id: Option<OperatorId>,
    pub change: ContactChange,
    pub workspace: Option<WorkspaceUpdate>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WriteResult {
    pub request_id: RequestId,
    pub contact: EffectiveContact,
    pub workspace_generation: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalIdentity {
    pub station_id: StationId,
    pub replica_id: ReplicaId,
    pub incarnation: Uuid,
}

/// Version-1 canonical representation: recursively sorted object keys, compact
/// UTF-8 JSON; array order is significant. See docs/logging-core.md.
pub fn canonical_bytes<T: Serialize>(value: &T) -> std::result::Result<Vec<u8>, serde_json::Error> {
    fn sorted(value: serde_json::Value) -> serde_json::Value {
        match value {
            serde_json::Value::Object(map) => {
                let ordered: BTreeMap<_, _> =
                    map.into_iter().map(|(k, v)| (k, sorted(v))).collect();
                serde_json::Value::Object(ordered.into_iter().collect())
            }
            serde_json::Value::Array(values) => {
                serde_json::Value::Array(values.into_iter().map(sorted).collect())
            }
            other => other,
        }
    }
    serde_json::to_vec(&sorted(serde_json::to_value(value)?))
}

/// A consistent session read for desktop switching. Only histories needed for
/// deletion recovery or an unfinished correction are included.
#[derive(Clone, Debug)]
pub struct SessionData {
    pub definition: SessionDefinition,
    pub contacts: Vec<EffectiveContact>,
    pub workspaces: Vec<Workspace>,
    pub history: BTreeMap<ContactId, Vec<ContactRevision>>,
    pub report: Vec<u8>,
}
#[derive(Clone, Debug)]
pub struct SerialReservation {
    pub id: AllocationId,
    pub number: u64,
    pub workspace: Workspace,
}
