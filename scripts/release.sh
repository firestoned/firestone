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
#       Write <dir>/checksums.sha256 over every other file in <dir>.
#
#   scripts/release.sh formula <version> <checksums.sha256>
#       Print the Homebrew formula for the tarballs the checksums name.
#
#   scripts/release.sh publish-formula <version> <firestone.rb>
#       Commit the formula to the tap, with the token in GH_TOKEN. GitHub signs commits
#       that are made through its API like this, so there is no key to keep.

set -euo pipefail

readonly REPOSITORY="https://github.com/firestoned/firestone"
readonly TAP="firestoned/homebrew-tap"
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

# The checksum of one tarball. A release without it has no formula.
checksum_of() {
    local sum
    sum="$(awk -v file="$2" '$2 == file { print $1 }' "$1")"
    [ -n "${sum}" ] || { echo "ERROR: $1 has no checksum for $2" >&2; exit 1; }
    echo "${sum}"
}

formula() {
    local version="${1#v}" sums="$2" platform
    local -a shas=()
    for platform in macos-arm64 macos-amd64 linux-arm64 linux-amd64; do
        shas+=("$(checksum_of "${sums}" "firestone-${platform}.tar.gz")")
    done
    local url="${REPOSITORY}/releases/download/v${version}"
    cat <<FORMULA
# Written by scripts/release.sh in ${REPOSITORY}. Do not edit.
class Firestone < Formula
  desc "Generate API specifications, clients and servers from resource schemas"
  homepage "https://firestoned.github.io/firestone/"
  version "${version}"
  license "Apache-2.0"

  on_macos do
    on_arm do
      url "${url}/firestone-macos-arm64.tar.gz"
      sha256 "${shas[0]}"
    end
    on_intel do
      url "${url}/firestone-macos-amd64.tar.gz"
      sha256 "${shas[1]}"
    end
  end

  on_linux do
    on_arm do
      url "${url}/firestone-linux-arm64.tar.gz"
      sha256 "${shas[2]}"
    end
    on_intel do
      url "${url}/firestone-linux-amd64.tar.gz"
      sha256 "${shas[3]}"
    end
  end

  def install
    bin.install "firestone"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/firestone --version")
  end
end
FORMULA
}

publish_formula() {
    local version="${1#v}" file="$2" path="Formula/firestone.rb" head name email
    if gh api "repos/${TAP}/contents/${path}" -H "Accept: application/vnd.github.raw" 2>/dev/null \
        | cmp -s - "${file}"; then
        echo "The tap is up to date."
        return 0
    fi
    head="$(gh api "repos/${TAP}/commits/main" --jq .sha)"
    read -r name email < <(gh api user --jq '"\(.login) \(.id)+\(.login)@users.noreply.github.com"')
    # shellcheck disable=SC2016 # the variables are those of GraphQL
    jq -n --arg repo "${TAP}" --arg head "${head}" --arg path "${path}" \
        --arg contents "$(base64 < "${file}" | tr -d '\n')" \
        --arg headline "firestone ${version}" --arg body "Signed-off-by: ${name} <${email}>" '{
            query: "mutation($input: CreateCommitOnBranchInput!) { createCommitOnBranch(input: $input) { commit { url } } }",
            variables: {input: {
                branch: {repositoryNameWithOwner: $repo, branchName: "main"},
                expectedHeadOid: $head,
                message: {headline: $headline, body: $body},
                fileChanges: {additions: [{path: $path, contents: $contents}]}
            }}
        }' | gh api graphql --input - --jq .data.createCommitOnBranch.commit.url
}

[ "$#" -ge 1 ] || usage
command="$1"
shift
case "${command}/$#" in
    check-version/1) check_version "$@" ;;
    tarball/3) tarball "$@" ;;
    checksums/1) checksums "$@" ;;
    formula/2) formula "$@" ;;
    publish-formula/2) publish_formula "$@" ;;
    *) usage ;;
esac
