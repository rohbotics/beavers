# Activity package API

Implemented 2026-11-15. New Field Day/CQP logs use embedded Lua packages. Native
`native-2026.1` definitions still reopen and evaluate with their original handler;
no existing definition or contact history is rewritten. POTA activation support
and its separate offline park catalog are implemented as of 2026-11-21.
New bundled logs use API 2 with the reusable runtime. Saved API 1 packages
and earlier API 2 snapshots use their recorded fresh-VM runtime.

## Files and ownership

- `src/activity/mod.rs`: versioned package/definition/field/fact/result types and
  the `ActivityEngine` interface.
- `src/activity/runtime.rs`: isolated Lua interpreter, limits, deterministic
  iteration and strict output validation.
- `activities/common.lua`, `field-day-2026.lua`, `cqp-2026.lua`: independent Lua
  implementations of configuration/contact checks, credit and duplicate rules,
  multipliers, bonuses, off-times, descriptions and export mappings.
- `activities/pota-2026.lua`: noncompetitive activation validation, UTC-day
  progress, duplicate keys and ADIF mappings.
- `src/parks.rs`: updateable park-directory cache and immutable selected-park metadata.
- `src/contest/lua.rs`: adapter for the existing desktop activity workflow.
- `tests/activity_engine.rs`, `tests/contests.rs`: contract, failure, native/Lua
  parity, persistence and performance coverage.

Lua owns activity rules. Rust owns SQLite, immutable contact history, durable
serial allocation, identities, file writing and standard ADIF/Cabrillo encoding.
The manual-radio UI supports Field Day, CQP and one-park POTA activations;
entry captions/examples consume package metadata. This is not an end-user package
installer, script editor or complete generic form designer. A third activity can
use the engine without a new scoring implementation, but may need setup/contact
fields in the UI. The broader log-model work remains relevant to POTA.

## Immutable package and log settings

`PackageSnapshot` retains package ID, exact Lua source, dependency data, API
version, runtime identifier and SHA-256 digest. The digest covers canonical JSON
of all these inputs. Incompatible versions or altered bytes are rejected. Source
and data are retained, not merely a URL/hash into an installed catalog.

`ActivityDefinition` combines that snapshot with activity-specific JSON settings.
It supports packages with and without competitive scoring. New configured desktop
logs use definition version 1, with separate station identity, pinned activity
package, and settings. The reader also accepts earlier flat definitions and the
original entry-only sentinel. The SQLite schema and existing source records stay
intact. New package revisions affect new logs, and reopening uses the saved package.

Runtime identity pins Lua 5.4.8 (`lua-src` 548.1.2), mlua 0.11.4, mlua-sys 0.8.3
and the recorded API semantics. `Cargo.lock` is retained and `build.rs` refuses an unnoticed
upgrade of these runtime dependencies. Future changes require an explicit
compatibility decision and runtime ID, never silent replay with new semantics.

## Verified packages and API 2 setup

Logger verifies the persisted package digest when it decodes a snapshot.
Creating a new package validates the identity and computes the digest once.
In memory the snapshot is immutable, and its clones share the same verification
and prepared setup state. Evaluating a handler still checks the size of that
call's input.

API 2 separates authored setup data from per-call input.

```lua
return {
  api_version = 2,
  id = "example.activity",
  setup = function(raw)
    return {
      default = { lookup = raw.lookup },
      per_handler = { keys = { eligible = raw.eligible } },
    }
  end,
  keys = function(input, reference)
    if reference.eligible[input.contact.band] then
      return {{input.contact.normalized_callsign, input.contact.band}}
    end
    return {}
  end,
}
```

`setup(raw)` runs in a sandbox at first use, once per loaded snapshot.
Its output is plain data. Logger retains it immutably on the host. A handler
receives the reference table named for that handler, or `default` when there
is no override. Nested reference arrays and maps support read-only indexing,
length, `ipairs`, and sorted `pairs`. Per-call values such as the draft,
contacts, settings, and report remain fresh. The handler never receives the
raw authored setup data unless the package explicitly returns it from setup.

Each call receives a read-only Lua view of the selected reference data, so
duplicate previews can avoid materializing the whole package dataset. Setup has
the default runtime limits, and its serialized result is limited to 512 KiB.
An error in setup prevents evaluation of that loaded snapshot.

## Lua module

Both versions use the same handler names. In API 1, the handler's second
argument is a fresh copy of the retained package data.

The combined text chunk returns a table:

```lua
return {
  api_version = 1,
  id = "example.activity",
  describe = function(_, data) return description end,
  validate = function(settings, data) return issues end,
  contact = function(input, data) return contact_issues end,
  keys = function(input, data) return duplicate_keys end, -- optional draft preview
  evaluate = function(input, data) return evaluation end,
}
```

