# The tools that build the touchscreen's program for its board: ESP-IDF and Rust. The project isn't in here.
# build-board.sh lends it to the container.
FROM docker.io/library/rust:1.100.1-slim-trixie AS rust
RUN rustup target add wasm32-unknown-emscripten riscv32imafc-unknown-none-elf

FROM docker.io/espressif/idf:v6.1.1@sha256:2b4f966c37eaedc19542b0637a5f850b2eff9478d8e858192aa0073d92c2dc91
COPY --from=rust /usr/local/rustup /usr/local/rustup
COPY --from=rust /usr/local/cargo /usr/local/cargo
ENV RUSTUP_HOME=/usr/local/rustup PATH=/usr/local/cargo/bin:$PATH

# The emulator that comes with ESP-IDF doesn't know this chip yet.
ENV QEMU_SHA256=afa59465495295b8aa4f804768983fa30b0bbf33d0f68a047f9caa436b9164c0
RUN curl --fail --silent --show-error --location --retry 3 --output /tmp/qemu.tar.xz \
      https://github.com/espressif/qemu/releases/download/esp-develop-9.2.2-20261109/qemu-riscv32-softmmu-esp_develop_9.2.2_20261109-x86_64-linux-gnu.tar.xz \
 && echo "$QEMU_SHA256  /tmp/qemu.tar.xz" | sha256sum --check \
 && tar --extract --xz --file /tmp/qemu.tar.xz --directory /opt \
 && rm /tmp/qemu.tar.xz
