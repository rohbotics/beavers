# Copy review — applied

Copy simplifications approved and applied on 2026-11-08. IDs preserve the original
review decisions. “Current copy” in the tables means the wording before this pass;
“Keep” entries retain that wording.

This covers screen labels, controls, choices, placeholders, tooltips, accessible
labels, notifications, setup/contest validation, and export messages. Dynamic values
are shown as `{call}`, `{path}`, etc. The [source-string inventory](copy-inventory.csv)
provides searchable locations for the current literals, including lower-level
errors and technical strings that should not be treated as interface copy. It is a
candidate catalog: data values, format strings and string fragments are included
for traceability, not proposed for rewriting.

## Vocabulary to settle first

| Decision | Recommendation |
| --- | --- |
| Log vs session | Use **log** throughout the interface. Keep “session” in implementation names for now. |
| Contact vs QSO | Use **contact** for a saved row. Keep **QSOs** where contest scoring counts them differently, such as CQP county-line contacts. |
| Our / station / your | Keep **Our callsign** on the operating screen, **Station callsign** in setup. Avoid switching to “your” in shared-station contexts. |
| Review vs check | Keep **Review** as the destination. Use **Check …** for an actionable problem. |
| Export vs submit | **Export** creates files. **Submit/upload** means sending them to the organizer; never imply export does that. |
| Technical terms | Keep callsign, exchange, serial, section, county, band, mode, UTC, ADIF and Cabrillo. Explain unfamiliar abbreviations in help rather than expanding every label. |
| Already approved wording | Keep **DUPE**, **OK**, and **RADIO / disconnected**. |
| Tone | Short labels; specific instructions; one useful confirmation. Remove repeated reassurance about retaining logs and drafts. |

## 1. Operating screen

Sources: [app.slint](../ui/app.slint), [ui_adapter.rs](../src/ui_adapter.rs).

| ID | Current copy | Proposed copy / treatment |
| --- | --- | --- |
| M01 | OUR CALLSIGN | Keep. |
| M02 | SEND · CLASS / SECTION | Keep. |
| M03 | SEND · SERIAL / LOCATION | Keep. |
| M04 | SENT · CLASS / SECTION; SENT · SERIAL / LOCATION | Keep for corrections: these describe the historical exchange. |
| M05 | Not set | **Not set** — keep. |
| M06 | Station setup pending | **Set up a log to begin**. Only show when setup is actually needed. |
| M07 | Not configured | **Not set**. |
| M08 | CURRENT CONTACT | Keep. |
| M09 | EDITING CONTACT · DRAFT PRESERVED | **EDIT CONTACT**. Move “Your unfinished contact is saved” to a tooltip/help description if needed. |
| M10 | DUPE | Keep, including all caps. |
| M11 | CALLSIGN | Keep. |
| M12 | CLASS | Keep for Field Day. |
| M13 | SERIAL | Keep for CQP. |
| M14 | SECTION | Keep for Field Day. |
| M15 | COUNTY / STATE | **LOCATION** or keep. The field also accepts provinces and DX; “County / state” is incomplete. |
| M16 | MODE | Keep. |
| M17 | USB, CW, Data, LSB, FM, AM | Keep. Do not rename the actual logged mode values as a copy edit. |
| M18 | W1AW; 2A; 123; SCV; SCLA | Keep as input examples. These are placeholders, not entered data. |
| M19 | Run · switch to Search & pounce | **Switch to Search & Pounce** as tooltip/accessibility text. Current mode can be a separate short label if needed. |
| M20 | Search & pounce · switch to Run | **Switch to Run**. |
| M21 | Log contact (Enter) | **Log contact · Enter**. |
| M22 | Clear | **Clear entry**. More explicit than “Clear.” |
| M23 | Abandon exchange | **Skip serial**. Tooltip: **Clear the entry and skip this serial.** Preserve the durable-serial behavior. |
| M24 | Save | Keep for a correction. |
| M25 | Delete | Keep. |
| M26 | Cancel edit | Keep. |
| M27 | Uncertain exchange | **Check exchange**. Keep “Uncertain” if we want the screen to describe the flag rather than instruct an action. |
| M28 | Excluded from score | **Not scored**. |
| M29 | Potential multiplier: {location} | **New multiplier: {location}**. This is a prospective cue, not a claim that points have already been awarded. |
| M30 | Show contact details / Hide contact details | Keep as chevron tooltips and accessible labels. No visible sentence needed. |
| M31 | · notes or flags set | **· has notes or flags**. Keep the visible dot indicator. |
| M32 | Unknown | **Unknown code** for a location-code lookup. Avoid changing canonical location names. |
| M33 | {frequency} MHz | Keep. |
| M34 | Edit frequency | Keep. |
| M35 | Frequency in MHz | Keep as an accessible label. |
| M36 | Edit frequency in MHz · Enter to apply · Escape to cancel | **Frequency in MHz · Enter to save · Esc to cancel**. |
| M37 | Section suggestions | **Location suggestions** when CQP is selected; **Section suggestions** for Field Day. |
| M38 | ↑/↓ select · Enter confirm · Esc dismiss | **↑/↓ choose · Enter select · Esc close**. |

