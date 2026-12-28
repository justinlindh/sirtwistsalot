PICO := thumbv8m.main-none-eabihf
PICO_CRATES := -p twist-types -p twist-protocol -p twist-motion -p twist-controller -p twist-screen

.PHONY: check rust pico web types demo deb deb-test

# The whole program with no hardware, on http://127.0.0.1:8080
demo:
	cd web && npm ci --no-audit --no-fund && npm run build
	@touch crates/server/src/web.rs # Picks up the new page.
	cargo run --release --bin sirtwist -- serve --mock

# Everything that must pass before a merge.
check: rust pico web

rust:
	cargo fmt --all --check
	cargo clippy --workspace --all-targets -- -D warnings
	cargo test --workspace
	git diff --exit-code -- web/src/lib/api

pico:
	cargo check --target $(PICO) $(PICO_CRATES)

web:
	@if [ -f web/package.json ]; then cd web && npm run check && npm test; fi

# Regenerates the TypeScript types.
types:
	cargo test -p twist-api -p twist-types --features twist-types/ts

# The package for the Raspberry Pi. deploy/install.sh builds and installs it.
deb:
	deploy/build.sh

# Tries the package out in a container.
deb-test:
	package=$$(deploy/build.sh | tee /dev/stderr | tail -n 1) && deploy/test.sh "$$package"
