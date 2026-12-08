use super::*;

#[derive(Clone, Debug)]
pub struct ExportFile {
    pub name: String,
    pub bytes: Vec<u8>,
}
/// Generate reviewable local artifacts. Never uploads or contacts an organizer.
pub fn export_bundle(
    config: &ContestConfig,
    contacts: &[EffectiveContact],
    report: &SubmissionReport,
) -> Result<Vec<ExportFile>> {
    if config.contest == Contest::Pota {
        return pota_bundle(config, contacts, report);
    }
    config.validate()?;
    if !report.attest_rules {
        return Err(CoreError::Invalid(
            "Review the log and tick “I've reviewed this log” before exporting.".into(),
        ));
    }
    let evaluation = config
        .package
        .as_ref()
        .map(|_| lua::evaluate(config, contacts, report))
        .transpose()?;
    if evaluation.as_ref().is_some_and(|e| e.score.is_none()) {
        return Err(CoreError::Invalid(
            "Contest package returned no score.".into(),
        ));
    }
    let result = if let Some(evaluation) = &evaluation {
        lua::score_from_evaluation(contacts, evaluation.clone())?
    } else {
        score(config, contacts, report)
    };
    let plan = evaluation.as_ref().and_then(|e| {
        e.exports.iter().find(|p| {
            p.kind
                == if config.contest == Contest::Cqp {
                    crate::activity::ExportKind::Cabrillo
                } else {
                    crate::activity::ExportKind::Worksheet
                }
        })
    });
    if evaluation.is_some() && plan.is_none() {
        return Err(CoreError::Invalid(
            "Activity package has no contest export mapping.".into(),
        ));
    }
    if let Some(plan) = plan {
        for (field, value) in &plan.fields {
            token(field, value, 64)?;
        }
    }
    if contacts.iter().any(EffectiveContact::conflicted)
        || result
            .issues
            .iter()
            .any(|i| i.blocking && i.contact_id.is_none())
    {
        return Err(CoreError::Invalid(
            "Resolve the log issues before exporting.".into(),
        ));
    }
    let name = report.name.as_deref().unwrap_or(&config.name);
    let email = report.email.as_deref().unwrap_or(&config.email);
    let address = report.address.as_deref().unwrap_or(&config.address);
    let club = report.club.as_deref().unwrap_or(&config.club);
    if name.trim().is_empty() || email.trim().is_empty() || address.trim().is_empty() {
        return Err(CoreError::Invalid(
            "Enter a name, email and postal address to export contest files.".into(),
        ));
    }
    if !email.contains('@') || email.chars().any(char::is_whitespace) {
        return Err(CoreError::Invalid("Enter a valid email address.".into()));
    }
    for (field, value) in [
        ("Name", name),
        ("Email", email),
        ("Postal address", address),
        ("Club", club),
    ] {
        if value.contains(['\r', '\n']) {
            return Err(CoreError::Invalid(format!("{field}: use a single line.")));
        }
        if config.contest == Contest::Cqp && !value.is_ascii() {
            return Err(CoreError::Invalid(format!(
                "{field}: Cabrillo requires ASCII characters."
            )));
        }
    }
    if config.contest == Contest::FieldDay {
        let (_, class) = fd_class(&config.category).unwrap();
        if report.participants == 0
            || (class == 'A' && report.participants < 3)
            || (class == 'B' && report.participants > 2)
        {
            return Err(CoreError::Invalid(
                "Check the participant count for this Field Day class.".into(),
            ));
        }
    }
    for contact in contacts {
        if let Some(q) = &contact.snapshot {
            if q.excluded {
                continue;
            }
            if evaluation.as_ref().map_or_else(
                || contact_issues(config, q).iter().any(|i| i.blocks_export()),
                |e| {
                    e.issues
                        .iter()
                        .any(|i| i.contact_id == Some(contact.identity.id) && i.blocks_export)
                },
            ) {
                return Err(CoreError::Invalid("Fix the band, mode or operator details before exporting, or mark the contact “Don't score”.".into()));
            }
        }
    }
    let mut files = Vec::new();
    let mut sorted: Vec<_> = contacts.iter().filter(|c| c.snapshot.is_some()).collect();
    sorted.sort_by_key(|c| (c.snapshot.as_ref().unwrap().occurred_at, c.identity.id));
    match config.contest {
        Contest::Pota => unreachable!(),
        Contest::FieldDay => {
            let mut rows = Vec::new();
            for c in &sorted {
                let q = c.snapshot.as_ref().unwrap();
                if !q.excluded {
                    rows.push((
                        q.band.as_str().to_string(),
                        plan.and_then(|p| {
                            p.rows
                                .iter()
                                .find(|r| r.get("contact_id") == Some(&c.identity.id.to_string()))
                        })
                        .and_then(|r| r.get("mode"))
                        .cloned()
                        .unwrap_or_else(|| {
                            mode_group(&q.radio_mode).unwrap_or("UNKNOWN").to_string()
                        }),
                        norm(&q.callsign),
                        q.occurred_at,
                    ));
                }
            }
            rows.sort();
            let mut sheet = "BAND\tMODE\tCALLSIGN\tUTC\n".to_string();
            for (band, mode, call, time) in rows {
                token("Callsign", &call, 13)?;
                sheet.push_str(&format!("{band}\t{mode}\t{call}\t{}\n", time.to_rfc3339()));
            }
            files.push(file("field-day-dupe-sheet.tsv", sheet));
            let mut summary=format!("ARRL FIELD DAY 2026 — SUMMARY WORKSHEET\nCall: {}\nClass: {}\nSection: {}\nParticipants: {}\nMaximum power used: {} W\nPower source: {:?}\nStart time (UTC): {}\nLate setup (27-hour operation): {}\nQSO points: {}\nPower multiplier: {}\nBonus points: {}\nClaimed score: {}\n\nBAND / MODE / COUNT\n",config.callsign,config.category,config.location,report.participants,config.power_watts,config.power_source,config.operating_start,config.late_setup,result.points,result.multipliers,result.bonus_points,result.claimed);
            for ((band, mode), count) in &result.by_band_mode {
                summary.push_str(&format!("{band} {mode} {count}\n"));
            }
            summary.push_str(&format!("\nName: {name}\nEmail: {email}\nPostal address: {address}\nClub: {club}\nOperators: {}\nLogger: {}\n",config.operators.join(", "),config.logger));
            summary.push_str("\nBONUS CLAIMS — attach supporting evidence\n");
            for b in &report.bonuses {
                summary.push_str(&format!("{} x {}: {}\n", b.code, b.quantity, b.evidence));
            }
            summary.push_str("\nEnter these totals on the ARRL Field Day website. Upload the dupe sheet and bonus evidence. This worksheet isn't the official entry form. GOTA and satellite contacts aren't included.\nhttps://field-day.arrl.org/fdentry.php\n");
            files.push(file("field-day-summary.txt", summary));
        }
        Contest::Cqp => {
            let mut log=format!("START-OF-LOG: 3.0\nCREATED-BY: Logger {}\nCONTEST: CA-QSO-PARTY\nCALLSIGN: {}\nCATEGORY-OPERATOR: {}\nCATEGORY-ASSISTED: {}\nCATEGORY-BAND: ALL\nCATEGORY-MODE: MIXED\nCATEGORY-POWER: {}\nCATEGORY-STATION: FIXED\nCATEGORY-TRANSMITTER: ONE\nLOCATION: {}\nCLAIMED-SCORE: {}\nOPERATORS: {}\nNAME: {}\nEMAIL: {}\nADDRESS: {}\nCLUB: {}\n",env!("CARGO_PKG_VERSION"),config.callsign,plan.and_then(|p|p.fields.get("CATEGORY-OPERATOR")).map(String::as_str).unwrap_or(if config.category=="MS"{"MULTI-OP"}else{"SINGLE-OP"}),plan.and_then(|p|p.fields.get("CATEGORY-ASSISTED")).map(String::as_str).unwrap_or(if config.category=="SO"{"NON-ASSISTED"}else{"ASSISTED"}),if config.power_watts<=5{"QRP"}else if config.power_watts<=100{"LOW"}else{"HIGH"},config.location,result.claimed,config.operators.join(" "),name,email,address,club);
            for (start, end) in &report.off_times {
                log.push_str(&format!(
                    "OFFTIME: {} {}\n",
                    start.format("%Y-%m-%d %H%M"),
                    end.format("%Y-%m-%d %H%M")
                ));
            }
            for c in sorted {
                let q = c.snapshot.as_ref().unwrap();
                let call = norm(&q.callsign);
                token("Callsign", &call, 13)?;
                if !valid_call(&call) {
                    return Err(CoreError::Invalid("Correct the callsign for Cabrillo export. ADIF can preserve the text as entered.".into()));
                }
                let sent_serial = q.sent.get("serial").map_or("", String::as_str);
                token("Sent serial", sent_serial, 6)?;
                let received_serial = get(q, "serial");
                token("Received serial", received_serial, 6)?;
                let mut locs = locations(get(q, "location"));
                if locs.is_empty() {
                    locs.push(String::new());
                }
                let mapped: Vec<_> = if let Some(plan) = plan {
                    plan.rows
                        .iter()
                        .filter(|r| r.get("contact_id") == Some(&c.identity.id.to_string()))
                        .map(|r| (r.get("location").cloned().unwrap_or_default(), Some(r)))
                        .collect()
                } else {
                    locs.into_iter().map(|loc| (loc, None)).collect()
                };
                if mapped.is_empty() {
                    return Err(CoreError::Invalid(
                        "Activity export mapping omitted a contact.".into(),
                    ));
                }
                for (location, mapping) in mapped {
                    let sent_serial = mapping
                        .and_then(|r| r.get("sent_serial"))
                        .map_or(sent_serial, String::as_str);
                    let received_serial = mapping
                        .and_then(|r| r.get("received_serial"))
                        .map_or(received_serial, String::as_str);
                    token("Sent serial", sent_serial, 6)?;
                    token("Received serial", received_serial, 6)?;
                    token("Location", &location, 4)?;
                    let mode = mode_group(&q.radio_mode).ok_or_else(|| {
                        CoreError::Invalid(
                            "Choose a supported mode before exporting Cabrillo.".into(),
                        )
                    })?;
                    let mode = mapping
                        .and_then(|r| r.get("mode"))
                        .map_or(mode, String::as_str);
                    token("Mode", mode, 2)?;
                    // CQP has no RST columns. County-line contacts expand to one
                    // line per county, retaining the same sent/received serial.
                    log.push_str(&format!(
                        "{}: {:5} {:2} {} {} {:13} {:6} {:4} {:13} {:6} {:4}\n",
                        if q.excluded { "X-QSO" } else { "QSO" },
                        q.frequency.get() / 1000,
                        mode,
                        q.occurred_at.format("%Y-%m-%d"),
                        q.occurred_at.format("%H%M"),
                        config.callsign,
                        sent_serial,
                        config.location,
                        call,
                        received_serial,
                        location
                    ));
                }
            }
            log.push_str("END-OF-LOG:\n");
            files.push(file("cqp.log", log));
        }
    }
    files.push(file("contacts.adi", adif(config, contacts)?));
    files.push(file("review.txt", result.review_text()));
    let manifest = serde_json::json!({"engine_version":config.engine_version(),"configuration":config,"report":report,"selected_revisions":contacts.iter().map(|c|(c.identity.id,c.selected_revision)).collect::<Vec<_>>(),"qso_points":result.points,"multipliers":result.multipliers,"bonus_points":result.bonus_points,"claimed_score":result.claimed});
    files.push(ExportFile {
        name: "manifest.json".into(),
        bytes: canonical_bytes(&manifest)?,
    });
    Ok(files)
}
fn file(name: &str, text: String) -> ExportFile {
    ExportFile {
        name: name.into(),
        bytes: text.into_bytes(),
    }
}
fn token(field: &str, value: &str, max: usize) -> Result<()> {
    if value.len() > max
        || !value.is_ascii()
        || value.chars().any(char::is_whitespace)
        || value.chars().any(char::is_control)
    {
        Err(CoreError::Invalid(format!("{field} {value:?} does not fit the export. Use at most {max} ASCII characters, without spaces or control characters.")))
    } else {
        Ok(())
    }
}
fn ascii_json<T: Serialize>(value: &T) -> Result<String> {
    let mut out = String::new();
    for c in serde_json::to_string(value)?.chars() {
        if c.is_ascii() {
            out.push(c)
        } else {
            let mut buffer = [0; 2];
            for unit in c.encode_utf16(&mut buffer) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        }
    }
    Ok(out)
}
pub fn adif(config: &ContestConfig, contacts: &[EffectiveContact]) -> Result<String> {
    fn field(name: &str, value: &str) -> String {
        format!("<{name}:{}>{value}", value.len())
    }
    let mut out = "<ADIF_VER:5>3.1.4<PROGRAMID:6>Logger<EOH>\n".to_string();
    for c in contacts {
        let Some(q) = &c.snapshot else { continue };
        out.push_str(&field("CALL", &norm(&q.callsign)));
        out.push_str(&field("STATION_CALLSIGN", &config.callsign));
        out.push_str(&field(
            "QSO_DATE",
            &q.occurred_at.format("%Y%m%d").to_string(),
        ));
        out.push_str(&field(
            "TIME_ON",
            &q.occurred_at.format("%H%M%S").to_string(),
        ));
        out.push_str(&field(
            "FREQ",
            &format!(
                "{}.{:06}",
                q.frequency.get() / 1_000_000,
                q.frequency.get() % 1_000_000
            ),
        ));
        out.push_str(&field("BAND", q.band.as_str()));
        match &q.radio_mode {
            RadioMode::Cw => out.push_str(&field("MODE", "CW")),
            RadioMode::Usb | RadioMode::Lsb => out.push_str(&field("MODE", "SSB")),
            RadioMode::Other(value) => match norm(value).as_str() {
                "FM" => out.push_str(&field("MODE", "FM")),
                "AM" => out.push_str(&field("MODE", "AM")),
                "RTTY" => out.push_str(&field("MODE", "RTTY")),
                "FT8" | "FT4" => {
                    out.push_str(&field("MODE", "MFSK"));
                    out.push_str(&field("SUBMODE", &norm(value)));
                }
                "PSK31" => {
                    out.push_str(&field("MODE", "PSK"));
                    out.push_str(&field("SUBMODE", "PSK31"));
                }
                _ => {}
            },
            RadioMode::Data => {}
        }
        if let Some(serial) = q.sent.get("serial").filter(|s| positive_serial(s)) {
            out.push_str(&field("STX", serial));
        }
        if let Some(serial) = q.received.get("serial").filter(|s| positive_serial(s)) {
            out.push_str(&field("SRX", serial));
        }
        if config.contest == Contest::Pota {
            out.push_str(&field("MY_SIG", "POTA"));
            out.push_str(&field("MY_SIG_INFO", &config.location));
            if let Some(op) = q.sent.get("operator") {
                out.push_str(&field("OPERATOR", op));
            }
        } else {
            out.push_str(&field(
                "CONTEST_ID",
                match config.contest {
                    Contest::FieldDay => "ARRL-FIELD-DAY",
                    Contest::Cqp => "CA-QSO-PARTY",
                    Contest::Pota => unreachable!(),
                },
            ));
        }
        out.push_str(&field("APP_LOGGER_CONTACT_ID", &c.identity.id.to_string()));
        out.push_str(&field("APP_LOGGER_SNAPSHOT", &ascii_json(q)?));
        out.push_str("<EOR>\n");
    }
    Ok(out)
}

