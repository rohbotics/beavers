# Proposal: SQLite contact revisions and peer replication

Status: peer replication remains a proposed design. The local revision storage and
resolver are implemented in `src/core`, with the desktop connected through
`src/application.rs` and `src/ui_adapter.rs`; see [the logging core contract](logging-core.md) for validation status.
This extends the product proposal with
an optional multi-station mode; it does not make distributed operation a
requirement for the first local logger release. No CRDT database extension is
required. Use ordinary SQLite through `rusqlite`, with replication and resolution
implemented in the Rust core.

## Goals and boundaries

Each station must be able to commit contacts and corrections locally through a
network outage. Connected stations exchange records and eventually derive the
same log. Every replica retains competing corrections, even when one correction
is preferred for display and scoring. A contact's originating station has priority
when resolving concurrent corrections, without permanently overriding all later
corrections by other stations.

The initial sizing case is approximately 5,000 contacts with two revisions each.
This is a design workload, not a measured performance result. Target Linux,
Windows, and macOS, including Raspberry Pi-class hardware with suitable storage.

Replication does not coordinate transmitters, guarantee a current global duplicate
check during partitions, or allocate globally consecutive serial numbers offline.
Those need separate, contest-specific policies. Internet access and a central
server are not required.

## Data model

Keep three identities distinct:

- `station_id`: stable application identity for authorship and contact ownership;
  independent of hostname, IP address, callsign, or operator shift.
- `replica_id`: identity of a database replica and its replication journal. Cloning
  or restoring a database must not silently create two active copies of this identity.
- `operator_id`: the person making a contact or correction, retained for attribution.

Generate globally unique contact and revision IDs locally. Their ordering is not
an indication of wall-clock time or causality.

| Record | Proposed fields and purpose |
|---|---|
| Contest session | Shared session ID, station callsign/category snapshot, exact contest definition hash, data format and resolver versions |
| Contact creation revision | Immutable `revision_id`, `contact_id`, `session_id`, `owner_station_id`, initial snapshot and authorship; the sole source of contact identity |
| Contact revision (all operations) | Immutable `revision_id`, `contact_id`, `author_station_id`, operator attribution, parent revision IDs, operation, full contact snapshot, informational creation UTC, format version |
| Revision parent | One row per child/parent edge; multiple parents explicitly join branches |
| Contact projection | Current effective snapshot, selected revision ID, head IDs/conflict status, pending-dependency status, resolver version; rebuildable locally |
| Local replication journal | Monotonic local sequence assigned to each newly accepted immutable object, including objects learned from peers |
| Peer progress | Peer replica/incarnation, contiguous durable receive cursor, reconciliation metadata |

The full snapshot includes the contact UTC, callsign, band/mode, integer-Hz
frequencies, sent/received exchange text, notes, and radio/logger attribution.
Preserve leading zeros and original exchange text. Do not synchronize derived
scores as authoritative data.

A `create` revision has no parents and is authored by its declared owner. A normal correction names the revision the
operator edited. An explicit conflict resolution names all heads the operator is
resolving. Parents must belong to the same contact; cycles are invalid. Each
contact has exactly one creation revision. Accept its complete rooted ancestry
before projecting it. There is no separate contact identity source object.

Use operations `create`, `set` and `delete`. Deletion is an immutable revision, not
physical removal of history. Restoration is a later `set` revision with an explicit
snapshot and parentage. Undo also creates a new revision; it never removes records.

Store a canonical representation or canonical payload hash for each immutable
object. Reusing an ID with different content is an integrity error, not an update.
Canonical encoding and authenticated authorship remain implementation decisions.

## Why this is a CRDT

The replicated source of truth is a grow-only set of immutable objects. Its merge
operation is set union: associative, commutative, and idempotent. Repeated delivery,
different delivery order, and temporary partitions do not change the eventual
object set, provided missing objects are eventually delivered.

The effective contact is a deterministic interpretation of that set. It is not a
last-write-wins mutable row and does not merge individual snapshot columns. A
callsign from one correction must not accidentally combine with an exchange from
an incompatible correction.

Convergence requires the same valid object set, contest configuration, and resolver
version. It does not mean concurrent corrections are semantically equivalent, that
all stations are currently synchronized, or that delivery is guaranteed by a CRDT.

## Revision resolution and owner priority

For each contact, consider the complete, valid revision DAG rooted at its initial
revision. A head is a revision with no known descendant in that DAG.

1. An explicit descendant supersedes its ancestors, regardless of author. This
   allows a non-owner to correct an owner-authored revision after seeing it.
