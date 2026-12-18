# Copyright (c) 2026 Erick Bourgeois, firestoned
# SPDX-License-Identifier: Apache-2.0

CP := $(shell which cp)
DIRNAME := $(shell which dirname)
MKDIR := $(shell which mkdir)

# Not made until a target needs one.
CLIENT_OUTDIR = $(eval CLIENT_OUTDIR := $(shell mktemp -d))$(CLIENT_OUTDIR)
SERVER_CLIENT_OUTDIR = $(eval SERVER_CLIENT_OUTDIR := $(shell mktemp -d))$(SERVER_CLIENT_OUTDIR)

# `npm ci` installs the version CI uses. Otherwise brew installs it as openapi-generator,
# and the npm wrapper as openapi-generator-cli.
export PATH := $(CURDIR)/node_modules/.bin:$(PATH)
OPENAPI_GEN = $(shell PATH="$(PATH)" command -v openapi-generator-cli || PATH="$(PATH)" command -v openapi-generator)

# The binary that the gen- and verify- targets use. It is built if it is this one.
BINARY := $(CURDIR)/target/release/firestone
FIRESTONE ?= $(BINARY)
VENV := .venv

ADDRESSBOOK_DIR := examples/addressbook
SERVER_RS_DIR := examples/addressbook/server-rs
RESOURCES := ${ADDRESSBOOK_DIR}/addressbook.yaml,${ADDRESSBOOK_DIR}/person.yaml,${ADDRESSBOOK_DIR}/postal_codes.yaml
OPENAPI_DOC := ${ADDRESSBOOK_DIR}/openapi.yaml

PKG := addressbook
CLIENT_PKG := addressbook.client
MAIN_FILE := ${ADDRESSBOOK_DIR}/main.py
STREAMLIT_FILE := ${ADDRESSBOOK_DIR}/addressbook/webui/pages.py

# The least that `make coverage` accepts, in percent.
COVERAGE_LINES := 97
COVERAGE_FUNCTIONS := 96
COVERAGE_DIR := target/coverage

GITLEAKS_VERSION := 8.21.2
SEMGREP_VERSION := 1.154.0
PAGEFIND_VERSION := 1.1.0
PLATFORMS := linux-amd64=x86_64-unknown-linux-musl linux-arm64=aarch64-unknown-linux-musl \
	macos-amd64=x86_64-apple-darwin macos-arm64=aarch64-apple-darwin \
	windows-amd64=x86_64-pc-windows-msvc

.DEFAULT_GOAL := help
.PHONY: help build test lint format coverage golden check \
	verify-rust verify-python python-lock \
	cargo-deny cargo-audit cargo-machete gitleaks semgrep security sbom \
	docs docs-index clean \
	gen-openapi gen-server gen-server-rust gen-client gen-cli gen-streamlit \
	gen-validations gen-validations-rust

help: ## Show this help
	@awk 'BEGIN {FS = ":.*## "} /^[a-zA-Z_-]+:.*## / {printf "  %-22s %s\n", $$1, $$2}' $(MAKEFILE_LIST)

# ── Firestone ────────────────────────────────────────────────────────────────

$(BINARY): $(shell find src templates schema -type f) Cargo.toml Cargo.lock
	cargo build --locked --release
	@touch $@

build: $(BINARY) ## Build the binary, as target/release/firestone

test: ## Run the unit, golden and command line tests
	cargo test --locked

format: ## Format the code
	cargo fmt

