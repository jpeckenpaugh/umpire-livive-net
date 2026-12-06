#!/bin/sh
# Build everything and run the full RPS-0 conformance matrix.
set -eu
cd "$(dirname "$0")/.."

echo "== cargo test =="
cargo test

echo "== native CLI =="
cargo build -p umpire-cli

echo "== wasm =="
cargo build -p umpire-wasm --release --target wasm32-unknown-unknown

echo "== conformance =="
exec node scripts/conformance.mjs
