# Contributing

Fork the repository, make a branch and open a pull request. Commits have to be signed, and signed off: `git commit -s -S`.

You need [Rust](https://rustup.rs); it installs the right version by itself.

```zsh
make build    # target/release/firestone
make test     # the tests of firestone
make lint     # formatting, clippy and shellcheck
make help     # everything else
```

If you change what is generated:

```zsh
make verify-python   # run generated Python. Needs python3
make verify-rust     # compile and test generated Rust. Uses openapi-generator if it is installed
make golden          # accept the new output. Read the diff before you commit it
```

[`.claude/rules`](.claude/rules) explains how the tests work, which dependencies are acceptable, the style of the code, and how to release.
