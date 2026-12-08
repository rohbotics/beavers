# Validation and visual inspection

Run from the repository root:

```sh
python3 scripts/validate.py
# With dependencies already cached:
python3 scripts/validate.py --offline
# While iterating on UI/layout:
python3 scripts/validate.py --offline --ui-only
```

Python 3's standard library and the Rust toolchain are sufficient. No desktop,
Xvfb, Python packages or Slint testing token is needed for this workflow.
The runner checks formatting, Clippy (warnings are failures), the regular test
suite, and an explicit rendered workflow suite. It continues after a failed check
to collect useful diagnostics, and returns nonzero if any check fails.
Each command has a 15-minute timeout; a cold build may require running Cargo first.

Artifacts are written to `target/ui-validation/`:

- `index.html`: screenshot gallery, check results and links to logs.
- `report.json`: machine-readable commands, exit codes, timing and image names.
- `format.log`, `clippy.log`, `tests.log`, `rendered.log`: diagnostics.
- `fd-*.png`, `cqp-*.png`, `pota-*.png`: actual rasterized windows, including the operator display.

`--output PATH` selects another artifact directory. Generated captures are replaced
on the next run, so copy a report directory to retain a comparison. The report
is produced even if a command fails; captures from earlier completed stages remain
useful when a later stage fails. The GitHub Actions workflow in `.github/workflows/validate.yml` runs this command
on Linux and always uploads the output directory, including on failures. The
workflow itself still needs its first run on GitHub; local validation is described
below.

## Test layers and boundaries

1. **Domain and storage:** existing tests under `tests/` exercise rules, source
   records, serial allocation, SQLite transactions, history, crash recovery,
   rebuilds, backup/restore, and exports.
2. **Application/UI behavior:** `src/tests.rs` uses the production adapter and a
   mock Slint backend. These fast tests cover keyboard navigation, accessible
   actions, selection/virtualization, corrections, retries and persistence.
   The mock renderer uses fixed text metrics and cannot establish layout quality.
3. **Rendered workflows:** `src/tests/rendered.rs` uses Slint's software renderer,
   real font measurement, the production adapter/application and isolated on-disk
   SQLite databases. It creates Field Day and CQP logs, activates the log
   control through accessibility, waits for durable saves, corrects a contact,
   adds 60 fictional contacts with varied callsigns, exchanges, phone/CW modes,
   portable calls, county-line exchanges, duplicates, notes and flags, then opens
   review, changes theme, and reopens the saved database. Populated captures show
   the beginning, middle and end of each 61-contact log plus minimum-size scrolling.
   Keyboard assertions verify scrolling to the final row, full
   visibility of the selected row inside the list viewport at both sizes, and opening
   the correct contact from that scrolled selection. Assertions verify
   committed/corrected/reopened contacts, nonblank captures, and bounds of selected
   important fields. Captures cover setup at preferred/minimum sizes, empty and
   populated logs, correction/details, review, minimum-size dark mode, 150% scale,
   the operator window and reopen. Setup also has a minimum-size dark dialog
   capture. Dialog tests exercise Escape/Close, disabled background actions,
   validation errors, and preserving the current log and unfinished draft.
   These tests are ignored by ordinary `cargo test`
   and run explicitly by the validation command.
4. **Visual inspection:** open the generated PNGs with an image viewer (agents
   should use `view_image`), and use the gallery to compare states. Check text
   clipping, overlap, spacing, contrast, focus visibility and hierarchy. A passing
   test is evidence of behavior and selected geometry, not aesthetic acceptance.

The rendered suite is an in-process integration test. It does not exercise command
line parsing, production event-loop startup/shutdown, operating-system window
management, actual monitors, native IME, or a screen reader. The existing storage
crash tests and export tests remain separate rather than being duplicated here.
Mock time advances explicitly while waiting for SQLite worker completion; waits
have deadlines rather than relying on a fixed sleep to assume a save completed.

## Working independently on future changes

