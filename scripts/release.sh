#!/usr/bin/env bash
# Copyright (c) 2026 Erick Bourgeois, firestoned
# SPDX-License-Identifier: Apache-2.0
#
# Release packaging for build.yaml. Kept here, not inline in the workflow, so a release
# can be put together and tested on any machine.
#
#   scripts/release.sh check-version <tag>
#       Fail unless <tag> is the version in Cargo.toml, with or without a leading v.
#
#   scripts/release.sh tarball <binary> <name> <dir>
#       Pack <binary>, with the license, as <dir>/<name>.tar.gz.
#
#   scripts/release.sh checksums <dir>
#       Write <dir>/checksums.sha256 over every other file in <dir>. firestoned/homebrew-tap
#       takes the checksums of the tarballs from it, so their names must stay the same.

set -euo pipefail

readonly CHECKSUMS="checksums.sha256"

usage() {
    sed -n 's/^#   \(scripts.*\)/usage: \1/p' "$0" >&2
    exit 2
}

# sha256sum is in coreutils, shasum comes with macOS.
sha256() {
    if command -v sha256sum >/dev/null 2>&1; then sha256sum "$@"; else shasum -a 256 "$@"; fi
}

check_version() {
    local version
    version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)"
    [ "${1#v}" = "${version}" ] && return 0
    echo "ERROR: the release is ${1}, but Cargo.toml has ${version}" >&2
    exit 1
}

tarball() {
    local binary="$1" name="$2" dir="$3" staging
    [ -f "${binary}" ] || { echo "ERROR: there is no ${binary}" >&2; exit 1; }
    staging="$(mktemp -d)"
    cp "${binary}" LICENSE README.md "${staging}/"
    chmod +x "${staging}/$(basename "${binary}")"
    mkdir -p "${dir}"
    tar -czf "${dir}/${name}.tar.gz" -C "${staging}" "$(basename "${binary}")" LICENSE README.md
    rm -rf "${staging}"
    ls -l "${dir}/${name}.tar.gz"
}

checksums() {
    cd "$1"
    rm -f "${CHECKSUMS}"
    local files=(*)
    sha256 "${files[@]}" > "../${CHECKSUMS}.tmp"
    mv "../${CHECKSUMS}.tmp" "${CHECKSUMS}"
    cat "${CHECKSUMS}"
}

[ "$#" -ge 1 ] || usage
command="$1"
shift
case "${command}/$#" in
    check-version/1) check_version "$@" ;;
    tarball/3) tarball "$@" ;;
    checksums/1) checksums "$@" ;;
    *) usage ;;
esac
