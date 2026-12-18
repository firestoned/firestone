<!--
  Copyright (c) 2026 Erick Bourgeois, firestoned
  SPDX-License-Identifier: Apache-2.0
-->

# Rust style

- Return early. Handle what is wrong or special first, so the main path is not nested.
- No numbers but `0` and `1` in code: the others are constants, named for what they mean.
- A string used more than once is a constant.
- Every public item has a documentation comment. Comments say why, not what.
- No `unwrap()` or `expect()` outside of tests: return an `Error`, and say with
  `.context(...)` what was being done and to which file.
- Standard output is for what is generated, and for nothing else. Use `log::debug` and
  friends for the rest, which goes to standard error.
- `make lint` is clean: clippy's pedantic lints are on, and warnings are errors.
- Every `.rs`, `.sh`, Makefile and workflow starts with the copyright and SPDX lines.
