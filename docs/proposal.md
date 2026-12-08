# Proposal: A focused ham radio contest logger

Status: initial product and architecture proposal. The application name and initial contest list remain open.

The separate [SQLite revision and replication proposal](replication.md) describes
the proposed CRDT model for future independent multi-station operation, including
owner conflict priority, reconnect recovery, and N1MM compatibility limits.

## Product direction

Build a reliable, offline-capable logger for semi-serious contesting, with a clean interface and fast keyboard operation. Its defining workflow is one radio shared by a radio operator and a person responsible for logging. The same application must work comfortably when one person performs both jobs.

The product should combine approachable setup and presentation with accurate exchanges, duplicate checks, scoring, radio integration, and submission files. Reliability during a contest takes priority over the number of supported contests or integrations.

## Platforms

- **Linux:** primary development and validation platform, including Wayland and X11.
- **macOS and Windows:** intended desktop targets; establish builds early and validate packaging, keyboard behavior, and radio connectivity on real systems.
- **Android and iOS:** future targets. Preserve a reusable Rust core and adaptable UI without making mobile a first-release requirement.

Initial mobile usefulness may come from a local-network companion displaying the current exchange and logging status. Standalone mobile logging, including direct radio connectivity, is a separate later milestone. Browser access is an option for the companion, not a requirement for the desktop architecture.

## Operating workflows

### Solo operation

The operator can enter, validate, save, and correct contacts without leaving the keyboard. Support both Run and Search & Pounce operation, with predictable focus and shortcuts. Corrections to an earlier contact must preserve the unfinished current draft.

### Paired operation

Track the radio operator and logger separately. Both see the current contact and whether it is still being entered, ready, or committed to the log. Provide an operator-facing layout with large callsign and exchange text, our sent exchange, and clear logging status.

Begin with one computer and an optional second window/display. Later, allow a companion device over the local network. The station host owns the authoritative log, current draft, and serial allocation; clients send commands and receive state updates.

Make control ownership explicit, particularly for tuning and message transmission. Provide quick identity changes and shift handoffs. Optional coordination cues can indicate a needed repeat or that a contact has been logged.

Solo/paired UI mode is separate from the contest entry category. Contest setup should explain relevant category restrictions, including rules requiring a single entrant to perform both operating and logging.

## Core experience

The default logging screen should show:

- Station callsign, contest, UTC, band, mode, and CAT connection state.
- A prominent callsign field and only the exchange fields needed for the contest.
- Our current sent exchange, especially the serial already allocated for the exchange.
- Immediate duplicate, validation, and potential multiplier feedback.
- Recent contacts with fast correction.
- A compact summary of contacts, rate, multipliers, and claimed score.
- A compact live band-plan view.

Keep maps, detailed statistics, and advanced controls in optional panels. Use readable fonts, daylight and dark themes, visible keyboard shortcuts, and status indicators that do not depend on color alone. Normal logging should not require modal dialogs.

Saving, correcting, and recovering contacts are first-class workflows. A duplicate warning must not prevent recording a contact. Callsign history and exchange suggestions must remain distinguishable from information actually copied.

## Initial capabilities

### Contest logging

- Contest-specific sent and received exchanges with validation.
- Duplicate checking according to the selected rules.
- Points, multipliers, and claimed score, recalculated after corrections.
- Serial allocation with a clear distinction between the current exchange and the next one. Handle abandoned exchanges explicitly rather than renumbering prior contacts.
- Manual band/mode/frequency entry when CAT is unavailable.
- Notes and uncertain-copy markers.
- Review of incomplete or suspicious entries before submission.
- Cabrillo export for supported contests and ADIF import/export for interchange.

Start with three to five selected contests and verify them thoroughly. The exact list should reflect the intended operators' actual events and cover different exchange/scoring patterns.

### CAT and band plans

Use Hamlib's `rigctld` as the initial radio adapter. Support connecting to an existing instance first; consider app-managed installation and process lifecycle later. Normalize frequency, mode, split/transmit state where available, and connection freshness behind an internal radio interface.

The band-plan view follows the radio frequency and distinguishes:

