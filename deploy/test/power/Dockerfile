# An emulated Raspberry Pi 3, which is the only one in QEMU with a memory card and a network. It runs
# the real Raspberry Pi OS, with its own kernel.
FROM docker.io/library/debian:trixie-slim
RUN apt-get update \
 && apt-get install --yes --no-install-recommends \
      cpio device-tree-compiler dosfstools e2fsprogs fdisk mtools openssh-client python3 \
      qemu-system-arm qemu-utils xz-utils zstd
