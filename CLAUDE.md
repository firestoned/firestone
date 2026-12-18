# Firestone Project Notes

## User Preferences
- The user prefers to handle git actions (staging, committing, pushing) themselves.

## Project Overview
Firestone is a command line tool, written in Rust, that turns resource schemas into API specifications, clients and servers. It is one binary: `schema/` and `templates/` are compiled into it.

## Rules
- `.claude/rules/dependencies.md`: own what is 500 lines or less. Read it before adding a crate.
- `.claude/rules/rust-style.md`
- `.claude/rules/testing.md`: what is generated may not change by accident.
- `.claude/rules/github-workflows.md`: CI and releases.

## Architecture
- `src/lib.rs`, `src/cli.rs`: the command line, and what each command does.
- `src/resource.rs`, `src/schema.rs`: reading resources, following `$ref`, and checking them against `schema/resource.yaml`.
- `src/node.rs`: the values everything works with. Maps and lists are shared, not copied, like Python's, as YAML output shows what is shared.
- `src/spec/`: a module for every output. They make the context that a template is rendered with.
- `src/templates.rs`: rendering with MiniJinja, and the filters that templates use.
- `templates/`: Jinja2 templates.

## Commands
- `make help` lists everything. `make check` is what to run before pushing.
- `make verify-python` and `make verify-rust` run and compile what is generated.

## Documentation
- The site is in `docs/site`, built with Zola: `make docs`.
- `ROADMAPS.md` has the plans and where they are.
