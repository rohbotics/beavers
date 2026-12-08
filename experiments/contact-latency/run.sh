#!/usr/bin/env bash
# Instrument a disposable copy of production code.
set -euo pipefail
repo="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
trial="$(mktemp -d "${TMPDIR:-/tmp}/logger-contact-latency.XXXXXXXX")"
trap 'rm -rf -- "$trial"' EXIT
for item in Cargo.toml Cargo.lock build.rs src activities ui tests; do
    cp -a -- "$repo/$item" "$trial/"
done
cp -- "$repo/experiments/contact-latency/trace.rs" "$trial/src/benchmark_trace.rs"
cp -- "$repo/experiments/contact-latency/contact_latency.rs" "$trial/src/tests/contact_latency.rs"
python3 "$repo/experiments/contact-latency/instrument.py" "$trial"
if [[ -n "${LOGGER_CONTACT_SQLITE_EXPERIMENT:-}" ]]; then
    python3 "$repo/experiments/contact-latency/atomic_serial.py" "$trial"
fi
sed -i "s/with_debug_info(cfg!(debug_assertions))/with_debug_info(true)/" "$trial/build.rs"
export LOGGER_CONTACT_LATENCY_DB_ROOT="${LOGGER_CONTACT_LATENCY_DB_ROOT:-$repo/target/contact-latency}"
CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$repo/target}" cargo test --manifest-path "$trial/Cargo.toml" \
    --locked --offline --release --bin beavers contact_latency -- --ignored --nocapture --test-threads=1
