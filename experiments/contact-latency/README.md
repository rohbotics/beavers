# Contact-entry latency benchmark

Run the release-mode experiment from the repository root.

```sh
LOGGER_CONTACT_LATENCY_CSV=/tmp/logger-contact-latency.csv \
  bash experiments/contact-latency/run.sh
```

The runner instruments a temporary source copy and uses the production SQLite
worker, activity runtime, and UI adapter. It puts disposable databases under
`target/contact-latency` on the workspace filesystem. Set
`LOGGER_CONTACT_LATENCY_DB_ROOT` to test a different filesystem.

The fixture is CQP because it exercises county suggestions, the duplicate
index, correction, and durable reservation of the next serial. Each run starts
with either 60 or 5,000 seeded contacts. Timing starts after opening and warming
the log. Each save series adds five warm-up contacts and 100 measured contacts.

Typing samples dispatch keyboard press and release events followed by a
1,320 × 850 software-rendered snapshot. The scenarios include a known duplicate
callsign, a partial county name, a correction, and a short burst while an
independent SQLite connection holds a write lock and a draft checkpoint is
pending. The lock keeps the background checkpoint pending for the entire burst.

The save series times Enter to the return from SQLite's contact transaction
commit, then until the UI accepts another callsign and displays the next
serial. It also measures the first painted ready frame, the longest
synchronously processed poll, rescoring, contact model updates, and the next
serial reservation. It checks that entry remains locked while the save is
pending. Polls use the application's 10 ms timer, advanced at wall-clock
intervals with the testing backend.

The reported paint times include synchronous snapshot production. Native
platform event delivery, display refresh and compositor latency are outside the
measurements. The per-event phase spans can nest. For example, UI updates
include time inside the Lua preview, and percentiles of separate phases cannot
be added to recover the total.

## Results from November 27, 2026

Release build on Linux x86-64, Ryzen 9 7940HS, with the disposable SQLite
databases on Btrfs on a WD Black SN850X NVMe drive. Each cell shows
p50 / p95 / p99 in milliseconds.

| Measurement | 60 seeded contacts | 5,000 seeded contacts |
| --- | ---: | ---: |
| Duplicate callsign typing to paint | 8.0 / 9.4 / 9.9 | 7.8 / 8.8 / 10.1 |
| County search typing to paint | 8.9 / 12.9 / 18.7 | 8.1 / 8.7 / 9.4 |
| Correction typing to paint | 7.8 / 9.1 / 10.9 | 7.7 / 8.0 / 8.1 |
| Typing to paint during a blocked checkpoint | 7.4 / 8.0 / 9.4 | 7.8 / 9.8 / 12.8 |
| Enter to durable commit | 29.6 / 32.3 / 36.7 | 26.7 / 30.8 / 39.6 |
| Commit to ready | 45.8 / 58.0 / 61.6 | 311.3 / 536.9 / 560.9 |
| Enter to ready | 75.8 / 87.2 / 91.2 | 343.8 / 566.2 / 591.4 |
| Enter to painted ready frame | 94.3 / 106.9 / 112.0 | 351.7 / 584.3 / 611.1 |
| Enter to next serial committed | 54.8 / 61.6 / 64.1 | 333.3 / 557.9 / 584.7 |
| Contact write on SQLite worker | 4.5 / 6.0 / 11.1 | 3.3 / 5.1 / 10.1 |
| Next serial reservation on SQLite worker | 3.9 / 5.2 / 6.0 | 45.8 / 87.4 / 90.4 |
| Whole-log rescoring | 11.4 / 16.8 / 17.3 | 232.1 / 433.8 / 456.8 |
| Contact model update | 0.2 / 0.5 / 0.9 | 5.3 / 9.6 / 10.8 |
| Longest save-time UI tick | 22.0 / 32.5 / 34.6 | 242.3 / 451.9 / 475.7 |

Typing medians for the large log ranged from 7.7 to 8.1 ms. The software
snapshot took 6.1–6.5 ms at the median. Lua key generation took 0.14–0.15 ms.
Successful lookup scenarios took about 1.4–1.6 µs at the median in the worked
index. The blocked checkpoint burst still accepted every keystroke.

Rescoring drove the post-commit delay at 5,000 contacts. The longest synchronous
save-time UI tick reached 490 ms. The next serial's worker transaction also
grew with the log. These stages are the main candidates for reducing
Enter-to-ready latency.

## Detailed save profiling

Use this mode to skip typing scenarios and collect 40 measured saves at each
starting log size.

```sh
LOGGER_CONTACT_PROFILE_ONLY=1 LOGGER_CONTACT_LATENCY_CSV=/tmp/logger-contact-profile.csv \
  bash experiments/contact-latency/run.sh
```

The score phases separate fact construction, ordering and ID checks, the JSON
input-size check, reference and module setup, Rust-to-Lua conversion, Lua rule
execution, output validation and decoding, garbage collection, output
consistency checks, and conversion into the desktop score and worked index.
The phase spans are disjoint. The Lua runtime spans also accumulate any
duplicate-preview calls during a save, so their totals can be slightly higher
than the work measured inside whole-log rescoring alone.

