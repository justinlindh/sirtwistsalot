# The tools that build the package for the Pi: a 64-bit Arm cross-compiler and the Pi's own camera
# library. The project isn't in here. build.sh lends it to the container.
FROM docker.io/library/node:26.13.0-trixie-slim AS node

FROM docker.io/library/rust:1.100.1-slim-trixie
COPY --from=node /usr/local/bin/node /usr/local/bin/node
COPY --from=node /usr/local/lib/node_modules /usr/local/lib/node_modules

# Only the camera library comes from Raspberry Pi's archive. The rest must stay Debian's, because
# the Arm libraries here have to match the versions of the container's own.
COPY raspberrypi-archive.asc /usr/share/keyrings/
COPY raspberrypi.sources /etc/apt/sources.list.d/
COPY raspberrypi.pref /etc/apt/preferences.d/raspberrypi
RUN dpkg --add-architecture arm64 \
 && apt-get update \
 && apt-get install --yes --no-install-recommends \
      ca-certificates debhelper dpkg-dev fakeroot file pkg-config rsync \
      gcc g++ gcc-aarch64-linux-gnu g++-aarch64-linux-gnu \
      libclang-dev libc6-dev:arm64 libcamera-dev:arm64 libdbus-1-dev:arm64 \
 && rm -rf /var/lib/apt/lists/* \
 && ln -s ../lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm \
 && rustup target add aarch64-unknown-linux-gnu thumbv8m.main-none-eabihf

ENV CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc \
    CC_aarch64_unknown_linux_gnu=aarch64-linux-gnu-gcc \
    CXX_aarch64_unknown_linux_gnu=aarch64-linux-gnu-g++ \
    AR_aarch64_unknown_linux_gnu=aarch64-linux-gnu-ar \
    PKG_CONFIG_ALLOW_CROSS=1 \
    PKG_CONFIG_LIBDIR_aarch64_unknown_linux_gnu=/usr/lib/aarch64-linux-gnu/pkgconfig:/usr/share/pkgconfig