Before changing behavior, identify its existing test layer. Add a workflow test
when the change crosses boundaries or can lose data. For a visible state, add a
named capture to the rendered suite and assert any important layout invariant.
Use accessible labels to interact with controls; use application callbacks where
setting up a scenario is not itself the behavior being tested. Do not replace
keyboard/input tests with property setters.

After a UI change, run the rendered suite, inspect the affected captures and both
window sizes, then run the complete validation command before calling it finished.
Report behavioral failures separately from visual findings. Leave product design
changes for their intended milestone unless a framework defect blocks inspection.

Initial inspection exposed the current design issues without changing the UI:
setup/review originally occupied nearly the entire preferred window with the
operating screen visible around the edges. Setup now uses a centered, framed
in-window dialog with a dimmed backdrop, a close button, scrolling content and
anchored footer actions; the original operator/logger row competed with scoring. Operator/logger fields
now live inside the expandable contact box alongside notes and flags. A centered
chevron opens/closes it and shows a dot when notes or flags are present. Log actions
are grouped with the compact selector in the footer, with scoring beside the
contact list. The footer uses one aligned row and stays quiet when idle; progress, errors and
action notifications add a message row only while present. Routine
save confirmations expire after four seconds, while storage errors remain visible. The contact box reserves two lines for readbacks, grows for wrapped exchanges,
and adds warning rows only when needed. DUPE appears beside the contact heading.
Station identity and the complete sent exchange now appear together
above contact entry, while log/contest selection lives in the bottom bar. At the minimum size, the bottom of the Field Day setup explanation
is clipped in the captured viewport. These are inputs to the planned
setup/operating-screen redesign; the current visual state is not an approved
baseline.

## Rendering reproducibility

Slint and its testing backend are pinned together at 1.18.1. The testing API is
preliminary and may change even in patch releases; keep it behind the test helpers.
The software renderer needs no GPU or display server. Captures use installed fonts
and native-widget styling, so operating system, font packages and Slint version can
change the pixels. The suite fixes the main clock labels but contact times and
other live status still vary. The 150% scenario explicitly simulates scale-factor
changes; real multi-monitor behavior still needs a desktop check.

We deliberately do not approve the current layout as a golden pixel baseline.
After the redesign, a pinned CI image, bundled/versioned fonts, controlled contact
and clock timestamps, and reviewed reference images would make image-diff gates
useful. For now, geometry assertions plus actual visual inspection avoid treating
font or timestamp changes as regressions, or treating the current layout as correct.

## Optional interactive automation through Slint MCP

Slint 1.18.1 also includes an embedded MCP server for inspecting elements, taking
screenshots and driving input in a running executable. For exploratory agent work:

```sh
SLINT_EMIT_DEBUG_INFO=1 SLINT_MCP_PORT=8080 SLINT_BACKEND=headless-software \
  cargo run --features slint/mcp -- --database /tmp/logger-inspection.sqlite --demo-cqp
```

Use a fresh disposable database path for a clean run; demo changes persist. Connect
an MCP client to `http://127.0.0.1:8080/mcp`. `initialize`, then `tools/list`, exposes
the supported operations and argument schemas. The MCP feature is opt-in via the
Cargo command, following Slint's guidance. It is not enabled in normal builds or
required by the validation runner. Building it may fetch additional dependencies.
This optional interactive route has not been exercised by the validation suite.

Slint's separate Python system-testing client can launch applications, query
accessible elements and capture screenshots, but its current distribution requires
a license access token. We do not need that dependency for these Rust workflows.

Official references:

- [Slint 1.18.1 testing API and MCP/headless guidance](https://docs.slint.dev/latest/docs/rust/i_slint_backend_testing/)
- [TestingBackendOptions (real renderer selection)](https://docs.slint.dev/latest/docs/rust/i_slint_backend_testing/struct.TestingBackendOptions.html)
- [Slint Python system testing and installation](https://testing.slint.dev/)
- [Python window screenshot API](https://testing.slint.dev/api/window/)


POTA catalog checks are in `tests/parks.rs`; their directory data is a marked test
fixture, never a bundled production park list. Run the standalone scale measurement
with `cargo test --release --locked --offline --test parks full_size_catalog_import_and_search -- --ignored --nocapture`.
