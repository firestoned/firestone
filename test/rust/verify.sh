#!/usr/bin/env bash
# Copyright (c) 2026 Erick Bourgeois, firestoned
# SPDX-License-Identifier: Apache-2.0
#
# Type-check firestone's generated rust against a real toolchain.
#
# Firestone's own tests only compare the generated text; nothing there catches a
# template that stops compiling. This regenerates into a throwaway crate and runs
# cargo test for the two variants that differ structurally:
#
#   1. a ruleset with CEL expressions, built with the cel feature on
#   2. a references-only ruleset, built with --no-default-features
#
# It then runs the committed example crates, which add hand written tests, and the
# generated axum server.
#
# Run it directly, or via `make verify-rust`. Without arguments it runs every part, or
# name the ones to run: validations, server, shapes, cli, examples. They do not depend on each
# other, so CI runs them side by side.
set -euo pipefail

FIRESTONE="${FIRESTONE:-firestone}"

# brew installs it as openapi-generator, the npm wrapper as openapi-generator-cli,
# so take whichever is on PATH rather than assuming one of them.
OPENAPI_GEN="${OPENAPI_GEN:-}"
if [ -z "${OPENAPI_GEN}" ]; then
    for candidate in openapi-generator openapi-generator-cli; do
        if command -v "${candidate}" >/dev/null 2>&1; then
            OPENAPI_GEN="${candidate}"
            break
        fi
    done
fi
WORKDIR="$(mktemp -d)"
trap 'rm -rf "${WORKDIR}"' EXIT

# Every crate below has the same dependencies, so they are only built once.
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-${WORKDIR}/target}"

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
RESOURCES="${REPO}/examples/addressbook/addressbook.yaml,${REPO}/examples/addressbook/person.yaml,${REPO}/examples/addressbook/postal_codes.yaml"

# A resource carrying only a reference, so the CEL runtime is never needed. The
# reference names its key explicitly, so the target resource does not have to be
# passed in and cannot smuggle a rule of its own into this variant.
cat > "${WORKDIR}/references_only.yaml" <<'YAML'
kind: tickets
apiVersion: v1
metadata:
  description: A resource whose only rule is a relationship
methods:
  resource: [get, post]
  instance: [get, put]
schema:
  type: array
  key:
    name: ticket_key
    schema:
      type: string
  items:
    type: object
    properties:
      owner:
        type: string
        references:
          kind: persons
          key: first_name
          immutable: true
YAML

build() {
    local name="$1" resources="$2" features="$3"
    local crate="${WORKDIR}/${name}"

    echo "==> ${name} (${features:-default features})"
    mkdir -p "${crate}/src"
    "${FIRESTONE}" generate \
        --title 'Validation type check' \
        --description 'Validation type check' \
        --resources "${resources}" \
        --version 1.0 \
        validations --language rust --output-dir "${crate}/src/validation"

    echo 'pub mod validation;' > "${crate}/src/lib.rs"
    cat > "${crate}/Cargo.toml" <<TOML
[package]
name = "${name}"
version = "0.1.0"
edition = "2021"
rust-version = "1.82"

[dependencies]
async-trait = "0.1"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
cel-interpreter = { version = "0.10", optional = true }

[features]
default = ["cel"]
cel = ["dep:cel-interpreter"]

[dev-dependencies]
tokio = { version = "1", features = ["macros", "rt"] }
TOML

    # shellcheck disable=SC2086
    cargo test --manifest-path "${crate}/Cargo.toml" ${features}
    # shellcheck disable=SC2086
    cargo clippy --manifest-path "${crate}/Cargo.toml" --all-targets ${features} -- -D warnings

    for file in "${crate}"/src/validation/*.rs; do
        rustfmt --edition 2021 --check "${file}" \
            || { echo "generated ${file##*/} is not rustfmt clean"; exit 1; }
    done
}

verify_validations() {
    build with_expressions "${RESOURCES}" ""
    build references_only "${WORKDIR}/references_only.yaml" "--no-default-features"

}

# Whether there is an openapi-generator to write the other half of a server.
has_generator() {
    [ -n "${OPENAPI_GEN}" ] && return 0
    if [ -n "${CI:-}" ]; then
        # CI installs it, so missing here means the step that does was dropped and this
        # whole part would quietly stop running.
        echo "no openapi-generator on PATH, and this is CI" >&2
        exit 1
    fi
    echo "    skipped: openapi-generator is not installed"
    return 1
}

