# Creation-revision experiment (retired)

The experiment established that a single authoritative revision family works for
this logger. Its design is now implemented directly in `src/core`; the duplicate
candidate backend and legacy-adapter code have been removed.

See [historical results](../../docs/contact-source-results.md) for measurements,
tradeoffs and limits, and [the current core contract](../../docs/logging-core.md)
for the adopted schema and API.

Production regression coverage lives in `tests/creation_revisions.rs`, together
with the existing logging-core, contest and headless UI tests:

```sh
cargo test --offline --locked --all-targets
```

Older prototype databases are deliberately not migrated. Default filenames now
include `v3`; explicit older database paths and backups are rejected without
modification. Networking and dependency staging remain future work.