### Contact details

| ID | Current copy | Proposed copy / treatment |
| --- | --- | --- |
| D01 | Radio operator | **Operator**. Tooltip/accessibility label can say **Transmitting operator callsign**. |
| D02 | Logger | Keep. |
| D03 | Contact notes | **Notes**. |
| D04 | Uncertain copy | **Uncertain exchange**. Use the same term as the entry warning. |
| D05 | Exclude from claimed score (retain in log) | **Don't score this contact**. Optional help: **The contact stays in the log.** |
| D06 | UTC: YYYY-MM-DD HH:MM:SS | **UTC date and time** as the label; keep the date format as an example/help. |
| D07 | Correction UTC | **Contact time (UTC)** as accessible text. |
| D08 | MHz | Keep as the frequency unit. |
| D09 | Correction frequency | **Contact frequency (MHz)** as accessible text. |
| D10 | Radio operator callsign / Logger callsign | **Operator callsign / Logger callsign**. Keep these more explicit than the visible short labels. |

### Band display, list and footer

| ID | Current copy | Proposed copy / treatment |
| --- | --- | --- |
| B01 | 20m · US license privileges | **20m · US license limits**. |
| B02 | CONTROL OPERATOR | **LICENSE CLASS**. The control selects a class, not an operator's identity. |
| B03 | Novice; Technician; General; Advanced; Extra | Keep the license-class names. |
| B04 | E; E/A/G; E/A; 14.000; 14.350 | Keep reference labels and frequency values. |
| B05 | OK | Keep. |
| B06 | No 20m privileges | **No 20m access for this license**. |
| B07 | Outside privileges | **Outside this license's limits**. |
| B08 | {band} · Manual band identification; verify permitted allocation. Privilege overlay is available only for US 20m. | **{band} · License limits shown for US 20m only.** Put any manual-band explanation in help. |
| B09 | Contacts · {count} | Keep. |
| B10 | {N} QSOs · {points} points × {multiplier} + {bonus} bonus = {total} · {issues} to review | Main screen: **Score {total} · {N} QSOs · {issues} to review**. Keep the calculation in Review. Do not equate QSOs with saved contact rows. |
| B11 | Configure a contest session for scoring | **Set up a contest log to see the score**. |
| B12 | UTC; CALLSIGN; EXCHANGE; MHz; BAND; MODE | Keep table headings. |
| B13 | !; D beside a row's time | Keep compact markers if needed, but provide **Needs review** / **Duplicate** in a tooltip or accessible description. They currently require guessing. |
| B14 | Undo delete · {call} | **Restore {call}** or keep. “Undo delete” is more explicit about which action is being undone. |
| B15 | LOG | Keep. |
| B16 | Back up log | **Back up** under the LOG heading, or keep if clarity wins over length. |
| B17 | Backing up… | Keep. |
| B18 | New session | **New log**. |
| B19 | Review / export | **Review & export**. |
| B20 | Retry save | Keep. |
| B21 | RADIO | Keep. |
| B22 | disconnected | Keep, as requested. |
| B23 | UTC; LOCAL | Keep. |
| B24 | Light mode / Dark mode | Keep. |
| B25 | Open operator display | **Operator display** for the tooltip. **Open operator display** is already useful accessible text. |
| B26 | Logger · {log name} | Keep the window-title pattern. |
| B27 | {contest title} · {station callsign} | Keep generated log-name pattern. |
| B28 | Field Day · local log | **Untitled log** for the automatically created, unconfigured log. |
| B29 | Field Day · demo | Keep: clearly distinguish fictional demo data. |

