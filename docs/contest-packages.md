# Embedded Lua activity packages

Status: implemented for Field Day/CQP on 2026-11-15 and POTA with an offline park
catalog on 2026-11-21, moved ahead of CAT and
the general-log setup redesign. New logs use pinned Lua package snapshots;
older native definitions remain supported without rewriting them.
See [runtime/API, verification and limitations](activity-engine-api.md).

Implement embedded Lua packages for contest definitions, validation,
formatting, and scoring. This revises the original proposal's conval-first
direction; conval remains a possible definition source and development comparison
tool, without a compatibility promise.

Packages should contain declarative tables for exchange fields, labels,
suggestions, categories, bands, modes, and multiplier lists, with functions for
exceptional validation, duplicate keys, QSO credits, multiplier keys, bonuses,
and contest-specific export mappings. The UI renders field descriptions rather
than requiring a new contest-specific screen.

Rust continues to own SQLite, immutable contact history, durable serial allocation,
operator identities, replication, file writing, and standard ADIF/Cabrillo encoding.
Scripts return structured results and export mappings through a versioned API;
they do not modify source contacts or allocate serials.

For reproducible evaluation across replicas:

- Pin the exact package bytes/hash, dependency data, runtime semantics, and API
  version in the session; retain the package for offline reopening and replay.
- Supply explicitly ordered contacts and fixed inputs. Do not expose the clock,
  randomness, network, filesystem, or arbitrary host functions to rule evaluation.
- Define stable iteration, integer arithmetic, and output ordering, and enforce
  execution and memory limits.
- Treat scoring caches as disposable derived state. On script failure, preserve
  logging and source records and clearly mark evaluation unavailable.

The first migration includes independent Field Day/CQP Lua implementations and
native parity checks for validation, scoring, duplicates, multipliers and export.
The native adapter remains as a compatibility path and comparison reference.

POTA exercises optional scores, program-specific ADIF mappings and a separate
reference catalog. Each log saves one park snapshot; the directory is not bundled
into Lua. Package distribution/installers, a fully generic setup designer and
new contact import formats remain future work. Evaluation is whole-log and stateless;
background/cached evaluation can be introduced without changing saved history.
