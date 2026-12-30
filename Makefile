PICO := thumbv8m.main-none-eabihf
PICO_CRATES := -p twist-types -p twist-protocol -p twist-motion -p twist-controller -p twist-pico -p twist-screen \
	-p twist-screen-core
PICO_PROGRAMS := firmware/target/$(PICO)/release

.PHONY: check rust pico pico-programs pico-emulator web card types demo deb deb-test camera-test screen screen-test \
	screen-header screen-board screen-board-test

# The whole program with no hardware, on http://127.0.0.1:8080
demo:
	cd web && npm ci --no-audit --no-fund && npm run build
	@touch crates/server/src/web.rs # Picks up the new page.
	cargo run --release --bin sirtwist -- serve --mock

# Everything that must pass before a merge.
check: rust pico web card

rust:
	cargo fmt --all --check
	cargo clippy --workspace --all-targets -- -D warnings
	cargo test --workspace
	git diff --exit-code -- web/src/lib/api

pico: pico-programs
	cargo check --target $(PICO) $(PICO_CRATES)
	cd firmware && cargo fmt --check
	cd firmware && cargo clippy --release --features bringup --lib --bins -- -D warnings

# The Pico's program and the one for trying out a new board, into target/pico
pico-programs:
	cd firmware && cargo build --locked --release && cargo build --locked --release --features bringup --bin bringup
	mkdir -p target/pico
	cp $(PICO_PROGRAMS)/sirtwist-pico target/pico/sirtwist-pico.elf
	cp $(PICO_PROGRAMS)/bringup target/pico/bringup.elf
	cargo run --quiet -p twist-pico --example uf2 -- target/pico/sirtwist-pico.elf target/pico/sirtwist-pico.uf2
	cargo run --quiet -p twist-pico --example uf2 -- target/pico/bringup.elf target/pico/bringup.uf2

# Tries both programs in an emulator of the Pico. Takes minutes, and needs Podman or Docker.
pico-emulator:
	firmware/emulator/run.sh

web:
	@if [ -f web/package.json ]; then cd web && npm run check && npm test; fi

# The script that looks after the Pi's memory card, as far as that goes without one.
card:
	deploy/test/card.sh

# Regenerates the TypeScript types.
types:
	cargo test -p twist-api -p twist-types --features twist-types/ts

# Tries the camera workers with the Pi's own camera library and made-up cameras. Needs Podman or Docker.
camera-test:
	crates/camera/test.sh

# The touchscreen for the browser, into web/public/screen. Needs Podman or Docker.
screen:
	screen/build.sh

# Drives the built screen in a browser, with a stand-in for the Pi.
screen-test: screen
	cd web && npm ci --no-audit --no-fund
	cargo build -p twist-screen-core --example stand_in
	node --test --test-force-exit screen/web/test/

# The touchscreen's program for its board, for both kinds of chip, into target/screen-board. Needs Podman or
# Docker, and room for an image of several GB.
screen-board:
	screen/build-board.sh

# Tries the board's program in an emulator, with a stand-in for the Pi.
screen-board-test:
	screen/build-board.sh --test

# Writes the C header of the touchscreen's core anew.
screen-header:
	UPDATE_HEADER=1 cargo test -p twist-screen-core --test header

# The package for the Raspberry Pi. deploy/install.sh builds and installs it.
deb:
	deploy/build.sh

# Tries the package out in a container.
deb-test:
	package=$$(deploy/build.sh | tee /dev/stderr | tail -n 1) && deploy/test.sh "$$package"
