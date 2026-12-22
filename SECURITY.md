# Security policy

## What this tool is not

rattle-boundary generates runtime checks from Rattle contract source.
Those checks are a safety net at the language boundary, not a security
boundary:

- They do not extend Rattle's formal proofs. A passed check says the
  contract text held for the concrete values seen so far, not that the
  program is correct.
- They say nothing about timing, termination, or memory safety.
- The tool is unaudited. It parses source text with a lenient parser
  and runs no untrusted code; treat it as a developer tool, not a
  hardened component.

## Reporting

Open a public issue for parser or codegen bugs that produce wrong
checks, especially a check that passes a contract it should reject.

Do not file issues about Rattle itself or its toolchain; those live
upstream at anthropics/rattle, which is a research preview, is not
maintained, and does not accept contributions.