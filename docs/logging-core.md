# Durable logging core (milestone 1)

The `logger::core` library implements local storage independently of Slint. The
desktop UI now uses it through `logger::application::DesktopSession` and the Slint
adapter in `src/ui_adapter.rs`. Native Field Day/CQP rules and exports live in
`src/contest`, outside the storage core. Networking and radio adapters remain later work.

## Ownership and API

`LoggingCore::open(path)` starts a dedicated thread, initializes/opens one SQLite
connection, and returns after startup succeeds. Keep the database on local disk
and give one application instance ownership of it. Do not share an active database
file between stations. `open` and offline restore are startup/maintenance calls;
normal operations enqueue bounded requests and return `Pending<T>`.

Use `Pending::try_result` in an event-loop adapter or `Pending::wait` outside the UI
thread. Consume each completion once. A full queue returns `QueueFull` before
accepting work. A dropped completion does not cancel accepted work. Shutdown
finishes accepted work in FIFO order and joins the worker. Worker disconnection
fails pending callers; explicit shutdown also reports a worker panic.

```rust,no_run
use logger::core::*;
use std::collections::BTreeMap;

let core = LoggingCore::open("station.sqlite")?;
let session = SessionDefinition {
    id: SessionId::new(),
    name: "Local log".into(),
    definition: b"local log definition v1".to_vec(),
    station: BTreeMap::from([("callsign".into(), "W1AW".into())]),
    format_version: FORMAT_VERSION,
    resolver_version: RESOLVER_VERSION,
    engine_version: "prototype-v1".into(),
};
let session = core.create_session(session)?.wait()?;
let station = core.identity()?.wait()?;
// Construct a full ContactSnapshot from copied information and radio state.
// A Create must name station.station_id as owner and declare its initial revision.
// Retain WriteRequest unchanged until its committed result is known.
core.shutdown()?;
# Ok::<(), CoreError>(())
```

The API exposes session creation/listing, contact writes/reads/history, workspace
checkpoints/recovery, verification, projection rebuild, backup, and shutdown.
Sessions freeze the exact definition bytes, station configuration, engine version,
format version, and resolver version from creation. Identical session creation is
idempotent; changed content under the same ID is rejected. Operator/logger
attribution belongs in each contact snapshot rather than mutating that definition.

## Records and encoding

Contact and revision IDs are UUID v4 values, generated locally once per operation.
Their comparison order is unsigned lexicographic UUID-byte order, independent of
creation time. Station identity denotes authorship and ownership; replica identity
and incarnation denote this database history. Operator IDs identify people.

The only authoritative contact source table is `revisions`. Its first operation is
`Create { session_id, owner_station_id, snapshot }`; subsequent operations are
`Set { snapshot }` and `Delete`. `ContactIdentity` is a derived read/command shape,
not a separately stored object. Each contact has exactly one owner-authored Create
with no parents; a partial unique index prevents duplicate creations. Log and owner
metadata cannot be supplied on Set/Delete operations. Contact and revision IDs stay
distinct. Indexed creation metadata is verified against the canonical payload.

A snapshot contains the complete UTC contact time, callsign as copied, string-valued
sent/received exchanges, integer-Hz operating frequency, logged band, radio mode,
notes, and radio-operator/logger attribution. Exchange leading zeros are preserved.
The core does not infer a digital protocol from `Data` or equate radio modes with
contest scoring modes. Band/frequency agreement and contest rules are later
validation concerns; blank callsigns/field names and invalid numeric frequency
representations are structural errors.

Format-2 immutable payloads use compact UTF-8 JSON with recursively sorted object
keys and no whitespace. Keys use Rust string ordering (equivalent to UTF-8 byte
ordering). UUIDs use lowercase hyphenated strings; timestamps use UTC RFC3339 as
serialized by chrono, retaining fractional precision. Integers use decimal notation;
strings retain exact Unicode code points without normalization, using serde_json's
JSON escaping. Arrays retain order; revision parents are unique and sorted by UUID
bytes. No floating-point fields are allowed in the format-2 domain records.

