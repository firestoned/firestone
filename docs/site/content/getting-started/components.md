---
title: "firestone and firestone-lib"
linkTitle: "firestone and firestone-lib"
weight: 4
description: >
  What the firestone binary does, and when you need the firestone-lib Python package.
---

## firestone

The command line tool, which generates everything described here. It is a single binary with no dependencies: see [Installation](../installation/).

```bash
firestone generate --resources book.yaml \
    --title "Library API" --description "Our books" --version 1.0 \
    openapi > openapi.yaml
```

Use it in a terminal, a Makefile or a CI pipeline:

```yaml
# .github/workflows/specs.yaml
- name: Generate the OpenAPI spec
  run: |
    firestone generate \
      --resources resources/book.yaml,resources/author.yaml \
      --title "Library API" --description "Our books" --version 1.0 \
      openapi > openapi.yaml
```

To use it from a program, run it and read its standard output. Only the output goes there: errors and `--debug` messages go to standard error, and the [exit code](../../reference/cli-command-reference/#exit-codes) says whether it worked.

## firestone-lib

A Python package with option types for [Click](https://click.palletsprojects.com/), logging setup and other helpers. firestone itself does not use it, but **a generated Python CLI does**:

```python
from firestone_lib import cli
from firestone_lib import utils as firestone_utils
```

So add it to the project that the generated CLI is a part of:

```bash
pip install firestone-lib
```

A generated Rust CLI, server or validation package does not need it, nor does a generated Streamlit UI.