There are no storage/serial-allocation callbacks. The second argument is retained
reference data, including county/section lists, bands, issue identities/messages
and policy flags. `describe` returns setup/sent/received field metadata, serial
requirement and export formats. `validate` and `contact` return structured issues;
English display text does not control scoring or export eligibility.

The desktop renders received fields in the order returned by `describe`.
Nonempty, unique field keys identify values through entry, draft recovery, and
contact correction. Labels and examples drive the display, and required fields
determine whether Enter on the callsign advances to the exchange. Packages
continue to determine validation and scoring for incomplete exchanges.

The optional `keys` hook takes settings and one draft contact. It returns zero or
more ordered lists of strings, using the same keys as the package's evaluated
contact rows. The application shows a duplicate preview when every returned key
has already been worked, ignoring the contact being corrected. Earlier Field
Day and CQP packages without the hook retain their legacy previews. Setup,
contest reports, and submission formats still use their existing workflows.

`evaluate` receives settings, ordered contact facts and report claims. Facts
include stable contact ID, UTC seconds/nanoseconds, raw callsign/exchanges, frequency
in Hz, band, mode and its original variant, notes, review/exclusion flags and
conflict state. Unicode-normalized text is provided alongside raw values, never
written back to source history. The contest adapter supplies nanosecond timestamps
for event/operating/off-time comparisons; timestamps outside that supported range
produce an explicit unavailable evaluation rather than integer wraparound.

Rust orders contacts by UTC/nanoseconds/ID, rejects repeated identities and omits
deleted contacts. Scripts receive values, not mutable source records. Evaluation
returns one result per input ID, issues, optional score totals and export plans.
Issues have a stable code and independent review, score-blocking and
export-blocking policies. Contact results include duplicate keys, multiplier keys,
credits and points. Noncompetitive packages can omit scores altogether.

After a contact commits, the desktop updates live duplicate previews immediately
and queues a full score snapshot on a worker. While that calculation is pending,
the entry remains available and review waits for the current score. A worker
result is applied only to the matching contact and report revision.

During desktop scoring, the host sets `report.include_export_plans` to
`false`. A package can skip constructing export rows in that case while
returning the same score, duplicate keys, and issues. CQP uses this field to
build Cabrillo rows on export. Calls that omit the field request the package's
normal export mappings.

Export plans contain structured data mappings; Rust validates/escapes the values
and writes standard files. The contest adapter consumes the worksheet/Cabrillo
mappings and preserves raw/lossless ADIF behavior. Export still requires review
and operator-provided entry details; nothing submits to an organizer.

## Runtime boundary

- The current runtime reuses one interpreter per host thread. Each call creates
  a fresh environment and initializes a fresh module. Standard-library tables
  are read-only and remain outside the call environment. Packages can shadow
  library names locally. Raw iteration of a library proxy does not enumerate its
  backing table.
- Each invocation installs a fresh instruction budget. It collects on success
  and discards the interpreter after a Lua error. The shared sandbox bootstrap
  runs once in the host, outside the package instruction budget.
- Packages supply text source. The host caches bytecode it compiles from verified
  packages in memory, keyed by the digest that includes the API and runtime.
  Each call initializes its module in a fresh environment. The cache keeps up to 16
  chunks of up to 512 KiB each.
- No filesystem, OS, clock, randomness, imports, bytecode loading, debug,
  coroutine, arbitrary host functions or protected error loops.
- Sorted `pairs`; `ipairs` for sequences; no address-derived `tostring`.
- Default limits: 32 MiB interpreter memory and 5 million VM instructions.
  Package/source/data limit 512 KiB; input limit 8 MiB; output depth at most 64.
- Validate identities, integer values, cycles and score arithmetic before accepting
  results. Failure is explicit, never a silent native fallback or an empty score.
- Evaluation failure preserves contact saving and drafts. The main screen shows
  **score unavailable**, Review shows the error, and contest export is blocked.

These controls apply to bundled, reviewed packages. They are not a security audit
of arbitrary downloaded Lua. Distribution, installation and signing remain future
work; do not infer those features from this runtime interface.

## Verification and performance

```sh
python3 scripts/validate.py --offline
cargo test --release --locked --offline --test contests lua_full_log_benchmark -- --ignored --nocapture
```

