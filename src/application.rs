//! Desktop workflow state, independent of Slint. SQLite is the concrete backend.
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use chrono::{TimeZone, Utc};

use crate::{
    contest::{self, Contest, ContestConfig, Score, SubmissionReport},
    core::*,
};

mod entry;
mod scoring;
use entry::EntryProfile;
pub use entry::{exchange_entry_value, exchange_readback, exchange_suggestions, ExchangeReadback};
use scoring::ScoreRefresh;

pub(crate) const GENERAL_DEFINITION: &[u8] = b"logger.general-entry.v1";
const DEFINITION: &[u8] = b"logger.field-day-entry.v1";
const CHECKPOINT_DELAY: Duration = Duration::from_millis(300);

#[derive(Default)]
pub struct SessionOptions {
    pub session_id: Option<SessionId>,
    pub demo: bool,
    pub demo_contest: Option<Contest>,
    pub config: Option<ContestConfig>,
}

#[derive(Clone)]
pub struct DeletedContact {
    pub contact: EffectiveContact,
    pub snapshot: ContactSnapshot,
}

struct LoadedSession {
    definition: SessionDefinition,
    config: Option<ContestConfig>,
    recovered: Recovered,
    entry_profile: EntryProfile,
}

impl LoadedSession {
    fn prepare(data: SessionData) -> Result<Self> {
        let definition = &data.definition;
        let config = ContestConfig::from_session(&data.definition)?;
        Ok(Self {
            definition: data.definition.clone(),
            entry_profile: EntryProfile::load(
                config.as_ref(),
                definition.definition == GENERAL_DEFINITION,
            )?,
            config,
            recovered: recover(data)?,
        })
    }
}

struct NextEntry {
    draft: Draft,
    saving_status: String,
}

struct PreparedWrite {
    request: WriteRequest,
    checkpoint: Option<WorkspaceUpdate>,
    after: WorkspaceState,
    notice: String,
}

enum Task {
    SessionCreate {
        pending: Pending<SessionDefinition>,
    },
    SessionLoad {
        pending: Pending<SessionData>,
    },
    SessionActivate {
        pending: Pending<()>,
        loaded: Box<LoadedSession>,
    },
    Allocate {
        pending: Pending<SerialReservation>,
    },
    Abandon {
        pending: Pending<Workspace>,
    },
    Report {
        pending: Pending<Vec<u8>>,
    },
    Export {
        pending: Pending<PathBuf>,
    },
    Backup {
        pending: Pending<()>,
        path: PathBuf,
    },
    Checkpoint {
        pending: Pending<Workspace>,
        saved: Box<WorkspaceState>,
    },
    Write {
        pending: Pending<DesktopWriteCompletion>,
        prepared: Box<PreparedWrite>,
    },
}

enum SessionAction {
    Create(Box<SessionDefinition>, Vec<String>),
    Resume(SessionId),
}
enum SerialAction {
    Allocate(AllocationId, Box<WorkspaceUpdate>),
    Abandon(AllocationId, Box<WorkspaceUpdate>),
}
struct ReportRequest {
    id: RevisionId,
    report: SubmissionReport,
    export: Option<bool>,
}

pub struct DesktopSession {
    core: LoggingCore,
    _database_lock: File,
    database_path: PathBuf,
    backup_path: Option<PathBuf>,
    pub definition: SessionDefinition,
    pub available_sessions: Vec<SessionDefinition>,
    pub park_catalog: crate::parks::CatalogStore,
    pub config: Option<ContestConfig>,
    entry_profile: EntryProfile,
    pub score: Score,
    scoring: ScoreRefresh,
    pub report: SubmissionReport,
    pub workflow_version: u64,
    queued_session: Option<SessionAction>,
    serial_action: Option<SerialAction>,
    queued_report: Option<ReportRequest>,
    queued_export: Option<bool>,
    pub station_id: StationId,
    pub contacts: Vec<EffectiveContact>,
    pub log_version: u64,
    pub entry_commit_version: u64,
    pub deleted: Vec<DeletedContact>,
    pub workspace: Workspace,
    correction_snapshot: Option<ContactSnapshot>,
    next_entry: Option<NextEntry>,
    persisted: Option<WorkspaceState>,
    generation: Option<u64>,
    task: Option<Task>,
    queued: Option<PreparedWrite>,
    paused: bool,
    last_change: Instant,
    pub notice: String,
    pub notice_kind: NoticeKind,
    pub error: Option<String>,
    pub closing: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NoticeKind {
    #[default]
    Info,
    Entry,
    Confirmation,
}

impl DesktopSession {
    /// Startup only, before showing windows. Normal requests are polled by tick.
    pub fn open(path: &Path, options: SessionOptions) -> Result<Self> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let database_lock = lock_desktop_database(path)?;
        let core = LoggingCore::open(path)?;
        let station_id = core.identity()?.wait()?.station_id;
        let mut sessions = core.sessions()?.wait()?;
        let chosen = options.session_id.or(core.active_session()?.wait()?);
        let initial_config = options.config.or_else(|| {
            if options.demo_contest == Some(Contest::Cqp) && sessions.is_empty() {
                Some(ContestConfig::cqp("W6DEMO", "SCLA"))
            } else {
                None
            }
        });
        let (definition, fresh) = if let Some(mut config) = initial_config {
            if config.contest == Contest::Pota {
                let snapshot = crate::parks::CatalogStore::beside(path)
                    .snapshot(&config.location, &config.station_region)
                    .map_err(|e| CoreError::Invalid(e.to_string()))?;
                if !snapshot.selected_location.is_empty() {
                    config.station_region =
                        crate::parks::subdivision(&snapshot.selected_location).into();
                }
                config.park_snapshot = Some(snapshot);
            }
            let definition = config.session()?;
            let names = config
                .operators
                .iter()
                .chain(std::iter::once(&config.logger))
                .cloned()
                .collect();
            let definition = core.create_desktop_session(definition, names)?.wait()?;
            sessions.push(definition.clone());
            (definition, true)
        } else if let Some(id) = chosen {
            (
                sessions
                    .iter()
                    .find(|s| s.id == id)
                    .cloned()
                    .ok_or(CoreError::NotFound("selected session"))?,
                false,
            )
        } else if sessions.len() == 1 {
            (sessions[0].clone(), false)
        } else if sessions.is_empty() {
            let station = if options.demo {
                BTreeMap::from([
                    ("callsign".into(), "W6DEMO".into()),
                    ("class".into(), "1D".into()),
                    ("section".into(), "SCV".into()),
                ])
            } else {
                BTreeMap::new()
            };
            let definition = core
                .create_session(SessionDefinition {
                    id: SessionId::new(),
                    name: if options.demo {
                        "Field Day · demo"
                    } else {
                        "Untitled log"
                    }
                    .into(),
                    definition: DEFINITION.to_vec(),
                    station,
                    format_version: FORMAT_VERSION,
                    resolver_version: RESOLVER_VERSION,
                    engine_version: "entry-prototype-v1".into(),
                })?
                .wait()?;
            sessions.push(definition.clone());
            (definition, true)
        } else {
            return Err(CoreError::Invalid(format!(
                "choose a session with --session ID: {}",
                sessions
                    .iter()
                    .map(|s| format!("{} ({})", s.id, s.name))
                    .collect::<Vec<_>>()
                    .join(", ")
            )));
        };
        let config = ContestConfig::from_session(&definition)?;
        if fresh && options.demo && config.is_none() {
            seed_demo(&core, &definition, station_id)?;
        }
        if fresh && options.demo_contest == Some(Contest::Cqp) {
            seed_cqp_demo(&core, &definition, station_id)?;
        }
        let entry_profile =
            EntryProfile::load(config.as_ref(), definition.definition == GENERAL_DEFINITION)?;
        let recovered = recover(core.session_data(definition.id)?.wait()?)?;
        core.set_active_session(definition.id)?.wait()?;
        let Recovered {
            contacts,
            deleted,
            workspace,
            generation,
            persisted,
            correction_snapshot,
            report,
        } = recovered;
        let score = config
            .as_ref()
            .map(|c| contest::score(c, &contacts, &report))
            .unwrap_or_default();
        let notice = if generation.is_some() && !is_empty(&workspace.state) {
            "Unfinished contact restored."
        } else {
            ""
        }
        .into();
        Ok(Self {
            core,
            _database_lock: database_lock,
            database_path: path.to_path_buf(),
            backup_path: None,
            definition,
            available_sessions: sessions,
            park_catalog: crate::parks::CatalogStore::beside(path),
            config,
            entry_profile,
            score,
            scoring: ScoreRefresh::default(),
            report,
            workflow_version: 0,
            queued_session: None,
            serial_action: None,
            queued_report: None,
            queued_export: None,
            station_id,
            contacts,
            log_version: 0,
            entry_commit_version: 0,
            deleted,
            workspace,
            correction_snapshot,
            next_entry: None,
            persisted,
            generation,
            task: None,
            queued: None,
            paused: false,
            last_change: Instant::now(),
            notice,
            notice_kind: NoticeKind::Info,
            error: None,
            closing: false,
        })
    }
    pub fn is_pota(&self) -> bool {
        self.config
            .as_ref()
            .is_some_and(|c| c.contest == Contest::Pota)
    }
    pub fn is_cqp(&self) -> bool {
        self.config
            .as_ref()
            .is_some_and(|c| c.contest == Contest::Cqp)
    }
    fn needs_serial(&self) -> bool {
        self.is_cqp()
            && matches!(&self.workspace.state,WorkspaceState::New{draft} if !draft.sent.contains_key("_serial_allocation"))
            && !self.closing
    }
    pub fn is_general(&self) -> bool {
        self.definition.definition == GENERAL_DEFINITION
    }