2. If there is one head, use its complete snapshot or deletion state.
3. If there are multiple heads, retain and flag all branches as a conflict.
4. Among those heads, prefer owner-authored heads. If more than one candidate
   remains, choose the lexicographically smallest revision ID using a specified
   byte ordering as the provisional winner. With no owner head, apply the same
   tie-break across all heads. This ordering is arbitrary, not a claim of correctness.
5. An operator resolves the conflict by creating a revision with all known heads
   as parents. A later-arriving unseen branch may reopen the conflict.

Owner priority applies to concurrent *heads*. An old owner revision does not gain
permanent precedence through its descendants. A revision covering just one branch
does not resolve the others. Multiple owner-authored heads are still a conflict
(for example, after accidental station identity duplication). An unresolved
delete/edit conflict is treated by the same head-selection rule and remains visible
in review even if the provisional winner deletes the contact.

Example: A owns a contact and creates R0. B creates R1 correcting R0; R1 becomes
effective. A independently creates R2 from R0. R1 and R2 are concurrent, so R2 is
preferred and the conflict is flagged. B can resolve both by creating R3 with
parents `[R1, R2]`; R3 then supersedes both despite B not owning the contact.

This is a proposed product policy, not a built-in SQLite behavior. Export must
surface unresolved conflicts and incomplete dependencies rather than silently
present a provisional score as reviewed. The precise export confirmation workflow
remains to be designed.

Do not apply a revision with missing ancestors to the effective projection. Retain
it durably as pending, request its dependencies, and display incomplete-sync status.
Promote it once its ancestry is complete and valid. Pending data can be relayed,
but a receipt for it is not proof that a contact is resolved or ready to export.

## Local commit and projection

The dedicated SQLite worker performs each local save as one transaction:

1. Validate the command and its parent revisions.
2. Insert the immutable Create/Set/Delete revision and its journal entry.
3. Resolve only the affected contact and update its projection and indexes.
4. Commit before reporting “saved locally” and notifying replication workers.

Publish UI changes only after commit. Keep drafts, local device configuration, and
radio control state separate from replicated contact history. Frequent frequency,
typing, or presence updates must not create revisions.

Incoming batches insert unseen objects, record pending dependencies, and update
affected projections transactionally. Parent-edge staging may need separate pending
tables so enforced SQLite relationships do not require parents to arrive first.
Bound batch size so catch-up work does not starve local saves.

Index revision IDs, revisions by contact, parent edges in both directions, journal
sequence, and contest-specific duplicate lookup keys. Materialize the effective log
for UI queries. Update scoring dependencies incrementally where practical; a full
background rescore is acceptable initially if measurements support it. A full
projection rebuild is for recovery, validation, or resolver upgrades, not every save.

## Transport and replication protocol

Proposed transport: UDP multicast discovery and optional ephemeral station status,
with persistent TCP connections for durable object exchange. Provide manual peer
addresses when multicast is unavailable. TCP handles connection-level ordering,
retransmission, flow control, and congestion control; the application still handles
durable receipt and reconciliation across connections.

No station is a mandatory central database server. Any peer holding an immutable
object can supply it, even when the original author is offline. Transport sender
identity must not be confused with the object's author or owner.

Handshake metadata includes protocol version, shared session ID, definition hash,
resolver version, station identity, replica identity, and journal incarnation.
Reject incompatible session/configuration combinations for active synchronization
and explain the mismatch. Do not infer a shared contest from callsign and date alone.

### Incremental exchange and deduplication

Each replica's local journal gives a transport order to objects it has accepted.
This sequence belongs to that replica, not to the original author, and is unrelated
to contact UTC or revision ancestry. This permits peers to relay each other's data.

On connection, compare durable receive cursors and request journal entries after
the last committed contiguous position. Transfer bounded batches with their journal
positions and immutable objects. Journal rows and their objects are committed
together. A known identical object needs no second journal entry or projection work.

After the receiver commits a batch and its receive cursor, it acknowledges that
position. A lost acknowledgment causes replay, which is safe. A crash before commit
causes replay as well. The cursor may advance only over a complete journal prefix:
receiving positions 101 and 103 does not prove possession of 102.

The primary key prevents duplicate revision insertion; verify identical content on
ID collisions. Do not deduplicate distinct contacts by callsign, timestamp, band,
or exchange: two genuine or accidentally repeated QSOs remain separate records.
Contest duplicate scoring is a different concern from replication deduplication.

Rebroadcasting an already accepted object must not create a new revision. Local
revision creation happens only for an application command or a deliberately mapped
external event, not as a side effect of receiving a projection.

