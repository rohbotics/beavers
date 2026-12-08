# Lua module reuse checker prototype

This standalone Python checker tests a small Lua source subset for **absence of
package state that can be changed across calls**. It is an experiment. Logger's
production runtime does not invoke it or reuse loaded modules.

Run the tests and inspect the bundled packages from the repository root.

```sh
python3 -B -m unittest discover -s experiments/activity-purity -v
for activity in field-day cqp pota; do
    python3 -B experiments/activity-purity/check.py \
        activities/common.lua "activities/$activity-2026.lua"
done
```

## What the profile permits

- A module consists of directly declared helpers, immutable scalar literals,
  and a returned table that contains metadata and named or inline handlers.
  No handler can reach that published table or replace a helper or constant.
- Handlers can read fresh host inputs, call approved operations, build local
  tables, and update local variables. A direct field or index write is allowed
  on a local variable initialized by a table constructor. The variable cannot
  be rebound. Assigning an alias to an input, a returned value, or another
  local table never grants permission to write through that alias. Nested
  writes require additional ownership analysis and are rejected.
- Calls are limited to declared helpers, allowlisted standard operations,
  and approved string methods. Generic loops use approved iterators.
  The checker rejects global access outside these builtins, upvalue writes,
  mutable module constants, unsupported tables and metatable operations,
  and unknown function calls. Unsupported syntax fails closed.

## Bundled packages

Field Day, CQP, and POTA all fail at the same first check in the shared
`activities/common.lua`. Its `check` helper appends to the `issues` table passed by
its caller. The checker needs proof that the caller owns that table. Supporting
these packages would require propagating table ownership across helper calls and
tracking module-level lookup tables as read-only.

## Trust and scope

- Acceptance is contingent on compiling the exact same checked text with
  Logger's pinned Lua runtime and verifying the package digest. The profile and
  allowlists depend on that runtime's trusted sandbox and library implementations.
- The host must pass freshly decoded plain data without script-callable values,
  custom metatables, or mutable host references. Module initialization and each
  invocation still run inside Logger's sandbox. The host keeps the module table
  and helpers private and decodes outputs into owned host values.
- Termination, allocation limits, garbage collection, and resource-limit
  outcomes require separate runtime controls. Reuse still needs per-call
  budget management and tests for history-independent behavior.
- The profile excludes nested function declarations, mutable captured tables,
  long strings and comments, dynamic dispatch, and writes through table aliases.
