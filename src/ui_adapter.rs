use std::{cell::RefCell, rc::Rc, time::Duration};

use chrono::{Local, Utc};
use logger::{
    activity::FieldKind,
    application::{
        exchange_entry_value, exchange_readback, exchange_suggestions, normalized, DesktopSession,
        ExchangeReadback,
    },
    contest::{self, BonusClaim, Contest, ContestConfig, PowerSource, SubmissionReport},
    core::*,
};
use slint::{ComponentHandle, Model, VecModel};

use crate::{
    band, AppWindow, BandState, BonusRow, ContactRow, OperatorWindow, ParkResult, ReceivedField,
    SectionSuggestion,
};
pub fn phonetics(value: &str) -> String {
    const LETTERS: [&str; 26] = [
        "Alpha", "Bravo", "Charlie", "Delta", "Echo", "Foxtrot", "Golf", "Hotel", "India",
        "Juliett", "Kilo", "Lima", "Mike", "November", "Oscar", "Papa", "Quebec", "Romeo",
        "Sierra", "Tango", "Uniform", "Victor", "Whiskey", "X-ray", "Yankee", "Zulu",
    ];
    const DIGITS: [&str; 10] = [
        "Zero", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine",
    ];
    value
        .split_whitespace()
        .map(|word| {
            word.chars()
                .map(|c| match c.to_ascii_uppercase() {
                    c @ 'A'..='Z' => LETTERS[(c as u8 - b'A') as usize].to_string(),
                    c @ '0'..='9' => DIGITS[(c as u8 - b'0') as usize].to_string(),
                    '/' => "Slash".to_string(),
                    '-' => "Dash".to_string(),
                    c => c.to_string(),
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

fn session_label(session: &SessionDefinition) -> String {
    if let Ok(Some(config)) = ContestConfig::from_session(session) {
        if session.name == format!("{} · {} · practice", config.title(), config.callsign) {
            return format!("{} · {}", config.title(), config.callsign);
        }
    }
    if session.name == "Field Day · local log" {
        return "Untitled log".into();
    }
    session.name.clone()
}

pub fn mode_name(mode: &RadioMode) -> &str {
    match mode {
        RadioMode::Usb => "USB",
        RadioMode::Lsb => "LSB",
        RadioMode::Cw => "CW",
        RadioMode::Data => "Data",
        RadioMode::Other(value) => value,
    }
}
fn mode(index: i32) -> RadioMode {
    match index {
        1 => RadioMode::Cw,
        2 => RadioMode::Data,
        3 => RadioMode::Lsb,
        4 => RadioMode::Other("FM".into()),
        5 => RadioMode::Other("AM".into()),
        6 => RadioMode::Other("FT8".into()),
        7 => RadioMode::Other("FT4".into()),
        8 => RadioMode::Other("RTTY".into()),
        9 => RadioMode::Other("PSK31".into()),
        _ => RadioMode::Usb,
    }
}
fn frequency(value: FrequencyHz) -> String {
    let hz = value.get();
    if hz.is_multiple_of(1000) {
        format!("{}.{:03}", hz / 1_000_000, (hz % 1_000_000) / 1000)
    } else {
        format!("{}.{:06}", hz / 1_000_000, hz % 1_000_000)
    }
}
fn row(
    state: &DesktopSession,
    contact: &EffectiveContact,
    review: bool,
    duplicate: bool,
) -> ContactRow {
    let q = contact.snapshot.as_ref().unwrap();
    ContactRow {
        time: q.occurred_at.format("%H:%M").to_string().into(),
        call: normalized(&q.callsign).into(),
        exchange: state.received_exchange_text(&q.received).into(),
        frequency: frequency(q.frequency).into(),
        band: q.band.as_str().into(),
        mode: mode_name(&q.radio_mode).into(),
        review,
        duplicate,
    }
}
fn capture(ui: &AppWindow, state: &mut DesktopSession) {
    if !state.draft_enabled() {
        return;
    }
    let mut draft = state.entry().clone();
    draft.callsign = ui.get_callsign().to_string();
    for row in ui.get_received_fields().iter() {
        let key = row.key.as_str();
        let value = exchange_entry_value(key, row.value.as_str());
        let value = value.as_ref();
        if draft.received.get(key).map(String::as_str) != Some(value) {
            draft.accepted.remove(key);
        }
        if !value.is_empty() {
            draft.received.insert(key.into(), value.into());
        } else {
            draft.received.remove(key);
        }
    }
    draft.notes = ui.get_notes().to_string();
    draft.uncertain = ui.get_uncertain();
    draft.excluded = ui.get_excluded();
    if state.is_pota() || state.is_general() {
        if ui.get_sent_report().is_empty() {
            draft.sent.remove("rst_sent");
        } else {
            draft
                .sent
                .insert("rst_sent".into(), ui.get_sent_report().to_string());
        }
    }
    if state.config.is_some() {
        draft.sent.insert(
            "operator".into(),
            normalized(ui.get_operator_call().as_str()),
        );
        draft
            .sent
            .insert("logger".into(), normalized(ui.get_logger_call().as_str()));
    }
    if state.editing().is_some() {
        draft
            .metadata
            .insert("utc".into(), ui.get_correction_utc().to_string());
        draft.metadata.insert(
            "frequency".into(),
            ui.get_correction_frequency().to_string(),
        );
        draft
            .metadata
            .insert("mode".into(), ui.get_correction_mode().to_string());
    }
    state.set_entry(draft);
}
type OperatorDisplay = Rc<RefCell<Option<OperatorWindow>>>;

fn copy_to_operator(ui: &AppWindow, display: &RefCell<Option<OperatorWindow>>) {
    let operator = display.borrow();
    let Some(op) = operator.as_ref() else {
        return;
    };
    op.set_call(ui.get_callsign());
    op.set_exchange(ui.get_exchange().to_ascii_uppercase().into());
    op.set_frequency(if ui.get_editing() {
        ui.get_edit_frequency()
    } else {
        ui.get_frequency()
    });
    op.set_mode(if ui.get_editing() {
        ui.get_edit_mode()
    } else {
        ui.get_mode()
    });
    op.set_status(ui.get_status());
    op.set_cue(ui.get_cue());
    op.set_contest_label(ui.get_contest_label());
    op.set_sent_exchange(ui.get_sent_exchange());
    op.set_sent_readback(ui.get_sent_readback());
}

#[derive(Default)]
struct ContactModelState {
    ids: Vec<ContactId>,
    version: Option<u64>,
    review_version: Option<(u64, bool)>,
    entry_commit_version: u64,
    sessions: Vec<SessionId>,
    notice: String,
    notice_timer: slint::Timer,
}

pub struct AppRuntime {
    _operator: OperatorDisplay,
    pub(crate) state: Rc<RefCell<DesktopSession>>,
    #[cfg(test)]
    rows: Rc<VecModel<ContactRow>>,
    #[cfg(test)]
    ids: Rc<RefCell<ContactModelState>>,
    _timer: slint::Timer,
    #[cfg(test)]
    pub(crate) cleanup: Option<std::path::PathBuf>,
}
impl AppRuntime {
    #[cfg(test)]
    pub fn flush(&self, ui: &AppWindow, op: &OperatorWindow) {
        self.state.borrow_mut().flush().unwrap();
        render(
            ui,
            &RefCell::new(Some(op.clone_strong())),
            &self.state.borrow(),
            &self.rows,
            &mut self.ids.borrow_mut(),
        );
    }
}
impl Drop for AppRuntime {
    fn drop(&mut self) {
        if let Err(error) = self.state.borrow_mut().flush() {
            eprintln!("Could not finish saving: {error}");
        }
        // Test fixture cleanup; production databases are never removed here.
        #[cfg(test)]
        if let Some(path) = &self.cleanup {
            let _ = std::fs::remove_dir_all(path);
        }
    }
}

fn render(
    ui: &AppWindow,
    op: &RefCell<Option<OperatorWindow>>,
    state: &DesktopSession,
    rows: &VecModel<ContactRow>,
    model_state: &mut ContactModelState,
) {
    if model_state.entry_commit_version != state.entry_commit_version {
        ui.set_cue("".into());
        model_state.entry_commit_version = state.entry_commit_version;
    }
    if model_state.version != Some(state.log_version) {
        let ids = &mut model_state.ids;
        let selection = usize::try_from(ui.get_selected_contact())
            .ok()
            .and_then(|index| ids.get(index).copied());
        let desired: std::collections::HashSet<_> =
            state.contacts.iter().map(|q| q.identity.id).collect();
        for index in (0..ids.len()).rev() {
            if !desired.contains(&ids[index]) {
                ids.remove(index);
                rows.remove(index);
            }
        }
        let reviewed: std::collections::HashSet<_> = state
            .score
            .issues
            .iter()
            .filter(|i| i.blocking)
            .filter_map(|i| i.contact_id)
            .collect();
        for (index, contact) in state.contacts.iter().enumerate() {
            let value = row(
                state,
                contact,
                reviewed.contains(&contact.identity.id)
                    || contact
                        .snapshot
                        .as_ref()
                        .is_some_and(|q| q.uncertain || q.excluded),
                state.score.duplicates.contains(&contact.identity.id),
            );
            let id = contact.identity.id;
            if ids.get(index) != Some(&id) {
                if let Some(old) = (index < ids.len())
                    .then(|| ids.iter().position(|value| *value == id))
                    .flatten()
                {
                    ids.remove(old);
                    rows.remove(old);
                }
                ids.insert(index, id);
                rows.insert(index, value);
            } else {
                if rows.row_data(index).as_ref() != Some(&value) {
                    rows.set_row_data(index, value);
                }
            }
        }
        if let Some(id) = selection {
            ui.set_selected_contact(
                ids.iter()
                    .position(|value| *value == id)
                    .map_or(-1, |i| i as i32),
            );
        }
        model_state.version = Some(state.log_version);
    }
    let choices: Vec<_> = state.available_sessions.iter().map(|s| s.id).collect();
    if model_state.sessions != choices {
        ui.set_sessions(slint::ModelRc::new(VecModel::from(
            state
                .available_sessions
                .iter()
                .map(|s| session_label(s).into())
                .collect::<Vec<slint::SharedString>>(),
        )));
        model_state.sessions = choices;
    }
    ui.set_session_index(
        state
            .available_sessions
            .iter()
            .position(|s| s.id == state.definition.id)
            .unwrap_or(0) as i32,
    );
    ui.set_serial_contest(state.serial_required());
    ui.set_pota_activation(state.is_pota());
    ui.set_general_log(state.is_general());
    ui.set_configured(state.config.is_some());
    ui.set_session_name(session_label(&state.definition).into());
    ui.set_contest_label(
        if state.is_general() {
            "General logging"
        } else if state.is_pota() {
            "POTA activation"
        } else if state.is_cqp() {
            "CQP 2026"
        } else {
            "Field Day"
        }
        .into(),
    );
    ui.set_station_call(
        state
            .definition
            .station
            .get("callsign")
            .map(String::as_str)
            .unwrap_or("Not set")
            .into(),
    );
    let sent = state.sent_exchange();
    let sent_text = if state.is_general() {
        sent.get("rst_sent").cloned().unwrap_or_else(|| "—".into())
    } else if state.is_pota() {
        sent.get("park").cloned().unwrap_or_default()
    } else if state.is_cqp() {
        format!(
            "{} {}",
            sent.get("serial").map_or("—", String::as_str),
            sent.get("location").map_or("", String::as_str)
        )
    } else {
        format!(
            "{} {}",
            sent.get("class").map_or("", String::as_str),
            sent.get("section").map_or("", String::as_str)
        )
    };
    ui.set_sent_exchange(if sent_text.trim().is_empty() {
        "Not set".into()
    } else {
        sent_text.trim().into()
    });
    ui.set_sent_readback(
        state
            .config
            .as_ref()
            .and_then(|c| c.park_snapshot.as_ref())
            .map(|p| p.park.name.clone())
            .unwrap_or_else(|| phonetics(sent_text.trim()))
            .into(),
    );
    if state.config.is_some() {
        ui.set_review_summary(
            format!(
                "{} QSOs · {} points × {} + {} bonus = {} · {} to review",
                state.score.counted_qsos,
                state.score.points,
                state.score.multipliers,
                state.score.bonus_points,
                state.score.claimed,
                state.score.issues.iter().filter(|i| i.blocking).count()
            )
            .into(),
        );
        ui.set_score_summary(
            format!(
                "Contacts {}: {} points",
                state.contacts.len(),
                state.score.claimed
            )
            .into(),
        );
    } else {
        ui.set_review_summary("Set up a contest log to see the score".into());
        ui.set_score_summary(format!("Contacts {}", state.contacts.len()).into());
    }
    if state.is_pota() {
        let progress = state
            .score
            .progress
            .iter()
            .map(|p| format!("{}: {} / {} eligible entries", p.label, p.current, p.target))
            .collect::<Vec<_>>();
        let latest = progress
            .last()
            .map(String::as_str)
            .unwrap_or("No eligible contacts yet");
        ui.set_score_summary(format!("Contacts {} · {latest}", state.contacts.len()).into());
        ui.set_review_summary(if progress.is_empty() {
            "POTA activation".into()
        } else {
            progress
                .iter()
                .rev()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n")
                .into()
        });
    }
    if state.score.evaluation_error.is_some() {
        ui.set_score_summary(if state.is_pota() {
            format!("Contacts {} · evaluation unavailable", state.contacts.len()).into()
        } else {
            format!("Contacts {}: score unavailable", state.contacts.len()).into()
        });
        ui.set_review_summary("Activity evaluation unavailable".into());
    }
    ui.set_score_pending(state.score_pending());
    if state.score_pending() {
        ui.set_score_summary(format!("Contacts {} · Updating score…", state.contacts.len()).into());
    }
    if ui.get_review_visible() {
        refresh_review_issues(ui, state, model_state);
    }
    ui.set_count(state.contacts.len() as i32);
    ui.set_editing(state.editing().is_some());
    ui.set_edit_frequency(
        state
            .original()
            .map(|q| frequency(q.frequency))
            .unwrap_or_default()
            .into(),
    );
    ui.set_edit_mode(
        state
            .original()
            .map(|q| mode_name(&q.radio_mode))
            .unwrap_or_default()
            .into(),
    );
    ui.set_deleted_call(
        state
            .deleted
            .last()
            .map(|d| normalized(&d.snapshot.callsign))
            .unwrap_or_default()
            .into(),
    );
    ui.set_storage_busy(state.locked() && !state.retry_available());
    ui.set_entry_enabled(!state.locked());
    ui.set_draft_enabled(state.draft_enabled());
    ui.set_retry_available(state.retry_available());
    ui.set_backup_busy(state.backup_pending());
    render_entry(ui, op, state, model_state);
}

fn refresh_review_issues(
    ui: &AppWindow,
    state: &DesktopSession,
    model_state: &mut ContactModelState,
) {
    let editing = state.editing().is_some();
    let version = (state.log_version, editing);
    if model_state.review_version != Some(version) {
        let mut text = state.review_text();
        if editing {
            text.insert_str(0, "Unsaved edits aren't included in the export.\n");
        }
        ui.set_review_issues(text.into());
        model_state.review_version = Some(version);
    }
}

fn render_entry(
    ui: &AppWindow,
    op: &RefCell<Option<OperatorWindow>>,
    state: &DesktopSession,
    model_state: &mut ContactModelState,
) {
    // Do not reset editor text/caret when the desired value is unchanged.
    let draft = state.entry();
    if ui.get_callsign().as_str() != draft.callsign {
        ui.set_callsign(draft.callsign.clone().into());
    }
    ui.set_required_exchange(state.received_fields().iter().any(|field| field.required));
    let fields: Vec<_> = state
        .received_fields()
        .iter()
        .map(|field| ReceivedField {
            key: field.key.clone().into(),
            label: field.label.clone().into(),
            heading: field.label.to_uppercase().into(),
            example: field.example.clone().into(),
            value: draft
                .received
                .get(&field.key)
                .map_or("", String::as_str)
                .into(),
            code_lookup: ExchangeReadback::for_key(&field.key) != ExchangeReadback::Text,
            long_readback: ExchangeReadback::for_key(&field.key) != ExchangeReadback::Section,
            numeric: field.kind == FieldKind::Integer,
            status: state.exchange_field_status(&field.key).into(),
        })
        .collect();
    let potential = fields
        .iter()
        .find(|field| !field.status.is_empty())
        .map(|field| field.status.clone())
        .unwrap_or_default();
    let model = ui.get_received_fields();
    if model.row_count() != fields.len()
        || model
            .iter()
            .zip(&fields)
            .any(|(old, new)| old.key != new.key)
    {
        ui.set_received_fields(slint::ModelRc::new(VecModel::from(fields)));
    } else {
        for (index, field) in fields.into_iter().enumerate() {
            if model.row_data(index).as_ref() != Some(&field) {
                model.set_row_data(index, field);
            }
        }
    }
    ui.set_exchange(state.received_exchange_text(&draft.received).into());
    if ui.get_notes().as_str() != draft.notes {
        ui.set_notes(draft.notes.clone().into());
    }
    if ui.get_sent_report().as_str() != draft.sent.get("rst_sent").map_or("", String::as_str) {
        ui.set_sent_report(
            draft
                .sent
                .get("rst_sent")
                .cloned()
                .unwrap_or_default()
                .into(),
        );
    }
    ui.set_uncertain(draft.uncertain);
    ui.set_excluded(draft.excluded);
    ui.set_operator_call(
        draft
            .sent
            .get("operator")
            .cloned()
            .or_else(|| state.config.as_ref().map(|c| c.operators[0].clone()))
            .unwrap_or_default()
            .into(),
    );
    ui.set_logger_call(
        draft
            .sent
            .get("logger")
            .cloned()
            .or_else(|| state.config.as_ref().map(|c| c.logger.clone()))
            .unwrap_or_default()
            .into(),
    );
    if let Some(context) = &draft.context {
        ui.set_correction_utc(
            draft
                .metadata
                .get("utc")
                .cloned()
                .unwrap_or_else(|| context.occurred_at.format("%Y-%m-%d %H:%M:%S").to_string())
                .into(),
        );
        ui.set_correction_frequency(
            draft
                .metadata
                .get("frequency")
                .cloned()
                .unwrap_or_else(|| frequency(context.frequency))
                .into(),
        );
        ui.set_correction_mode(
            draft
                .metadata
                .get("mode")
                .and_then(|s| s.parse().ok())
                .unwrap_or(match context.radio_mode {
                    RadioMode::Cw => 1,
                    RadioMode::Data => 2,
                    RadioMode::Lsb => 3,
                    RadioMode::Other(ref value) if value == "FM" => 4,
                    RadioMode::Other(ref value) if value == "AM" => 5,
                    RadioMode::Other(ref value) if value == "FT8" => 6,
                    RadioMode::Other(ref value) if value == "FT4" => 7,
                    RadioMode::Other(ref value) if value == "RTTY" => 8,
                    RadioMode::Other(ref value) if value == "PSK31" => 9,
                    RadioMode::Other(_) => -1,
                    _ => 0,
                }),
        );
    }
    let band = FrequencyHz::parse_mhz(ui.get_frequency().as_str())
        .ok()
        .and_then(contest::band_for)
        .unwrap_or("unknown");
    ui.set_current_band(band.into());
    let duplicate = FrequencyHz::parse_mhz(ui.get_frequency().as_str())
        .ok()
        .is_some_and(|frequency| state.duplicate_preview(frequency, mode(ui.get_mode_index())));
    ui.set_duplicate(duplicate);
    let feedback = if !state.notice.is_empty() {
        state.notice.as_str()
    } else if duplicate {
        "DUPE"
    } else if !potential.is_empty() {
        potential.as_str()
    } else {
        ""
    };
    ui.set_status(state.storage_status().unwrap_or(feedback).into());
    let entry_notice = state.notice_kind == logger::application::NoticeKind::Entry;
    ui.set_entry_message(if entry_notice {
        state.notice.clone().into()
    } else {
        "".into()
    });
    ui.set_storage_message(state.storage_status().unwrap_or("").into());
    if model_state.notice != state.notice {
        model_state.notice = state.notice.clone();
        model_state.notice_timer.stop();
        ui.set_notification(if entry_notice {
            "".into()
        } else {
            state.notice.clone().into()
        });
        if state.notice_kind == logger::application::NoticeKind::Confirmation {
            let weak = ui.as_weak();
            model_state.notice_timer.start(
                slint::TimerMode::SingleShot,
                Duration::from_secs(4),
                move || {
                    if let Some(ui) = weak.upgrade() {
                        ui.set_notification("".into());
                    }
                },
            );
        }
    }
    copy_to_operator(ui, op);
}

pub fn create_app(
    session: DesktopSession,
) -> std::result::Result<(AppWindow, OperatorDisplay, AppRuntime), slint::PlatformError> {
    let ui = AppWindow::new()?;
    let op: OperatorDisplay = Rc::new(RefCell::new(None));
    ui.set_session_name(session_label(&session.definition).into());
    ui.set_station_call(
        session
            .definition
            .station
            .get("callsign")
            .map(String::as_str)
            .unwrap_or("Not set")
            .into(),
    );
    let sent = session.sent_exchange();
    let exchange = format!(
        "{} {}",
        sent.get("class").map_or("", String::as_str),
        sent.get("section").map_or("", String::as_str)
    )
    .trim()
    .to_string();
    ui.set_sent_exchange(if exchange.is_empty() {
        "Not set".into()
    } else {
        exchange.clone().into()
    });
    ui.set_sent_readback(phonetics(&exchange).into());
    ui.on_phonetics(|value| phonetics(value.as_str()).into());
    ui.on_exchange_readback(|key, value| exchange_readback(key.as_str(), value.as_str()).into());
    let section_results = RefCell::new((Vec::new(), slint::ModelRc::default()));
    ui.on_exchange_suggestions(move |key, value| {
        let matches = exchange_suggestions(key.as_str(), value.as_str());
        let mut cached = section_results.borrow_mut();
        if cached.0 != matches {
            cached.1 = slint::ModelRc::new(VecModel::from(
                matches
                    .iter()
                    .map(|&(code, name)| SectionSuggestion {
                        code: code.into(),
                        name: name.into(),
                    })
                    .collect::<Vec<_>>(),
            ));
            cached.0 = matches;
        }
        cached.1.clone()
    });
    let weak = ui.as_weak();
    ui.on_unconfirmed_field(move || {
        weak.upgrade()
            .and_then(|ui| {
                ui.get_received_fields().iter().position(|field| {
                    !exchange_suggestions(field.key.as_str(), field.value.as_str()).is_empty()
                })
            })
            .map_or(-1, |index| index as i32)
    });
    let weak = ui.as_weak();
    ui.on_received_edited(move |index, value| {
        let Some(ui) = weak.upgrade() else { return };
        let Ok(index) = usize::try_from(index) else {
            return;
        };
        let model = ui.get_received_fields();
        let Some(mut field) = model.row_data(index) else {
            return;
        };
        field.value = value;
        model.set_row_data(index, field);
        ui.invoke_draft_changed();
    });
    ui.on_band_privileges(|license, mode, tuning| {
        let state = band::privileges(
            license,
            if mode >= 6 {
                2
            } else if mode >= 3 {
                0
            } else {
                mode
            },
            tuning,
        );
        BandState {
            allowed: state.allowed,
            description: state.description.into(),
            extra_low: state.segments[0],
            data: state.segments[1],
            extra_phone: state.segments[2],
            advanced_phone: state.segments[3],
            general_phone: state.segments[4],
        }
    });
    let state = Rc::new(RefCell::new(session));
    let catalog = state.borrow().park_catalog.clone();
    render_catalog_status(&ui, &catalog);
    let catalog_download = Rc::new(RefCell::new(
        None::<std::sync::mpsc::Receiver<logger::parks::Result<logger::parks::CatalogVersion>>>,
    ));
    let weak = ui.as_weak();
    let cache = catalog.clone();
    ui.on_search_parks(move || {
        if let Some(ui) = weak.upgrade() {
            render_catalog_status(&ui, &cache);
            render_park_search(&ui, &cache, false);
        }
    });
    let weak = ui.as_weak();
    let cache = catalog.clone();
    ui.on_choose_park(move |index| {
        if let Some(ui) = weak.upgrade() {
            if ui.get_storage_busy() {
                return;
            }
            if let Some(row) = usize::try_from(index)
                .ok()
                .and_then(|i| ui.get_setup_park_results().row_data(i))
                .filter(|r| r.active)
            {
                ui.set_setup_location(row.reference);
                render_park_search(&ui, &cache, true);
            }
        }
    });
    let weak = ui.as_weak();
    ui.on_choose_park_region(move |index| {
        if let Some(ui) = weak.upgrade() {
            if ui.get_storage_busy() {
                return;
            }
            if let Some(code) = usize::try_from(index)
                .ok()
                .filter(|i| *i > 0)
                .and_then(|i| ui.get_setup_park_regions().row_data(i))
            {
                ui.set_setup_region(logger::parks::subdivision(code.as_str()).into());
            } else {
                ui.set_setup_region("".into());
            }
        }
    });
    let weak = ui.as_weak();
    let cache = catalog.clone();
    let pending = catalog_download.clone();
    ui.on_refresh_parks(move || {
        if let Some(ui) = weak.upgrade() {
            if pending.borrow().is_some() || ui.get_storage_busy() {
                return;
            }
            ui.set_park_catalog_busy(true);
            ui.set_park_catalog_message("".into());
            *pending.borrow_mut() = Some(cache.refresh());
        }
    });
    let rows = Rc::new(VecModel::default());
    let ids = Rc::new(RefCell::new(ContactModelState::default()));
    ui.set_contacts(rows.clone().into());
    render(&ui, &op, &state.borrow(), &rows, &mut ids.borrow_mut());

    // Wire mutations through the application. All completions are polled below.
    macro_rules! bind {
        ($callback:ident, $body:expr) => {{
            let weak = ui.as_weak();
            let operator = Rc::downgrade(&op);
            let session = state.clone();
            let rows = rows.clone();
            let ids = ids.clone();
            ui.$callback(move || {
                let (Some(ui), Some(op)) = (weak.upgrade(), operator.upgrade()) else {
                    return;
                };
                let mut state = session.borrow_mut();
                capture(&ui, &mut state);
                ($body)(&ui, &mut state);
                render(&ui, &op, &state, &rows, &mut ids.borrow_mut());
            });
        }};
    }
    let weak = ui.as_weak();
    let operator = Rc::downgrade(&op);
    let session = state.clone();
    let model = ids.clone();
    ui.on_draft_changed(move || {
        let (Some(ui), Some(op)) = (weak.upgrade(), operator.upgrade()) else {
            return;
        };
        let mut state = session.borrow_mut();
        if !state.draft_enabled() {
            return;
        }
        let call = ui.get_callsign();
        let uppercase = call.to_ascii_uppercase();
        if call.as_str() != uppercase {
            ui.set_callsign(uppercase.into());
        }
        capture(&ui, &mut state);
        if state.error.is_none() {
            state.notice.clear();
        }
        render_entry(&ui, &op, &state, &mut model.borrow_mut());
    });
    bind!(on_submit, |ui: &AppWindow, state: &mut DesktopSession| {
        if state.locked() {
            return;
        }
        if state.editing().is_some() && state.config.is_some() {
            let context = (|| -> Result<ContactContext> {
                let occurred_at = parse_utc(ui.get_correction_utc().as_str())?;
                let frequency = FrequencyHz::parse_mhz(ui.get_correction_frequency().as_str())
                    .map_err(CoreError::Invalid)?;
                let band = contest::band_for(frequency).ok_or_else(|| {
                    CoreError::Invalid("Choose a frequency on a supported amateur band.".into())
                })?;
                Ok(ContactContext {
                    occurred_at,
                    frequency,
                    band: Band::new(band).unwrap(),
                    radio_mode: if ui.get_correction_mode() < 0 {
                        state.original().unwrap().radio_mode.clone()
                    } else {
                        mode(ui.get_correction_mode())
                    },
                })
            })();
            match context {
                Ok(context) => {
                    let mut draft = state.entry().clone();
                    draft.context = Some(Box::new(context));
                    state.set_entry(draft);
                }
                Err(error) => {
                    state.notice_kind = logger::application::NoticeKind::Info;
                    state.notice = error.to_string();
                    return;
                }
            }
        }
        match FrequencyHz::parse_mhz(ui.get_frequency().as_str()) {
            Ok(frequency) => {
                state.submit(frequency, mode(ui.get_mode_index()));
                state.tick();
            }
            Err(error) => {
                state.notice_kind = logger::application::NoticeKind::Info;
                state.notice = error;
            }
        }
    });
    bind!(
        on_clear_draft,
        |ui: &AppWindow, state: &mut DesktopSession| {
            if !state.locked() {
                state.clear();
                ui.set_cue("".into());
            }
        }
    );
    bind!(
        on_delete_contact,
        |_: &AppWindow, state: &mut DesktopSession| state.delete()
    );
    bind!(
        on_undo_delete,
        |_: &AppWindow, state: &mut DesktopSession| state.undo_delete()
    );
    bind!(
        on_backup_log,
        |_: &AppWindow, state: &mut DesktopSession| state.request_backup()
    );
    bind!(
        on_retry_save,
        |_: &AppWindow, state: &mut DesktopSession| {
            state.retry();
            state.tick();
        }
    );

    bind!(
        on_close_setup,
        |ui: &AppWindow, state: &mut DesktopSession| {
            if !state.locked() {
                state.notice.clear();
                ui.set_setup_message("".into());
                ui.set_setup_visible(false);
            }
        }
    );
    bind!(
        on_create_session,
        |ui: &AppWindow, state: &mut DesktopSession| {
            ui.set_setup_message("".into());
            let result = (|| -> Result<()> {
                let call = normalized(ui.get_setup_call().as_str());
                let name = ui.get_setup_log_name();
                if ui.get_setup_contest() == 3 {
                    return state.request_general_log(
                        name.as_str(),
                        &call,
                        ui.get_setup_location().as_str(),
                    );
                }
                let category = normalized(ui.get_setup_category().as_str());
                let location = normalized(ui.get_setup_location().as_str());
                let mut config = if ui.get_setup_contest() == 2 {
                    ContestConfig::pota(&call, &location)
                } else if ui.get_setup_contest() == 1 {
                    ContestConfig::cqp(&call, &location)
                } else {
                    ContestConfig::field_day(&call, &category, &location)
                };
                config.category = category;
                config.station_region = normalized(ui.get_setup_region().as_str());
                config.operators = ui
                    .get_setup_operators()
                    .split([',', ' ', ';'])
                    .map(normalized)
                    .filter(|s| !s.is_empty())
                    .collect();
                if config.operators.is_empty() {
                    config.operators.push(call);
                }
                config.logger = normalized(ui.get_setup_logger().as_str());
                if config.logger.is_empty() {
                    config.logger = config.operators[0].clone();
                }
                config.name = ui.get_setup_name().trim().into();
                config.email = ui.get_setup_email().trim().into();
                config.address = ui.get_setup_address().trim().into();
                config.club = ui.get_setup_club().trim().into();
                config.power_watts = ui.get_setup_power() as u32;
                config.power_source = match ui.get_setup_source() {
                    1 => PowerSource::Generator,
                    2 => PowerSource::BatteryRenewable,
                    _ => PowerSource::Commercial,
                };
                config.late_setup = ui.get_setup_late();
                if config.contest == Contest::FieldDay {
                    config.operating_start = parse_utc(ui.get_setup_start().as_str())?;
                }
                state.request_named_activity(config, name.as_str())
            })();
            match result {
                Ok(()) => {
                    ui.set_setup_log_name("".into());
                    ui.set_setup_visible(false);
                }
                Err(error) => {
                    state.notice_kind = logger::application::NoticeKind::Info;
                    state.notice = error.to_string();
                    ui.set_setup_message(state.notice.clone().into());
                }
            }
        }
    );
    let weak = ui.as_weak();
    let operator = Rc::downgrade(&op);
    let session = state.clone();
    let model = rows.clone();
    let row_ids = ids.clone();
    ui.on_switch_session(move |index| {
        let (Some(ui), Some(op)) = (weak.upgrade(), operator.upgrade()) else {
            return;
        };
        let mut state = session.borrow_mut();
        capture(&ui, &mut state);
        if let Some(id) = usize::try_from(index)
            .ok()
            .and_then(|i| state.available_sessions.get(i))
            .map(|s| s.id)
        {
            if id != state.definition.id {
                if let Err(error) = state.request_switch(id) {
                    state.notice_kind = logger::application::NoticeKind::Info;
                    state.notice = error.to_string();
                }
            }
        }
        render(&ui, &op, &state, &model, &mut row_ids.borrow_mut());
    });
    let bonus_rows = Rc::new(VecModel::from(bonus_rows()));
    ui.set_review_bonuses(bonus_rows.clone().into());
    let model = bonus_rows.clone();
    ui.on_bonus_changed(move |index, quantity, evidence| {
        if let Some(mut row) = usize::try_from(index).ok().and_then(|i| model.row_data(i)) {
            row.quantity = quantity;
            row.evidence = evidence;
            model.set_row_data(index as usize, row);
        }
    });
    let weak = ui.as_weak();
    let session = state.clone();
    let model = bonus_rows.clone();
    let contact_model = ids.clone();
    ui.on_show_review(move || {
        let Some(ui) = weak.upgrade() else { return };
        let mut state = session.borrow_mut();
        if state.score_pending() {
            return;
        }
        capture(&ui, &mut state);
        for index in 0..model.row_count() {
            let mut row = model.row_data(index).unwrap();
            let claim = state
                .report
                .bonuses
                .iter()
                .find(|c| c.code == row.code.as_str());
            row.quantity = claim.map_or(0, |c| c.quantity as i32);
            row.evidence = claim.map(|c| c.evidence.clone()).unwrap_or_default().into();
            model.set_row_data(index, row);
        }
        ui.set_review_participants(state.report.participants.max(state.config.as_ref().map_or(
            1,
            |c| {
                c.operators
                    .iter()
                    .chain(std::iter::once(&c.logger))
                    .collect::<std::collections::BTreeSet<_>>()
                    .len() as u32
            },
        )) as i32);
        if let Some(config) = &state.config {
            ui.set_review_name(
                state
                    .report
                    .name
                    .clone()
                    .unwrap_or_else(|| config.name.clone())
                    .into(),
            );
            ui.set_review_email(
                state
                    .report
                    .email
                    .clone()
                    .unwrap_or_else(|| config.email.clone())
                    .into(),
            );
            ui.set_review_address(
                state
                    .report
                    .address
                    .clone()
                    .unwrap_or_else(|| config.address.clone())
                    .into(),
            );
            ui.set_review_club(
                state
                    .report
                    .club
                    .clone()
                    .unwrap_or_else(|| config.club.clone())
                    .into(),
            );
        }
        ui.set_review_attested(false);
        ui.set_review_off_times(
            state
                .report
                .off_times
                .iter()
                .map(|(a, b)| {
                    format!(
                        "{} / {}",
                        a.format("%Y-%m-%d %H:%M:%S"),
                        b.format("%Y-%m-%d %H:%M:%S")
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
                .into(),
        );
        refresh_review_issues(&ui, &state, &mut contact_model.borrow_mut());
        ui.set_review_visible(true);
    });
    let weak = ui.as_weak();
    let operator = Rc::downgrade(&op);
    let session = state.clone();
    let model = rows.clone();
    let row_ids = ids.clone();
    let bonuses = bonus_rows.clone();
    ui.on_save_review(move |action| {
        let (Some(ui), Some(op)) = (weak.upgrade(), operator.upgrade()) else {
            return;
        };
        let mut state = session.borrow_mut();
        capture(&ui, &mut state);
        let result = (|| -> Result<()> {
            let mut off_times = Vec::new();
            for line in ui
                .get_review_off_times()
                .lines()
                .filter(|s| !s.trim().is_empty())
            {
                let (a, b) = line.split_once('/').ok_or_else(|| {
                    CoreError::Invalid("Enter each off-time as UTC start / end.".into())
                })?;
                off_times.push((parse_utc(a)?, parse_utc(b)?));
            }
            let report = SubmissionReport {
                name: Some(ui.get_review_name().trim().into()),
                email: Some(ui.get_review_email().trim().into()),
                address: Some(ui.get_review_address().trim().into()),
                club: Some(ui.get_review_club().trim().into()),
                participants: ui.get_review_participants().max(0) as u32,
                attest_rules: ui.get_review_attested(),
                off_times,
                bonuses: bonuses
                    .iter()
                    .filter(|b| b.quantity > 0)
                    .map(|b| BonusClaim {
                        code: b.code.to_string(),
                        quantity: b.quantity as u32,
                        evidence: b.evidence.to_string(),
                    })
                    .collect(),
            };
            state.request_report(
                report,
                match action {
                    1 => Some(true),
                    2 => Some(false),
                    _ => None,
                },
            )
        })();
        if let Err(error) = result {
            state.notice_kind = logger::application::NoticeKind::Info;
            state.notice = error.to_string();
        }
        render(&ui, &op, &state, &model, &mut row_ids.borrow_mut());
    });
    bind!(
        on_review_next,
        |ui: &AppWindow, state: &mut DesktopSession| {
            if let Some(id) = state
                .score
                .issues
                .iter()
                .filter(|i| i.blocking)
                .find_map(|i| i.contact_id)
            {
                state.begin_correction(id);
                ui.set_review_visible(false);
                ui.set_details_visible(true);
            }
        }
    );

    let weak = ui.as_weak();
    let operator = Rc::downgrade(&op);
    let session = state.clone();
    let model = rows.clone();
    let row_ids = ids.clone();
    ui.on_edit_contact(move |index| {
        let (Some(ui), Some(op)) = (weak.upgrade(), operator.upgrade()) else {
            return;
        };
        let mut state = session.borrow_mut();
        capture(&ui, &mut state);
        if let Some(id) = usize::try_from(index)
            .ok()
            .and_then(|i| row_ids.borrow().ids.get(i).copied())
        {
            state.begin_correction(id);
        }
        render(&ui, &op, &state, &model, &mut row_ids.borrow_mut());
    });
    let weak = ui.as_weak();
    let operator = Rc::downgrade(&op);
    let session = state.clone();
    let model = rows.clone();
    let row_ids = ids.clone();
    ui.on_change_frequency(move |value| {
        let (Some(ui), Some(op)) = (weak.upgrade(), operator.upgrade()) else {
            return false;
        };
        let legacy = {
            let state = session.borrow();
            state.config.is_none() && !state.is_general()
        };
        let Ok(hz) = FrequencyHz::parse_mhz(value.as_str()) else {
            ui.set_status(
                if !legacy {
                    "Enter a supported amateur-band frequency in MHz."
                } else {
                    "Enter a frequency from 14.000 to 14.350 MHz."
                }
                .into(),
            );
            ui.set_entry_message(ui.get_status());
            copy_to_operator(&ui, &op);
            return false;
        };
        if (legacy && !(14_000_000..=14_350_000).contains(&hz.get()))
            || (!legacy && contest::band_for(hz).is_none())
        {
            ui.set_status(
                if !legacy {
                    "Enter a supported amateur-band frequency in MHz."
                } else {
                    "Enter a frequency from 14.000 to 14.350 MHz."
                }
                .into(),
            );
            ui.set_entry_message(ui.get_status());
            copy_to_operator(&ui, &op);
            return false;
        }
        if session.borrow().locked() {
            return false;
        }
        ui.set_tuning((hz.get() as f64 - 14_000_000.0) as f32 / 1000.0);
        ui.set_frequency(frequency(hz).into());
        let mut state = session.borrow_mut();
        capture(&ui, &mut state);
        state.notice.clear();
        render(&ui, &op, &state, &model, &mut row_ids.borrow_mut());
        true
    });
    let weak = ui.as_weak();
    let operator = Rc::downgrade(&op);
    ui.on_set_cue(move |cue| {
        if let (Some(ui), Some(op)) = (weak.upgrade(), operator.upgrade()) {
            ui.set_cue(cue);
            copy_to_operator(&ui, &op);
        }
    });
    let weak = ui.as_weak();
    let operator = Rc::downgrade(&op);
    ui.on_show_operator(move || {
        if let (Some(ui), Some(op)) = (weak.upgrade(), operator.upgrade()) {
            let show = || -> std::result::Result<(), slint::PlatformError> {
                if op.borrow().is_none() {
                    *op.borrow_mut() = Some(OperatorWindow::new()?);
                }
                copy_to_operator(&ui, &op);
                op.borrow().as_ref().unwrap().show()
            };
            if let Err(error) = show() {
                ui.set_notification(
                    format!("Couldn't open the operator display.\nDetails: {error}").into(),
                );
            }
        }
    });
    let weak = ui.as_weak();
    let session = state.clone();
    ui.window().on_close_requested(move || {
        if let Some(ui) = weak.upgrade() {
            if ui.get_review_visible() && !session.borrow().locked() {
                ui.invoke_save_review(0);
                if !session.borrow().report_pending() {
                    session.borrow_mut().notice =
                        "Fix the review fields or close Review before quitting.".into();
                    return slint::CloseRequestResponse::KeepWindowShown;
                }
            }
            let mut state = session.borrow_mut();
            capture(&ui, &mut state);
            state.request_close();
        }
        slint::CloseRequestResponse::KeepWindowShown
    });
    let timer = slint::Timer::default();
    let weak = ui.as_weak();
    let operator = Rc::downgrade(&op);
    let session = state.clone();
    let model = rows.clone();
    let row_ids = ids.clone();
    let pump = Rc::new(move || {
        let (Some(ui), Some(op)) = (weak.upgrade(), operator.upgrade()) else {
            return;
        };
        let completed =
            catalog_download
                .borrow()
                .as_ref()
                .and_then(|pending| match pending.try_recv() {
                    Ok(result) => Some(result.map_err(|e| e.to_string())),
                    Err(std::sync::mpsc::TryRecvError::Empty) => None,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        Some(Err("Park download stopped. Please retry.".into()))
                    }
                });
        if let Some(result) = completed {
            *catalog_download.borrow_mut() = None;
            ui.set_park_catalog_busy(false);
            render_catalog_status(&ui, &catalog);
            match result {
                Ok(_) => {
                    ui.set_park_catalog_message("".into());
                    render_park_search(&ui, &catalog, false);
                }
                Err(error) => ui.set_park_catalog_message(error.into()),
            }
        }
        let mut state = session.borrow_mut();
        let before = (
            state.workflow_version,
            state.workspace.generation,
            state.locked(),
            state.retry_available(),
            state.storage_status().map(str::to_owned),
        );
        state.tick();
        let after = (
            state.workflow_version,
            state.workspace.generation,
            state.locked(),
            state.retry_available(),
            state.storage_status().map(str::to_owned),
        );
        if before != after || ui.get_entry_enabled() == state.locked() {
            render(&ui, &op, &state, &model, &mut row_ids.borrow_mut());
        }
        ui.set_utc(Utc::now().format("%H:%M:%S").to_string().into());
        ui.set_local_time(Local::now().format("%H:%M:%S").to_string().into());
        if state.closing && state.settled() {
            if let Some(op) = op.borrow().as_ref() {
                let _ = op.hide();
            }
            let _ = ui.hide();
            let _ = slint::quit_event_loop();
        }
    });
    let completed = pump.clone();
    ui.on_storage_completed(move || completed());
    let weak = ui.as_weak();
    state.borrow_mut().set_storage_completion_notifier(move || {
        let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_storage_completed());
    });
    // The timer also handles debounced drafts, scoring, and catalog downloads.
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(10),
        move || pump(),
    );
    ui.set_utc(Utc::now().format("%H:%M:%S").to_string().into());
    ui.set_local_time(Local::now().format("%H:%M:%S").to_string().into());
    Ok((
        ui,
        op.clone(),
        AppRuntime {
            _operator: op.clone(),
            state,
            #[cfg(test)]
            rows,
            #[cfg(test)]
            ids,
            _timer: timer,
            #[cfg(test)]
            cleanup: None,
        },
    ))
}

fn parse_utc(value: &str) -> Result<chrono::DateTime<Utc>> {
    if let Ok(time) = chrono::DateTime::parse_from_rfc3339(value.trim()) {
        return Ok(time.with_timezone(&Utc));
    }
    for format in ["%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M"] {
        if let Ok(time) = chrono::NaiveDateTime::parse_from_str(value.trim(), format) {
            return Ok(time.and_utc());
        }
    }
    Err(CoreError::Invalid(
        "Use UTC: YYYY-MM-DD HH:MM, with optional seconds.".into(),
    ))
}
fn bonus_rows() -> Vec<BonusRow> {
    [
        ("emergency", "Emergency power (per transmitter)"),
        ("media", "Media coverage"),
        ("public", "Public location"),
        ("table", "Information table"),
        ("sm-message", "Message to SM / SEC"),
        ("messages", "Messages handled (max 10)"),
        ("alternate", "Alternate power (5 contacts)"),
        ("bulletin", "W1AW bulletin"),
        ("education", "Education activity"),
        ("official", "Elected official visit"),
        ("agency", "Served agency visit"),
        ("web", "Online entry"),
        ("youth", "Youth operators"),
        ("social", "Social media"),
        ("safety", "Safety officer (class A)"),
        ("responsibility", "Site responsibilities"),
    ]
    .into_iter()
    .map(|(code, label)| BonusRow {
        code: code.into(),
        label: label.into(),
        help: match code {
            "sm-message" => "Message to the Section Manager or Section Emergency Coordinator.",
            "alternate" => "Make at least five contacts using alternate power.",
            "agency" => "A visit by a representative of an agency served by local ARES, such as emergency management or the Red Cross.",
            "web" => "Claim only after submitting the entry online. The app exports files; it does not submit them.",
            "youth" => "Youth must make contacts to qualify.",
            "safety" => "Designate a safety officer for class A and retain the required checklist.",
            "responsibility" => "Designated people cover setup through teardown, check hazards and safety, and act as visitor contacts. Retain the signed checklist.",
            _ => "Check the Field Day rules and retain supporting evidence. GOTA and satellite bonuses are not supported.",
        }.into(),
        quantity: 0,
        evidence: "".into(),
    })
    .collect()
}

#[cfg(test)]
pub fn create_test_app(
    session: DesktopSession,
) -> std::result::Result<(AppWindow, OperatorWindow, AppRuntime), slint::PlatformError> {
    let (ui, display, runtime) = create_app(session)?;
    let op = OperatorWindow::new()?;
    *display.borrow_mut() = Some(op.clone_strong());
    copy_to_operator(&ui, &display);
    Ok((ui, op, runtime))
}

fn render_catalog_status(ui: &AppWindow, catalog: &logger::parks::CatalogStore) {
    match catalog.version() {
        Ok(Some(v)) => {
            ui.set_park_catalog_ready(true);
            ui.set_park_catalog_status(
                format!(
                    "{} parks · cached {}",
                    v.records,
                    v.imported_at.split('T').next().unwrap_or(&v.imported_at)
                )
                .into(),
            );
        }
        Ok(None) => {
            ui.set_park_catalog_ready(false);
            ui.set_park_catalog_status("Download park list for offline search.".into());
        }
        Err(e) => {
            ui.set_park_catalog_ready(false);
            ui.set_park_catalog_status("Park list unavailable".into());
            ui.set_park_catalog_message(e.to_string().into());
        }
    }
}
fn render_park_search(ui: &AppWindow, catalog: &logger::parks::CatalogStore, selected: bool) {
    let query = ui.get_setup_location();
    match catalog.search(query.as_str(), 5) {
        Ok(parks) => {
            let exact = parks
                .iter()
                .find(|p| p.reference.eq_ignore_ascii_case(query.trim()) && p.active);
            if let Some(park) = exact {
                ui.set_setup_park_description(
                    format!("{} · {}", park.name, park.location_description)
                        .trim_end_matches(" · ")
                        .into(),
                );
                let choices = if park.locations.len() > 1 {
                    std::iter::once("Choose operating location".to_string())
                        .chain(park.locations.iter().cloned())
                        .collect()
                } else {
                    Vec::new()
                };
                if selected
                    || ui.get_setup_selected_park().as_str() != park.reference
                    || ui
                        .get_setup_park_regions()
                        .iter()
                        .map(|s| s.to_string())
                        .collect::<Vec<_>>()
                        != choices
                {
                    if park.locations.len() == 1 {
                        ui.set_setup_region(logger::parks::subdivision(&park.locations[0]).into());
                    } else if park.locations.len() > 1 {
                        ui.set_setup_region("".into());
                    }
                    ui.set_setup_park_region_index(0);
                }
                ui.set_setup_selected_park(park.reference.clone().into());
                ui.set_setup_park_regions(
                    Rc::new(VecModel::from(
                        choices
                            .into_iter()
                            .map(slint::SharedString::from)
                            .collect::<Vec<_>>(),
                    ))
                    .into(),
                );
            } else {
                ui.set_setup_park_description(if query.trim().is_empty() {
                    "".into()
                } else if parks.is_empty() {
                    "No matching park in the cached list.".into()
                } else {
                    "".into()
                });
                ui.set_setup_selected_park("".into());
                ui.set_setup_park_regions(Default::default());
                if query.trim().is_empty() {
                    ui.set_setup_region("".into());
                }
            }
            let rows = if exact.is_some() {
                Vec::new()
            } else {
                parks
                    .into_iter()
                    .map(|p| ParkResult {
                        reference: p.reference.into(),
                        name: p
                            .name
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ")
                            .into(),
                        location: p
                            .location_description
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ")
                            .into(),
                        active: p.active,
                    })
                    .collect()
            };
            ui.set_setup_park_results(Rc::new(VecModel::from(rows)).into());
        }
        Err(e) => ui.set_park_catalog_message(e.to_string().into()),
    }
}