### Reconnects, partitions, and recovery

During a partition, each station continues committing locally. Its UI shows stale
peer state and distinguishes local saves from peer-confirmed durable copies. On
reconnection, both sides transfer missing objects, fetch pending ancestors, and
resolve affected contacts. Corrections, deletions, and restorations use the same
automatic catch-up path as new contacts.

Periodically perform anti-entropy reconciliation: compare immutable-object
inventories or hashes over fixed ID buckets, then exchange IDs and missing payloads
for differing buckets. At the target scale, a complete ID/hash inventory is a
reasonable initial fallback; a Merkle tree is optional optimization. Counts or the
largest revision ID alone cannot prove equality. Reconcile objects, not just the
effective contact projection, because suppressed branches also matter.

Inventory agreement at a point in time is not permanent synchronization while new
writes continue. Report replication lag and peer receipts, rather than promising
that every station is always identical. The protocol should work if all discovery
notifications are lost once a connection can be established.

Restoration must invalidate stale cursor assumptions. A managed backup restore
assigns a new replica identity/incarnation, preserves authorship history, resets
peer progress, and performs inventory reconciliation. Never reuse a journal
identity after truncating or replacing its history. Periodic inventory checks are
also required to detect unannounced rollback from a disk image or old database copy.
If all surviving copies lose an object, replication cannot reconstruct it; backups
remain necessary.

A fresh replacement station gets new identities and can obtain the full log from
any intact peer. Existing contacts retain their original owners. Owner absence
does not block non-owner corrections under this model. Ownership transfer is a
separate explicit operation requiring an agreed authority/epoch design; it is not
enabled by changing a hostname or importing a database. Until specified, ownership
is immutable and transfer is unsupported.

Do not garbage-collect revision history or deletion records in the first version.
Safe compaction requires a membership/retirement policy, recovery rules, and handling
for replicas returning with old data. Likewise, journal pruning requires an
inventory/snapshot fallback for expired cursors.

## Authorship, validation, and compatibility

Owner priority is meaningful only if station identity and revision authorship can
be trusted. Define station enrollment and authenticate authorship independently of
the relay connection, for example through signed canonical revision envelopes.
A shared group secret alone does not prevent one member from impersonating another
author. The exact identity/key mechanism is still open.

Validate object sizes, session/contact membership, immutable identity consistency,
parentage, and supported formats. Quarantine malformed objects and expose the
error; do not claim successful convergence by silently dropping unknown records.
Distinguish structurally invalid data from a loggable QSO with an unusual or invalid
contest exchange. Retaining an operator's copied exchange remains a requirement.

Resolver upgrades change derived behavior and must be coordinated for a shared
session. Preserve source revisions, version the resolver, and rebuild projections
explicitly. Schema migrations must not rewrite historical authorship or parentage.

## N1MM differences and compatibility caveats

This section describes documented N1MM Logger+ behavior and the proposed adapter
boundary. It does not claim wire compatibility with N1MM's internal protocol.

### Different correction and recovery semantics

