#!/usr/bin/env bash
# Copyright (c) 2026 Erick Bourgeois, firestoned
# SPDX-License-Identifier: Apache-2.0
#
# Run gitleaks, downloading it into target/tools if it is not installed.
#
#   scripts/gitleaks.sh <version> <arguments of gitleaks>...

set -euo pipefail

version="$1"
shift
if command -v gitleaks >/dev/null 2>&1; then
    exec gitleaks "$@"
fi

tools="target/tools/gitleaks-${version}"
if [ ! -x "${tools}/gitleaks" ]; then
    os="$(uname -s | tr '[:upper:]' '[:lower:]')"
    case "$(uname -m)" in
        x86_64) arch=x64 ;;
        *) arch=arm64 ;;
    esac
    tarball="gitleaks_${version}_${os}_${arch}.tar.gz"
    url="https://github.com/gitleaks/gitleaks/releases/download/v${version}"
    mkdir -p "${tools}"
    (
        cd "${tools}"
        curl -fsSLO "${url}/${tarball}"
        curl -fsSLO "${url}/gitleaks_${version}_checksums.txt"
        grep " ${tarball}\$" "gitleaks_${version}_checksums.txt" > expected.txt
        if command -v sha256sum >/dev/null 2>&1; then
            sha256sum -c expected.txt
        else
            shasum -a 256 -c expected.txt
        fi
        tar -xzf "${tarball}" gitleaks
    )
fi
exec "${tools}/gitleaks" "$@"
