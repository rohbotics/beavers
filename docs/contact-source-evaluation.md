# Evaluation plan: creation revisions as contact source

Status: the experiment is complete and creation revisions have been adopted in the
main prototype (schema 3 / source format 2); see [results](contact-source-results.md).
This document retains the original evaluation scope. Legacy conversion was waived
because there is no real data; older prototype files are left untouched.

## Decision to test

Can one immutable revision family represent both contact creation and subsequent
changes, while retaining current durability, deterministic resolution, serial
guarantees, and future disconnected collaboration?

Compare two authoritative models:

- Current: immutable ContactIdentity plus immutable Set/Delete revisions.
- Candidate: Create revision containing identity metadata and initial snapshot,
  followed by Set/Delete revisions. An optional contact index is derived state.

The goal is simpler authoritative objects and invariants, not the fewest physical
tables. Sessions/logs, parent edges, current-contact projections, receipts,
workspaces, serial records, and the local journal still exist.

## Candidate contract

Keep independent contact and revision UUIDs for this evaluation. Equating contact
ID with creation revision ID is a separate decision and is not needed to test this
one. Retain the current application commands and EffectiveContact/ContactIdentity
read shapes; derive identity from the Create revision internally.

Create carries contact ID, log/session ID, owner station ID, and initial snapshot.
Its own revision ID is the root. It has no parents and its author must match the
owner. Set/Delete carry contact ID, parent IDs, and the existing change contents.
Only Create establishes log membership and owner; edits cannot redefine them.
Snapshots remain full snapshots, not field deltas.

For accepted histories require exactly one Create, a complete acyclic graph rooted
at that Create, same-contact parents, and the existing deterministic head-selection
policy. A partial unique SQL index can enforce at most one Create per contact;
graph validation must enforce existence, reachability, and the remaining rules.
SQL columns and canonical payloads must agree, as they do in current verification.

Do not introduce a global or per-contact sequential version requirement. Local
stale-edit checks remain; peer histories may contain concurrent branches. A local
journal sequence is transport order, not causal order or contact UTC.

## Actual implementation impact

| Area | Current dependency | Candidate work |
| --- | --- | --- |
| Domain and encoding (`domain.rs`) | Identity is a source object; revisions only Set/Delete | Add a versioned Create representation and validated identity extraction; preserve command/read API where possible |
| Resolver (`resolver.rs`) | Receives identity plus a complete revision DAG | Derive identity from Create, validate its uniqueness and root semantics, then reuse head selection |
| SQLite (`schema.sql`) | Circular deferred contact/initial-revision relationship and contact foreign keys | Prototype revision-only authoritative storage, indexed root lookup, parent constraints and any derived identity index |
| Save path (`storage.rs`) | Create writes identity and revision; correction reads identity | Create one source revision, derive/load identity for later commands; preserve receipts, CAS and all-or-nothing writes |
| Verification/rebuild (`storage.rs`) | Enumerates identities, verifies source bytes and journal membership | Enumerate Create roots; validate every revision including rootless/disconnected records; rebuild identity/current indexes |
| Serial ledger (`session.rs`) | Uses identity, initial Set snapshot, contact foreign keys and historical serial join | Read initial snapshot from Create; adapt identity joins and references without weakening consumed-serial invariants |
| Journal | Separate contact and revision source entries | One revision entry for new contact creation; maintain local sequence/idempotency semantics |
| Backup/restore and migration | Original schema SQL and immutable source bytes are checked | Prove a compatibility path separately; do not edit old migration SQL or rewrite source objects in place |
| Application/UI/export | Use ContactIdentity/EffectiveContact rather than direct SQL | Expected little behavior change if read/command API remains stable; audit all exhaustive revision matches |

A foreign key from a serial-use record to a derived identity index creates a rebuild
dependency. The spike must decide whether to rebuild that index transactionally
without dropping references, or reference authoritative roots directly. Calling a
table derived does not make existing foreign-key constraints disappear.

