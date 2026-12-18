---
title: "Documentation of the Code"
weight: 1
---

# Documentation of the Code

What firestone's own code does is written down next to it, in Rust documentation comments. To read it as a site:

```bash
git clone https://github.com/firestoned/firestone
cd firestone
cargo doc --no-deps --document-private-items --open
```

Firestone is a command line tool, so its modules are not an API to build on: they change whenever that suits the tool. Use [the command](./cli-command-reference.md) instead, whose options and output are stable.

`CONTRIBUTING.md` in the repository explains how to change firestone, and how to test the change.
