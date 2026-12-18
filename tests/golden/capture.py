#!/usr/bin/env python3
# Copyright (c) 2026 Erick Bourgeois, firestoned
# SPDX-License-Identifier: Apache-2.0
"""
Capture what the last Python release of firestone, v0.11.1, generates.

This is how the files next to it were made. It needs a checkout of that tag with its
dependencies installed, and is run from it:

    python capture.py <directory with the files> <resource sets as JSON lists, ...>
"""

import json
import multiprocessing
import pathlib
import sys
import tempfile

from click.testing import CliRunner

from firestone.__main__ import main

EXAMPLE = ["addressbook.yaml", "person.yaml", "postal_codes.yaml"]
MASK = (1 << 64) - 1


def variants(golden: pathlib.Path) -> dict:
    """Get the arguments of every variant, by name."""
    lines = (golden / "variants.txt").read_text("utf-8").splitlines()
    return dict(line.split(": ", 1) for line in lines if line and not line.startswith("#"))


def generate(resources: list, args: str) -> str:
    """Get everything one run writes, as one text, or None if it fails."""
    with tempfile.TemporaryDirectory() as tmp:
        out = pathlib.Path(tmp, "out")
        common = ["generate", "-t", 'A "title" {x}', "-d", "It's a <description>", "-v", "1.0"]
        rest = [str(out) if arg == "@" else arg for arg in args.split(" ")]
        result = CliRunner(mix_stderr=False).invoke(main, [*common, "-r", ",".join(resources), *rest])
        if result.exit_code:
            return None
        files = {str(p.relative_to(out)): p.read_text("utf-8") for p in out.rglob("*") if p.is_file()}
        if not out.exists():
            files = {"stdout": result.stdout}
        return "".join(f"==> {name} <==\n{files[name]}\n" for name in sorted(files))


def digest(text: str) -> str:
    """Hash a text with FNV-1a, which takes no dependency to check."""
    value = 0xCBF29CE484222325
    for byte in text.encode("utf-8"):
        value = ((value ^ byte) * 0x100000001B3) & MASK
    return f"{value:016x}"


def capture_set(job: tuple) -> str:
    """Capture one set of resources, as a line of the corpus."""
    path, args = job
    data = json.loads(path.read_text("utf-8"))
    with tempfile.TemporaryDirectory() as tmp:
        files = []
        for index, resource in enumerate(data):
            files.append(str(pathlib.Path(tmp, f"{index}.json")))
            pathlib.Path(files[-1]).write_text(json.dumps(resource), "utf-8")
        texts = {name: generate(files, args[name]) for name in args}
    expected = {name: digest(text) if text is not None else None for name, text in texts.items()}
    return json.dumps({"name": path.stem, "resources": data, "expected": expected}, separators=(",", ":"))


def capture(golden: pathlib.Path, sets: list):
    """Capture the example in full, and the sets as hashes."""
    args = variants(golden)
    example = [str(golden.parent.parent / "examples/addressbook" / name) for name in EXAMPLE]
    for name in args:
        (golden / "addressbook" / f"{name}.txt").write_text(generate(example, args[name]), "utf-8")

    with multiprocessing.Pool() as pool:
        rows = pool.map(capture_set, [(pathlib.Path(path).resolve(), args) for path in sets])
    (golden / "corpus.jsonl").write_text("\n".join(rows) + "\n", "utf-8")


if __name__ == "__main__":
    capture(pathlib.Path(sys.argv[1]).resolve(), sys.argv[2:])