    pub fn request_general_log(
        &mut self,
        name: &str,
        callsign: &str,
        location: &str,
    ) -> Result<()> {
        let name = name.trim();
        let callsign = normalized(callsign);
        if name.is_empty() {
            return Err(CoreError::Invalid("Enter a log name.".into()));
        }
        if !contest::valid_call(&callsign) {
            return Err(CoreError::Invalid("Enter a valid station callsign.".into()));
        }
        let mut station = BTreeMap::from([("callsign".into(), callsign.clone())]);
        if !location.trim().is_empty() {
            station.insert("location".into(), location.trim().into());
        }
        self.queue_new_log(
            SessionDefinition {
                id: SessionId::new(),
                name: name.into(),
                definition: GENERAL_DEFINITION.to_vec(),
                station,
                format_version: FORMAT_VERSION,
                resolver_version: RESOLVER_VERSION,
                engine_version: "general-entry-v1".into(),
            },
            vec![callsign],
        )
    }

    pub fn request_new_session(&mut self, config: ContestConfig) -> Result<()> {
        self.request_named_activity(config, "")
    }

    pub fn request_named_activity(&mut self, mut config: ContestConfig, name: &str) -> Result<()> {
        if self.locked() {
            return Err(CoreError::Invalid(
                "Wait for the current operation to finish.".into(),
            ));
        }
        if config.contest == Contest::Pota {
            // Admission uses the current cache. Replay uses only the saved snapshot.
            let snapshot = self
                .park_catalog
                .snapshot(&config.location, &config.station_region)
                .map_err(|e| CoreError::Invalid(e.to_string()))?;
            if !snapshot.selected_location.is_empty() {
                config.station_region =
                    crate::parks::subdivision(&snapshot.selected_location).into();
            }
            config.park_snapshot = Some(snapshot);
        }
        let names = config
            .operators
            .iter()
            .chain(std::iter::once(&config.logger))
            .cloned()
            .collect();
        let mut definition = config.session()?;
        if !name.trim().is_empty() {
            definition.name = name.trim().into();
        }
        self.queue_new_log(definition, names)
    }

