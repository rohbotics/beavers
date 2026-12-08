//! Adapter between existing contest workflow and the generic activity engine.
use super::*;
use crate::activity::{
    ActivityDefinition, ActivityEngine, Evaluation, EvaluationInput, LuaEngine, PackageSnapshot,
};
use serde_json::{json, Value};

pub fn bundled(contest: Contest) -> PackageSnapshot {
    let (id, script, rules_version, rules_source, start, end, title) = match contest {
        Contest::FieldDay => (
            "arrl.field-day.2026",
            include_str!("../../activities/field-day-2026.lua"),
            "2026-04",
            FD_RULES,
            fd_start(),
            fd_end(),
            "Field Day 2026",
        ),
        Contest::Pota => (
            "pota.activator.2026-11",
            include_str!("../../activities/pota-2026.lua"),
            "2026-11-12",
            POTA_RULES,
            fd_start(),
            fd_end(),
            "POTA activation",
        ),
        Contest::Cqp => (
            "cqp.2026",
            include_str!("../../activities/cqp-2026.lua"),
            "2026-07-19",
            CQP_RULES,
            cqp_start(),
            cqp_end(),
            "California QSO Party 2026",
        ),
    };
    let issues: BTreeMap<_,_> = ContactIssue::ALL.iter().map(|i| {
        let code = serde_json::to_value(i).unwrap().as_str().unwrap().to_owned();
        (code, json!({"message":i.message(),"review":i.needs_review(),"score":i.blocks_score(),"export":i.blocks_export()}))
    }).collect();
    let counties: BTreeMap<_, _> = COUNTIES.iter().copied().collect();
    let sections: BTreeMap<_, _> = crate::sections::SECTIONS.iter().copied().collect();
    let regions: BTreeMap<_, _> = regions().into_iter().map(|r| (r, true)).collect();
    let us: BTreeMap<_, _> = super::regions()
        .into_iter()
        .take(50)
        .map(|r| (r, true))
        .collect();
    let mut bands: Vec<_> = HF_BANDS
        .iter()
        .copied()
        .chain([
            ("6m", 50_000_000, 54_000_000),
            ("2m", 144_000_000, 148_000_000),
            ("1.25m", 222_000_000, 225_000_000),
            ("70cm", 420_000_000, 450_000_000),
            ("33cm", 902_000_000, 928_000_000),
            ("23cm", 1_240_000_000, 1_300_000_000),
        ])
        .collect();
    if contest == Contest::Pota {
        bands.extend_from_slice(WARC_BANDS);
    }
    let hf: BTreeMap<_, _> = HF_BANDS.iter().map(|(b, _, _)| (*b, true)).collect();
    let bonus_labels: BTreeMap<_, _> = [
        "emergency",
        "media",
        "public",
        "table",
        "sm-message",
        "messages",
        "alternate",
        "bulletin",
        "education",
        "official",
        "agency",
        "web",
        "youth",
        "social",
        "safety",
        "responsibility",
    ]
    .into_iter()
    .map(|c| (c, bonus_label(c)))
    .collect();
    PackageSnapshot::new_with_setup(id, format!("{}\n{script}",include_str!("../../activities/common.lua")), json!({
        "cqp":contest==Contest::Cqp,"title":title,"rules_version":rules_version,"rules_source":rules_source,
        "start":start.timestamp_nanos_opt().unwrap(),"finish":end.timestamp_nanos_opt().unwrap(),
        "issues":issues,"counties":counties,"sections":sections,"regions":regions,"us":us,"bands":bands,"hf":hf,"bonus_labels":bonus_labels,
    })).expect("bundled package must fit the API limits")
}
fn invalid(e: impl std::fmt::Display) -> CoreError {
    CoreError::Invalid(e.to_string())
}
fn settings(config: &ContestConfig) -> Result<Value> {
    let mut value = json!({
        "contest": config.contest,
        "year": config.year,
        "rules_version": config.rules_version,
        "rules_source": config.rules_source,
        "callsign": config.callsign,
        "category": config.category,
        "location": config.location,
        "station_region": config.station_region,
        "power_watts": config.power_watts,
        "power_source": config.power_source,
        "operators": config.operators,
        "logger": config.logger,
        "name": config.name,
        "email": config.email,
        "address": config.address,
        "club": config.club,
        "late_setup": config.late_setup,
        "operating_start": config.operating_start.timestamp_nanos_opt()
            .ok_or_else(|| invalid("Operating start is outside the supported timestamp range."))?,
    });
    if let Some(snapshot) = &config.park_snapshot {
        value["park_snapshot"] = serde_json::to_value(snapshot)?;
    }
    Ok(value)
}
pub fn describe(config: &ContestConfig) -> Result<crate::activity::Description> {
    LuaEngine::default()
        .describe(
            config
                .package
                .as_ref()
                .ok_or_else(|| invalid("No Lua package."))?,
        )
        .map_err(invalid)
}
pub fn validate(config: &ContestConfig) -> Result<()> {
    let package = config
        .package
        .as_ref()
        .ok_or_else(|| invalid("No Lua package."))?
        .clone();
    let expected_id = match config.contest {
        Contest::FieldDay => "arrl.field-day.2026",
        Contest::Cqp => "cqp.2026",
        Contest::Pota => "pota.activator.2026-11",
    };
    if package.id != expected_id {
        return Err(invalid("Contest package identity mismatch."));
    }
    let issues = LuaEngine::default()
        .validate_settings(&ActivityDefinition {
            package,
            settings: settings(config)?,
        })
        .map_err(invalid)?;
    if let Some(i) = issues.first() {
        return Err(if i.code == "unsupported" {
            CoreError::Unsupported(i.message.clone())
        } else {
            invalid(&i.message)
        });
    }
    Ok(())
}
/// Evaluate the log and build its submission mappings.
pub fn evaluate(
    config: &ContestConfig,
    contacts: &[EffectiveContact],
    report: &SubmissionReport,
) -> Result<Evaluation> {
    evaluate_for(config, contacts, report, EvaluationPurpose::Export)
}