Store the resulting canonical bytes unchanged. Identity collisions are checked by
exact content, not a noncryptographic hash. A digest/signature scheme is deferred
until authenticated replication; it must reference the frozen canonical bytes.
`canonical_bytes` is the encoder; it is not an untrusted network acceptance API.
Historical bytes are never rewritten to match a newer serializer.

## Transactions and retries

A `WriteRequest` carries a request ID, intended revision ID, informational creation
UTC, author operator, full change, and optional workspace transition. Station
authorship comes from the local identity; it cannot be supplied by the caller.

Each transaction validates the command, inserts immutable records and parent edges,
appends journal entries, resolves the affected contact, updates its projection,
applies its workspace transition, records its request receipt, and commits before
replying. Creation writes one source revision and one revision journal entry.
Parent edges use deferred composite foreign keys to enforce same-contact membership
within complete transaction batches. The resolver validates exactly one Create,
root authorship, complete ancestry and acyclicity before a local write commits. SQL triggers reject updates/deletions of source
history, journal entries, and receipts.

Retry the exact request after an uncertain result. A stored receipt returns its
original result without reapplying the workspace transition, even if later edits
exist. Reusing a request ID with different content is an error. Distinct contacts
with identical QSO data remain distinct; contest duplicates are not SQL uniqueness
violations. Failed transactions leave no receipt and can be retried.

Corrections/deletions name the currently effective revision. Stale bases and
conflicted contacts are rejected by this local write API. Restore names a current
deletion and creates a new `set` revision with an explicit snapshot. Undo is a
restore operation, never removal of history. The UI connector must preserve the
original contact metadata when constructing a correction snapshot.

The pure resolver accepts a complete revision DAG, rejects malformed ancestry,
retains concurrent heads, applies owner priority only among heads, and breaks ties
by UUID bytes. A descendant supersedes its ancestors regardless of author. Network
ingestion, incomplete dependencies, and interactive conflict resolution are not
exposed yet. Normal writes update one contact; full rebuild is a maintenance task.

The journal records newly accepted sessions and revisions (including Create) in
the same transaction as their insertion. Its sequence is local acceptance order,
not contact chronology. History and journal are not pruned in this version.

## Workspaces

A workspace is either a new draft or a correction containing a target/base revision,
parked new draft, and correction text. Drafts distinguish editor/search text from
explicitly accepted values. Live radio state, focus, caret, and transient cues are
not part of revision history.

A new workspace has generation 0 and requires `expected_generation: None`. Each
subsequent checkpoint requires the stored generation and advances by exactly one.
The workspace's session cannot change. Correction targets/base revisions must
belong to that session/contact, but may be stale: recovery must not erase work
merely because its target subsequently changed.

Include a workspace update in a contact write to consume the draft or restore its
parked draft atomically with the contact. A generation mismatch rolls back the
entire write. The caller coordinates editor updates while submission is pending;
the core never guesses which newer text can be cleared. Recovered work remains
unfinished. Only acknowledged checkpoints carry the storage durability guarantee;
the desktop adapter checkpoints after 300 ms of idle editing and forces a final
checkpoint before close. Contact submission queues the required draft checkpoint
and the contact write as one worker job. They remain separate transactions, so a
failed contact write leaves the submitted draft recoverable. The operator can
type into the next draft during the save and next serial reservation. A failed
save keeps the original request available for retry and preserves the next draft
in memory. After the save, the next draft follows the normal checkpoint policy.
The next serial is displayed only after its reservation commits, and submitting
another contact waits for the save and any required serial reservation. Worker
completions wake the desktop event loop, with its regular timer as a fallback.

## Durability and recovery

The connection enables foreign keys, WAL, `synchronous=FULL`, and a two-second busy
timeout. Error categories distinguish busy, full, I/O, encoding, validation,
identity collision, stale state, incompatibility, and worker failures. The original
SQLite error is retained. Guarantees still depend on filesystem/device behavior.

Schema version, immutable format version, and resolver version are separate.
The current prototype uses schema 3, source format 2 and resolver version 2.
Bootstrap runs transactionally and records the exact schema SQL. Unrecognized and
older/newer schemas are rejected without conversion. There is no real data to
migrate at this stage; default filenames use `v3` to leave older prototype files
untouched. An explicit older path needs a fresh `--database` destination instead.
Restore accepts only backups of the current schema.

