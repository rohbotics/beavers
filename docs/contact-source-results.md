# Creation-revision experiment results

Status: historical experiment findings, followed by production adoption. The main
core now uses schema 3 / source format 2 with Create/Set/Delete revisions. The user
confirmed there is no real data to migrate, so older prototypes are refused and
fresh default database filenames are used instead of a compatibility layer.

The test-only backend was retired. Its representation, source-integrity and serial
reference regressions now run against the main core in `tests/creation_revisions.rs`.
The benchmark and legacy-adapter findings below describe the earlier experiment;
they are not claims about current production compatibility or timing.

## Recommendation

Prefer one authoritative contact revision family for the next source format:
Create contains immutable log membership, ownership and the initial snapshot;
Set/Delete contain subsequent changes. Keep distinct contact/revision IDs and
current deterministic DAG resolution. Do not introduce sequential aggregate
versions or a global event order.

The experiment found no need for a separate authoritative identity object or even
an identity cache. An indexed Create lookup can produce the existing
ContactIdentity read shape. Serial-use references can point to that permanent
creation event, independently of rebuildable current-state projections.

This changes the earlier conservative recommendation to retain the split: its
integrity and reference requirements can be expressed without the identity table.
The reason to adopt is a simpler creation/source-object contract, not an assertion
that fewer physical tables are always better or faster. Parent indexes, projections,
journals, workspaces, receipts and serial ledgers remain separate tables.

This recommendation has now been adopted by changing the main storage implementation,
not by keeping a second backend. The wider log-model/UI and peer transport work
remain separate.

## Implemented and tested

The test-only store uses WAL/FULL SQLite and is excluded from the application build.
It refuses existing application databases. Its Create/Set/Delete representation is
adapted to the existing resolver after validating creation semantics; this reuses
existing conflict policy instead of claiming an independent implementation of it.

Functional checks establish:

- Stable identity, log membership and ownership are derived from exactly one valid
  owner-authored Create. Root metadata is not available on correction operations.
- Owner/nonowner branches and a merge produce the same heads and effective state as
  the production resolver across all 24 delivery permutations of a four-event DAG.
- Dependency staging survives restart, repeated delivery is idempotent, and missing
  ancestors cannot produce a visible contact. Cycles, cross-contact parents,
  contradictory creations and descendants of rejected dependencies are quarantined.
- Local stale edits, create/correct/delete/restore, receipt retries, unfinished
  workspace persistence, serial reserve/consume/abandon and inherited allocation
  checks work without an identity source row.
- Failure at receipt insertion rolls back source, serial use, workspace transition
  and projection together. A transient promotion storage error rolls back rather
  than permanently marking a valid event invalid.
- Abrupt child-process exit preserves committed work and removes uncommitted work;
  retry after a lost reply returns the original result without another creation.
- Projection deletion/rebuild preserves serial references, and full-source checking
  detects rootless accepted records instead of silently skipping them.
- Field Day and CQP produce identical scores and submission artifact bytes through
  the production and candidate stores for the compared fixtures. ADIF parity is
  also checked for branching history fixtures.

The complete normal test suite passes: **72 tests, zero failures**, with three
explicit workload tests excluded from the normal run. The paired experiment
workload was executed separately in release mode twice. Clippy with warnings denied
and formatting checks also pass.

## Compatibility findings

A read-only adapter was exercised against genuine schema-v1 and v2 fixtures. It
retains exact original identity/revision bytes, receipt command/result bytes and
old journal positions in a separate candidate artifact, and validates equivalent
history resolution. Original source database bytes remain unchanged. An injected
mid-import failure rolls back completely; an attempted duplicate import leaves the
existing result intact. Original fixtures remain valid production inputs, including
normal v1 migration. An exact historical receipt can be retried through a legacy
receipt adapter without recreating the contact.

This is evidence for a compatibility strategy, **not a finished migration**. The
adapter does not migrate drafts, allocations, serial uses, people, review reports,
active selection or replica identities. No in-place conversion, resumable migration
or production checkpoint protocol was implemented. Whole-file candidate backups
and reopening were tested separately from the legacy adapter.

Most importantly, adapted Create bytes differ from an old initial Set plus its
identity record. Original revision IDs are retained inside this experiment, but
these translated events must not be exchanged as if they were the original
canonical authored objects. Production needs an explicit source-format namespace
and legacy adapter/evidence contract. Existing peer cursors must never be reused
against renumbered journal positions. The candidate artifact's journal is a new
local sequence, while old positions are retained as legacy evidence.

## Paired workload

Two runs used 5,000 contacts with one correction each (10,000 revisions), the same
requests/snapshots, WAL/FULL commits, the same NVMe/btrfs filesystem under
`/home/rohan/logger/target/creation-experiment`, and release builds. Every resulting
current contact was compared. Reopen/load was repeated 20 times with a warm OS
cache. Database sizes were measured after WAL checkpointing.

| Measurement | Current production | Candidate |
| --- | --- | --- |
| Create save p95, run 1 | 3.339 ms | 2.690 ms |
| Create save p95, run 2 | 2.880 ms | 2.310 ms |
| Verify + rebuild, run 1 | 946.6 ms | 658.7 ms |
| Verify + rebuild, run 2 | 2,036.2 ms | 960.3 ms |
| Open + load median, run 1 | 18.54 ms | 14.93 ms |
| Open + load median, run 2 | 18.01 ms | 12.70 ms |
| Checkpointed database, run 2 | 43,913,216 bytes | 40,013,824 bytes |

These establish no observed performance blocker. They do not isolate the causal
impact of one versus two source tables: the candidate is synchronous rather than
worker-driven, omits some production indexes/checks, has different receipt storage,
and has no separate projection-head table. The workload does not reserve a CQP
serial on every timed save; serial correctness is checked by separate tests. The
large rebuild variation between runs also argues against a precise speedup claim.
These are warm-cache laptop measurements, not guarantees for other hardware,
cold startup, or replication throughput.

## Original adoption work assessment (historical)

1. Specify the versioned Create contract, canonical bytes, supported legacy
   semantics and collision handling. Preserve source evidence and stable IDs.
2. Integrate creation-derived identity into the production storage path while
   retaining existing command/read interfaces and existing validation coverage.
3. Implement a complete atomic/recoverable migration or dual-format reader,
   including serials, drafts, reports, identities, receipts and backups.
4. Bring dependency staging into a bounded production ingestion path with explicit
   error classes and resource limits; add authentication/enrollment as part of
   replication. Neither one nor two source tables supplies those guarantees.

The inbox tests use structural authorship claims, not cryptographic identities.
When incompatible creations collide, the already accepted root stays and the new
one is quarantined. The tests prove delivery-order independence for valid histories,
not agreement under arbitrary malicious root collisions. A peer trust/enrollment
policy must address those cases in either schema design.
