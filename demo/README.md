# Demo: a Rust program calling a verified Rattle library

This demo shows the whole story on real inputs:

1. **Real Rattle source.** `tests/fixtures/bytes_excerpt.rt` is a
   verbatim excerpt of the verified zlib `bytes` module from
   [anthropics/rattle](https://github.com/anthropics/rattle)
   (Apache-2.0). Its `load16` reads two bytes with no bounds check,
   because Rattle callers prove `at + 2 ≤ length s` at build time.
2. **Generated checks.** `rattle-boundary gen` reads those contracts
   and emits a self-contained Rust module with `check_load16` and
   friends.
3. **A Rust client.** `demo/client/main.rs` calls the checks before
   crossing the FFI boundary, and shows the contrast: an unchecked
   call reads silently past the slice, a checked call gets a clean
   `Violation` with the clause text and the argument values.

## What is real and what is mocked

Real: the Rattle source, the generated checks, the client program.

Mocked: the Rattle library itself. Building the real `.so` needs the
Rattle toolchain (x86-64 Linux with AVX2); the tool that produces the
bindings is cargo-rattle. The mock in `main.rs` mimics the shape of
the compiled export: a raw read with no bounds check.

## Run it

```sh
./demo/run.sh
```

The script runs the four steps: generate, compile the checks as a
library, compile the client against them, run.

## The real version

This demo mocks the FFI boundary because building the real `.so`
needs the Rattle toolchain. The unmocked version, with the real
toolchain proving and compiling a real Rattle crate, lives in
[`real/`](real/) and needs Docker.