`verify` checks SQLite integrity/foreign keys, canonical source records and indexed
membership, journal coverage, revision ancestry/edges, effective snapshots, indexed
projection columns, and head sets. The serial high-water projection tracks the
highest numeric sent serial in every contact history by session and station.
Revision inserts maintain it in the same transaction. Opening an existing
schema 3 database initializes the projection from history if needed. Verification
checks the projection, and rebuild and restore reconstruct it. Serial reservation
uses this projection and the indexed allocation ledger to choose the next number.

`rebuild_projections` first validates source history, then replaces derived
projections in one transaction. Source revisions stay intact. Verification enumerates every revision history, so malformed
histories without a Create are rejected rather than skipped. There is no automatic
full rebuild on each open/save.

`backup` uses [SQLite's online backup API through rusqlite](https://docs.rs/rusqlite/0.38.0/rusqlite/backup/struct.Backup.html) to create a new path, refuses to overwrite
existing files, and completes before reporting success. Backup is a bounded-worker
maintenance operation and can delay queued writes; invoke it between contacts.

`LoggingCore::restore_backup(source, destination)` is offline replacement recovery.
It requires an unused destination, verifies the backup's source records, stages a
copy, assigns a fresh replica ID and journal incarnation, rebuilds/verifies
projections, checkpoints/closes it, and publishes it without overwriting an old
database. The source and old database remain available. On Unix, publication also
syncs the parent directory. The staging/publish step uses hard links and therefore
requires a filesystem that supports them.

Restore preserves station identity and historical authorship. Stop the original
station before resuming the restored one. This is not a cloning/enrollment API:
a second active station must receive a new station identity before writing.
Unmanaged database copies and identity-clone detection are deferred to replication.

## Desktop connection (milestone 2)

Normal startup resumes one supported Field Day entry session or creates an empty
one. Multiple sessions require explicit `--session UUID`; incompatible contest
snapshots and ambiguous workspace recovery are rejected instead of silently
reinterpreted. `--demo` uses a separate database and seeds samples only on creation.
Configured Field Day/CQP sessions now use separate pinned rule snapshots; see
[contest workflows](contests.md). Legacy unconfigured sessions remain unchanged.

`DesktopSession` owns the workspace, cached effective contacts, base revision of a
correction, and durable undo candidates recovered from deletion history. It keeps
one operation in flight; newer typing can coexist with an older checkpoint, whose
completion advances only the persisted generation. A contact write first ensures
the current editor is checkpointed, then commits the revision and post-save
workspace together. The adapter freezes entry until completion and retains failed
requests unchanged for retry. Normal close waits for pending work and a final
checkpoint; a checkpoint failure leaves the window open with the entry intact.

The Slint adapter reuses the contact model and translates row positions to stable
contact IDs at the callback boundary. Contact selection survives row insertion and
removal. Correction snapshots retain original UTC/frequency/mode and unchanged raw
exchange values. Both windows render the same pending/success/failure state. A
10 ms timer polls completions; it does not rebuild/scan contact rows on idle ticks.

The Back up log button checkpoints current editable state and queues an online
backup beside the database. Offline `--restore-from BACKUP --database NEW_PATH`
uses the managed restore API before opening the replacement. Manual frequency/mode,
theme, and run/search presentation state currently reset on startup. These are
local operating preferences, not replicated revisions.

## Validation

Run:

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo test --release --test logging_core sizing_case -- --ignored --nocapture
mkdir -p target/core-benchmark
TMPDIR="$PWD/target/core-benchmark" cargo test --release --test logging_core startup_load -- --ignored --nocapture
```

Domain tests cover decimal frequency parsing, canonical encoding, preserved zeros,
owner/non-owner conflicts, descendants, multiple parents, late branches, and invalid
ancestry. On-disk storage tests cover lifecycle/reopen, receipts, immutable-ID
collisions, transactional workspace consumption, stale generations, backup/restore,
projection repair, schema incompatibility, immutable triggers, and worker failure.
Failure tests inject a receipt-insertion error after provisional writes and exit
subprocesses before commit and after commit but before consuming the reply.

The ignored sizing test creates 5,000 contacts with a correction each and prints
save p95 and projection-rebuild duration. A separate ignored startup test builds
the same workload plus a recoverable correction workspace, closes the database,
and measures 30 reopens with fresh workers/connections. It loads all 5,000 decoded
contact snapshots and the workspace through the public API without rebuilding.
Measure on target hardware/storage.

Validation completed on the local Linux development environment after dependencies
were fetched:

- Full Rust test suite, including native contest fixtures, including headless UI and on-disk core
  tests; the two explicit workload benchmarks remain opt-in.
- Clippy for all targets with warnings denied.
- Formatting check, locked offline dependency resolution, and release desktop build.
The following measurements predate schema 3 and are historical baselines, not
new-format performance guarantees.

- Initial release sizing workload (`/tmp`, memory-backed tmpfs): 5,000 contacts,
  10,000 revisions; save p95 approximately
  **0.290 ms**, projection rebuild approximately **641 ms** (whole test: 3.46 s).

Startup benchmark on the local NVMe-backed btrfs workspace filesystem (30 reopens,
5,000 contacts / 10,000 revisions, one correction workspace, approximately 41.8 MiB
main database):

| Phase | Median | p95 |
|---|---:|---:|
| Open database and initialize worker | 1.297 ms | 1.411 ms |
| Read identity and sessions | 0.091 ms | 0.235 ms |
| Load all contact projections | 32.908 ms | 43.324 ms |
| Recover workspace | 0.208 ms | 0.366 ms |
| Total | **34.071 ms** | **44.750 ms** |

The first reopen took 41.772 ms total. Every sample used a new connection; the OS
filesystem cache was warm from fixture creation. Timing includes decoding and
transferring complete contact snapshots to the caller, but excludes UI startup,
rendering, fixture creation, validation assertions, and shutdown. This is a core
reopen/load measurement, not cold-boot or end-to-end desktop startup timing.
Individual phase percentiles do not sum to the total percentile.

Compilation exposed unsigned integers at the SQLite boundary. The adapter now uses
SQLite's signed 64-bit integers while preserving the domain's checked unsigned Hz
and generation types. A regression test verifies the maximum supported frequency
round-trips and an overflowing workspace generation leaves persisted state intact.

The startup benchmark sets `TMPDIR` to the workspace because the default `/tmp` is
memory-backed on this machine. The earlier save/rebuild figures used that tmpfs;
they do not measure disk commit latency. These development-machine measurements
are not Raspberry Pi, production-storage, power-loss, or cross-platform guarantees.
The subprocess tests exercise process termination, not physical power failure.

Milestone-2 headless UI tests also cover empty normal logs, commit-before-feedback,
repeated submission, close/reopen of corrections and parked drafts, undo after
restart, retry following injected storage failure, a newer draft surviving an older
checkpoint, stable row selection, demo seeding/session selection, close failure,
and backup containing the current workspace. A real Xvfb desktop smoke check could
not run in the sandbox because Xvfb could not bind its display socket; real display,
font/scaling, and second-monitor checks remain manual desktop validation.

Schema 3 also includes active-session selection, person identities, serial
reservation/consumption/abandonment and authored report revision records. Serial
uses reference permanent creation revision IDs, so projection rebuilds preserve
those references. See [contest storage policies](contests.md#storage-and-validation).

The creation-revision adoption tests cover all 24 orders of a complete four-node
branch/merge batch, creation/index consistency, duplicate roots, missing creation,
strict metadata placement, initial-snapshot edit/delete recovery and inherited
serial high-water behavior. The isolated experiment was retired after adoption;
see its [historical findings](contact-source-results.md).

Adoption validation: 68 normal tests pass (two explicit workloads excluded), Clippy
with warnings denied, formatting and the release build pass. The schema-3 full-core
release sizing test was also run separately with `TMPDIR` on NVMe/btrfs under
`target/main-creation-benchmark`: 5,000 contacts / 10,000 revisions, save p95
2.319 ms and source verification plus projection rebuild 1.316 s. This is one run
on this machine, not a cross-schema speedup claim; normal open/save does not invoke
a full rebuild.
