#!/usr/bin/env bash
# Build the experimental unit tests from a temporary copy of Logger.
set -euo pipefail
repo="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
trial="$(mktemp -d "${TMPDIR:-/tmp}/logger-vm-reuse.XXXXXXXX")"
trap 'rm -rf -- "$trial"' EXIT
for item in Cargo.toml Cargo.lock build.rs src activities ui; do
    cp -a -- "$repo/$item" "$trial/"
done
cp -- "$repo/experiments/activity-runtime/vm_reuse.rs" "$trial/src/activity/vm_reuse_experiment.rs"
printf '\n#[cfg(test)]\n#[path = "vm_reuse_experiment.rs"]\nmod vm_reuse_experiment;\n' >> "$trial/src/activity/runtime.rs"
# Add the source-loading baseline only to the temporary test build.
sed -i '/^fn load_package(lua: /a\    #[cfg(test)] if vm_reuse_experiment::LOAD_SOURCE.get() { return lua.load(&package.source).set_name(&package.id).set_mode(ChunkMode::Text).into_function(); }' "$trial/src/activity/runtime.rs"
sed -i -e 's/^fn settings(/pub(crate) fn settings(/' -e 's/^fn facts(/pub(crate) fn facts(/' "$trial/src/contest/lua.rs"
CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$repo/target}" cargo test --manifest-path "$trial/Cargo.toml" \
    --locked --offline --release --lib vm_reuse_experiment -- --ignored --nocapture --test-threads=1