    fn queue_new_log(&mut self, definition: SessionDefinition, names: Vec<String>) -> Result<()> {
        if self.locked() {
            return Err(CoreError::Invalid(
                "Wait for the current operation to finish.".into(),
            ));
        }
        self.queued_session = Some(SessionAction::Create(Box::new(definition), names));
        self.retry();
        Ok(())
    }
    pub fn request_switch(&mut self, id: SessionId) -> Result<()> {
        if self.locked() {
            return Err(CoreError::Invalid(
                "Wait for the current operation to finish.".into(),
            ));
        }
        let definition = self
            .available_sessions
            .iter()
            .find(|s| s.id == id)
            .ok_or(CoreError::NotFound("session"))?;
        ContestConfig::from_session(definition)?;
        self.queued_session = Some(SessionAction::Resume(id));
        self.retry();
        Ok(())
    }
    pub fn report_pending(&self) -> bool {
        self.queued_report.is_some()
    }
    pub fn request_report(&mut self, report: SubmissionReport, export: Option<bool>) -> Result<()> {
        if self.locked() {
            return Err(CoreError::Invalid(
                "Wait for the current operation to finish.".into(),
            ));
        }
        if self.config.is_none() {
            return Err(CoreError::Invalid(
                "Set up a contest log before exporting.".into(),
            ));
        }
        self.queued_report = Some(ReportRequest {
            id: RevisionId::new(),
            report,
            export,
        });
        self.retry();
        Ok(())
    }
    pub fn review_text(&self) -> String {
        let mut lines = Vec::new();
        let mut issues: Vec<_> = self.score.issues.iter().collect();
        issues.sort_by_key(|issue| !issue.blocking);
        let contacts: std::collections::HashMap<_, _> =
            if issues.iter().any(|issue| issue.contact_id.is_some()) {
                self.contacts
                    .iter()
                    .filter_map(|contact| {
                        contact
                            .snapshot
                            .as_ref()
                            .map(|snapshot| (contact.identity.id, snapshot))
                    })
                    .collect()
            } else {
                Default::default()
            };
        for issue in issues {
            let label = issue
                .contact_id
                .and_then(|id| contacts.get(&id))
                .map(|q| {
                    format!(
                        "{} {} {}",
                        q.callsign,
                        q.band.as_str(),
                        q.occurred_at.format("%m-%d %H:%M")
                    )
                })
                .unwrap_or_else(|| "Log".into());
            lines.push(format!(
                "{} {label}: {}",
                if issue.blocking { "Check" } else { "Note ·" },
                issue.message
            ));
        }
        if lines.is_empty() {
            if self.is_pota() {
                "No contact issues found. Check the park, operator and location before exporting."
                    .into()
            } else {
                "No contact issues found. Check log details and bonus evidence before exporting."
                    .into()
            }
        } else {
            lines.join("\n")
        }
    }
    fn person(&self, name: &str) -> Option<OperatorId> {
        self.definition
            .station
            .get(&format!("operator:{name}"))
            .and_then(|s| s.parse::<uuid::Uuid>().ok())
            .map(OperatorId::from_uuid)
    }
    fn apply_session(&mut self, session: LoadedSession) {
        let LoadedSession {
            definition,
            config,
            recovered: loaded,
            entry_profile,
        } = session;
        if !self
            .available_sessions
            .iter()
            .any(|s| s.id == definition.id)
        {
            self.available_sessions.push(definition.clone());
        }
        self.definition = definition;
        self.config = config;
        self.entry_profile = entry_profile;
        self.contacts = loaded.contacts;
        self.deleted = loaded.deleted;
        self.workspace = loaded.workspace;
        self.generation = loaded.generation;
        self.persisted = loaded.persisted;
        self.correction_snapshot = loaded.correction_snapshot;
        self.report = loaded.report;
        self.reset_score();
        self.queued_session = None;
        self.serial_action = None;
        self.log_version += 1;
        self.entry_commit_version += 1;
        self.workflow_version += 1;
        self.notice_kind = NoticeKind::Confirmation;
        self.notice = "Log opened.".into();
        self.error = None;
    }
    pub fn entry(&self) -> &Draft {
        if let Some(next) = &self.next_entry {
            return &next.draft;
        }
        self.workspace_entry()
    }
    fn workspace_entry(&self) -> &Draft {
        match &self.workspace.state {
            WorkspaceState::New { draft } => draft,
            WorkspaceState::Correcting { edit, .. } => edit,
        }
    }
    pub fn locked(&self) -> bool {
        self.queued.is_some()
            || self.queued_session.is_some()
            || self.serial_action.is_some()
            || self.queued_report.is_some()
            || self.queued_export.is_some()
            || self.needs_serial()
            || matches!(self.task, Some(Task::Write { .. } | Task::Export { .. }))
            || self.closing
    }
    pub fn draft_enabled(&self) -> bool {
        !self.closing
            && (!self.locked()
                || self.next_entry.is_some()
                || (self.needs_serial()
                    && self.queued_session.is_none()
                    && self.queued.is_none()
                    && self.queued_report.is_none()
                    && self.queued_export.is_none()
                    && matches!(self.serial_action, None | Some(SerialAction::Allocate(..)))))
    }
    pub fn backup_pending(&self) -> bool {
        self.backup_path.is_some() || matches!(self.task, Some(Task::Backup { .. }))
    }
    pub fn request_backup(&mut self) {
        if self.locked() || self.backup_pending() {
            return;
        }
        let mut filename = self
            .database_path
            .file_name()
            .unwrap_or_default()
            .to_os_string();
        filename.push(format!(
            ".backup-{}-{}.sqlite",
            Utc::now().format("%Y%m%dT%H%M%SZ"),
            uuid::Uuid::new_v4()
        ));
        self.backup_path = Some(self.database_path.with_file_name(filename));
        self.retry();
    }
    pub fn retry_available(&self) -> bool {
        self.paused
    }
    pub fn editing(&self) -> Option<ContactId> {
        if self.next_entry.is_some() {
            return None;
        }
        match self.workspace.state {
            WorkspaceState::Correcting { contact_id, .. } => Some(contact_id),
            _ => None,
        }
    }
    pub fn original(&self) -> Option<&ContactSnapshot> {
        self.next_entry
            .is_none()
            .then_some(self.correction_snapshot.as_ref())
            .flatten()
    }
    pub fn set_entry(&mut self, draft: Draft) {
        if !self.draft_enabled() || self.entry() == &draft {
            return;
        }
        if let Some(next) = &mut self.next_entry {
            next.draft = draft;
        } else {
            match &mut self.workspace.state {
                WorkspaceState::New { draft: value } => *value = draft,
                WorkspaceState::Correcting { edit, .. } => *edit = draft,
            }
        }
        self.changed();
    }
    fn changed(&mut self) {
        self.last_change = Instant::now();
        self.notice.clear();
        self.notice_kind = NoticeKind::Info;
    }
    pub fn begin_correction(&mut self, id: ContactId) {
        if self.locked() {
            return;
        }
        let Some(contact) = self.contacts.iter().find(|q| q.identity.id == id) else {
            return;
        };
        if contact.conflicted() {
            self.error =
                Some("Resolve this contact's conflicting revisions before editing.".into());
            return;
        }
        let snapshot = contact.snapshot.as_ref().unwrap().clone();
        let parked = match &self.workspace.state {
            WorkspaceState::New { draft } => draft.clone(),
            WorkspaceState::Correcting { parked, .. } => parked.clone(),
        };
        self.workspace.state = WorkspaceState::Correcting {
            contact_id: id,
            base_revision: contact.selected_revision,
            parked,
            edit: draft_from_snapshot(&snapshot),
        };
        self.correction_snapshot = Some(snapshot);
        self.changed();
    }
    pub fn clear(&mut self) {
        if self.locked() {
            return;
        }
        if self.is_cqp() && self.editing().is_none() {
            if let Some(id) = self
                .entry()
                .sent
                .get("_serial_allocation")
                .and_then(|s| s.parse::<uuid::Uuid>().ok())
                .map(AllocationId::from_uuid)
            {
                self.serial_action = Some(SerialAction::Abandon(
                    id,
                    Box::new(self.update(self.after_edit())),
                ));
                self.retry();
                return;
            }
        }
        self.workspace.state = self.after_edit();
        self.correction_snapshot = None;
        self.changed();
    }
    fn after_edit(&self) -> WorkspaceState {
        let draft = match &self.workspace.state {
            WorkspaceState::Correcting { parked, .. } => parked.clone(),
            _ => {
                let mut draft = Draft::default();
                for key in ["operator", "logger"] {
                    if let Some(value) = self.entry().sent.get(key) {
                        draft.sent.insert(key.into(), value.clone());
                    }
                }
                draft
            }
        };
        WorkspaceState::New { draft }
    }
    pub fn submit(&mut self, frequency: FrequencyHz, mode: RadioMode) {
        if self.locked() {
            return;
        }
        let draft = self.entry().clone();
        if let Some(field) = self.received_fields().iter().find(|field| {
            !exchange_suggestions(
                &field.key,
                draft.received.get(&field.key).map_or("", String::as_str),
            )
            .is_empty()
        }) {
            self.notice = format!(
                "Choose a {} from the suggestions.",
                field.label.to_lowercase()
            );
            self.notice_kind = NoticeKind::Entry;
            return;
        }
        let call = normalized(&draft.callsign);
        let field = normalized(draft.received.get("class").map_or("", String::as_str));
        let location = draft.received.get("section").map_or("", String::as_str);
        if (self.config.is_none()
            && !self.is_general()
            && (call.len() < 3
                || !call.chars().any(|c| c.is_ascii_digit())
                || !call.chars().all(|c| c.is_ascii_alphanumeric() || c == '/')
                || field.split_whitespace().count() != 1
                || normalized(location).split_whitespace().count() != 1))
            || (self.is_general() && !contest::valid_call(&call))
            || call.is_empty()
        {
            self.notice_kind = NoticeKind::Entry;
            self.notice = if self.is_general() {
                "Enter a valid callsign."
            } else if self.is_cqp() {
                "Enter a callsign, serial and location."
            } else {
                "Enter a callsign, class and section."
            }
            .into();
            return;
        }
        let mut snapshot = self
            .correction_snapshot
            .clone()
            .unwrap_or_else(|| ContactSnapshot {
                occurred_at: Utc::now(),
                callsign: String::new(),
                sent: self.sent_exchange(),
                received: Exchange::new(),
                frequency,
                band: Band::new(if self.config.is_some() || self.is_general() {
                    contest::band_for(frequency).unwrap_or("unknown")
                } else {
                    "20m"
                })
                .unwrap(),
                radio_mode: mode,
                attribution: Attribution {
                    radio_operator: None,
                    logger: None,
                },
                notes: draft.notes.clone(),
                uncertain: draft.uncertain,
                excluded: draft.excluded,
            });
        snapshot.callsign = call.clone();
        snapshot.notes = draft.notes.clone();
        snapshot.uncertain = draft.uncertain;
        snapshot.excluded = draft.excluded;
        if self.editing().is_some() {
            if let Some(context) = &draft.context {
                snapshot.occurred_at = context.occurred_at;
                snapshot.frequency = context.frequency;
                snapshot.band = context.band.clone();
                snapshot.radio_mode = context.radio_mode.clone();
            }
        }
        if let Some(config) = &self.config {
            let operator = draft
                .sent
                .get("operator")
                .cloned()
                .unwrap_or_else(|| config.operators[0].clone());
            let logger = draft
                .sent
                .get("logger")
                .cloned()
                .unwrap_or_else(|| config.logger.clone());
            snapshot.attribution = Attribution {
                radio_operator: self.person(&operator),
                logger: self.person(&logger),
            };
            snapshot.sent.insert("operator".into(), operator);
            snapshot.sent.insert("logger".into(), logger);
        }
        if self.is_general() {
            let callsign = &self.definition.station["callsign"];
            let operator = self.person(callsign);
            snapshot.attribution = Attribution {
                radio_operator: operator,
                logger: operator,
            };
        }
        if self.is_pota() || self.is_general() {
            if let Some(value) = draft.sent.get("rst_sent") {
                snapshot.sent.insert("rst_sent".into(), value.clone());
            } else {
                snapshot.sent.remove("rst_sent");
            }
        }
        for field in self
            .received_fields()
            .iter()
            .filter(|field| !field.required)
        {
            if !draft.received.contains_key(&field.key) {
                snapshot.received.remove(&field.key);
            }
        }
        // Preserve copied exchange text; normalization is presentation/lookup only.
        for (key, value) in &draft.received {
            let unchanged = ["class", "section"].contains(&key.as_str())
                && snapshot
                    .received
                    .get(key)
                    .is_some_and(|old| normalized(old) == normalized(value));
            if !unchanged {
                snapshot.received.insert(key.clone(), value.clone());
            }
        }
        let revision_id = RevisionId::new();
        let (change, verb) = match self.workspace.state {
            WorkspaceState::Correcting {
                contact_id,
                base_revision,
                ..
            } => (
                ContactChange::Correct {
                    contact_id,
                    base_revision,
                    snapshot,
                },
                "Saved changes to",
            ),
            _ => (
                ContactChange::Create {
                    identity: ContactIdentity {
                        id: ContactId::new(),
                        session_id: self.definition.id,
                        owner_station_id: self.station_id,
                        initial_revision_id: revision_id,
                    },
                    snapshot,
                },
                "Logged",
            ),
        };
        self.queue(
            change,
            revision_id,
            self.after_edit(),
            format!("{verb} {call}."),
        );
        let WorkspaceState::New { draft } =
            self.queued.as_ref().expect("submitted write").after.clone()
        else {
            unreachable!("submissions return to a new contact");
        };
        self.next_entry = Some(NextEntry {
            draft,
            saving_status: format!("Saving {call}…"),
        });
        self.entry_commit_version += 1;
    }
    pub fn delete(&mut self) {
        if self.locked() {
            return;
        }
        if let WorkspaceState::Correcting {
            contact_id,
            base_revision,
            ..
        } = self.workspace.state
        {
            let call = normalized(&self.correction_snapshot.as_ref().unwrap().callsign);
            self.queue(
                ContactChange::Delete {
                    contact_id,
                    base_revision,
                },
                RevisionId::new(),
                self.after_edit(),
                format!("Deleted {call}."),
            );
        }
    }
    pub fn undo_delete(&mut self) {
        if self.locked() {
            return;
        }
        let Some(deleted) = self.deleted.last() else {
            return;
        };
        let change = ContactChange::Restore {
            contact_id: deleted.contact.identity.id,
            deletion_revision: deleted.contact.selected_revision,
            snapshot: deleted.snapshot.clone(),
        };
        self.queue(
            change,
            RevisionId::new(),
            self.workspace.state.clone(),
            format!("Restored {}.", normalized(&deleted.snapshot.callsign)),
        );
    }
    fn queue(
        &mut self,
        change: ContactChange,
        revision_id: RevisionId,
        after: WorkspaceState,
        notice: String,
    ) {
        self.queued = Some(PreparedWrite {
            checkpoint: None,
            request: WriteRequest {
                request_id: RequestId::new(),
                revision_id,
                created_at: Utc::now(),
                author_operator_id: self.person(
                    self.entry()
                        .sent
                        .get("logger")
                        .map(String::as_str)
                        .or_else(|| self.config.as_ref().map(|c| c.logger.as_str()))
                        .unwrap_or(""),
                ),
                change,
                workspace: None,
            },
            after,
            notice,
        });
        self.error = None;
        self.paused = false;
    }
    pub fn sent_exchange(&self) -> Exchange {
        if let Some(original) = self.original() {
            return original.sent.clone();
        }
        let mut sent = self.entry().sent.clone();
        if let Some(config) = &self.config {
            if config.contest == Contest::Pota {
                sent.insert("park".into(), config.location.clone());
                sent.insert("station_region".into(), config.station_region.clone());
            } else if config.contest == Contest::Cqp {
                sent.insert("location".into(), config.location.clone());
            } else {
                sent.insert("class".into(), config.category.clone());
                sent.insert("section".into(), config.location.clone());
            }
            sent.entry("operator".into())
                .or_insert_with(|| config.operators[0].clone());
            sent.entry("logger".into())
                .or_insert_with(|| config.logger.clone());
        } else {
            for field in ["class", "section"] {
                if let Some(value) = self.definition.station.get(field) {
                    sent.insert(field.into(), value.clone());
                }
            }
        }
        sent
    }
    pub fn set_storage_completion_notifier(&mut self, notify: impl Fn() + Send + Sync + 'static) {
        self.core.set_completion_notifier(notify);
    }

