# Current next steps

Updated 2026-11-21. This is the current working sequence; the original proposal
remains background. CAT and replication implementation are paused while we finish
single-operator, manual-radio logging. The Lua activity engine backs new Field Day/CQP/POTA logs.

## Completed foundation

- Durable SQLite worker, immutable contact history, corrections/delete/undo,
  draft recovery, backup/restore and UI connection.
- Field Day/CQP setup, scoring, review/export and durable CQP serials. New logs
  use Lua packages; earlier native log definitions remain supported.
- Separate Field Day and CQP demos.
- Package-driven received fields and duplicate previews, with versioned
  definitions for newly configured logs and support for reading older definitions.
- Manual POTA activation setup, Lua validation/UTC-day progress, ADIF mapping and
  an offline park catalog with immutable per-log selection snapshots.
- [Repeatable validation and visual inspection](testing.md): Rust checks plus real
  headless Field Day/CQP workflows, screenshot gallery, and CI artifact capture.
- Creation-as-revision adopted in the main core: schema 3, source/resolver version
  2, no separate authoritative contact identity table. Older prototype files are
  not converted; fresh default filenames keep them untouched.

## Completed: first POTA activation slice and offline catalog

POTA now uses the Lua engine without contest points or a required exchange. The
manual flow supports one park/operating location per log, multi-day UTC progress,
optional signal reports and park-to-park references, corrections and reviewed
ADIF export. A separately cached directory supports offline reference/name search,
active-reference selection and explicit cross-border location choices. The log
retains the selected park snapshot and catalog version, not the entire directory.

See [activity engine / POTA operation and catalog import](activity-engine-api.md).
No automatic log uploads, park spotting, satellite/repeater metadata or multi-park
activation setup is claimed. Personal logbook inclusion and award confirmations
remain separate work.

## Next: settle the log model and setup flow

Design before implementation. Start from the user action **New log**, rather than
requiring every activity to be a timed contest entry.

Agreed direction:

- A named log has a purpose: general logging, contest or activation. Purpose
  selects relevant defaults, fields, checks and exports.
- One local SQLite database holds multiple logs. The current `sessions` storage
  can evolve behind this terminology; renaming tables is not itself a milestone.
- Personal logbook includes the user's own selected logs without copying contacts.
  Inclusion is explicit and repeat-safe, with corrections remaining linked.
- Club-call logs stay separate from personal credit; operator attribution records
  participation. Portable/alternate callsigns need an explicit identity policy.
- Future club collaboration is **Join shared log**. Devices replicate that log;
  personal inclusion settings remain local by default. Joining is not implemented
  in this next milestone.

Produce a reviewable setup flow and operating-screen layout by walking through:
general home logging, a personal POTA activation, CQP, and a club Field Day log.
WAS is a cross-log evaluation of the personal logbook, not a special logging session.

Resolve before coding:

- Minimum setup fields for each purpose and a clear preview of the sent exchange.
- Which configuration is fixed and how mistakes can be corrected without silently
  rewriting historical station identity, location or transmitted exchanges.
- How station callsign/portable identity and log inclusion are represented.
- The minimal contact facts needed for general logging and activation exports.
  Specific program/award requirements need verification before implementation.

## Then: implement the manual operating experience incrementally

Proposed implementation order, subject to the setup/model design above:

1. Introduce the general-log path and coherent New/Open log setup, retaining the
   existing contest handlers and source history underneath.
2. Reorganize the operating screen around manual frequency/mode, sent/received
   information, save status and contact correction. Persist manual radio settings;
   streamline solo identity entry and move infrequent controls out of the entry row.
3. Make review/export a coherent flow, separating contact issues, activity-specific
   claims and submission details. Preserve keyboard navigation and draft recovery.
4. Add the agreed activation context and export behavior, then personal-logbook
   inclusion. Detailed POTA support and award/confirmation tracking require their
   own scoped acceptance criteria rather than being assumed complete by the UI.

These are proposed slices, not implementation already authorized or completed.
Keep the durable source contract stable where possible; derived indexes and UI
presentation can evolve without copying or rewriting contacts.

## Release readiness and extensibility

- Support historical databases and backups with immutable, transactional
  migrations and fixtures from shipped releases. Preserve replay by recorded
  activity package and runtime ID. Provide read-only contact history and raw
  export when an old scoring runtime is unavailable.
- Move whole-log scoring and export generation off the UI thread. Acknowledge
  durable saves promptly, discard derived results when contact or report
  revisions change, and reuse one evaluation and UTC date across export
  artifacts. Measure responsiveness and evaluation limits on representative
  large logs before setting supported sizes.
- Extend the versioned definition to support general logs and future purposes.
  Reuse the package-driven entry interface as setup, review, and export become
  more adaptable.
- Add native Windows and macOS builds and core tests in CI. Exercise production
  launch, clean shutdown, reopen, and backup restore with disposable logs.
- Make checkpoint-ordering tests use explicit dispatch and completion points.
  Isolate rendered screenshot output by validation run so partial runs cannot
  report stale images.

## Deferred work

- Initial read-only Hamlib `rigctld` CAT integration, followed by separately scoped
  tuning/control commands.
- Peer replication and shared-log joining, then the paired-device companion flow.
- Broader imports, award confirmation services and additional contest/program
  support. Their order can change with operating priorities.

See [current core behavior](logging-core.md), [contest scope](contests.md), and the
[replication proposal](replication.md) for implemented boundaries and future design.
