<!--
  Copyright (c) 2026 Erick Bourgeois, firestoned
  SPDX-License-Identifier: Apache-2.0
-->

# Workflows

- A step calls a target of the Makefile or a script in `scripts/`, so that it can be run
  and fixed on any machine.
- Actions are pinned by commit, with the version in a comment. Dependabot updates them.
- Prefer the actions of `firestoned/github-actions`, and fix them there. Building is the
  exception: they use `cross` for ARM, where `build.yaml` has ARM runners, so that the
  tests run on every platform.
- The token can only read, unless a job needs more and says so.

| Workflow | Purpose |
|---|---|
| `build.yaml` | Pull requests, main and releases. The checks to require are "PR Checks Passed" and "Verify Signed Commits" |
| `security-scan.yaml` | Dependencies, secrets and static analysis: daily, and as a part of `build.yaml` |
| `codeql.yaml`, `scorecard.yaml` | What GitHub and OpenSSF have to say |
| `docs.yaml` | The documentation site |

## Releases

1. Add the version to `docs/site/content/changelog.md`.
2. Publish a GitHub release with the tag `v<version>`, such as `v1.2.3`. `build.yaml`
   stamps it into `Cargo.toml` and `Cargo.lock` before building, with
   `scripts/release.sh stamp-version`, so `firestone --version` and the SBOMs have it.
   A tag that is not a version fails the release.
3. Set `version` in `Cargo.toml` on main too, and run `cargo build`, so that what is
   built from main says which release it follows.

It then attaches a tarball for every platform, signatures, SBOMs, provenance and
checksums. `firestoned/homebrew-tap` takes the new version and the checksums from the
release within an hour, or right away with `gh workflow run update.yaml -R
firestoned/homebrew-tap`. No token of this repository can write to the tap.
