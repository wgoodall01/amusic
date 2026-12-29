.SUFFIXES: # No built-in rules

# The folder that has all the music. For real music: make dev MEDIA_ROOT=/Volumes/Music
MEDIA_ROOT ?= _data/media

# Who can open the web app. For other devices on the network too: make dev HOST=::
HOST ?= localhost

.PHONY: build
build: build-api build-web

.PHONY: build-api
build-api:
	cargo build

.PHONY: build-web
build-web: node_modules
	cd pkg/web && bun run build

# The API client for the web app. It's committed, so only a change to the API needs this.
.PHONY: codegen
codegen: node_modules
	mkdir -p target
	cargo run --quiet --bin gen_openapi_spec > target/openapi.json
	cd pkg/web && bun run codegen

# The logo's variants and the web app's icons. They're committed, so only a change to assets/logo.svg needs this.
.PHONY: assets
assets: node_modules
	bun assets/generate.ts

# Both servers, with the web app on http://localhost:3000
.PHONY: dev
dev:
	$(MAKE) -j2 dev-api dev-web

.PHONY: dev-api
dev-api:
	mkdir -p _data/app _data/media
	cargo build --bin server
	$(MAKE) -j2 dev-api-build dev-api-run

# Speakers get their music from the web app's port. Each restart turns Sonos off, or every change to the code would
# make the speakers say everything again. An admin can turn it on in the app's settings. Two watchers, so that the server keeps running until a new one has been built
.PHONY: dev-api-build
dev-api-build:
	watchexec --postpone --watch pkg/api --watch Cargo.toml --watch Cargo.lock -- cargo build --bin server

.PHONY: dev-api-run
dev-api-run:
	watchexec --restart --no-vcs-ignore --watch-non-recursive target/debug --filter server -- \
		target/debug/server --app-dir _data/app --media-root "$(MEDIA_ROOT)" \
		--public-port 3000 --config media_player.sonos.enabled=false

.PHONY: dev-web
dev-web: node_modules
	cd pkg/web && bun run dev --host $(HOST)

.PHONY: fmt
fmt: node_modules
	cargo fmt
	cd pkg/web && bun run fmt

# Changes nothing. `make fmt` fixes the formatting.
.PHONY: lint
lint: lint-api lint-web lint-scripts

.PHONY: lint-api
lint-api:
	cargo fmt --check
	cargo clippy --all-targets --locked -- -D warnings

.PHONY: lint-web
lint-web: node_modules
	cd pkg/web && bun run fmt:check && bun run lint && bun run typecheck

.PHONY: lint-scripts
lint-scripts:
	shellcheck scripts/*.sh

.PHONY: test
test:
	cargo test --locked

# In a headless browser, against the dev servers. Starts them if they aren't running.
.PHONY: e2e
e2e: browser
	cd pkg/web && bun run e2e

.PHONY: docker
docker:
	docker build -t amusic .

# In a headless browser, against the container
.PHONY: e2e-docker
e2e-docker: docker browser
	./scripts/test_container.sh amusic

# The version of Chromium that goes with our version of Playwright
.PHONY: browser
browser: node_modules
	cd pkg/web && bun run playwright install --only-shell chromium

prototype_tests := $(wildcard prototype/test*.py)

.PHONY: test-prototype $(prototype_tests)
test-prototype: $(prototype_tests)
$(prototype_tests):
	uv run $@

node_modules: package.json bun.lock pkg/web/package.json
	bun install --frozen-lockfile
	touch node_modules
