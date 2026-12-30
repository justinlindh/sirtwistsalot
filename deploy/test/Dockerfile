# A computer like the Pi, as far as a package can tell: Debian with systemd, and an emulator for the
# 64-bit Arm program.
# Without policy-rc.d, packages may start their services here, as on a real computer.
FROM docker.io/library/debian:trixie-slim
RUN apt-get update && apt-get install --yes --no-install-recommends ca-certificates
# The Pi's own camera library and OpenOCD, as in the container that builds the package.
COPY --from=build raspberrypi-archive.asc /usr/share/keyrings/
COPY --from=build raspberrypi.sources /etc/apt/sources.list.d/
COPY --from=build raspberrypi.pref /etc/apt/preferences.d/raspberrypi
RUN dpkg --add-architecture arm64 \
 && apt-get update \
 && apt-get install --yes --no-install-recommends \
      systemd systemd-sysv dbus polkitd curl procps qemu-user libc6:arm64 libcamera0.8:arm64 libgcc-s1:arm64 \
      dnsmasq-base iw network-manager wpasupplicant openocd:arm64 \
 && rm -f /usr/sbin/policy-rc.d \
 && echo 'APT::Install-Recommends "false";' > /etc/apt/apt.conf.d/small
CMD ["/sbin/init"]
