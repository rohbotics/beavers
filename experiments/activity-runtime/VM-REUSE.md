# Lua interpreter reuse experiment

The timings below are historical API 1 measurements. Re-running the experiment
against current bundled packages uses API 2's verified snapshots and prepared
reference tables, which changes the work in every path. The final column of a
new run measures the production reusable runtime, including its cached
read-only reference factory.

The experimental path reused a Lua VM while copying the base bindings and
library tables into a fresh environment, executing the sandbox setup, and
initializing a fresh package module for each call. Median duplicate-preview
time fell by about 6%, or 22 µs per evaluation. The comparison used a fresh VM
with cached bytecode as the baseline.

| Activity | Fresh p50 | Reused p50 | Fresh p95 | Reused p95 | Fresh p99 | Reused p99 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Field Day | 371.59 µs | 349.44 µs | 425.68 µs | 404.29 µs | 555.12 µs | 555.12 µs |
| CQP | 377.26 µs | 355.75 µs | 397.54 µs | 375.70 µs | 455.77 µs | 437.99 µs |
| POTA | 389.95 µs | 367.68 µs | 406.65 µs | 381.75 µs | 434.86 µs | 406.56 µs |

The release benchmark ran 5,000 calls per path per activity, after 300 warmups per
path. Fresh and reused measurements were interleaved with alternating order.
Both paths used warm package bytecode. The timed engine call included package
verification, input sizing, execution, and output decoding. The reuse path
also included a full garbage collection on every successful evaluation.
The harness prepared the preview JSON in advance. Settings construction,
the UI, and duplicate-index lookups were outside the timed region. Measurements
came from one run on Linux x86-64 with an AMD Ryzen 9 7940HS and rustc 1.99.1.

## Isolation checks

- Every preview in the benchmark matched the fresh result. For each activity,
  three reused evaluations of a 100-contact fixture matched the fresh result.
- Packages that changed globals, library functions, input, and reference data
  left no changes visible to subsequent calls. The test also checked that
  primitive string method lookup reflected the current invocation's copy and
  that the sandbox withheld `dump` and `format` through both lookup paths.
- One hundred calls with a small instruction limit succeeded. Runaway execution
  and excess memory use returned errors and retired the VM. The next call
  rebuilt it successfully.
- The prototype restores primitive string dispatch and runs full collection
  before keeping the VM. A call that errors leaves the slot empty. The same
  ownership pattern leaves the slot empty if Rust unwinds during the call.
  The tests exercised normal return and Lua errors.
- The sandbox runs inside the instruction hook. Its initial environment
  contains fewer globals to filter than the production environment, so the
  number of instructions available to a borderline package can differ.
  The VM's memory baseline can differ as well.

## Shared read-only libraries

The second reuse path prepares the sandbox once per VM. Each call creates an
environment whose `__index` resolves names through the VM's allowlist. Library
tables sit behind separate read-only proxies, and primitive string method lookup
uses the same restricted string proxy. Each call still loads cached bytecode
and initializes a fresh module before invoking its handler.

The benchmark interleaves four paths, rotating the starting path and alternating
the execution order. The uncached baseline starts a fresh VM and compiles Lua
source on every call. The other three paths use warm cached bytecode. Both
reuse paths reset the instruction hook, run a full collection on success, and
discard the VM on invocation failure.

| Activity | Fresh VM + source p50 / p95 | Fresh VM + cache p50 / p95 | Reuse + copy p50 / p95 | Reuse + proxy p50 / p95 |
| --- | ---: | ---: | ---: | ---: |
| Field Day | 594 / 626 µs | 383 / 409 µs | 365 / 390 µs | 301 / 324 µs |
| CQP | 619 / 684 µs | 389 / 434 µs | 371 / 416 µs | 308 / 345 µs |
| POTA | 638 / 662 µs | 399 / 420 µs | 378 / 399 µs | 320 / 338 µs |

Each path measured 5,000 calls per activity after 300 warmups. All preview
outputs matched. Both reuse paths also matched the fresh VM with cached
bytecode on 100-contact scoring replays.

The proxy rejects writes to shared library members, including through aliases
and table helpers. Calls can still shadow global names locally. The isolation
test covers that behavior, primitive string lookup, a module-local counter that
starts fresh on every call, and recovery from instruction and memory failures.

The proxy is a compatibility change for packages that mutate or enumerate
standard-library tables. For example, Logger's current `pairs` uses raw
iteration, so proxy backing entries are absent when enumerating the proxy.
Shared sandbox initialization also runs outside each call's instruction budget,
and the reused VM has a different memory baseline.

Run the benchmark and checks from the repository root.

```sh
bash experiments/activity-runtime/run-vm-reuse.sh
```

The runner creates a temporary source copy and reuses the repository's Cargo
target directory. It uses cached dependencies and a single test thread.
