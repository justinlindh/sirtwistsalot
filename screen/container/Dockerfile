# The tools that build the touchscreen for the browser: Emscripten, Rust and LVGL. The project isn't in
# here. build.sh lends it to the container.
FROM docker.io/library/rust:1.100.1-slim-trixie AS rust
RUN rustup target add wasm32-unknown-emscripten riscv32imafc-unknown-none-elf

FROM docker.io/emscripten/emsdk:7.0.5@sha256:b65cf3fb6a6737d45401458342164e1e5a1f20b5917bc4dc6c445bae6a0f10c1
COPY --from=rust /usr/local/rustup /usr/local/rustup
COPY --from=rust /usr/local/cargo /usr/local/cargo
ENV RUSTUP_HOME=/usr/local/rustup PATH=/usr/local/cargo/bin:$PATH

# The same package that ESP-IDF fetches for the board.
ENV LVGL=9.6.1 LVGL_SHA256=1340df19afcf3f8e939730b249026cf96aa59b8342af5c4d8cc17ac8a1748a8f
RUN curl --fail --silent --show-error --location --retry 3 --output /tmp/lvgl.zip \
      "https://components-file.espressif.com/components/lvgl/lvgl/$LVGL/lvgl__lvgl-v$LVGL.zip" \
 && echo "$LVGL_SHA256  /tmp/lvgl.zip" | sha256sum --check \
 && mkdir /opt/lvgl \
 && python3 -m zipfile --extract /tmp/lvgl.zip /opt/lvgl \
 && rm -r /tmp/lvgl.zip /opt/lvgl/demos /opt/lvgl/docs /opt/lvgl/examples
