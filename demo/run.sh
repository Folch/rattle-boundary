#!/bin/sh
# Build and run the rattle-boundary demo, step by step.
#
# The Rattle source is a verbatim excerpt of anthropics/rattle's
# verified zlib bytes module. The checks are generated from it. The
# FFI boundary is mocked (see demo/client/main.rs).
set -e
cd "$(dirname "$0")/.."

RT_SOURCE=tests/fixtures/bytes_excerpt.rt
OUT=demo/out
mkdir -p "$OUT"

echo "== step 1: generate checks from the real Rattle source =="
cargo run --quiet -- gen --out "$OUT/checks.rs" "$RT_SOURCE"

echo
echo "== step 2: compile the generated checks as a Rust library =="
rustc --edition 2021 --crate-type lib --out-dir "$OUT" "$OUT/checks.rs"
echo "   produced $OUT/libchecks.rlib"

echo
echo "== step 3: compile the client that links the checks =="
rustc --edition 2021 --extern "checks=$OUT/libchecks.rlib" -o "$OUT/demo" demo/client/main.rs

echo
echo "== step 4: run =="
"$OUT/demo"