## 2. New-log dialog

Sources: SetupPanel in [app.slint](../ui/app.slint), configuration checks in
[contest/mod.rs](../src/contest/mod.rs).

| ID | Current copy | Proposed copy / treatment |
| --- | --- | --- |
| S01 | New contest session | **New contest log**. **New log** is the eventual general/contest/activation flow; that broader flow is not implemented yet. |
| S02 | 2026 rules | Keep; the supported rule year matters. |
| S03 | Close setup | **Close setup** — keep as icon tooltip/accessibility text. |
| S04 | Choose a contest and set up your station. One station at a fixed location. | **Choose a contest and enter your station details.** Move **Fixed station only** beside the contest-specific help rather than lose the limitation. |
| S05 | Contest | Keep. |
| S06 | ARRL Field Day; California QSO Party | Keep official contest names. |
| S07 | Station callsign | Keep. |
| S08 | Class (e.g. 2A) | **Class**; put **e.g. 2A** in the input example/help. |
| S09 | Category (SO, SOA, MS) | **Category**; show SO / SOA / MS as choices or examples. A selector would be a UI change, not just copy. |
| S10 | ARRL/RAC section | **Section**; explain ARRL/RAC in help if useful. |
| S11 | County / state / DX | **Location**. Help: **CA county code, state, province or DX.** |
| S12 | Operator callsigns | **Operators**. Keep explicit accessible label. |
| S13 | Comma-separated transmitting operators | **Callsigns, separated by commas**. |
| S14 | Logger callsign | Keep, or **Logger** with a callsign example. |
| S15 | Highest power (watts) | **Maximum power (W)**. Help must still mean the maximum used during the whole operation. |
| S16 | Commercial mains | **Mains power**. |
| S17 | Generator / vehicle battery | Keep; the distinction affects Field Day scoring. |
| S18 | Battery / renewable (not vehicle-charged) | **Battery / renewable**. Help: **Not charged by a vehicle.** Do not omit that qualification altogether. |
| S19 | Operating start UTC | **Start time (UTC)**. |
| S20 | Setup started after 1800 UTC (27 h) | **Setup began after 18:00 UTC on June 27**. Put the 27-hour eligibility explanation in help. |
| S21 | Name | Keep. |
| S22 | Email | Keep. |
| S23 | Postal address | Keep. |
| S24 | Club (optional) | Keep. |
| S25 | Field Day: phone 1 point; CW/digital 2. Declare the maximum power used for the whole entry. D/E/F limit 100 W; A/B/C limit 500 W. Bonus claims are entered in Review. | **Phone: 1 point. CW/data: 2. Power limit: 100 W for D/E/F, 500 W for A/B/C. Add bonuses in Review.** Move the power explanation to the power field. |
| S26 | CQP 2026: CW and phone 3 points. CA sends a 4-letter county; outside CA sends a state/province/DX. SO/SOA requires one person operating and logging. MS requires two transmitting operators. | **CW/phone: 3 points. CA stations send a county code; others send a state, province or DX.** Move the operator/category qualifications beside Category. Keep their exact meaning. |
| S27 | Cancel | Keep. |
| S28 | Create session | **Create log**. |
| S29 | Creating… | Keep. |
| S30 | Setup station callsign; Setup category; Setup location; Setup operators; Setup logger | **Station callsign; Category; Station location; Operator callsigns; Logger callsign** as accessible labels. The dialog already provides setup context. |
| S31 | Submission name; Submission email; Submission address | Keep for accessibility. Consider grouping these fields under **Export details (optional)** instead of explaining them repeatedly. That grouping needs a UI change. |

## 3. Review and export

Sources: ReviewPanel in [app.slint](../ui/app.slint), [application.rs](../src/application.rs),
[export.rs](../src/contest/export.rs).

