# Beavers

<img src="ui/icons/logger.png" alt="Beavers logo" width="128">

*beavers, the friendly logger*

See the [current roadmap](docs/roadmap.md) for completed work and next steps.

A Rust + Slint ham radio logging prototype with durable local SQLite storage.

The visual direction is a warm paper surface, forest-green station rail, restrained
orange alerts, large contact entry, and a quiet second display for the radio operator.

## Screenshots

### Contact entry

![Field Day contact entry with a draft exchange, band limits, and a populated log](docs/screenshots/contact-entry.png)

### New log setup

![New log dialog with General logging selected and fields for the log name, station callsign, and location](docs/screenshots/new-log.png)

### Operator display

![Separate operator display showing the tuned frequency, mode, and sent exchange with phonetic readback](docs/screenshots/operator-display.png)

## Run

Install a current stable Rust toolchain, then:

```sh
cd ~/logger
cargo run
```

The first build downloads and compiles Slint and its platform dependencies. On Linux,
a C/C++ toolchain and the platform libraries required by Slint's default backend are
needed. See <https://docs.slint.dev/latest/docs/slint/guide/getting-started/>.
Slint is pinned to 1.18.1. `Cargo.lock` records the resolved dependencies and should
be kept with the application source.

For KDE/Linux desktop integration, build and install a launcher:

```sh
cargo build --release
python3 scripts/install-desktop.py
```

Then launch **Beavers** from the application menu. The launcher and windows use the
same application ID so the desktop can associate them. Startup notification is
disabled because the app does not explicitly complete a launcher startup handshake.
If an older Beavers icon is pinned, unpin it and pin the running app again. The
launcher points to this checkout's optimized release executable; rerun the installer after
moving the checkout, or pass `--binary /absolute/path/to/beavers` for another build.
Use `--prepare-only` to stage the launcher and icon under `target/desktop` instead
of installing them in `$XDG_DATA_HOME` (default `~/.local/share`).

New empty databases open **New log** setup with general logging, Field Day 2026,
California QSO Party 2026, and POTA activation. Existing logs resume their last selected session. The default database is `logger/logger-v3.sqlite` under the platform data
directory: `$XDG_DATA_HOME` (or `~/.local/share`) on Linux,
`~/Library/Application Support` on macOS, and `%LOCALAPPDATA%` on Windows. The chosen
path is printed at startup. Only run one application instance against a database.

This prototype uses schema 3 and source format 2. Default filenames include `v3`
so older prototype databases stay untouched. Explicit older database paths and
backups are rejected; use a fresh `--database` path instead of converting them.

To choose a file or try fictional sample contacts:

```sh
cargo run -- --database ./my-log.sqlite
cargo run -- --demo
cargo run -- --demo-cqp
```

`--demo` uses a separate `demo-v3.sqlite` by default and seeds samples only when creating
a new session. Changes in demo mode also persist. `--demo-cqp` uses its own `demo-cqp-v3.sqlite`
log with fictional CQP contacts, phone/CW scoring, a county-line exchange,
and a duplicate. It reserves real durable serials; the first new exchange sends 6.
`--session UUID` selects a session
when a database contains several; the session selector switches without discarding
other sessions or their drafts. Old prototype logs remain unconfigured logs.
Choose **New session** to start a configured contest; existing source records are
never silently converted to different rules. See [supported contests](docs/contests.md).

## Beta builds

The [Beta builds workflow](.github/workflows/beta.yml) runs automatically on
`v*-beta*` tags or on demand in the GitHub mirror. It runs the Rust tests, builds a
release executable, and uploads a ZIP for Windows x64 and each Mac architecture
(Apple silicon and Intel). Extract `beavers.exe` on Windows or `Beavers.app` on
macOS. The Windows executable is unsigned. The Mac bundle is ad hoc signed and
still needs Developer ID signing and notarization for a public beta download.

Use **New log** for a disposable general log, save and correct a contact, close
and reopen the app, then try backup and restore. Record the OS, architecture,
build tag and steps to reproduce any issue. On systems with a prior Logger
install, Beavers uses the existing default database location.

## Source and Git mirror

Use Fossil for check-ins. In the original checkout, the repository database is
`.vcs/beavers.fossil` and the generated Git mirror is `.vcs/git-mirror`.
After a check-in, refresh the local mirror:

