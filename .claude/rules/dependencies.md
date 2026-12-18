<!--
  Copyright (c) 2026 Erick Bourgeois, firestoned
  SPDX-License-Identifier: Apache-2.0
-->

# Dependencies: own it if it is 500 lines or less

We would rather maintain a little code than keep upgrading crates, or wait for others to
fix them. The same rule holds in the other firestoned projects.

Before adding a dependency, for development too, or when touching an existing one:

1. List what firestone uses, or would use, of it: not all that the crate can do.
2. Estimate the lines of Rust that do exactly that, without tests, blanks and comments.
3. 500 or less: write it here, as a module named for what it does.
4. More: use the crate, and record the measurement below.

Never write cryptography, TLS or compression by hand, however small.

When replacing something whose output people see, capture that output first and compare.

## What firestone depends on

| Crate | Used for | Its size | Why not owned |
|---|---|---|---|
| `minijinja` | Rendering `templates/`, and `--template` files of users | 21,000 lines, no dependencies | A template language with macros, inheritance, loop controls and error positions is far over 500 lines |
| `saphyr-parser` | Events from YAML, with positions and anchors | 3,800 lines; `arraydeque`, `thiserror` | A complete YAML scanner is over 500 lines, and resources are written by hand with all of its syntax |

Both without default features where they have any.

## What is owned instead

| Module | Lines | Instead of |
|---|---|---|
| `cli.rs` | 455 | `clap` |
| `yaml_write.rs`, `yaml_scalar.rs` | 580 | `serde_yaml` and the like. Over the limit on purpose: none of them writes YAML as PyYAML does, and output must not change |
| `json.rs` | 207 | `serde_json` |
| `node.rs` | 357 | `indexmap`, and the value types of both |
| `schema.rs` | 122 | `jsonschema`, for the keywords `schema/resource.yaml` uses |
| `methods.rs` | 482 | `minijinja-contrib`, which lacks `rsplit`, `partition`, `removeprefix`, `update` and others |
| `error.rs`, `log.rs` | 39 | `anyhow`, `tracing` |
