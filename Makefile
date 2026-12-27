PICO := thumbv8m.main-none-eabihf
PICO_CRATES := -p twist-types -p twist-protocol -p twist-motion -p twist-controller

.PHONY: check rust pico web types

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