lint: ## Check formatting, clippy and shellcheck; warnings are errors
	cargo fmt -- --check
	cargo clippy --locked --all-targets -- -D warnings
	shellcheck scripts/*.sh test/rust/verify.sh

golden: ## Accept what is generated now as what the golden tests expect
	UPDATE_GOLDEN=1 cargo test --locked --test golden

coverage: ## Measure test coverage, and fail if it is below the minimum
	@mkdir -p $(COVERAGE_DIR)
	cargo llvm-cov --locked --no-report
	cargo llvm-cov report --html --output-dir $(COVERAGE_DIR)
	cargo llvm-cov report --json --summary-only --output-path $(COVERAGE_DIR)/summary.json
	cargo llvm-cov report --summary-only --show-missing-lines > $(COVERAGE_DIR)/uncovered.txt
	@scripts/coverage-summary.sh $(COVERAGE_DIR)/summary.json Coverage $(COVERAGE_DIR)/uncovered.txt
	cargo llvm-cov report --summary-only --fail-under-lines $(COVERAGE_LINES) \
		--fail-under-functions $(COVERAGE_FUNCTIONS) > /dev/null

check: lint test security ## What to run before pushing

# ── Generated code ───────────────────────────────────────────────────────────

# Any of: validations server shapes examples. All of them if there are none.
PARTS ?=

verify-rust: ${FIRESTONE} ## Compile, lint and test generated rust (PARTS="server shapes" for some)
	FIRESTONE=${FIRESTONE} test/rust/verify.sh $(PARTS)

verify-python: ${FIRESTONE} ${VENV} ## Run generated python
	FIRESTONE=${FIRESTONE} ${VENV}/bin/pytest -q test/python

${VENV}: test/python/requirements.txt
	python3 -m venv $@
	$@/bin/pip install --quiet --require-hashes -r $<
	@touch $@

python-lock: ## Update test/python/requirements.txt from requirements.in
	uv pip compile --universal --python-version 3.12 --generate-hashes --no-emit-index-url \
		-o test/python/requirements.txt test/python/requirements.in

# ── Supply chain ─────────────────────────────────────────────────────────────

security: cargo-deny cargo-audit cargo-machete gitleaks semgrep ## Run every security check

cargo-deny: ## Check advisories, licenses and sources of dependencies
	cargo deny check # reads .cargo/deny.toml

cargo-audit: ## Check dependencies against the RustSec advisories
	cargo audit --deny warnings

cargo-machete: ## Look for unused dependencies
	cargo machete --skip ./examples

# Downloaded, and compared with its published checksum, if it is not installed.
gitleaks: ## Look for secrets in the repository and its history
	scripts/gitleaks.sh $(GITLEAKS_VERSION) detect --source . --redact --no-banner

semgrep: ## Run static analysis
	$(if $(shell command -v uvx),uvx,pipx run) semgrep==$(SEMGREP_VERSION) scan --config=p/rust \
		--severity=ERROR --severity=WARNING --error --metrics=off src

sbom: ## Write and check the SBOM of every platform, in sbom/
	@mkdir -p sbom
	@set -e; for platform in $(PLATFORMS); do \
		file="sbom/firestone-$${platform%%=*}.cdx.json"; \
		cargo cyclonedx --all --describe crate --target "$${platform#*=}" --spec-version 1.5 --format json; \
		mv firestone.cdx.json "$$file"; \
		scripts/sbom.sh annotate "$$file"; \
		scripts/sbom.sh check "$$file"; \
	done

# ── Documentation ────────────────────────────────────────────────────────────

docs: ## Check and build the documentation site, with Zola 0.19
	SKIP_LYCHEE=true docs/site/scripts/test-docs.sh

docs-index: ## Index the built site for its search
	npx --yes pagefind@$(PAGEFIND_VERSION) --site docs/site/public

clean: ## Remove what was built
	cargo clean
	rm -rf sbom dist docs/site/public

# ── The addressbook example ──────────────────────────────────────────────────

gen-openapi: ${FIRESTONE} ## Write the OpenAPI document of the example
	${FIRESTONE} generate \
		--title 'Example person and addressbook API' \
		--description 'Example person and addressbook API' \
		--resources ${RESOURCES} \
		--version 1.0 \
		openapi \
		--version 3.1.0 \
		> ${OPENAPI_DOC}

gen-server: $(OPENAPI_GEN) \
			${OPENAPI_DOC} ## Generate the FastAPI server of the example
	${OPENAPI_GEN} generate \
		-i ${OPENAPI_DOC} \
		-g python-fastapi \
		--package-name addressbook \
		-o ${SERVER_CLIENT_OUTDIR} \
		--skip-validate-spec \
		-c ${ADDRESSBOOK_DIR}/openapi-gen-server-config.json

	@echo "Copying model files from temp dir to project"
	${MKDIR} -pv ${ADDRESSBOOK_DIR}/addressbook/models
	${CP} -rv ${SERVER_CLIENT_OUTDIR}/src/addressbook/models/[a-z]* ${ADDRESSBOOK_DIR}/addressbook/models

	#${RM} -f ${ADDRESSBOOK_DIR}/addressbook/models/extra_models*

	@echo "Copying api files from temp dir to ${ADDRESSBOOK_DIR}"
	${MKDIR} -pv ${ADDRESSBOOK_DIR}/addressbook/apis
	${CP} -rv ${SERVER_CLIENT_OUTDIR}/src/addressbook/security_api.py ${ADDRESSBOOK_DIR}/addressbook
	${CP} -rv ${SERVER_CLIENT_OUTDIR}/src/addressbook/apis/* ${ADDRESSBOOK_DIR}/addressbook/apis

gen-client: $(OPENAPI_GEN) \
			${ADDRESSBOOK_DIR}/addressbook/apis ## Generate the python client of the example
	${OPENAPI_GEN} generate \
		-i ${OPENAPI_DOC} \
		-g python \
		-o ${CLIENT_OUTDIR} \
		--skip-validate-spec \
		-c ${ADDRESSBOOK_DIR}/openapi-gen-config.json

	@echo "Copying client files from ${CLIENT_OUTDIR} to project"
	${CP} -rv ${CLIENT_OUTDIR}/addressbook/* ${ADDRESSBOOK_DIR}/addressbook

gen-validations: ${FIRESTONE} ## Generate the python validation package of the example
	${FIRESTONE} generate \
		--title 'Example person and addressbook API' \
		--description 'Example person and addressbook API' \
		--resources ${RESOURCES} \
		--version 1.0 \
		 validations \
		 --output-dir ${ADDRESSBOOK_DIR}/addressbook/validation

gen-server-rust: ${OPENAPI_GEN} ${FIRESTONE} gen-openapi ## Generate the axum server of the example, and its implementation
	@echo "Generating the axum server from the OpenAPI document"
	${OPENAPI_GEN} generate \
		-i ${OPENAPI_DOC} \
		-g rust-axum \
		-o ${SERVER_RS_DIR}/api \
		--skip-validate-spec \
		-p packageName=addressbook_api,packageVersion=1.0.0

	@echo "Generating the implementation of the traits it declares"
	@# --force: this example is generator output, so it is refreshed wholesale.
	@# A real project leaves it off, and keeps the Backend it wrote.
	${FIRESTONE} generate \
		--title 'Example person and addressbook API' \
		--description 'Example person and addressbook API' \
		--resources ${RESOURCES} \
		--version 1.0 \
		 server \
		 --pkg addressbook_server \
		 --api-pkg addressbook_api \
		 --output-dir ${SERVER_RS_DIR}/app \
		 --force

	@echo "Formatting"
	cd ${SERVER_RS_DIR} && cargo fmt --all

gen-validations-rust: ${FIRESTONE} ## Generate the rust validation package of the example
	${FIRESTONE} generate \
		--title 'Example person and addressbook API' \
		--description 'Example person and addressbook API' \
		--resources ${RESOURCES} \
		--version 1.0 \
		 validations \
		 --language rust \
		 --output-dir ${ADDRESSBOOK_DIR}/validation-rs/src/validation

gen-cli: $(FIRESTONE) ${VENV} ## Generate the python CLI of the example
	@echo "Creating directory for ${MAIN_FILE}"
	${MKDIR} -pv $(shell ${DIRNAME} ${MAIN_FILE})

	${FIRESTONE} generate \
		--title 'Addressbook CLI' \
		--description 'This is the CLI for the example Addressbook' \
		--resources ${RESOURCES} \
		--version 1.0 \
		 cli \
		 --pkg ${PKG} \
		 --client-pkg ${CLIENT_PKG} > ${MAIN_FILE}

	${FIRESTONE} generate \
		--title 'Addressbook CLI' \
		--description 'This is the CLI for the example Addressbook' \
		--resources ${RESOURCES} \
		--version 1.0 \
		 cli \
		 --pkg ${PKG} \
		 --client-pkg ${CLIENT_PKG} \
		 --output-dir ${ADDRESSBOOK_DIR}/addressbook/cli \
		 --as-modules

	@echo "Formatting the generated CLI"
	${VENV}/bin/black --line-length 100 ${MAIN_FILE} ${ADDRESSBOOK_DIR}/addressbook/cli

gen-streamlit: $(FIRESTONE) ## Generate the streamlit pages of the example
	@echo "Creating directory for ${STREAMLIT_FILE}"
	${MKDIR} -pv $(shell ${DIRNAME} ${STREAMLIT_FILE})

	${FIRESTONE} generate \
		--title 'Addressbook CLI' \
		--description 'This is the streamlit module for the example Addressbook' \
		--resources ${RESOURCES} \
		--version 1.0 \
		 streamlit \
		 --as-modules \
		 --col-mappings '{"addressbook": ["addrtype", "street", "state", "country"]}' \
		 --backend-url "http://localhost:8080" \
		 --output-dir $(shell ${DIRNAME} ${STREAMLIT_FILE})
