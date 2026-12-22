# AGENTS.md

Conventions for this repository, for humans and agents.

## Language

All code, comments, commit messages, and documentation are in English.

## Scope rules

- The tool reads `.rt` source text only. It never needs the Rattle
  toolchain, and it never runs Rattle code.
- Every clause that is not checked gets a reason. Nothing is skipped
  silently. If you add a feature, add its refusal path and a test for
  the reason string.
- Generated modules are self-contained (no imports, no dependencies)
  and deterministic: no timestamps, no machine-specific data.
- The README states what the tool does not check. Keep that section
  honest when changing the checked subset.

## Dependencies

Zero external dependencies, by design. The standard library only. Do
not add dependencies without a strong reason stated in the PR.

## Testing

- `tests/fixtures` holds real excerpts from anthropics/rattle
  (Apache-2.0, attribution in each file header) plus one synthetic
  fixture. Keep fixture content verbatim; attribution headers may be
  added on top.
- Integration tests must keep compiling and running generated code:
  a change to codegen that breaks the generated Rust fails the suite.
- Run before committing: `cargo fmt`, `cargo clippy --all-targets --
  -D warnings`, `cargo test`.

## Commits

Conventional commits (`feat:`, `fix:`, `test:`, `docs:`). Plain
language, no em dashes, no semicolon padding.