## Smallest useful implementation spike

1. Add an isolated candidate representation and pure resolver adapter. Convert
   existing in-memory identity/history fixtures into candidate fixtures without
   modifying their stored canonical bytes. Compare effective results, heads,
   deletions and conflicts with the production resolver.
2. Add a real SQLite candidate store using disposable databases. Exercise create,
   correct, delete, restore, receipts, workspace transitions, serial reservation
   consumption, source verification, projection/index rebuild and reopen. Reuse
   behavioral fixtures where possible rather than cloning the full UI/application.
3. Add a bounded, test-only peer ingestion harness. Stage missing dependencies,
   promote validated complete histories, and test independent delivery order and
   replay. This establishes schema viability, not a production network protocol,
   discovery, authentication or device enrollment implementation.
4. Compare database size, indexed identity lookup, local save, reopen and full
   rebuild against the existing 5,000-contact/10,000-revision workload on the same
   filesystem and durability settings. Separate source validation and graph work
   from SQLite/query costs. No performance improvement is assumed.

Keep the spike separate from production migrations and UI redesign. It should
produce executable evidence and a short decision record, not two permanent
production backends. There should be no new user-facing configuration.

## Required evidence

- Normal create/correct/delete/restore produces equivalent current contacts,
  conflict heads, scores and export inputs.
- Failed commits roll back source, indexes, journal, receipt and serial use
  together; retries do not duplicate creation or consume a second serial.
- Lost replies, close/reopen and backup/restore preserve stable identities and
  unfinished workspaces.
- Complete accepted histories give the same result for every tested delivery
  order. Include owner/nonowner concurrent edits, merges and deletion branches.
- A correction before Create or an absent parent stays pending across reopen.
  Re-delivery is idempotent; a rejected dependency never becomes visible state.
- Conflicting Create events for one contact, reused revision IDs with different
  bytes, owner/log redefinition, cross-contact parents, multiple roots, cycles
  and disconnected histories are rejected or quarantined with explicit reasons.
- Missing roots are detected even if a rebuild enumerates only valid Create
  records. Incomplete staged objects are distinguished from corrupt accepted data.
- Identity and current-state indexes can be rebuilt from authoritative revisions
  without losing serial-use links, deletion history or root metadata.
- CQP historical serial high-water and inherited allocation checks still work
  after corrections, deletion, restore and source replay.

Permutations and malformed graphs are important here: passing the existing local
linear lifecycle tests alone cannot demonstrate offline collaboration safety.

## Compatibility gate before adoption

The current source format cannot be turned into Create revisions merely by moving
SQL rows: the initial Set payload lacks identity metadata. Creating a new payload
changes an immutable source object. Preserve old contact/revision IDs and canonical
bytes, source authorship, request receipts and backup readability. Never renumber
existing journal sequences within their current incarnation.

Choose and test an explicit legacy reader/adapter or a documented new-format
conversion retaining original source evidence. Include genuine schema-v1 and
schema-v2 databases, interrupted migration, repeat opening and old-backup restore.
If legacy source objects remain supported, acknowledge that legacy and new creation
representations coexist; do not claim a universal one-object protocol without
specifying that compatibility boundary. No peer wire format is finalized today.

## Effort and decision gates

The pure resolver experiment is small. The SQLite/serial/recovery experiment is a
medium core refactor. Compatibility and dependency ingestion are the largest and
least certain portions; estimate production conversion after the spike exposes
their concrete design. A table-only SQL experiment would understate the work.

Adopt the candidate if it yields a clearer source/ingestion model, equivalent
correctness, rebuildable indexes, acceptable measured performance and a credible
compatibility path without disproportionate special cases. Keep the current split
if it merely moves identity bookkeeping into new caches and adapters without
simplifying the authoritative model. Both outcomes are valid findings.

The highest-cost commitments are canonical object semantics, IDs, ownership and
replication compatibility. Physical SQLite layout and projections are more readily
migrated. Settle the source contract before finalizing peer transport.