| ID | Current copy | Proposed copy / treatment |
| --- | --- | --- |
| R01 | Review and export | **Review & export**, matching the opening button. |
| R02 | Submitter name | **Name**. A persistent field label would be clearer than a placeholder alone. |
| R03 | Contact email | **Email**. |
| R04 | Postal address; Club (optional) | Keep. |
| R05 | Edit next flagged contact | **Review next contact**. |
| R06 | Participants (including loggers/visitors) | **Total participants**. Help: **Include operators, loggers and visitors.** |
| R07 | Evidence file / documentation note | **Evidence file or note**. |
| R08 | SO/SOA off-times: one UTC start / end interval per line (minimum 15 minutes). Example: 2026-10-03 23:00 / 2026-10-04 00:00 | **Off-times (UTC), one per line. Each must last at least 15 minutes.** Keep the example separately beside the input. Show SO/SOA context only when necessary. |
| R09 | I reviewed copied exchanges, exclusions, operating time, category and bonus evidence. Keep incomplete contacts in the log. | Checkbox: **I've reviewed this log.** Nearby help: **Check exchanges, excluded contacts, times, category and bonus evidence.** Move the instruction about keeping incomplete contacts to entry/review help. |
| R10 | Field Day export: summary worksheet, band/mode dupe sheet, ADIF and review. Complete the official ARRL web entry and attach actual bonus proof; these files do not submit your entry. | **Exports a summary, dupe sheet, ADIF and review notes. Submit through the ARRL website with your bonus evidence.** |
| R11 | CQP export: Cabrillo 3.0, ADIF and review. County-line contacts produce one QSO line per county using the same serial. Upload the file yourself to the CQP organizer. | **Exports Cabrillo, ADIF and review notes. Upload the Cabrillo file to CQP.** Move the county-line encoding explanation into export help. |
| R12 | Save review | Keep. |
| R13 | Export submission files | **Export contest files**. |
| R14 | Export ADIF / review | **Export ADIF & notes**. |
| R15 | Close | Keep. |
| R16 | No contact issues. Check category, operating time, roster and any bonus evidence before export. | **No contact issues found. Check log details and bonus evidence before exporting.** |
| R17 | A correction is open; export uses committed contacts. | **Unsaved edits aren't included in the export.** |
| R18 | REVIEW {contact}: {issue} | **Check {contact}: {issue}**. The message should identify the action, not just the severity. |
| R19 | INFO {contact}: {issue} | **Note · {contact}: {issue}**. Date notices remain advisory. |
| R20 | Session | **Log** in review messages without a specific contact. |
| R21 | Review submitter name | **Name for contest entry** as accessible text. |

### Field Day bonus labels

These are contest concepts, not opportunities to change eligibility or amounts.

| ID | Current copy | Proposed copy / treatment |
| --- | --- | --- |
| F01 | Emergency power (per TX) | **Emergency power (per transmitter)**. |
| F02 | Media publicity | **Media coverage**. |
| F03 | Public location | Keep. |
| F04 | Public information table | **Information table**. |
| F05 | Message to SM / SEC | Keep the recognized abbreviations; expand them in help if needed. |
| F06 | Messages handled (max 10) | Keep. |
| F07 | Alternate power (5 QSOs) | **Alternate power (5 contacts)**. These are contacts for this bonus; preserve the five-contact requirement. |
| F08 | W1AW bulletin | Keep. |
| F09 | Educational activity | **Education activity** or keep. |
| F10 | Elected official visit | Keep. |
| F11 | Served agency visit | Keep the contest terminology; explain “served agency” in help. |
| F12 | Web submission | **Online entry** or keep the recognizable contest term. Never imply the app submits it. |
| F13 | Youth making contacts | **Youth operators**. Help must retain that the youth actually make contacts. |
| F14 | Social media | Keep. |
| F15 | Safety officer (class A) | Keep. |
| F16 | Site responsibilities | Keep, with the actual qualifying responsibilities in help. |

## 4. Confirmations, progress and recovery

Sources: [application.rs](../src/application.rs), [ui_adapter.rs](../src/ui_adapter.rs).