    pub fn retry(&mut self) {
        self.paused = false;
        self.error = None;
    }
    pub fn request_close(&mut self) {
        self.closing = true;
        self.retry();
    }
    pub fn settled(&self) -> bool {
        self.task.is_none()
            && self.queued_session.is_none()
            && self.serial_action.is_none()
            && self.queued_report.is_none()
            && self.queued_export.is_none()
            && self.backup_path.is_none()
            && self.queued.is_none()
            && !self.score_pending()
            && self.persisted.as_ref() == Some(&self.workspace.state)
    }
    pub fn storage_status(&self) -> Option<&str> {
        if let Some(error) = &self.error {
            Some(error)
        } else if self.queued_session.is_some() {
            Some("Opening log…")
        } else if self.serial_action.is_some() || self.needs_serial() {
            Some("Preparing next serial…")
        } else if self.queued_report.is_some() {
            Some("Saving review…")
        } else if self.queued_export.is_some() || matches!(self.task, Some(Task::Export { .. })) {
            Some("Exporting…")
        } else if self.queued.is_some() || matches!(self.task, Some(Task::Write { .. })) {
            Some(
                self.next_entry
                    .as_ref()
                    .map_or("Saving…", |next| next.saving_status.as_str()),
            )
        } else if self.backup_pending() {
            Some("Backing up…")
        } else {
            None
        }
    }
    fn update(&self, state: WorkspaceState) -> WorkspaceUpdate {
        WorkspaceUpdate {
            expected_generation: self.generation,
            workspace: Workspace {
                generation: self.generation.map_or(0, |g| g + 1),
                state,
                ..self.workspace.clone()
            },
        }
    }
    /// Nonblocking; called periodically by the desktop adapter.
    pub fn tick(&mut self) {
        self.advance_score();
        if let Some(task) = self.task.take() {
            match task {
                Task::SessionCreate { pending } => match pending.try_result() {
                    None => self.task = Some(Task::SessionCreate { pending }),
                    Some(Ok(definition)) => {
                        self.queued_session = Some(SessionAction::Resume(definition.id));
                        if !self
                            .available_sessions
                            .iter()
                            .any(|s| s.id == definition.id)
                        {
                            self.available_sessions.push(definition);
                        }
                    }
                    Some(Err(error)) => self.failed(error),
                },
                Task::SessionLoad { pending } => match pending.try_result() {
                    None => self.task = Some(Task::SessionLoad { pending }),
                    Some(Ok(data)) => match LoadedSession::prepare(data) {
                        Ok(loaded) => match self.core.set_active_session(loaded.definition.id) {
                            Ok(pending) => {
                                self.task = Some(Task::SessionActivate {
                                    pending,
                                    loaded: Box::new(loaded),
                                });
                            }
                            Err(error) => self.session_load_failed(error),
                        },
                        Err(error) => self.session_load_failed(error),
                    },
                    Some(Err(error)) => self.session_load_failed(error),
                },
                Task::SessionActivate { pending, loaded } => match pending.try_result() {
                    None => self.task = Some(Task::SessionActivate { pending, loaded }),
                    Some(Ok(())) => self.apply_session(*loaded),
                    Some(Err(error)) => self.session_load_failed(error),
                },
                Task::Allocate { pending } => match pending.try_result() {
                    None => self.task = Some(Task::Allocate { pending }),
                    Some(Ok(reservation)) => {
                        self.accept_serial_reservation(reservation.workspace);
                        self.serial_action = None;
                    }
                    Some(Err(error)) => self.failed(error),
                },
                Task::Abandon { pending } => match pending.try_result() {
                    None => self.task = Some(Task::Abandon { pending }),
                    Some(Ok(workspace)) => {
                        self.accept_workspace(workspace);
                        self.serial_action = None;
                        self.notice_kind = NoticeKind::Confirmation;
                        self.notice = "Entry cleared. Serial skipped.".into();
                    }
                    Some(Err(error)) => self.failed(error),
                },
                Task::Report { pending } => match pending.try_result() {
                    None => self.task = Some(Task::Report { pending }),
                    Some(Ok(_)) => {
                        let request = self.queued_report.take().unwrap();
                        self.report = request.report;
                        self.queued_export = request.export;
                        self.invalidate_score();
                        self.notice_kind = NoticeKind::Confirmation;
                        self.notice = "Review saved.".into();
                    }
                    Some(Err(error)) => self.failed(error),
                },
                Task::Export { pending } => match pending.try_result() {
                    None => self.task = Some(Task::Export { pending }),
                    Some(Ok(path)) => {
                        self.notice_kind = NoticeKind::Confirmation;
                        self.notice = format!("Exported to {}", path.display());
                        self.queued_export = None;
                    }
                    Some(Err(error)) => {
                        self.queued_export = None;
                        self.error = Some(format!("Couldn't export the log.\nDetails: {error}"));
                        self.closing = false;
                    }
                },
                Task::Backup { pending, path } => match pending.try_result() {
                    None => self.task = Some(Task::Backup { pending, path }),
                    Some(Ok(())) => {
                        self.notice_kind = NoticeKind::Confirmation;
                        self.notice = format!("Backup saved to {}", path.display());
                        self.error = None;
                    }
                    Some(Err(error)) => {
                        self.error = Some(format!(
                            "Couldn't back up the log. Choose Back up to retry.\nDetails: {error}"
                        ));
                        self.closing = false;
                    }
                },
                Task::Checkpoint { pending, saved } => match pending.try_result() {
                    None => self.task = Some(Task::Checkpoint { pending, saved }),
                    Some(Ok(workspace)) => {
                        self.generation = Some(workspace.generation);
                        self.workspace.generation = workspace.generation;
                        self.persisted = Some(*saved);
                        self.error = None;
                    }
                    Some(Err(error)) => self.failed(error),
                },
                Task::Write {
                    pending,
                    mut prepared,
                } => match pending.try_result() {
                    None => self.task = Some(Task::Write { pending, prepared }),
                    Some(Ok(completion)) => {
                        if let Some(checkpoint) = completion.checkpoint {
                            self.accept_workspace(checkpoint);
                            prepared.checkpoint = None;
                        }
                        match completion.result {
                            Ok(result) => self.applied(result, *prepared),
                            Err(error) => {
                                self.queued = Some(*prepared);
                                self.failed(error);
                            }
                        }
                    }
                    Some(Err(error)) => {
                        self.queued = Some(*prepared);
                        self.failed(error);
                    }
                },
            }
        }
        if self.task.is_some() || self.paused {
            return;
        }
        if self.dispatch_serial() {
            return;
        }
        let dirty = self.persisted.as_ref() != Some(&self.workspace.state);
        if let Some(mut prepared) = self.queued.take() {
            // Retain the prepared request on retry. If a prior attempt
            // checkpointed successfully, it has already cleared this checkpoint.
            if prepared.request.workspace.is_none() {
                let mut after = self.update(prepared.after.clone());
                if dirty {
                    let checkpoint = self.update(self.workspace.state.clone());
                    after.expected_generation = Some(checkpoint.workspace.generation);
                    after.workspace.generation = checkpoint.workspace.generation + 1;
                    prepared.checkpoint = Some(checkpoint);
                }
                prepared.request.workspace = Some(after);
            }
            match self
                .core
                .write_desktop(prepared.request.clone(), prepared.checkpoint.clone())
            {
                Ok(pending) => {
                    self.task = Some(Task::Write {
                        pending,
                        prepared: Box::new(prepared),
                    })
                }
                Err(error) => {
                    self.queued = Some(prepared);
                    self.failed(error);
                }
            }
        } else if dirty
            && (self.backup_path.is_some()
                || self.queued_session.is_some()
                || self.queued_report.is_some()
                || self.queued_export.is_some()
                || self.closing
                || self.last_change.elapsed() >= CHECKPOINT_DELAY)
        {
            let saved = self.workspace.state.clone();
            match self.core.checkpoint(self.update(saved.clone())) {
                Ok(pending) => {
                    self.task = Some(Task::Checkpoint {
                        pending,
                        saved: Box::new(saved),
                    })
                }
                Err(error) => self.failed(error),
            }
        } else if !dirty {
            if self.dispatch_session_or_report() {
                return;
            }
            if let Some(path) = self.backup_path.take() {
                match self.core.backup(path.clone()) {
                    Ok(pending) => self.task = Some(Task::Backup { pending, path }),
                    Err(error) => {
                        self.error = Some(format!(
                            "Couldn't back up the log. Choose Back up to retry.\nDetails: {error}"
                        ));
                        self.closing = false;
                    }
                }
            }
        }
    }
    fn session_load_failed(&mut self, error: CoreError) {
        self.queued_session = None;
        self.closing = false;
        self.workflow_version += 1;
        self.error = Some(format!("Couldn't open the selected log.\nDetails: {error}"));
    }