# The server is openapi-generator's; this is the implementation firestone writes for
# the traits it declares. Regenerated here so a template that stops compiling, or a
# name the two no longer agree on, fails.
verify_server() {
    echo "==> generated axum server implementation"
    has_generator || return 0
    SERVER="${WORKDIR}/server"
    mkdir -p "${SERVER}"
    "${FIRESTONE}" generate \
        --title 'Server type check' --description 'Server type check' \
        --resources "${RESOURCES}" --version 1.0 \
        openapi > "${WORKDIR}/openapi.yaml"
    "${OPENAPI_GEN}" generate -i "${WORKDIR}/openapi.yaml" -g rust-axum \
        -o "${SERVER}/api" --skip-validate-spec \
        -p packageName=type_check_api,packageVersion=1.0.0 >/dev/null
    "${FIRESTONE}" generate \
        --title 'Server type check' --description 'Server type check' \
        --resources "${RESOURCES}" --version 1.0 \
        server --pkg type_check_server --api-pkg type_check_api \
        --output-dir "${SERVER}/app"
    cat > "${SERVER}/Cargo.toml" <<'TOML'
[workspace]
members = ["api", "app"]
resolver = "2"
TOML
    # Only firestone's half is linted. The other is openapi-generator's, and a new rust
    # release finding something in it is not a problem firestone can fix. It still has
    # to compile, as firestone's half depends on it.
    cargo clippy --manifest-path "${SERVER}/Cargo.toml" -p type_check_server --no-deps \
        --all-targets -- -D warnings
    cargo test --manifest-path "${SERVER}/Cargo.toml"
}

verify_shapes() {
    echo "==> generated axum servers for other operation sets"
    has_generator || return 0
    # A schema whose operation set differs from the addressbook's exercises other
    # branches of the handlers template, and other import sets. The example alone
    # would let a two-line schema ship broken.
    # Every shape declares methods.resource explicitly, because leaving it out
    # defaults to all of them and so always produces a POST body: that hid a
    # missing models import for any schema with path params and no body.
    for shape in "resource: [post]" \
                 "resource: [get]" \
                 "resource: [get, delete]" \
                 "resource: [get]
  instance: [get]" \
                 "resource: [get]
  instance: [get, delete]" \
                 "resource: [get]
  instance_attrs: [get]" \
                 "resource: [head]
  instance: [head]" \
                 "resource: [delete]
  instance: [get]" \
                 "instance: [get, delete]" \
                 "instance: [head]" \
                 "instance_attrs: [get, put, delete]" \
                 "resource: [get]
  instance: [get, delete] # with values"; do
        # Printed so a failure in CI names the shape that produced it.
        echo "    shape: methods.${shape}" | tr '\n' ' '
        echo
        cat > "${WORKDIR}/shape.yaml" <<YAML
kind: things
apiVersion: v1
metadata:
  description: One operation set
methods:
  ${shape}
schema:
  type: array
  key:
    name: thing_key
    schema:
      type: string
  items:
    type: object
    properties:
      name:
        type: string
YAML
        # The routes for a single value of an attribute must not be wired to the
        # backend calls of the resource it belongs to.
        if [[ "${shape}" == *"# with values" ]]; then
            cat >> "${WORKDIR}/shape.yaml" <<'YAML'
      tags:
        type: array
        items:
          type: string
        schema:
          extends_attribute: true
          key:
            name: tag
          methods:
            instance: [get, head, put, delete]
          items:
            type: string
YAML
        fi
        rm -rf "${WORKDIR}/shape"
        mkdir -p "${WORKDIR}/shape"
        "${FIRESTONE}" generate --title S --description S --version 1.0 \
            --resources "${WORKDIR}/shape.yaml" openapi > "${WORKDIR}/shape.json"
        "${OPENAPI_GEN}" generate -i "${WORKDIR}/shape.json" -g rust-axum \
            -o "${WORKDIR}/shape/api" --skip-validate-spec \
            -p packageName=shape_api,packageVersion=1.0.0 >/dev/null
        "${FIRESTONE}" generate --title S --description S --version 1.0 \
            --resources "${WORKDIR}/shape.yaml" \
            server --pkg shape_app --api-pkg shape_api \
            --output-dir "${WORKDIR}/shape/app"
        cat > "${WORKDIR}/shape/Cargo.toml" <<'TOML'
[workspace]
members = ["api", "app"]
resolver = "2"
TOML
        cargo clippy --manifest-path "${WORKDIR}/shape/Cargo.toml" -p shape_app --no-deps \
            --all-targets -- -D warnings
        # Not only clippy: a generated test that panics is a generator bug too.
        cargo test --manifest-path "${WORKDIR}/shape/Cargo.toml"
    done
}