| ID | Current copy | Proposed copy / treatment |
| --- | --- | --- |
| N01 | Unfinished entry recovered. | **Unfinished contact restored.** |
| N02 | Session opened. Previous session and its draft are retained. | **Log opened.** Remove the second sentence; preserving another log is normal behavior. |
| N03 | Logged {call}. | Keep. |
| N04 | Corrected {call}. Draft restored. | **Saved changes to {call}.** Only add **Unfinished contact restored** when there actually was one. |
| N05 | Deleted {call}. Draft restored. | **Deleted {call}.** Let the Restore action communicate recovery. |
| N06 | Restored {call}. | Keep. |
| N07 | Needs review. | Replace with the actual reason, e.g. **Check the received serial**. Don't append a vague instruction when the row already has a review marker. |
| N08 | Exchange abandoned; its serial will not be reused. | **Entry cleared. Serial skipped.** A specific serial can be included if available. |
| N09 | Review saved. | Keep. |
| N10 | Export saved: {path} | **Exported to {path}**. |
| N11 | Backup saved: {path} | **Backup saved to {path}**. |
| N12 | Opening contest session… | **Opening log…** |
| N13 | Saving serial allocation… | **Preparing next serial…** |
| N14 | Saving submission review… | **Saving review…** |
| N15 | Writing export files… | **Exporting…** |
| N16 | Saving locally… | **Saving…** |
| N17 | Backing up locally… | **Backing up…** |
| N18 | Not saved: {error}. Entry retained. Choose Retry. | **Couldn't save. Your entry is still here. Choose Retry save.** Preserve `{error}` in a details area; don't discard the cause. |
| N19 | finish the pending operation first | **Wait for the current operation to finish.** |
| N20 | create a configured contest session first; existing logs remain available | **Set up a contest log before exporting.** |
| N21 | Confirm a location suggestion before logging. | **Choose a location from the suggestions.** |
| N22 | Confirm a section suggestion before logging. | **Choose a section from the suggestions.** |
| N23 | Enter a callsign, class (e.g. 2A), and section (e.g. CT). | **Enter a callsign, class and section.** For CQP, it must instead name **callsign, serial and location**. The current shared message is misleading. |
| N24 | Enter a frequency from 14.000 to 14.350 MHz. | Keep that range only in the legacy 20m-only workflow. Configured logs need **Enter a supported amateur-band frequency in MHz.** The current error incorrectly gives the 20m range in both cases. |
| N25 | frequency is outside supported amateur bands | **Choose a frequency on a supported amateur band.** |
| N26 | use UTC YYYY-MM-DD HH:MM[:SS] | **Use UTC: YYYY-MM-DD HH:MM, with optional seconds.** |
| N27 | off-time must be UTC start / end | **Enter each off-time as UTC start / end.** Keep the timestamp example with it. |
| N28 | Correct the review form or close it before exiting. | **Fix the review fields or close Review before quitting.** |
| N29 | Could not open operator display: {error} | **Couldn't open the operator display: {error}**. Currently printed to the terminal rather than presented in the window. |
| N30 | Duplicate · same band and mode | **DUPE** on the operator display too. Keep the detailed duplicate rules in help; CQP also considers location. |
| N31 | Draft held while editing. | Remove from routine status; the contact heading already signals an edit. This older message can still reach the operator display. |

## 5. Setup errors

Source: [contest/mod.rs](../src/contest/mod.rs). These are actual validation errors;
shorter wording must not change which configurations are accepted.