    fn failed(&mut self, error: CoreError) {
        self.workflow_version += 1;
        self.error = Some(if self.next_entry.is_some() {
            format!("Couldn't save {}. Choose Retry save to retry the submitted contact.\nDetails: {error}", normalized(&self.workspace_entry().callsign))
        } else {
            format!("Couldn't save. Your entry is still here. Choose Retry save.\nDetails: {error}")
        });
        self.paused = true;
        self.closing = false;
    }
    fn applied(&mut self, result: WriteResult, prepared: PreparedWrite) {
        self.log_version += 1;
        let id = result.contact.identity.id;
        match &prepared.request.change {
            ContactChange::Delete { .. } => {
                if let Some(index) = self.contacts.iter().position(|q| q.identity.id == id) {
                    let snapshot = self.contacts.remove(index).snapshot.unwrap();
                    self.deleted.push(DeletedContact {
                        contact: result.contact.clone(),
                        snapshot,
                    });
                }
            }
            ContactChange::Restore { .. } => {
                self.deleted.retain(|d| d.contact.identity.id != id);
                self.contacts.push(result.contact.clone());
            }
            _ => {
                if let Some(contact) = self.contacts.iter_mut().find(|q| q.identity.id == id) {
                    *contact = result.contact.clone();
                } else {
                    self.contacts.push(result.contact.clone());
                }
            }
        }
        self.contacts.sort_by(|a, b| {
            b.snapshot
                .as_ref()
                .unwrap()
                .occurred_at
                .cmp(&a.snapshot.as_ref().unwrap().occurred_at)
                .then_with(|| a.identity.id.cmp(&b.identity.id))
        });
        self.workspace.state = prepared.after;
        self.workspace.generation = result.workspace_generation.unwrap();
        self.generation = result.workspace_generation;
        self.persisted = Some(self.workspace.state.clone());
        if let Some(next) = self.next_entry.take() {
            self.workspace.state = WorkspaceState::New { draft: next.draft };
            self.correction_snapshot = None;
        } else if !matches!(prepared.request.change, ContactChange::Restore { .. }) {
            self.entry_commit_version += 1;
            self.correction_snapshot = None;
        }
        self.report.attest_rules = false;
        self.notice_kind = NoticeKind::Confirmation;
        self.notice = prepared.notice;
        self.refresh_after_contact(&result.contact);
        self.workflow_version += 1;
        self.error = None;
    }
    /// Called after the event loop stops (or by tests); never on a live UI path.
    pub fn flush(&mut self) -> Result<()> {
        self.closing = true;
        loop {
            self.tick();
            if self.paused {
                self.closing = false;
                return Err(CoreError::Invalid(self.error.clone().unwrap_or_default()));
            }
            if self.settled() {
                self.closing = false;
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

fn lock_desktop_database(path: &Path) -> Result<File> {
    let canonical = match path.canonicalize() {
        Ok(path) => path,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            // Resolve symlinks in the parent even when creating a new database.
            // Reject dangling database symlinks, which have no canonical lock path.
            match fs::symlink_metadata(path) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                _ => return Err(error.into()),
            }
            let parent = path.parent().filter(|p| !p.as_os_str().is_empty());
            let name = path
                .file_name()
                .ok_or_else(|| CoreError::Invalid("missing database filename".into()))?;
            parent.unwrap_or(Path::new(".")).canonicalize()?.join(name)
        }
        Err(error) => return Err(error.into()),
    };
    let mut lock_path = canonical.into_os_string();
    lock_path.push(".desktop-lock");
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path)?;
    match lock.try_lock() {
        Ok(()) => Ok(lock),
        Err(fs::TryLockError::WouldBlock) => Err(CoreError::DesktopInUse),
        Err(fs::TryLockError::Error(error)) => Err(error.into()),
    }
}

fn is_empty(state: &WorkspaceState) -> bool {
    matches!(state,WorkspaceState::New{draft} if draft.callsign.is_empty() && draft.received.is_empty() && draft.notes.is_empty() && !draft.uncertain && !draft.excluded && !draft.sent.contains_key("serial"))
}
pub fn normalized(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_uppercase()
}
pub fn draft_from_snapshot(snapshot: &ContactSnapshot) -> Draft {
    Draft {
        callsign: normalized(&snapshot.callsign),
        received: snapshot
            .received
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    if ["class", "section"].contains(&k.as_str()) {
                        normalized(v)
                    } else {
                        v.clone()
                    },
                )
            })
            .collect(),
        accepted: snapshot.received.clone(),
        sent: snapshot.sent.clone(),
        notes: snapshot.notes.clone(),
        uncertain: snapshot.uncertain,
        excluded: snapshot.excluded,
        metadata: BTreeMap::new(),
        context: Some(Box::new(ContactContext {
            occurred_at: snapshot.occurred_at,
            frequency: snapshot.frequency,
            radio_mode: snapshot.radio_mode.clone(),
            band: snapshot.band.clone(),
        })),
    }
}