Parity coverage includes setup/power/category boundaries, all Field Day bonus
codes and quantities, modes, uncertain/excluded/conflicted contacts, duplicate
keys, CQP county lines, off-times, Unicode normalization, shuffled replay and
export file bytes. Runtime tests cover hash/version changes, offline snapshot
round trips, sandbox restrictions, instruction/memory limits, malformed output,
cycles, and activities without scores. Desktop workflows cover serial durability,
correction/delete/restore, reopening and backup/restore. A deliberate failing
package test verifies successful contact commits and exact-package reopening.

On this workspace, release full evaluation of 5,000 contacts measured about
127 ms for Field Day and 142 ms for CQP, matching the native result. These are
single-run measurements, not latency guarantees. Current desktop scoring uses a
full synchronous evaluation after relevant changes. Large-log background work or
caching can be added without changing the immutable source/package contract;
no incremental mutable Lua state or database projection rebuild is involved.

## POTA activation flow

Choose **New log → POTA activation**. Supply the on-air callsign and choose a park;
operator/logger defaults follow the callsign. The supported slice is one activated
reference and operating location per log, including multi-day direct contacts.
The rules package retains the November 2026 snapshot. It returns no score: the UI
shows estimated progress for each UTC day instead of points. Reports are optional,
and Enter in the callsign field logs without a required exchange.

Other park references can be comma-separated. The Lua ADIF plan expands them into
separate park-to-park records. Review offers **Export POTA ADIF** (`activation.adi`)
and **Export raw archive**. The latter preserves incomplete/excluded source facts;
use `activation.adi` for upload. No name, email, bonus claims or serials are required.
Specific digital modes (FT8/FT4/RTTY/PSK31), phone and CW are supported, as are
30m/17m/12m alongside the existing bands. Satellite/repeater metadata, automatic
digital logging, spotting and uploads are outside this slice.

Validation receives an explicit `as_of_utc` in the engine input report. The desktop
supplies today's UTC date, and the upload manifest records it. This permits
reproducible future-date checking without exposing a clock inside Lua. Correction,
exclusion, duplicates, midnight boundaries and reopening are covered by tests.
Competitive packages still must return scores; optional scores do not silently
turn a broken contest package into a zero-point result.

Reference checks were based on the [POTA rules](https://docs.pota.app/docs/rules.html),
[ADIF reference](https://docs.pota.app/docs/activator_reference/ADIF_for_POTA_reference.html),
[park-to-park guide](https://docs.pota.app/docs/activator_reference/park_2_park.html) and
[digital modes guide](https://docs.pota.app/docs/digital_modes.html). Progress is a
local estimate; final credit is determined by POTA's upload processing.

## Offline park directory

The park directory is separate from the Lua rules package and the source log.
In POTA setup, choose **Download park list** once, then search by reference or
name offline. **Update park list** refreshes it explicitly; opening a log never
starts a download. The source is the public
[POTA extended CSV](https://pota.app/all_parks_ext.csv).

The prototype download uses the platform `curl` executable on a worker thread,
with HTTPS-only redirects, a timeout and a size limit. A fetch/import failure
leaves the previous working list available. An alternative is importing a file:

```sh
cargo run -- --import-pota-parks /path/to/all_parks_ext.csv
# For a custom logging database directory:
cargo run -- --database /path/to/log.sqlite --import-pota-parks /path/to/all_parks_ext.csv
```

The catalog lives in `pota-parks.sqlite` beside the logging database and is shared
by logs in that directory. It uses its own application/schema identity, indexed
reference lookup and Unicode full-text name search. Import validates the extended
CSV and replaces records, search index and version metadata in one transaction.
It does not touch the logger's source tables. CLI import does not open the UI or
create the logging database.

New POTA log creation resolves an active reference against this cache. Unknown or
inactive references cannot be selected for a new activation. A single listed
location fills the state/province; a cross-border park requires an explicit
choice. Representative catalog coordinates/grid are retained as park metadata,
never asserted to be the station's actual coordinates.

Each log retains only its selected park's reference/name/location data, selected
operating location, source URL, CSV SHA-256 version and import time. These bytes
are part of the immutable log definition and therefore included in log backup and
replication. The complete directory is not embedded or passed to Lua. Later cache
renames, removals or deactivations do not rewrite saved logs or change their
recorded name. Existing pre-catalog POTA definitions remain readable without a
cache; they are not silently augmented from today's directory.

`tests/parks.rs` covers parsing/quoting/Unicode, search, rejected/atomic updates,
location selection, source snapshots, reopening without a catalog, unrelated-file
protection and CLI import. UI tests/screen captures include search and multi-location
selection. A synthetic 100,000-record release benchmark measured about 430 ms for
import, under 1 ms for exact lookup, 8 ms for a reference prefix, and 57 ms for a
broad name search. The live download could not be exercised in the development
sandbox because pota.app DNS is unavailable; import and UI tests use marked fixtures.
