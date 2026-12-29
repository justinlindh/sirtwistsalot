# A virtual PC that treats a memory card for the Pi as the Pi's start does. It's fast enough to take the power
# away hundreds of times.
FROM docker.io/library/debian:trixie-slim
RUN echo 'do_symlinks = no' > /etc/kernel-img.conf \
 && apt-get update \
 && apt-get install --yes --no-install-recommends \
      busybox dmsetup dosfstools e2fsprogs fdisk findutils initramfs-tools linux-image-amd64 mtools python3 \
      qemu-system-x86 qemu-user-static xz-utils zstd