enum EvaluationPurpose {
    Score,
    Export,
}

fn evaluate_for(
    config: &ContestConfig,
    contacts: &[EffectiveContact],
    report: &SubmissionReport,
    purpose: EvaluationPurpose,
) -> Result<Evaluation> {
    let mut report_value = serde_json::to_value(report)?;
    if matches!(purpose, EvaluationPurpose::Score) {
        report_value["include_export_plans"] = json!(false);
    }
    let times: Vec<_> = report
        .off_times
        .iter()
        .map(|(a, b)| {
            Ok((
                a.timestamp_nanos_opt()
                    .ok_or_else(|| invalid("Off-time is outside the supported timestamp range."))?,
                b.timestamp_nanos_opt()
                    .ok_or_else(|| invalid("Off-time is outside the supported timestamp range."))?,
            ))
        })
        .collect::<Result<_>>()?;
    report_value["off_times"] = json!(times);
    if config.contest == Contest::Pota {
        report_value["as_of_utc"] = json!(Utc::now().format("%Y-%m-%d").to_string());
    }
    for bonus in report_value["bonuses"].as_array_mut().unwrap() {
        bonus["has_evidence"] = json!(!bonus["evidence"].as_str().unwrap().trim().is_empty());
    }
    if contacts
        .iter()
        .filter_map(|c| c.snapshot.as_ref())
        .any(|q| q.occurred_at.timestamp_nanos_opt().is_none())
    {
        return Err(invalid(
            "Contact time is outside the supported activity timestamp range.",
        ));
    }
    let input = EvaluationInput::from_effective(settings(config)?, contacts, report_value);
    LuaEngine::default()
        .evaluate(
            config
                .package
                .as_ref()
                .ok_or_else(|| invalid("No Lua package."))?,
            &input,
        )
        .map_err(invalid)
}
pub fn score(
    config: &ContestConfig,
    contacts: &[EffectiveContact],
    report: &SubmissionReport,
) -> Result<Score> {
    let evaluation = evaluate_for(config, contacts, report, EvaluationPurpose::Score)?;
    if config.contest != Contest::Pota && evaluation.score.is_none() {
        return Err(invalid("Contest package returned no score."));
    }
    score_from_evaluation(contacts, evaluation)
}
pub fn score_from_evaluation(
    contacts: &[EffectiveContact],
    evaluation: Evaluation,
) -> Result<Score> {
    let by_id: BTreeMap<_, _> = contacts.iter().map(|q| (q.identity.id, q)).collect();
    let totals = evaluation.score.unwrap_or(crate::activity::ScoreTotals {
        credited_qsos: evaluation.contacts.iter().map(|r| r.credits).sum(),
        points: 0,
        multiplier: 0,
        bonus: 0,
        total: 0,
    });
    let mut out = Score {
        progress: evaluation.progress,
        counted_qsos: totals.credited_qsos,
        points: totals.points,
        multipliers: totals.multiplier,
        bonus_points: totals.bonus,
        claimed: totals.total,
        ..Score::default()
    };
    for i in evaluation.issues {
        out.issues.push(ReviewIssue {
            contact_id: i.contact_id,
            message: i.message,
            blocking: i.needs_review,
        });
    }
    for row in evaluation.contacts {
        if row.duplicate {
            out.duplicates.insert(row.contact_id);
        }
        for key in row.duplicate_keys {
            out.worked.entry(key).or_default().insert(row.contact_id);
        }
        out.multiplier_keys.extend(row.multiplier_keys);
        if row.credits > 0 {
            let q = by_id
                .get(&row.contact_id)
                .and_then(|q| q.snapshot.as_ref())
                .ok_or_else(|| invalid("Unknown contact in score."))?;
            *out.by_band_mode
                .entry((
                    q.band.as_str().into(),
                    mode_group(&q.radio_mode).unwrap_or("?").into(),
                ))
                .or_default() += row.credits;
        }
    }
    Ok(out)
}