1. Regulatory privileges for the station location and relevant control operator.
2. Recommended mode segments and activity frequencies.
3. Contest-specific band, mode, or frequency restrictions.

Support a live frequency marker, mode segments, a selected privilege overlay, and clear stale-CAT status. Click-to-tune must respect control ownership. Later enhancements can include split-frequency markers and band-edge proximity based on estimated occupied bandwidth. The display is advisory; unavailable radio state must not be presented as a verified permission to transmit.

Band-plan data should work offline and carry source, jurisdiction, effective date, and version metadata. The initial jurisdiction and authoritative update sources remain to be selected.

### Reliability

- Commit each completed contact locally before reporting it as logged.
- Recover unfinished drafts separately from completed contacts.
- Record contact revisions and support undo/recovery of accidental changes.
- Provide automatic and user-triggered backups using SQLite's backup facilities.
- Keep logging available through internet failures and CAT disconnects.
- Preserve original exchange text, including leading zeros.

## Proposed technology stack

| Area | Direction |
|---|---|
| Application and domain logic | Rust |
| Desktop UI | Slint, subject to a focused prototype |
| Local database | SQLite through `rusqlite`, with bundled SQLite |
| Database execution | Dedicated worker thread with explicit commands/results |
| Radio integration | Hamlib `rigctld` over TCP |
| Contest definitions | Typed internal Rust model, initially compatible with a documented conval subset |
| Additional definition compatibility | N1MM UDC import as a later, explicitly scoped feature |
| Log interchange/submission | ADIF and contest-specific Cabrillo output |
| Future companion transport | Local network API; protocol remains open |

Slint is the preferred UI candidate because it integrates directly with Rust and offers desktop and future mobile targets. Validate keyboard focus, dense tables, correction workflows, multiwindow behavior, and packaging before committing. Qt Quick/QML through CXX-Qt remains an alternative if the prototype exposes substantial gaps. Tauri is not the selected direction.

An async runtime may be useful for radio and companion services, but is not required throughout the application. Keep the threading model simple and keep blocking database or radio work off the UI thread.

## Architecture

```text
Slint views
    │ user commands / view state
Rust UI adapter
    │
Application services
    ├── Contest engine: exchanges, validation, duplicates, scoring
    ├── Session state: current draft, serial allocation, roles
    ├── Storage worker: SQLite, transactions, revisions, backups
    ├── Radio adapters: rigctld first
    ├── Band-plan service: versioned offline data and overlays
    ├── Import/export: definitions, ADIF, Cabrillo
    └── Future companion service
```

Keep domain types independent of Slint, SQLite, and Hamlib. The UI adapter translates domain state into display models. Application services coordinate persistence and state transitions, and publish a successful-save event only after commit. A UI framework change must not require rewriting contest rules.

## Contest definition strategy

There is no adopted universal rules format assumed by this proposal. Use existing community work through adapters rather than coupling the application to another logger's storage or UI conventions.

### Original conval-first proposal (revised, deferred)

The later [embedded Lua contest package note](contest-packages.md) records the
preferred direction to evaluate after initial CAT integration. The original
conval approach below remains background, not the current implementation plan.

Evaluate conval YAML as the first imported rules format. Implement supported semantics in Rust, using its source and expected-result examples as references. The Go evaluator can serve as a development comparison tool without being a runtime dependency.

Compatibility must cover rule precedence, property derivation, conditional exchanges, duplicate scope, points, and multiplier behavior—not merely parsing YAML. Define supported capabilities explicitly and reject or flag unsupported behavior. conval is a useful starting point, not assumed to cover every operating workflow, export layout, or contest edge case.

Keep our field presentation, serial lifecycle, operator roles, and export mappings in separate application configuration. Provide native Rust handlers for exceptional rules when declarative definitions are insufficient.

### N1MM UDC later

Add a documented subset importer when it enables contests users need. Translate its field references and behaviors into our internal model. Do not assume UDC support grants access to N1MM's built-in contest implementations. Unsupported parameters must produce a compatibility report, not silently change scoring.

Preserve definition provenance, imported source, revision/hash, and any supplemental configuration. Store the exact definition snapshot and engine version with each session. Applying newer rules to an existing session must be explicit and reversible.

## Storage shape