| ID | Current copy | Proposed copy / treatment |
| --- | --- | --- |
| E01 | only the pinned 2026 rules are supported | **Only 2026 rules are available.** |
| E02 | enter the station callsign | **Enter a valid station callsign.** |
| E03 | enter operator and logger callsigns | **Enter valid operator and logger callsigns.** |
| E04 | operator roster contains duplicate callsigns | **Each operator should be listed once.** |
| E05 | power must be 1–1500 watts | **Enter power from 1 to 1500 W.** |
| E06 | submission details must be single-line ASCII | **Use one line per field and plain ASCII characters.** Ideally distinguish line breaks from unsupported characters and identify the field. The present message is broader than some validation branches. |
| E07 | Field Day class must be a transmitter count followed by A–F | **Enter a Field Day class, such as 2A.** Keep the full format in field help. |
| E08 | unknown Field Day section | **Choose a valid Field Day section.** |
| E09 | 2026 class {class} power limit is {limit} W | **Class {class} allows up to {limit} W.** |
| E10 | class D uses commercial power; choose E for emergency home power | **Use class E for emergency home power; class D uses mains power.** |
| E11 | class E requires emergency power | **Class E requires emergency power.** Keep. |
| E12 | class B permits at most two participants, including the logger | **Class B allows two participants at most, including the logger.** |
| E13 | invalid Field Day transmitter count | **Enter at least one transmitter.** |
| E14 | CQP currently supports SO, SOA and MS at one fixed location/radio | **Choose SO, SOA or MS. Only one fixed station/radio is supported.** |
| E15 | use a 4-letter CA county or a state/province/DX code | **Enter a CA county code, state, province or DX.** Keep the four-letter example/help for counties. |
| E16 | CQP single-operator entries require the same person to operate and log | **For SO/SOA, the operator and logger must be the same person.** |
| E17 | CQP MS requires at least two transmitting operators | **MS requires at least two operators.** |

## 6. Contact and score review messages

Source: [contest/mod.rs](../src/contest/mod.rs).

| ID | Current copy | Proposed copy / treatment |
| --- | --- | --- |
| V01 | invalid callsign | **Check the callsign.** |
| V02 | self contact is not eligible | **Callsign matches our station.** |
| V03 | uncertain copy needs review | **Check the copied exchange.** |
| V04 | unsupported radio mode | **This mode isn't supported.** |
| V05 | frequency and band do not agree | **Frequency doesn't match the band.** |
| V06 | outside the 2026 event period | **Outside the contest dates.** Remains advisory. |
| V07 | invalid received class | **Check the received class.** |
| V08 | unknown received section | **Check the received section.** |
| V09 | sent exchange differs from session setup | **Sent exchange doesn't match log setup.** |
| V10 | outside declared operating interval | **Outside the log's operating times.** Remains advisory. |
| V11 | CQP permits the six contest HF bands only | **CQP supports 160, 80, 40, 20, 15 and 10m.** |
| V12 | CQP CW contact is inside a US phone sub-band (160m exception does not apply) | **CW frequency is in a US phone segment.** Put the detailed jurisdiction/160m explanation in help. Preserve the existing check's scope. |
| V13 | CQP supports CW and phone only | **Use CW or phone for CQP.** |
| V14 | received serial must be a positive integer | **Enter a received serial greater than zero.** Leading zeros are still valid. |
| V15 | missing sent serial | **Sent serial is missing.** Do not suggest inventing or reusing an allocation. |
| V16 | invalid received county/state/province/DX | **Check the received location code.** |
| V17 | non-CA to non-CA contact has no credit | **CQP contacts must include a CA station.** |
| V18 | a California contact must send its 4-letter county | **Use the CA county code, not CA.** |
| V19 | sent location differs from configured fixed location | **Sent location doesn't match log setup.** |
| V20 | single-operator entry used a different operator/logger | **SO/SOA requires the same operator and logger.** |
| V21 | operator not in session roster | **Operator isn't listed for this log.** |
| V22 | missing transmitting operator attribution | **Operator callsign is missing.** |
| V23 | unresolved revision conflict | **This contact has conflicting edits.** Keep technical revision details separately. |
| V24 | operator excluded this contact from scoring | **Not scored by choice.** |
| V25 | Verify CW phone-subband compliance in the station's jurisdiction; only US sub-band checks are automated | **Check local CW frequency limits. Only US limits are checked automatically.** |
| V26 | MS transmitting operator changed before ten minutes | **MS operator changed before the 10-minute minimum.** |
| V27 | CQP has no individual bonus points; remove bonus claims | **CQP has no bonus points. Remove these claims.** |
| V28 | MS requires contacts by at least two transmitting operators | **MS needs contacts logged by at least two operators.** |
| V29 | off-times must be non-overlapping and at least 15 minutes | **Off-times must not overlap and must last at least 15 minutes.** |
| V30 | off-time is outside the 2026 event period | **Off-time is outside the contest dates.** Remains advisory. |
| V31 | an off-time contains a logged contact | **A contact falls inside an off-time.** |
| V32 | single-operator operating span exceeds 24 hours after declared off-times | **Operating time exceeds 24 hours after off-times.** |
| V33 | unsupported bonus {code} (satellite/GOTA require separate station support) | **Bonus {code} isn't supported.** Keep satellite/GOTA scope in the relevant help. |
| V34 | invalid/ineligible/unsubstantiated bonus {code} | This needs specific messages, not just a shorter sentence: **Check the quantity for {bonus}**, **{bonus} isn't available for this class**, or **Add evidence for {bonus}**. |