pub fn inspect(
    config: &ContestConfig,
    snapshot: &ContactSnapshot,
) -> Result<Vec<crate::activity::Issue>> {
    let q = facts(snapshot);
    let issues = LuaEngine::default()
        .inspect_contact(
            &ActivityDefinition {
                package: config
                    .package
                    .as_ref()
                    .ok_or_else(|| invalid("No Lua package."))?
                    .clone(),
                settings: settings(config)?,
            },
            &q,
        )
        .map_err(invalid)?;
    Ok(issues)
}
pub fn contact_issues(
    config: &ContestConfig,
    snapshot: &ContactSnapshot,
) -> Result<Vec<ContactIssue>> {
    inspect(config, snapshot)?
        .into_iter()
        .map(|i| serde_json::from_value(json!(i.code)).map_err(invalid))
        .collect()
}

fn facts(snapshot: &ContactSnapshot) -> crate::activity::ContactFacts {
    let id = ContactId::from_uuid(uuid::Uuid::nil());
    crate::activity::ContactFacts {
        id,
        occurred_at: snapshot.occurred_at.timestamp(),
        utc_date: snapshot.occurred_at.format("%Y-%m-%d").to_string(),
        occurred_at_nanos: snapshot.occurred_at.timestamp_subsec_nanos(),
        callsign: snapshot.callsign.clone(),
        normalized_callsign: norm(&snapshot.callsign),
        normalized_mode: norm(match &snapshot.radio_mode {
            RadioMode::Usb => "USB",
            RadioMode::Lsb => "LSB",
            RadioMode::Cw => "CW",
            RadioMode::Data => "Data",
            RadioMode::Other(v) => v,
        }),
        normalized_received: snapshot
            .received
            .iter()
            .map(|(k, v)| (k.clone(), norm(v)))
            .collect(),
        frequency_hz: snapshot.frequency.get(),
        band: snapshot.band.as_str().into(),
        mode: match &snapshot.radio_mode {
            RadioMode::Usb => "USB",
            RadioMode::Lsb => "LSB",
            RadioMode::Cw => "CW",
            RadioMode::Data => "Data",
            RadioMode::Other(v) => v,
        }
        .into(),
        mode_kind: match &snapshot.radio_mode {
            RadioMode::Usb => "usb",
            RadioMode::Lsb => "lsb",
            RadioMode::Cw => "cw",
            RadioMode::Data => "data",
            RadioMode::Other(_) => "other",
        }
        .into(),
        sent: snapshot.sent.clone(),
        received: snapshot.received.clone(),
        notes: snapshot.notes.clone(),
        uncertain: snapshot.uncertain,
        excluded: snapshot.excluded,
        conflicted: false,
    }
}

pub fn duplicate_keys(
    config: &ContestConfig,
    snapshot: &ContactSnapshot,
) -> Result<Option<Vec<Vec<String>>>> {
    LuaEngine::default()
        .duplicate_keys(
            &ActivityDefinition {
                package: config
                    .package
                    .as_ref()
                    .ok_or_else(|| invalid("No activity package."))?
                    .clone(),
                settings: settings(config)?,
            },
            &facts(snapshot),
        )
        .map_err(invalid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cqp_builds_cabrillo_rows_only_for_export() {
        let config = ContestConfig::cqp("K6TEST", "SCLA");
        let id = ContactId::new();
        let revision = RevisionId::new();
        let contact = EffectiveContact {
            identity: ContactIdentity {
                id,
                session_id: SessionId::new(),
                owner_station_id: StationId::new(),
                initial_revision_id: revision,
            },
            selected_revision: revision,
            heads: vec![revision],
            resolver_version: RESOLVER_VERSION,
            snapshot: Some(ContactSnapshot {
                occurred_at: cqp_start(),
                callsign: "W1AW".into(),
                sent: Exchange::from([
                    ("serial".into(), "001".into()),
                    ("location".into(), "SCLA".into()),
                    ("operator".into(), "K6TEST".into()),
                    ("logger".into(), "K6TEST".into()),
                ]),
                received: Exchange::from([
                    ("serial".into(), "0007".into()),
                    ("location".into(), "SCLA/SMAT".into()),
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
            }),
        };
        let contacts = [contact];
        let report = SubmissionReport::default();
        let scored = evaluate_for(&config, &contacts, &report, EvaluationPurpose::Score).unwrap();
        let mut exported = evaluate(&config, &contacts, &report).unwrap();

        assert!(scored.exports.is_empty());
        let cabrillo = exported
            .exports
            .iter()
            .find(|plan| plan.kind == crate::activity::ExportKind::Cabrillo)
            .unwrap();
        assert_eq!(cabrillo.rows.len(), 2);
        assert_eq!(cabrillo.rows[0]["received_serial"], "0007");
        exported.exports.clear();
        assert_eq!(scored, exported);
    }
}