Use one local application database initially, with multiple contest sessions. Suggested logical entities:

| Entity | Responsibility |
|---|---|
| Contest sessions | Contest identity, categories, definition snapshot, station snapshot |
| Contacts | Stable ID, session, UTC, callsign, integer-Hz frequencies, band, mode, reports, attribution |
| Exchange fields | Sent/received direction, semantic field name, original text value |
| Operating shifts | Radio operator, logger, station/radio, start/end |
| Contact revisions | Changes, author/device, timestamp, deletion/recovery history |
| Draft state | Recoverable unfinished contact and active exchange allocation |
| Schema migrations | Database upgrade history |

Use stable contact IDs rather than callsign/time as identity. Enforce relationships and basic data integrity in SQLite; keep contest duplicate rules in the engine so validly recorded duplicates can exist. Add indexes for session/time and session/callsign/band/mode queries. Store scoring results only as rebuildable derived data.

The host process owns database access. Companion devices communicate through the application; they do not open the live database on a network share. Select journaling and durability settings during implementation based on recovery requirements and measured behavior.

In the proposed future multi-station mode, each station process owns its own local
SQLite database and exchanges immutable revisions with peers. This differs from a
companion, which sends commands to its station host. See the
[replication design](replication.md) for the source records and rebuildable contact
projection; the table above remains the logical storage outline for the local logger.
The current prototype stores contact creation and later changes together in
`revisions`; contact identity is derived from Create, and Contacts above describes
the rebuildable read model rather than a second authoritative source table.

## Delivery stages

### 1. Prove the UI and platform fit

Build a small Slint prototype with keyboard contact entry, a populated log table, correction while preserving a draft, a second operator window, and a CAT-driven band-plan marker. Establish Linux, macOS, and Windows builds. Exercise focus, responsiveness, display scaling, and packaging.

### 2. Deliver a dependable local logger

Implement persistence/recovery, solo and paired workflows, the selected contests, manual and CAT operation, initial band-plan data, scoring, ADIF interchange, and verified Cabrillo exports. Validate rules with boundary cases, corrections, example logs, and official contest requirements.

### 3. Expand operation and compatibility

Add the local-network companion, selected UDC imports, additional contests, practice mode, and session reports. Consider CW/keyer and voice-message integration, optional Enter Sends Message, DX cluster/bandmap spots, FLRig, and digital-mode integrations as separately scoped additions.

### 4. Evaluate standalone mobile

Adapt touch layouts, persistence, export/sharing, lifecycle behavior, and radio connectivity for Android/iOS. Reuse domain logic while validating each mobile platform independently.

## Deferred scope

AI transcription and speech-assisted logging are deferred. Also defer SO2R, multiple transmitters, distributed multi-station logging, comprehensive award/QSL management, cloud synchronization, and extensive station automation. Initial operation requires neither a cloud account nor internet connectivity.

## Decisions still needed

- Initial contests and operating modes.
- First radio models and CAT features to validate.
- Initial band-plan jurisdiction and privilege profiles.
- Minimum OS versions and required CPU architectures.
- Application licensing, after checking distribution requirements for dependencies and bundled definition/data files.
- Slint adoption after the prototype, and the exact supported conval subset.
- Whether the first remote companion is browser-based or uses a native client.

## References

- [Slint Rust API](https://docs.slint.dev/latest/docs/rust/slint/) and [platform FAQ](https://slint.dev/faqs).
- [rusqlite](https://github.com/rusqlite/rusqlite).
- [Hamlib network device control](https://github.com/Hamlib/Hamlib/wiki/Network-Device-Control).
- [conval](https://github.com/ftl/conval), [definition model](https://github.com/ftl/conval/blob/master/definition.go), and [rules collection](https://github.com/ftl/conval/tree/master/rules).
- [N1MM UDC reference](https://n1mmwp.hamdocs.com/appendices/udc-editor/).
- [Not1MM database implementation](https://github.com/mbridak/not1mm/blob/master/not1mm/lib/database.py).
- [Cabrillo specification](https://wwrof.org/cabrillo/cabrillo-v3-header/) and [QSO data](https://wwrof.org/cabrillo/cabrillo-qso-data/).
