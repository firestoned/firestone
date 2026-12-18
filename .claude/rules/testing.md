<!--
  Copyright (c) 2026 Erick Bourgeois, firestoned
  SPDX-License-Identifier: Apache-2.0
-->

# Testing

Write the test first, for a feature as for a fix.

| Where | What |
|---|---|
| `src/<module>_tests.rs` | Unit tests, included at the end of `src/<module>.rs` |
| `tests/cli.rs` | Exit codes, and what goes to which stream |
| `tests/golden.rs` | What is generated, byte for byte |
| `test/python/` | Generated Python is imported and run |
| `test/rust/verify.sh` | Generated Rust is compiled, linted and tested |

## Golden files

`tests/golden/` has what firestone 0.11.1, the last version in Python, generated:

- `addressbook/`: the example, in full, so that a change is readable in a diff.
- `corpus.jsonl`: 155 other sets of resources, and the hash of what each of the
  invocations in `variants.txt` gave.
- `capture.py`: how that was captured. It needs a checkout of tag `v0.11.1`.

When output is meant to change, run `make golden`, and read the diff of `addressbook/`
before committing it. If a hash changes and nothing in `addressbook/` does, add a unit
test for what changed.

Generated text that looks right may still not work: after changing a template also run
`make verify-python` or `make verify-rust`, and the `gen-` targets to update `examples/`.

## Coverage

`make coverage` fails below the minimum in the Makefile. Raise that when it has gone up.