## 7. Export errors and generated documents

Source: [export.rs](../src/contest/export.rs).

| ID | Current copy | Proposed copy / treatment |
| --- | --- | --- |
| X01 | review contacts, category, operating time and bonus evidence, then acknowledge the submission review | **Review the log and tick “I've reviewed this log” before exporting.** Match whatever checkbox wording is approved. |
| X02 | resolve session/conflict issues before submission | **Resolve the log issues before exporting.** |
| X03 | name, email, and postal address are required for submission | **Enter a name, email and postal address to export contest files.** |
| X04 | enter a valid contact email address | **Enter a valid email address.** |
| X05 | submission details must be single-line (ASCII for Cabrillo) | **Use one line per field. Cabrillo requires ASCII characters.** Identify the offending field if possible. |
| X06 | participant count does not match the Field Day entry class | **Check the participant count for this Field Day class.** |
| X07 | fix band/mode or category/attribution issues (or explicitly exclude the contact) before submission | **Fix the band, mode or operator details before exporting, or mark the contact “Don't score.”** The actual reason should be shown beside the contact. |
| X08 | correct the callsign before Cabrillo export; ADIF preserves uncertain raw text | **Correct the callsign for Cabrillo export. ADIF can preserve the text as entered.** |
| X09 | unsupported mode must be corrected before Cabrillo export | **Choose a supported mode before exporting Cabrillo.** |
| X10 | ARRL FIELD DAY 2026 — SUMMARY WORKSHEET | Keep the descriptive document title. |
| X11 | Declared highest power | **Maximum power used**. |
| X12 | Operating start UTC | **Start time (UTC)**. |
| X13 | Late setup (27-hour eligibility) | **Late setup (27-hour operation)**. Keep the eligibility qualification in the explanatory note. |
| X14 | Claimed score | Keep the recognized contest term in exported documents. |
| X15 | BONUS CLAIMS (attach actual documentation) | **BONUS CLAIMS — attach supporting evidence**. |
| X16 | Complete the official ARRL Field Day web entry with these totals and upload the dupe sheet and supporting bonus evidence. This worksheet is not a submission or an official ARRL summary form. Cabrillo alone is not a Field Day entry. No GOTA or satellite operations are included by this version. | **Enter these totals on the ARRL Field Day website. Upload the dupe sheet and bonus evidence. This worksheet isn't the official entry form. GOTA and satellite contacts aren't included.** Keep the destination link. |
| X17 | Field Day worksheet field names: Call, Class, Section, Participants, Power source, QSO points, Power multiplier, Bonus points, Name, Email, Postal address, Club, Operators, Logger | Keep these ordinary report labels. |
| X18 | Cabrillo header names, QSO/X-QSO records, ADIF tags, filenames, contest identifiers, county/section codes and NATO words | **Not editorial copy.** Preserve required formats and data values. |
| X19 | cannot represent copied value {value:?} in a Cabrillo/dupe-sheet field; correct it before exporting | **Value {value} doesn't fit this export field.** Identify the field and show its permitted length/characters; that requires more context than the current formatter supplies. |

## 8. Operator display, accessibility and terminal text

