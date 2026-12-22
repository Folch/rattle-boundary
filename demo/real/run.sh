#!/bin/sh
# Build the demo image (first time is slow: Rust and cargo-rattle
# compile under emulation) and run the real end-to-end demo.
#
# Everything compiles and runs under linux/amd64 emulation (Rosetta on
# Apple Silicon, QEMU elsewhere, native on an x86-64 Linux host).
set -e
cd "$(dirname "$0")"
REPO="$(cd ../.. && pwd)"

docker build --platform linux/amd64 -t rattle-boundary-real-demo -f Dockerfile .

docker run --rm --platform linux/amd64 \
    -v "$REPO":/work \
    -w /work/demo/real \
    rattle-boundary-real-demo \
    sh -eux -c '
        # Build targets go to /tmp, not into the mounted repo, so the
        # host workspace stays clean.
        export CARGO_TARGET_DIR=/tmp/target

        # 1. Build rattle-boundary, the checks generator.
        cargo build --release --manifest-path /work/Cargo.toml
        export RATTLE_BOUNDARY_BIN=/tmp/target/release/rattle-boundary

        # 2. Build the client. build.rs drives cargo-rattle (prove the
        #    Rattle crate, compile it to a shared object, write the
        #    bindings) and rattle-boundary (generate the runtime
        #    checks from the same source).
        cd client
        cargo build --release

        # 3. Run the demo.
        /tmp/target/release/real-demo
    '