The serial measurements separate the allocation-ledger lookup, historical
serial query, and transaction commit. The runner prints SQLite's plan for the
exact historical SQL using the fixture's session and station IDs.

The detailed run used the same host and fixture design as the first benchmark.
Each cell shows p50 / p95 in milliseconds.

| Phase | 60 seeded contacts | 5,000 seeded contacts |
| --- | ---: | ---: |
| Enter to ready | 63.66 / 75.68 | 339.67 / 568.72 |
| Whole-log rescore | 6.98 / 11.50 | 245.22 / 436.41 |
| Build contact facts | 0.38 / 0.59 | 8.30 / 13.53 |
| Clone, order and verify contact IDs | 0.18 / 0.32 | 6.48 / 9.95 |
| JSON input-size check | 0.17 / 0.28 | 4.86 / 8.40 |
| Convert inputs to Lua | 1.80 / 2.43 | 54.00 / 98.57 |
| Execute Lua evaluation | 2.50 / 4.01 | 97.50 / 173.97 |
| Validate Lua values | 0.36 / 0.76 | 18.86 / 33.82 |
| Decode Lua results | 0.74 / 1.50 | 32.25 / 59.13 |
| Garbage collection | 0.80 / 1.18 | 7.92 / 11.73 |
| Check result consistency | 0.03 / 0.05 | 1.46 / 2.62 |
| Build desktop score and worked index | 0.06 / 0.11 | 3.72 / 6.04 |
| Reserve next serial | 3.02 / 4.51 | 51.37 / 81.55 |
| Find ledger maximum | 0.05 / 0.06 | 0.05 / 0.07 |
| Find historical maximum | 1.07 / 1.39 | 39.22 / 69.04 |
| Commit serial transaction | 1.10 / 1.54 | 10.77 / 11.37 |

The serial-history query used this plan at both sizes.

```text
SEARCH c USING INDEX creations_session (session_id=?)
SEARCH r USING INDEX revisions_contact (contact_id=?)
USE TEMP B-TREE FOR ORDER BY
```

The allocation-ledger maximum remained inexpensive. The historical query
visited the session's contact revisions and extracted serials from their JSON
payloads on each allocation. SQLite chose the contact and creation indexes
and a temporary B-tree instead of reading the highest serial directly from
the existing expression index.

The rescore rebuilt and converted the whole contact list. CQP also produced
Cabrillo mapping rows during normal scoring, so those rows passed through Lua
output checking and decoding before the application reduced the result to its
score and worked index. This run did not isolate the time spent specifically
on export rows.

### CQP score-only evaluation

After gating Cabrillo rows on export, a paired release test on the same
5,000 in-memory contacts measured 138 ms p50 for score-only evaluation and
169 ms p50 with export plans. The test alternated execution order, collected
20 samples per path, and included conversion to the desktop score. The
separate end-to-end SQLite run measured 341 ms p50 for Enter to ready, close to
the prior 340 ms. Output validation and decoding took 10 ms and 18 ms at the
median, down from 19 ms and 32 ms in the earlier instrumented run. The paired
test isolates the export-plan cost from between-run variation.

### Background scoring and indexed serial reservation

With the score worker and serial high-water projection enabled, a repeat run
at 5,000 contacts produced the following results. The table compares
separate release runs of 40 saves each, in milliseconds.

| Measurement | Before p50 / p95 | After p50 / p95 |
| --- | ---: | ---: |
| Enter to ready | 341.2 / 374.7 | 67.8 / 77.9 |
| Commit to ready | 313.8 / 347.8 | 33.4 / 40.5 |
| Longest UI tick while waiting for entry | 259.9 / 294.2 | 7.9 / 13.3 |
| Reserve next serial | 41.25 / 43.34 | 1.80 / 2.59 |
| Historical serial lookup | 30.018 / 31.670 | 0.012 / 0.015 |

The score caught up 250 ms after Enter at the median. The harness measures
entry readiness first and then waits for the score before the next sample.
It captures score subphases from the scoring thread. SQLite now finds the
historical maximum using the primary key on session and station. The slowest
save in this run took 208 ms to be ready, including 177 ms to commit the contact.

### Save notifications and lazy review formatting

The event-driven save benchmark enables the testing backend's event queue and
drains completion callbacks at roughly 1 ms intervals. The fallback timer still
advances on its 10 ms cadence. The earlier background-scoring comparison used
the timer alone.

| Measurement at 5,000 contacts | Before p50 / p95 | After p50 / p95 |
| --- | ---: | ---: |
| Enter to durable contact commit | 35.4 / 37.7 ms | 13.8 / 15.0 ms |
| Commit to ready | 33.4 / 40.5 ms | 15.2 / 22.5 ms |
| Enter to ready | 67.8 / 77.9 ms | 28.8 / 36.4 ms |
| Enter to painted ready frame | 75.5 / 86.5 ms | 35.7 / 44.0 ms |

