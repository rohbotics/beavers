use super::*;
use crate::activity::{FieldKind, FieldSpec};

pub(super) struct EntryProfile {
    pub fields: Vec<FieldSpec>,
    pub serial_required: bool,
}

impl EntryProfile {
    pub fn load(config: Option<&ContestConfig>, general: bool) -> Result<Self> {
        if let Some(config) = config.filter(|config| config.package.is_some()) {
            let description = contest::lua::describe(config)?;
            let mut keys = std::collections::BTreeSet::new();
            if description
                .received_fields
                .iter()
                .any(|field| field.key.is_empty() || !keys.insert(&field.key))
            {
                return Err(CoreError::Invalid(
                    "Received field keys must be nonempty and unique.".into(),
                ));
            }
            return Ok(Self {
                fields: description.received_fields,
                serial_required: description.serial_required,
            });
        }

        let serial_required = config.is_some_and(|c| c.contest == Contest::Cqp);
        let fields: &[_] = if general {
            &[("rst_received", "Received report", "59")]
        } else if serial_required {
            &[
                ("serial", "Serial", "123"),
                ("location", "Location", "SCLA"),
            ]
        } else {
            &[("class", "Class", "2A"), ("section", "Section", "SCV")]
        };

        Ok(Self {
            fields: fields
                .iter()
                .map(|&(key, label, example)| FieldSpec {
                    key: key.into(),
                    label: label.into(),
                    kind: FieldKind::Text,
                    required: !general,
                    help: String::new(),
                    example: example.into(),
                    choices: Vec::new(),
                })
                .collect(),
            serial_required,
        })
    }
}

/// Input and readback behavior for region-code fields used by existing packages.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ExchangeReadback {
    Text,
    Section,
    Location,
}

impl ExchangeReadback {
    pub fn for_key(key: &str) -> Self {
        match key {
            "section" => Self::Section,
            "location" => Self::Location,
            _ => Self::Text,
        }
    }
}

pub fn exchange_entry_value<'a>(key: &str, value: &'a str) -> std::borrow::Cow<'a, str> {
    if key == "class" && value.bytes().any(|byte| byte.is_ascii_lowercase()) {
        std::borrow::Cow::Owned(value.to_ascii_uppercase())
    } else {
        std::borrow::Cow::Borrowed(value)
    }
}

pub fn exchange_suggestions(key: &str, value: &str) -> Vec<(&'static str, &'static str)> {
    match ExchangeReadback::for_key(key) {
        ExchangeReadback::Section => crate::sections::suggestions(value),
        ExchangeReadback::Location => contest::location_suggestions(value),
        ExchangeReadback::Text => Vec::new(),
    }
}

pub fn exchange_readback(key: &str, value: &str) -> String {
    match ExchangeReadback::for_key(key) {
        ExchangeReadback::Section => match crate::sections::name(value) {
            "Unknown" => "Unknown code".into(),
            name => name.into(),
        },
        ExchangeReadback::Location => contest::locations(value)
            .iter()
            .map(|code| {
                contest::county(code).unwrap_or_else(|| {
                    if contest::regions().contains(&code.as_str()) {
                        code
                    } else {
                        "Unknown code"
                    }
                })
            })
            .collect::<Vec<_>>()
            .join(", "),
        ExchangeReadback::Text => String::new(),
    }
}

impl DesktopSession {
    pub fn received_fields(&self) -> &[FieldSpec] {
        &self.entry_profile.fields
    }

    pub fn serial_required(&self) -> bool {
        self.entry_profile.serial_required
    }

    pub fn received_exchange_text(&self, received: &Exchange) -> String {
        self.received_fields()
            .iter()
            .filter_map(|field| received.get(&field.key))
            .map(|value| normalized(value))
            .filter(|value| !value.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub fn exchange_field_status(&self, key: &str) -> String {
        let Some(config) = self.config.as_ref().filter(|c| c.contest == Contest::Cqp) else {
            return String::new();
        };
        if key != "location" || self.score.multipliers >= 58 {
            return String::new();
        }
        let value = self.entry().received.get(key).map_or("", String::as_str);
        let potential = contest::locations(value)
            .into_iter()
            .filter_map(|loc| {
                let key = if config.is_ca() && contest::county(&loc).is_some() {
                    "CA".into()
                } else {
                    loc
                };
                (key != "DX"
                    && (contest::county(&key).is_some()
                        || contest::regions().contains(&key.as_str()))
                    && !self.score.multiplier_keys.contains(&key))
                .then_some(key)
            })
            .collect::<Vec<_>>()
            .join(", ");
        if potential.is_empty() {
            potential
        } else {
            format!("New multiplier: {potential}")
        }
    }

    pub fn duplicate_preview(&self, frequency: FrequencyHz, mode: RadioMode) -> bool {
        let draft = self.entry();
        let callsign = normalized(&draft.callsign);
        if callsign.is_empty() {
            return false;
        }
        let original = self.original();
        let frequency = original.map_or(frequency, |q| q.frequency);
        let Some(band) = contest::band_for(frequency) else {
            return false;
        };
        let mode = original.map_or(mode, |q| q.radio_mode.clone());
        let editing = self.editing();
        let Some(config) = &self.config else {
            return self.contacts.iter().any(|contact| {
                Some(contact.identity.id) != editing
                    && contact.snapshot.as_ref().is_some_and(|q| {
                        normalized(&q.callsign) == callsign
                            && contest::mode_group(&q.radio_mode) == contest::mode_group(&mode)
                            && q.band.as_str() == band
                    })
            });
        };
        let keys = if config.package.is_some() {
            let snapshot = ContactSnapshot {
                occurred_at: original.map_or_else(Utc::now, |q| q.occurred_at),
                callsign: callsign.clone(),
                sent: self.sent_exchange(),
                received: draft.received.clone(),
                frequency,
                band: Band::new(band).expect("known band"),
                radio_mode: mode.clone(),
                attribution: Attribution {
                    radio_operator: None,
                    logger: None,
                },
                notes: draft.notes.clone(),
                uncertain: draft.uncertain,
                excluded: draft.excluded,
            };
            match contest::lua::duplicate_keys(config, &snapshot) {
                Ok(Some(keys)) => keys,
                Ok(None) => legacy_keys(config.contest, draft, &callsign, band, &mode),
                Err(_) => return false,
            }
        } else {
            legacy_keys(config.contest, draft, &callsign, band, &mode)
        };
        !keys.is_empty() && keys.iter().all(|key| self.worked_key(key, editing))
    }
}

fn legacy_keys(
    contest: Contest,
    draft: &Draft,
    callsign: &str,
    band: &str,
    mode: &RadioMode,
) -> Vec<Vec<String>> {
    if contest == Contest::Pota {
        return Vec::new();
    }
    let location = if contest == Contest::Cqp {
        contest::locations(draft.received.get("location").map_or("", String::as_str))
    } else {
        vec![String::new()]
    };
    location
        .into_iter()
        .map(|location| {
            let county = if contest::county(&location).is_some() {
                location
            } else {
                String::new()
            };
            vec![
                callsign.into(),
                band.into(),
                contest::mode_group(mode).unwrap_or("?").into(),
                county,
            ]
        })
        .collect()
}