```sh
export FOSSIL_HOME="$PWD/.vcs/config"
fossil git export .vcs/git-mirror --mainbranch main
```

Once the hosting destination is selected, configure the mirror with the URL of
an empty Git repository and push the mirrored `main` branch and tags. For a
GitHub destination, run **Beta builds** from the Actions tab to get the first
native artifacts. The workflow uploads artifacts to the run for review before
tester distribution.

## Try the workflow

Use `cargo run -- --demo` for the sample-based walkthrough below.

1. Enter `K6ABC`, press Enter to move to Class, enter `2A`, then press Enter to
   move to Section, enter `SCV`, and press Enter to log. Section readback shows
   both NATO phonetics and the full name (Santa Clara Valley), or Unknown for an
   unrecognized code. Names use the [ARRL/RAC section list](https://contests.arrl.org/contestmultipliers.php?a=wve)
   and the April 2026 Field Day packet; the lookup works offline.
   You can also type a section name or partial name such as `western new`, or a
   small typo such as `westrn new`. Up/Down selects a suggestion; Enter confirms
   its code, then a second Enter logs. Click a suggestion to confirm it, or Escape
   to dismiss the list. Exact section codes keep the one-Enter logging workflow.
   Search text stays as typed; confirmed codes and log-row readback are uppercase.
   Storage preserves copied exchange text. NATO
   readback applies to short codes rather than spelling out a name search.
2. Enter `W1AW` to see the worked-before warning. Duplicate contacts remain loggable.
3. Start a new draft, then select an earlier contact. Click a row, or Tab to the
   list and use Up/Down (Home/End) and Enter. Save a correction or cancel:
   the unfinished draft is restored. Selecting a different row while editing discards
   the unsaved correction but retains the original parked draft. Choose Delete
   while editing to remove that record and restore your draft. Undo delete
   beside the contact count restores it; repeated Undo restores earlier deletions.
   Undo remains available while you continue logging and after reopening the session.
4. Open the operator display and move it to another screen. Entry, tuning, status,
   and repeat-request cues update together.
5. Choose USB, LSB, CW, Data, FM or AM beside the frequency. Click the frequency to edit it
   in MHz (14.000–14.350); press Enter to apply or Escape to cancel. Mode changes keep the current frequency. Each new contact records its
   mode; correcting a contact shows and preserves its original frequency and mode.
   The band panel continues to show the live radio state.
6. Toggle Run/Search & Pounce and light/dark mode to explore the layout.
7. Close and reopen the same database. Contacts, deletions, the current draft, and
   an unfinished correction (including its parked draft) recover automatically.
   Drafts checkpoint after 300 ms of inactivity. Normal close waits for pending
   saves and a final checkpoint; storage failures keep the window open.
8. Choose **Back up log** to create a consistent backup beside the database. The
   status shows its path. To restore with the original application stopped, choose
   a new destination (existing files are never overwritten):

   ```sh
   cargo run -- --restore-from /path/to/backup.sqlite --database ./recovered.sqlite
   ```

Contact entry is held while a save is pending. Rows and “Logged” feedback appear
only after commit. On failure the entry remains available and **Retry save** retries
the same request. Recent typing since the last checkpoint can be lost on a crash;
manual frequency/mode and presentation settings currently reset on restart.

## Configured contest workflow

Choose **New session**, select Field Day or CQP, and enter station location,
class/category, operators, logger and maximum power. Every configured log supports
scoring and file export. Contest-date mismatches appear in review as advisory
warnings; they do not disable scoring or export. You decide which files to submit.
Use the session selector to return to an older log.

For CQP, the entry fields become **Serial** and **County / state**. Read the durable
sent number on either display before transmitting it. **Abandon exchange** skips
that number explicitly. Incomplete copied exchanges remain loggable for review;
known duplicates are never blocked or deleted automatically.

**Notes / flags** adds notes, uncertainty or explicit score exclusion, and lets a
correction change UTC/frequency/mode. **Review / export** collects submission contact
details, Field Day bonus claims/evidence, or CQP off-times. Acknowledge the review
before exporting. Field Day generates a summary worksheet and dupe sheet for the
official ARRL entry process; CQP generates Cabrillo. Both include ADIF and review
artifacts. The logger writes files locally and does not submit an entry.

## What is real, and what is a sketch

- Real SQLite-backed entry, revisions, corrections, delete/undo, draft recovery,
  backups, elementary checks, duplicate feedback, UTC clock, repeat cues, and a
  synchronized second window.
- Demo contacts and demo station/exchange identities are fictional. Normal logs
  start empty. Radio state is manually entered and does not control hardware.
- The band display uses US 20m allocations and control-operator license classes.
  The class overlay and out-of-range warning follow USB, CW, or Data selection.
  Data is a generic logging category, not a modem or a specific digital protocol.
  Mode changes do not control a radio. Occupied signal bandwidth is not calculated.
  Boundaries follow [ARRL frequency allocations](https://www.arrl.org/frequency-allocations)
  and [Part 97](https://www.arrl.org/part-97-text). Voluntary activity band plans
  and other jurisdictions are not implemented.
- Run/Search & Pounce switch currently changes presentation only.
- Field Day and CQP have pinned 2026 scoring, duplicate rules, review, and submission
  artifacts. The first implementation supports one main/fixed station; GOTA,
  satellite, mobile and multi-transmitter workflows remain unsupported.
- CQP serials are persisted before display, parked during corrections, consumed
  atomically with a save, and never reused after abandonment or deletion.
- No CAT, ADIF import, external definition loader or peer networking yet.
- The UI uses the SQLite worker through application commands. See
  [the core contract](docs/logging-core.md) for APIs, recovery, and validation.

## Structure

- `ui/app.slint`: shared colors, controls, logging layout, and operator window.
- `src/main.rs`: startup, database/session selection, and offline restore.
- `src/application.rs`: editable workspace, commit completion, retries, demo setup,
  and backup coordination, independent of Slint.
- `src/ui_adapter.rs`: Slint callbacks, setup/review forms, incremental contact models, and operator display.
- `src/contest/`: versioned Field Day/CQP rules, validation, scoring and local export.
- `tests/contests.rs`: rule fixtures, serial lifecycle and source-preserving migrations.
- `docs/contests.md`: supported categories, serial policies, export workflow and sources.
- `src/lib.rs` and `src/core/`: typed records, SQLite worker, immutable revisions,
  projections, draft checkpoints, and backup/recovery APIs.
- `tests/core_domain.rs` and `tests/logging_core.rs`: core and on-disk storage tests.
- `src/sections.rs`: offline ARRL/RAC section names for entry readback.
- `src/band.rs`: the prototype's US 20m privilege calculations.
- `src/tests.rs`: headless UI and correction workflow tests.
- `docs/proposal.md`: product and architectural direction.
- `docs/replication.md`: proposed SQLite CRDT revisions, peer synchronization, and N1MM compatibility boundaries.
- `docs/logging-core.md`: implemented core contract, milestone boundaries, and validation results.

Domain records and application workflows stay independent of Slint. The adapter
polls worker completions without waiting on database work in the event loop.

## Validation status

Run `python3 scripts/validate.py` for formatting, Clippy, tests, and real rendered
UI workflows with an HTML screenshot gallery at `target/ui-validation/index.html`.
Use `--offline` with cached dependencies or `--ui-only` while iterating on layout.
See [validation and visual inspection](docs/testing.md) for coverage, limitations,
agent workflow, and optional interactive Slint MCP automation.

Run `cargo test` for logging-core, band boundary, phonetic readback, and headless UI tests.
Core tests cover on-disk contact history, retries, transactional drafts, backup/restore,
projection rebuilds, integer boundaries, and process-crash recovery. See
[the core contract](docs/logging-core.md#validation) for workload results. The UI
tests cover keyboard and accessibility activation, list virtualization and scrolling,
model reuse, correction/draft restoration, commit-aware feedback, failed-save
retry, selection identity, backup/restore, and persisted session recovery. Slint debug metadata is enabled in
debug builds for the UI tests; the testing backend is a development dependency only.

Window sizing uses preferred dimensions plus minimum dimensions. The rendered
suite captures real fonts, minimum/preferred sizes, simulated 150% scaling, and both
windows without a desktop. Real monitor placement, native input and OS window
behavior still require a desktop check with `cargo run`.

Final distribution licensing and the application license remain to be selected.
