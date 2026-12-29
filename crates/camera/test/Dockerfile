# The Pi's own camera library, with made-up cameras instead of real ones, to try the worker with.
# test.sh lends it the project.
FROM docker.io/library/rust:1.100.1-slim-trixie
RUN apt-get update \
 && apt-get install --yes --no-install-recommends \
      ca-certificates g++ git libclang-dev libjpeg-dev libssl-dev libudev-dev libyaml-dev libyuv-dev meson ninja-build openssl \
      patch pkg-config procps python3-jinja2 python3-ply python3-yaml \
 && rm -rf /var/lib/apt/lists/*
RUN rustup component add clippy
RUN git clone --quiet --depth 1 --branch v0.8.0+rpt20261104 https://github.com/raspberrypi/libcamera /libcamera
COPY exposures.patch /
RUN cd /libcamera && patch --strip=1 < /exposures.patch \
 && meson setup build --buildtype=release --prefix=/usr --libdir=lib/x86_64-linux-gnu \
      -Dpipelines=virtual,vimc -Dipas=vimc -Dgstreamer=disabled -Dpycamera=disabled -Dv4l2=disabled \
      -Dtest=false -Dlc-compliance=disabled -Dcam=disabled -Dqcam=disabled \
 && ninja -j 8 -C build install
