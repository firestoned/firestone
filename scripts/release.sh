#!/usr/bin/env bash
# Copyright (c) 2026 Erick Bourgeois, firestoned
# SPDX-License-Identifier: Apache-2.0
#
# Release packaging for build.yaml. Kept here, not inline in the workflow, so a release
# can be put together and tested on any machine.
#
#   scripts/release.sh stamp-version <tag>
#       Make <tag>, without a leading v, the version in Cargo.toml and Cargo.lock, which
#       firestone --version and the SBOMs read. The release is the tag: Cargo.toml on main
#       is only the version of what is built from it.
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

stamp_version() {
    local version="${1#v}"
    # Three numbers, then what semver allows: 1.2.3, 1.2.3-rc.1, 1.2.3+build.5
    if ! [[ "${version}" =~ ^[0-9]+\.[0-9]+\.[0-9]+([-+][0-9A-Za-z.+-]+)?$ ]]; then
        echo "ERROR: the release ${1} is no version, such as v1.2.3" >&2
        exit 1
    fi
    # Only the version of the package: the first version line, which is in [package]
    awk -v v="${version}" '!done && /^version = "/ { $0 = "version = \"" v "\""; done = 1 } 1' \
        Cargo.toml > Cargo.toml.tmp
    # And its entry in the lockfile, so that --locked builds still agree with it
    awk -v v="${version}" '
        /^name = "firestone"$/ { ours = 1 }
        ours && /^version = "/ { $0 = "version = \"" v "\""; ours = 0 }
        1' Cargo.lock > Cargo.lock.tmp
    cat Cargo.toml.tmp > Cargo.toml
    cat Cargo.lock.tmp > Cargo.lock
    rm Cargo.toml.tmp Cargo.lock.tmp
    echo "firestone ${version}"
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
    stamp-version/1) stamp_version "$@" ;;
    tarball/3) tarball "$@" ;;
    checksums/1) checksums "$@" ;;
    *) usage ;;
esac
