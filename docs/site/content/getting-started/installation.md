---
title: "Installation"
linkTitle: "Installation"
weight: 1
description: >
  Install the firestone binary and verify your installation.
---

## Overview

Firestone is one binary. It needs no Python, no other runtime and no configuration, and the resource schema and all templates are inside it.

## Homebrew

On macOS and Linux:

```bash
brew install firestoned/tap/firestone
```

To upgrade, or to remove it:

```bash
brew upgrade firestone
brew uninstall firestone
```

## Download

Every [release](https://github.com/firestoned/firestone/releases) has a tarball for each platform:

| Platform | File |
|----------|------|
| macOS, Apple silicon | `firestone-macos-arm64.tar.gz` |
| macOS, Intel | `firestone-macos-amd64.tar.gz` |
| Linux, x86_64 | `firestone-linux-amd64.tar.gz` |
| Linux, ARM64 | `firestone-linux-arm64.tar.gz` |
| Windows, x86_64 | `firestone-windows-amd64.tar.gz` |

The Linux binaries are static, so they also run in an empty container image.

```bash
curl -fsSLO https://github.com/firestoned/firestone/releases/latest/download/firestone-linux-amd64.tar.gz
tar -xzf firestone-linux-amd64.tar.gz firestone
sudo install firestone /usr/local/bin/
```

### Verify a download

`checksums.sha256` has the checksums of the tarballs and SBOMs. Each tarball is signed with [cosign](https://docs.sigstore.dev/), and has an SBOM and SLSA provenance:

```bash
curl -fsSLO https://github.com/firestoned/firestone/releases/latest/download/firestone-linux-amd64.tar.gz.bundle

cosign verify-blob \
    --bundle firestone-linux-amd64.tar.gz.bundle \
    --certificate-identity-regexp 'https://github.com/firestoned/firestone' \
    --certificate-oidc-issuer https://token.actions.githubusercontent.com \
    firestone-linux-amd64.tar.gz
```

## From Source

With [Rust](https://rustup.rs) installed:

```bash
cargo install --locked --git https://github.com/firestoned/firestone
```

## Verify Your Installation

```bash
firestone --version
firestone --help
```

### Generate a Simple Spec

```bash
cat > test-resource.yaml <<EOF
kind: test
apiVersion: v1
metadata:
  description: A test resource
methods:
  resource:
    - get
schema:
  type: array
  key:
    name: id
    schema:
      type: string
  items:
    type: object
    properties:
      name:
        type: string
EOF

firestone generate \
    --title "Test API" \
    --description "A test" \
    --version 1.0 \
    --resources test-resource.yaml \
    openapi
```

You should see an OpenAPI document as YAML.

## Coming from the Python Package

Up to 0.11 firestone was a Python package, `firestoned` on PyPI. That package gets no new versions. The commands, their options and their output are the same, with these exceptions:

- `openapi --ui-server` is gone. See [Swagger UI](../../advanced-topics/swagger-ui-server/) for what to use instead.
- `--template` with a file that does not exist is an error. It used to be ignored.
- `import firestone` is no longer possible. Run the binary instead.

```bash
pip uninstall firestoned
brew install firestoned/tap/firestone
```

Custom templates are still Jinja2. They are rendered by [MiniJinja](https://docs.rs/minijinja), and can call the methods of Python's strings, such as `rstrip` and `split`, and the common ones of lists and dictionaries. What is not supported is an error that names it and its line:

- Methods that remove or reorder, such as `pop`, `insert` and `sort`. Use filters, such as `sort`.
- Changing a list or dictionary written in the template, except for `append` and `extend` on one that starts as `{% set names = [] %}`.
- Some filters of Jinja2: `wordwrap`, `truncate`, `wordcount`, `urlencode`, `striptags` and `tojson(indent=...)`.

Three things print differently: tuples as lists, `[1, 2]` and not `(1, 2)`, quotes from `escape` as `&#x27;` and not `&#39;`, and the layout of `pprint`.

## Installing Additional Tools

Firestone generates specs and code, but you'll often want additional tools for the full workflow.

### OpenAPI Generator (for client/server code)

```bash
# macOS and Linux
brew install openapi-generator

# With npm
npm install -g @openapitools/openapi-generator-cli
```

It needs Java.

### What Generated Python Needs

```bash
# A generated CLI
pip install click firestone-lib

# A generated web UI
pip install streamlit
```

## Next Steps

- [Quickstart Tutorial](../quickstart/) - Build your first resource in 5 minutes
- [Architecture Overview](../architecture/) - How firestone works