| ID | Current copy | Proposed copy / treatment |
| --- | --- | --- |
| A01 | Logger · operator display | Keep the window title. |
| A02 | SEND {exchange}; {frequency} MHz · {mode}; — | Keep. These communicate actual operating state. |
| A03 | Field Day; CQP 2026 | Keep the contest identity; make year usage consistent when we next review log naming. |
| A04 | Contacts. Use arrow keys to select and Enter to edit. | **Contacts. Arrow keys select; Enter edits.** |
| A05 | {time} {call} {exchange} {frequency} MHz {band} {mode} | Keep meaningful accessible row content; add review/duplicate state if it isn't announced elsewhere. |
| A06 | Close setup; Current log; Log notification; Our callsign; Our sent exchange | Keep these descriptive accessible labels. Shortening visible text should not make screen-reader labels cryptic. |
| A07 | Station setup pending / Not configured on initial display | Use the same empty-state wording as M06/M07, rather than a second set of phrases. |
| A08 | Usage: logger [--database PATH] [--session UUID] [--demo \| --demo-cqp] [--restore-from BACKUP] | Keep the actual flags. “Log” terminology can change in descriptions without renaming `--session`. |
| A09 | Normal runs resume a local Field Day entry log. | **Reopens your last log.** The existing text is too Field Day-specific. |
| A10 | --demo and --demo-cqp use separate persistent demo databases. | **Demo logs are saved separately.** |
| A11 | New session opens setup for Field Day or CQP (verified 2026 rules). Existing logs are retained. | **Create a Field Day or CQP log using 2026 rules.** Remove the repeated retention reassurance. |
| A12 | Opening log: {path} | Keep in terminal output. |
| A13 | --restore-from requires --database with a NEW destination path | **Use --database with a new destination path when restoring a backup.** |
| A14 | cannot locate application data directory; use --database PATH | **Can't find the app data folder. Use --database PATH.** |
| A15 | unknown argument: {argument}; invalid session ID; --database requires a path; --session requires an ID; --restore-from requires a backup path | Keep the specific flag/error facts. Use consistent sentence case and punctuation. |

## 9. Lower-level failures that can surface as copy

The rows below group diagnostic situations rather than quote every literal.
The app currently exposes some core/parser/filesystem errors directly. The raw
catalog includes their exact text and locations. These need a concise user-facing
headline plus details, rather than replacing technical facts in the storage layer.

| ID | Current examples | Proposed user-facing treatment |
| --- | --- | --- |
| T01 | multiple recovered workspaces require reconciliation | **Couldn't restore the unfinished entry.** Keep the recovery details available. |
| T02 | recovered correction has no base snapshot | **Couldn't restore this unfinished edit.** Preserve the diagnostic separately. |
| T03 | configured workspace belongs to another session; source/format/resolver/engine version failures | **This log couldn't be opened.** Explain the specific compatibility or identity problem in details; don't suggest overwriting it. |
| T04 | SQLite busy/locked, I/O, worker-disconnection, checkpoint and backup failures | **Couldn't save / back up / open the log**, according to the action. Retain the exact cause and appropriate retry action. |
| T05 | existing restore destination, unsupported old database, invalid backup and integrity failures | Explain the concrete corrective action. Never turn these into a generic “Something went wrong.” |
| T06 | Cabrillo token length/character restrictions, ADIF encoding and parser errors | Name the field and permitted format. Keep the original technical details for diagnosis. |

## Applied on 2026-11-08

All proposed copy treatments above have been applied. The tables retain the old
wording as a before/after reference; “Keep” rows remain unchanged. Field examples,
rule qualifications, bonus help and accessible labels accompany the shorter copy.
The source inventory now records the current implementation.

Contact validation uses typed issue identities for score eligibility, advisory
severity and export gates. Notification kinds route entry prompts and expire
confirmations independently of their wording. Storage failures retain diagnostic
details below a short headline. Export errors name the offending field and format;
bonus checks identify eligibility, quantities or missing evidence.

The main screen shows the score total, QSOs and review count. Review retains the
full calculation. Setup groups optional export details, and Review has persistent
field labels. Protocol keys, file formats, saved contact values and contest rules
are unchanged.

Help references: [ARRL Field Day rules](https://www.arrl.org/field-day-rules),
[2026 responsibilities checklist](https://www.arrl.org/files/file/Field-Day/2026/2026-Field%20Day%20Responsibilities%20Checklist.pdf).

Validation: `python3 scripts/validate.py --offline`. Generated screenshots and
workflow results are in `target/ui-validation/index.html`.