fn seed_demo(core: &LoggingCore, session: &SessionDefinition, station: StationId) -> Result<()> {
    for (minute, call, class, section) in [
        (42, "W1AW", "2A", "CT"),
        (40, "VE3XYZ", "3A", "ON"),
        (38, "K7ABC", "1B", "WWA"),
        (36, "N4DEMO", "4A", "GA"),
        (33, "W0TEST", "2A", "CO"),
    ] {
        let revision_id = RevisionId::new();
        core.write(WriteRequest {
            request_id: RequestId::new(),
            revision_id,
            created_at: Utc::now(),
            author_operator_id: None,
            change: ContactChange::Create {
                identity: ContactIdentity {
                    id: ContactId::new(),
                    session_id: session.id,
                    owner_station_id: station,
                    initial_revision_id: revision_id,
                },
                snapshot: ContactSnapshot {
                    occurred_at: Utc.with_ymd_and_hms(2026, 6, 27, 18, minute, 0).unwrap(),
                    callsign: call.into(),
                    sent: ["class", "section"]
                        .into_iter()
                        .filter_map(|k| session.station.get(k).map(|v| (k.into(), v.clone())))
                        .collect(),
                    received: BTreeMap::from([
                        ("class".into(), class.into()),
                        ("section".into(), section.into()),
                    ]),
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
            },
            workspace: None,
        })?
        .wait()?;
    }
    Ok(())
}

/// Seed through the durable serial ledger, just like live CQP logging.
fn seed_cqp_demo(
    core: &LoggingCore,
    session: &SessionDefinition,
    station: StationId,
) -> Result<()> {
    let mut workspace = Workspace {
        format_version: FORMAT_VERSION,
        id: WorkspaceId::new(),
        session_id: session.id,
        generation: 0,
        state: WorkspaceState::New {
            draft: Draft::default(),
        },
    };
    let mut expected_generation = None;
    let operator = session
        .station
        .get("operator:W6DEMO")
        .map(|id| id.parse::<uuid::Uuid>().map(OperatorId::from_uuid))
        .transpose()
        .map_err(|e| CoreError::Invalid(e.to_string()))?;
    for (index, (call, serial, location, cw)) in [
        ("W1DEMO", "0007", "CT", false),
        ("K7DEMO", "0023", "WA", true),
        ("VE3DEMO", "0012", "ON", false),
        ("K6DEMO", "0042", "ALAM/SCLA", true),
        ("W1DEMO", "0018", "CT", false), // Visible duplicate example.
    ]
    .into_iter()
    .enumerate()
    {
        let reservation = core
            .reserve_serial(
                AllocationId::new(),
                WorkspaceUpdate {
                    expected_generation,
                    workspace: workspace.clone(),
                },
            )?
            .wait()?;
        workspace = reservation.workspace;
        let WorkspaceState::New { draft } = &workspace.state else {
            unreachable!()
        };
        let mut sent = draft.sent.clone();
        sent.extend(Exchange::from([
            ("location".into(), "SCLA".into()),
            ("operator".into(), "W6DEMO".into()),
            ("logger".into(), "W6DEMO".into()),
        ]));
        let previous_generation = workspace.generation;
        workspace.generation += 1;
        workspace.state = WorkspaceState::New {
            draft: Draft::default(),
        };
        let revision_id = RevisionId::new();
        core.write(WriteRequest {
            request_id: RequestId::new(),
            revision_id,
            created_at: Utc::now(),
            author_operator_id: operator,
            change: ContactChange::Create {
                identity: ContactIdentity {
                    id: ContactId::new(),
                    session_id: session.id,
                    owner_station_id: station,
                    initial_revision_id: revision_id,
                },
                snapshot: ContactSnapshot {
                    occurred_at: contest::cqp_start() + chrono::Duration::minutes(index as i64 * 3),
                    callsign: call.into(),
                    sent,
                    received: Exchange::from([
                        ("serial".into(), serial.into()),
                        ("location".into(), location.into()),
                    ]),
                    frequency: FrequencyHz::new(if cw { 14_030_000 } else { 14_250_000 }).unwrap(),
                    band: Band::new("20m").unwrap(),
                    radio_mode: if cw { RadioMode::Cw } else { RadioMode::Usb },
                    attribution: Attribution {
                        radio_operator: operator,
                        logger: operator,
                    },
                    notes: "Fictional CQP demo contact".into(),
                    uncertain: false,
                    excluded: false,
                },
            },
            workspace: Some(WorkspaceUpdate {
                expected_generation: Some(previous_generation),
                workspace: workspace.clone(),
            }),
        })?
        .wait()?;
        expected_generation = Some(workspace.generation);
        workspace.generation += 1;
    }
    Ok(())
}

struct Recovered {
    contacts: Vec<EffectiveContact>,
    deleted: Vec<DeletedContact>,
    workspace: Workspace,
    generation: Option<u64>,
    persisted: Option<WorkspaceState>,
    correction_snapshot: Option<ContactSnapshot>,
    report: SubmissionReport,
}
fn recover(data: SessionData) -> Result<Recovered> {
    let mut contacts = Vec::new();
    let mut deleted = Vec::new();
    for contact in data.contacts {
        if contact.snapshot.is_some() {
            contacts.push(contact);
        } else {
            let history = data
                .history
                .get(&contact.identity.id)
                .ok_or(CoreError::NotFound("deletion history"))?;
            let head = history
                .iter()
                .find(|r| r.id == contact.selected_revision)
                .ok_or(CoreError::NotFound("deletion revision"))?;
            if let Some(snapshot) = head
                .parents
                .first()
                .and_then(|id| history.iter().find(|r| r.id == *id))
                .and_then(|r| r.change.snapshot())
            {
                deleted.push((
                    head.created_at,
                    DeletedContact {
                        contact,
                        snapshot: snapshot.clone(),
                    },
                ));
            }
        }
    }
    deleted.sort_by_key(|(time, d)| (*time, d.contact.selected_revision));
    let mut workspaces = data.workspaces;
    if workspaces.len() > 1 {
        return Err(CoreError::Invalid(
            "multiple recovered workspaces require reconciliation".into(),
        ));
    }
    let recovered = workspaces.pop();
    let generation = recovered.as_ref().map(|w| w.generation);
    let persisted = recovered.as_ref().map(|w| w.state.clone());
    let workspace = recovered.unwrap_or(Workspace {
        format_version: FORMAT_VERSION,
        id: WorkspaceId::new(),
        session_id: data.definition.id,
        generation: 0,
        state: WorkspaceState::New {
            draft: Draft::default(),
        },
    });
    let correction_snapshot = if let WorkspaceState::Correcting {
        contact_id,
        base_revision,
        ..
    } = workspace.state
    {
        match data
            .history
            .get(&contact_id)
            .and_then(|h| h.iter().find(|r| r.id == base_revision))
            .and_then(|r| r.change.snapshot())
        {
            Some(snapshot) => Some(snapshot.clone()),
            _ => {
                return Err(CoreError::Invalid(
                    "recovered correction has no base snapshot".into(),
                ))
            }
        }
    } else {
        None
    };
    let mut report: SubmissionReport = if data.report.is_empty() {
        SubmissionReport::default()
    } else {
        serde_json::from_slice(&data.report)?
    };
    report.attest_rules = false;
    Ok(Recovered {
        contacts,
        deleted: deleted.into_iter().map(|(_, d)| d).collect(),
        workspace,
        generation,
        persisted,
        correction_snapshot,
        report,
    })
}
impl DesktopSession {
    fn accept_workspace(&mut self, workspace: Workspace) {
        self.workspace = workspace;
        self.generation = Some(self.workspace.generation);
        self.persisted = Some(self.workspace.state.clone());
        self.workflow_version += 1;
        self.error = None;
    }
    fn accept_serial_reservation(&mut self, workspace: Workspace) {
        let mut latest = self.workspace_entry().clone();
        self.accept_workspace(workspace);
        if let WorkspaceState::New { draft } = &mut self.workspace.state {
            // The reservation owns these fields. The current editor owns the
            // rest, including any keystrokes after the request was dispatched.
            for key in ["serial", "_serial_allocation", "location"] {
                if let Some(value) = draft.sent.get(key) {
                    latest.sent.insert(key.into(), value.clone());
                }
            }
            *draft = latest;
        }
    }
    fn dispatch_serial(&mut self) -> bool {
        // Switching away keeps the parked allocation intact for the old session.
        if self.needs_serial()
            && self.queued_session.is_none()
            && self.serial_action.is_none()
            && self.queued.is_none()
        {
            let mut update = self.update(self.workspace.state.clone());
            if let WorkspaceState::New { draft } = &mut update.workspace.state {
                if let Some(config) = &self.config {
                    draft
                        .sent
                        .insert("location".into(), config.location.clone());
                }
            }
            self.serial_action = Some(SerialAction::Allocate(
                AllocationId::new(),
                Box::new(update),
            ));
        }
        let result = match &self.serial_action {
            Some(SerialAction::Allocate(id, update)) => self
                .core
                .reserve_serial(*id, (**update).clone())
                .map(|pending| Task::Allocate { pending }),
            Some(SerialAction::Abandon(id, update)) => self
                .core
                .abandon_serial(*id, (**update).clone())
                .map(|pending| Task::Abandon { pending }),
            None => return false,
        };
        match result {
            Ok(task) => self.task = Some(task),
            Err(error) => self.failed(error),
        }
        true
    }
    fn dispatch_session_or_report(&mut self) -> bool {
        if let Some(action) = &self.queued_session {
            let result = match action {
                SessionAction::Create(def, names) => self
                    .core
                    .create_desktop_session((**def).clone(), names.clone())
                    .map(|pending| Task::SessionCreate { pending }),
                SessionAction::Resume(id) => self
                    .core
                    .session_data(*id)
                    .map(|pending| Task::SessionLoad { pending }),
            };
            match result {
                Ok(task) => self.task = Some(task),
                Err(error) if matches!(action, SessionAction::Resume(_)) => {
                    self.session_load_failed(error)
                }
                Err(error) => self.failed(error),
            }
            return true;
        }
        if let Some(request) = &self.queued_report {
            let result = canonical_bytes(&request.report)
                .map_err(CoreError::from)
                .and_then(|bytes| self.core.save_report(self.definition.id, request.id, bytes));
            match result {
                Ok(pending) => self.task = Some(Task::Report { pending }),
                Err(error) => self.failed(error),
            }
            return true;
        }
        if let Some(submission) = self.queued_export {
            if self.score_pending() {
                return true;
            }
            let Some(config) = &self.config else {
                self.queued_export = None;
                return true;
            };
            let files = if submission {
                contest::export_bundle(config, &self.contacts, &self.report)
            } else {
                contest::adif(config, &self.contacts).map(|adi| {
                    vec![
                        contest::ExportFile {
                            name: "contacts.adi".into(),
                            bytes: adi.into_bytes(),
                        },
                        contest::ExportFile {
                            name: "review.txt".into(),
                            bytes: self.review_text().into_bytes(),
                        },
                    ]
                })
            };
            let result = files.and_then(|files| {
                let filename = format!(
                    "logger-export-{}-{}",
                    Utc::now().format("%Y%m%dT%H%M%S"),
                    uuid::Uuid::new_v4()
                );
                let path = self.database_path.with_file_name(filename);
                self.core
                    .write_artifacts(path, files.into_iter().map(|f| (f.name, f.bytes)).collect())
            });
            match result {
                Ok(pending) => self.task = Some(Task::Export { pending }),
                Err(error) => {
                    self.queued_export = None;
                    self.error = Some(format!("Export not written: {error}"));
                    self.workflow_version += 1;
                }
            }
            return true;
        }
        false
    }
}