To exercise typing with an issue for nearly every contact, run:

```sh
LOGGER_CONTACT_ISSUE_TYPING=1 LOGGER_CONTACT_LATENCY_CSV=/tmp/logger-issue-typing.csv \
  bash experiments/contact-latency/run.sh
```

The issue-heavy run seeded 5,000 contacts, all but one with an invalid
received serial. With Review closed, median keyboard dispatch took
0.6–1.6 ms across correction, county search, and duplicate callsign typing.
Median key to software-rendered frame was 6.9–19.2 ms. The full UI update span
was zero throughout typing because the adapter used its entry-only path.

### SQLite checkpoint and atomic CQP serial experiment

```sh
LOGGER_CONTACT_SQLITE_EXPERIMENT=1 LOGGER_CONTACT_LATENCY_CSV=/tmp/logger-sqlite-options.csv \
  bash experiments/contact-latency/run.sh
```

The runner builds the atomic prototype in its disposable source tree. It
alternates 40 saves per path after warmup in one 5,000-contact log. The draft
checkpoint remains a separate durable transaction in both paths. The prototype
combines the contact write, next allocation, and next workspace in the second
transaction. Further saves wait for the background score as in the other runs.

| Measurement | Separate p50 / p95 (ms) | Atomic p50 / p95 (ms) |
| --- | ---: | ---: |
| Acquire initial draft checkpoint write lock | 0.038 / 0.055 | 0.038 / 0.061 |
| Update draft after acquiring lock | 0.88 / 1.01 | 0.88 / 0.98 |
| Commit draft checkpoint | 0.92 / 10.54 | 0.99 / 10.69 |
| Acquire contact write lock | 0.004 / 0.010 | 0.005 / 0.011 |
| Commit contact transaction | 1.05 / 1.64 | 1.08 / 1.60 |
| Enter to durable contact | 4.80 / 14.13 | 5.07 / 14.96 |
| Enter to durable next serial | 7.94 / 18.13 | 5.07 / 14.96 |
| Enter to ready | 19.05 / 31.43 | 17.37 / 23.63 |
| Enter to painted ready frame | 25.55 / 38.74 | 24.53 / 31.62 |

Lock acquisition was small under the measured single-writer workload. The
largest tail within the separately measured SQLite phases was the wall time
inside the checkpoint's `COMMIT`. The instrumentation did not split that
call into operating-system flush and other SQLite work.

The prototype adds the next allocation ID to the saved command identity
and stores the reservation alongside the write result. An identical retry
after restart recovered the same serial. A retry with a different allocation
ID was rejected. Injecting an allocation failure rolled back the contact
write and preserved the prior workspace. With separate transactions, that
same next-allocation failure can leave the contact committed. The production
runtime continues to use separate transactions.

## WAL checkpoint policy

```sh
LOGGER_CONTACT_WAL_EXPERIMENT=1 \
  LOGGER_CONTACT_LATENCY_CSV=/tmp/logger-wal.csv \
  bash experiments/contact-latency/run.sh
```

The benchmark runs 100 measured CQP saves per policy after five warm-up
saves, starting each policy from a copy of the same 5,000-contact log. Both
writers use `synchronous=FULL` and start with an empty WAL. The first keeps
SQLite's 1,000-page automatic checkpoint threshold. The second disables
automatic checkpoints and runs a passive checkpoint on the writer after every
ten measured saves, once the save, next serial reservation, and score have
settled. The experiment records transaction latency, checkpoint wall time,
peak WAL file size sampled after saves, and clean reopen time. It checks the
reopened contact count for both policies. A clean reopen measures ordinary
startup and does not exercise crash recovery.

| Measurement | Automatic | Between bursts |
| --- | ---: | ---: |
| Draft checkpoint commit, p50 / p95 / p99 | 10.46 / 10.71 / 10.92 ms | 10.38 / 10.64 / 10.77 ms |
| Contact commit, p50 / p95 / p99 | 1.10 / 1.75 / 11.21 ms | 1.10 / 1.73 / 2.21 ms |
| Enter to next keystroke, p50 / p95 / p99 | 2.30 / 2.91 / 3.50 ms | 2.38 / 2.99 / 3.45 ms |
| Enter to next submission enabled, p50 / p95 / p99 | 30.19 / 34.53 / 39.82 ms | 30.71 / 36.04 / 38.58 ms |
| Passive checkpoint, p50 / max | — | 14.43 / 16.19 ms |
| Peak WAL file size | 4.03 MiB | 2.09 MiB |
| Clean reopen, one sample | 177.76 ms | 189.70 ms |

Moving the checkpoints reduced the contact-commit tail in this single-writer
run. The draft checkpoint commit still took about 10 ms, and end-to-end
submit readiness was similar. The passive checkpoints occupied the writer
between timed saves, so these timings exclude any wait an overlapping
operation would incur. Production keeps SQLite's automatic policy.