verify_cli() {
    echo "==> generated rust CLI, with options given as JSON"
    has_generator || return 0
    # Every kind of field that the CLI takes as JSON, as the client crate types it: a map,
    # a list of objects, a list of maps, and an object with properties of its own. The
    # version has two numbers, which Cargo only takes as three.
    cat > "${WORKDIR}/books.yaml" <<'YAML'
kind: books
apiVersion: v1
metadata:
  description: Books, with fields of every kind
methods:
  resource: [get, post]
  instance: [get, put, delete]
schema:
  type: array
  key:
    name: book_id
    schema:
      type: string
  items:
    type: object
    required: [title, chapters]
    properties:
      book_id:
        expose: false
        schema:
          type: string
      title:
        type: string
      pages:
        type: integer
      tags:
        type: object
        additionalProperties:
          type: string
      chapters:
        type: array
        items:
          type: object
          properties:
            name:
              type: string
      editions:
        type: array
        items:
          type: object
          additionalProperties: true
      publisher:
        type: object
        properties:
          name:
            type: string
YAML
    local crate="${WORKDIR}/books_cli"
    rm -rf "${crate}" "${WORKDIR}/books_client"
    mkdir -p "${crate}/src"
    "${FIRESTONE}" generate --title Books --description Books --version 1.0 \
        --resources "${WORKDIR}/books.yaml" openapi > "${WORKDIR}/books.json"
    "${OPENAPI_GEN}" generate -i "${WORKDIR}/books.json" -g rust -o "${WORKDIR}/books_client" \
        --skip-validate-spec --library reqwest \
        -p packageName=books_client,prependFormOrBodyParameters=true,useSingleRequestParameter=false \
        >/dev/null
    "${FIRESTONE}" generate --title Books --description Books --version 1.0 \
        --resources "${WORKDIR}/books.yaml" \
        cli --language rust --pkg books_cli --client-pkg books_client --as-modules \
        --output-dir "${crate}/src"
    # Its Cargo.toml leaves where the client crate is to fill in
    sed 's|^books_client = .*|books_client = { path = "../books_client" }|' \
        "${crate}/src/Cargo.toml" > "${crate}/Cargo.toml"
    rm "${crate}/src/Cargo.toml"
    cat > "${crate}/src/main.rs" <<'RUST'
use clap::Parser;

mod books;

#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    command: books::BooksCommands,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Nothing listens there, so a request that is sent fails, after the options are read
    let context = books::ApiContext {
        base_url: Some("http://127.0.0.1:9".to_owned()),
        api_key: None,
    };
    books::handle_books_command(&context, &Cli::parse().command).await
}
RUST
    cargo build --manifest-path "${crate}/Cargo.toml"
    local cli="${CARGO_TARGET_DIR}/debug/books_cli" out="${WORKDIR}/books_cli.out"
    # Valid JSON for every field gets as far as sending the request
    if "${cli}" create --title T --pages 3 --tags '{"a":"b"}' --chapters '[{"name":"one"}]' \
        --editions '[{"year":1999}]' --publisher '{"name":"P"}' > "${out}" 2>&1; then
        echo "the request was sent, with nothing to send it to" >&2
        exit 1
    fi
    if grep -q -- '--' "${out}"; then
        echo "valid JSON was refused:" >&2
        cat "${out}" >&2
        exit 1
    fi
    # JSON that is not valid is an error that names the option, not a value left out
    if "${cli}" create --title T --chapters '[]' --tags '{not json' > "${out}" 2>&1 \
        || ! grep -q -- '--tags: ' "${out}"; then
        echo "--tags with JSON that is not valid did not fail as it should:" >&2
        cat "${out}" >&2
        exit 1
    fi
}

verify_examples() {
    # The committed example crate carries hand written behaviour tests for the parts of
    # the engine's contract a rule's examples cannot express, so run those too.
    echo "==> committed example crate"
    cargo test --manifest-path "${REPO}/examples/addressbook/validation-rs/Cargo.toml"
    cargo clippy --manifest-path "${REPO}/examples/addressbook/validation-rs/Cargo.toml" \
        --all-targets --all-features -- -D warnings

    echo "==> committed example server"
    cargo clippy --manifest-path "${REPO}/examples/addressbook/server-rs/Cargo.toml" -p addressbook_server --no-deps \
        --all-targets --all-features -- -D warnings
    cargo test --manifest-path "${REPO}/examples/addressbook/server-rs/Cargo.toml"
    cargo fmt --manifest-path "${REPO}/examples/addressbook/server-rs/Cargo.toml" --all --check

    echo "==> committed example validation crate is formatted"
    cargo fmt --manifest-path "${REPO}/examples/addressbook/validation-rs/Cargo.toml" --check
}

if [ "$#" -eq 0 ]; then
    set -- validations server shapes cli examples
fi
for part in "$@"; do
    case "${part}" in
        validations | server | shapes | cli | examples) "verify_${part}" ;;
        *) echo "there is no part '${part}'" >&2; exit 2 ;;
    esac
done

echo "==> generated rust type check clean: $*"