N1MM keeps local copies of all QSOs, with the originating computer authoritative
for its contacts. Any connected computer may edit/delete a contact while its
originating computer is connected. Its documentation warns that offline edits to
another computer's QSOs can be overwritten by the originating computer's copy.
Automatic reconnect resync covers new QSOs; missed edits/deletions require manual
resync. See the [multi-operator guide](https://n1mmwp.hamdocs.com/manual-operating/multiple-computer-and-multiple-op-contesting/)
and [Network Status manual](https://n1mmwp.hamdocs.com/manual-windows/network-status-window/).

Our proposal allows durable non-owner corrections while the owner is offline,
retains concurrent branches, prefers the owner only among concurrent heads, and
automatically reconciles all revision types after reconnect. An empty replacement
database cannot imply deletion of formerly owned contacts: only explicit deletion
revisions do. Stable application identities replace hostname-based ownership.

N1MM's network manual describes TCP connections to port 12070. Its external UDP
XML broadcasts, normally using port 12060, are a separate integration interface.
The public manuals reviewed do not specify how simultaneous internal corrections
are ordered; do not assume CRDT ancestry, compare-and-swap, or conflict review.

### External adapter versus native network participation

| Capability | Established interface and limit |
|---|---|
| Observe N1MM log changes | External UDP `contactinfo`, `contactreplace`, and `contactdelete` packets include contact IDs; useful for a live bridge, not a reliable revision stream |
| Send a new contact to N1MM | Documented ADIF-style `Log` input inserts into the active contest; contest field support and round-trip identity need verification |
| Update/delete existing N1MM contacts | The documented `Log` input does not establish an update/delete API or external ID preservation |
| Join as a native N1MM station | No public internal replication specification was found in the reviewed manuals; requires separate investigation and compatibility testing |

Sources: [external UDP messages](https://n1mmwp.hamdocs.com/appendices/external-udp-broadcasts/)
and [sending log data to N1MM](https://n1mmwp.hamdocs.com/sending-log-data-to-n1mm/).
N1MM requires matching application versions on its network; its internal protocol
must not be assumed to be a stable third-party API. N1MM UDC rules import is a
separate feature and does not provide network compatibility.

Keep a bridge outside the core CRDT resolver. It needs a durable inbound journal,
external ID mappings, session mapping, source attribution, and loop suppression.
Use one designated ingestion authority per N1MM network/session initially; multiple
independent bridges must not manufacture competing revisions for the same event.

Specific adapter caveats:

- N1MM packets expose current state, not our revision parent DAG. The bridge can
  record an observation, but cannot reconstruct unseen concurrent edits or infer
  causality from packet arrival order or a contact's QSO timestamp.
- UDP loss, duplication, and reordering require reconciliation against an
  authoritative N1MM snapshot/export through a separately established mechanism.
  Receiving broadcasts alone cannot guarantee synchronization after downtime.
- An edit can emit `contactdelete` followed by `contactreplace`. A missing or
  reordered replace must not be silently interpreted as a proven permanent delete.
  Buffering is helpful but cannot remove this ambiguity without reconciliation.
- Deduplicate repeated packets and forwarded copies with external IDs and normalized
  state. A payload hash alone is not a revision ID: a legitimate later change back
  to a previous value must remain representable once event order is established.
- `StationName` identifies the sender, which may be forwarding another station's
  contact. Do not treat every packet sender as the contact owner. N1MM contest
  numbers are local to a database, so map contest instances explicitly.
- Exchange fields have contest-specific meanings, frequencies use 10-Hz units in
  these packets, and some fields are locale-sensitive. Preserve raw input alongside
  normalized values and validate each supported contest mapping.
- Do not authenticate an external observation as a native owner's signed revision.
  Record bridge provenance and define its authority explicitly. The bridge is a
  trust boundary, not a way to impersonate an absent originating station.
- Export only resolved snapshots to N1MM. Its interfaces do not preserve our
  branches, conflict flags, or revision history; a round trip cannot be assumed
  lossless. Suppress echoes without suppressing genuine later edits.

First compatibility milestone: receive and reconcile N1MM contacts into our log.
Dependable two-way mixed-network operation remains uncommitted until correction,
deletion, identity, and recovery interfaces are established. Do not write directly
to a live N1MM database as a substitute for an integration protocol.

## Validation before adoption

Use a transport-independent test harness to deliver immutable objects in arbitrary
orders, duplicate them, delay dependencies, and split/rejoin replicas. Verify equal
object sets produce identical projections and conflict sets for a fixed resolver.
Include non-owner descendants, concurrent owner/non-owner heads, multiple owner
heads, multi-parent resolution, late branches, and delete/restore conflicts.

Exercise crashes before/after commit and acknowledgment, missing journal positions,
third-party relaying, restored backups, cloned identities, incompatible versions,
and initial full synchronization. Verify real contest duplicates remain distinct.
For an N1MM adapter, test lost/reordered delete-replace pairs, forwarded packets,
echoes, contest mappings, and reconciliation after a bridge outage separately.

Benchmark the sizing case on actual Raspberry Pi hardware and intended storage:
local durable-save latency, indexed duplicate lookup, full projection rebuild,
reconnect catch-up while logging, and scoring after corrections. Initial goals are
under 50 ms p95 local save/projection, under 10 ms duplicate lookup, and a full
projection rebuild in a few seconds. These are targets, not guarantees. Preserve
durability rather than weakening commits to satisfy a benchmark.

## Remaining decisions

The [contact source experiment](contact-source-results.md) led to creation-as-revision
in the production prototype (schema 3 / source format 2). Older prototype data is
not migrated. Peer ingestion, pending dependencies and transport remain proposed.

- Canonical encoding, ID generation, station enrollment, and authorship signatures.
- Exact protocol messages, batching limits, discovery settings, and reconnect timing.
- Replica-incarnation handling for unmanaged rollback and clone detection.
- Ownership transfer, station retirement, and eventual history compaction.
- Contest-specific serial allocation and conflict/export review UX.
- Supported N1MM integration scope after an isolated interoperability prototype.