/// Encode a structured activity ADIF plan; no park eligibility or scoring rules
/// live in this writer. Raw source snapshots accompany every generated record.
fn mapped_adif(
    contacts: &[EffectiveContact],
    plan: &crate::activity::ExportPlan,
) -> Result<String> {
    let mut out = "<ADIF_VER:5>3.1.4<PROGRAMID:6>Logger<EOH>\n".to_string();
    let by_id: BTreeMap<_, _> = contacts
        .iter()
        .map(|c| (c.identity.id.to_string(), c))
        .collect();
    for row in &plan.rows {
        let c = row
            .get("contact_id")
            .and_then(|id| by_id.get(id))
            .ok_or_else(|| CoreError::Invalid("Unknown contact in activity export.".into()))?;
        let q = c
            .snapshot
            .as_ref()
            .ok_or_else(|| CoreError::Invalid("Deleted contact in activity export.".into()))?;
        let mut fields = BTreeMap::from([
            ("CALL".to_string(), norm(&q.callsign)),
            (
                "QSO_DATE".into(),
                q.occurred_at.format("%Y%m%d").to_string(),
            ),
            ("TIME_ON".into(), q.occurred_at.format("%H%M%S").to_string()),
            ("BAND".into(), q.band.as_str().to_uppercase()),
            (
                "FREQ".into(),
                format!(
                    "{}.{:06}",
                    q.frequency.get() / 1_000_000,
                    q.frequency.get() % 1_000_000
                ),
            ),
        ]);
        fields.extend(
            row.iter()
                .filter(|(k, _)| k.as_str() != "contact_id")
                .map(|(k, v)| (k.clone(), v.clone())),
        );
        // Map modern digital submodes to standard ADIF mode/submode pairs.
        if let Some(mode) = fields.get("MODE").cloned() {
            match mode.as_str() {
                "FT8" | "FT4" => {
                    fields.insert("MODE".into(), "MFSK".into());
                    fields.insert("SUBMODE".into(), mode);
                }
                "PSK31" => {
                    fields.insert("MODE".into(), "PSK".into());
                    fields.insert("SUBMODE".into(), mode);
                }
                _ => {}
            }
        }
        fields.insert("APP_LOGGER_CONTACT_ID".into(), c.identity.id.to_string());
        fields.insert("APP_LOGGER_SNAPSHOT".into(), ascii_json(q)?);
        for (key, value) in fields {
            if key.is_empty()
                || !key
                    .bytes()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_')
                || !value.is_ascii()
            {
                return Err(CoreError::Invalid(
                    "Activity export contains a non-ASCII ADIF field or invalid field name.".into(),
                ));
            }
            out.push_str(&format!("<{key}:{}>{value}", value.len()));
        }
        out.push_str("<EOR>\n");
    }
    Ok(out)
}
fn pota_bundle(
    config: &ContestConfig,
    contacts: &[EffectiveContact],
    report: &SubmissionReport,
) -> Result<Vec<ExportFile>> {
    config.validate()?;
    if !report.attest_rules {
        return Err(CoreError::Invalid(
            "Review the log and tick “I've reviewed this log” before exporting.".into(),
        ));
    }
    let result = lua::evaluate(config, contacts, report)?;
    if result.issues.iter().any(|i| i.blocks_export) {
        return Err(CoreError::Invalid(
            "Fix or exclude the contacts flagged in Review before exporting POTA ADIF.".into(),
        ));
    }
    let plan = result
        .exports
        .iter()
        .find(|p| p.kind == crate::activity::ExportKind::Adif)
        .ok_or_else(|| CoreError::Invalid("Activity package has no ADIF mapping.".into()))?;
    let adi = mapped_adif(contacts, plan)?;
    let manifest = serde_json::json!({"engine_version":config.engine_version(),"configuration":config,"report":report,"evaluation_as_of_utc":plan.fields.get("as_of_utc"),"progress":result.progress,"selected_revisions":contacts.iter().map(|c|(c.identity.id,c.selected_revision)).collect::<Vec<_>>()});
    Ok(vec![
        file("activation.adi", adi),
        file(
            "review.txt",
            if result.issues.is_empty() {
                "No contact issues found. Check the park, operator and location before exporting."
                    .into()
            } else {
                score(config, contacts, report).review_text()
            },
        ),
        file("manifest.json", serde_json::to_string_pretty(&manifest)?),
    ])
}
