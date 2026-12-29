# An emulator of the RP2350, with a small program of ours that a test drives. Its source isn't in this project.
FROM docker.io/library/golang:1.27.3-trixie AS build
RUN git clone --quiet https://github.com/akhenakh/rp2350sim /sim \
 && git -C /sim checkout --quiet 1587281e62e7fea244b7b2e253374d15c1f619c4
COPY emulator.patch norflash.go main.go /ours/
RUN cd /sim && git apply /ours/emulator.patch \
 && cp /ours/norflash.go internal/rp2350/ \
 && mkdir cmd/twist && cp /ours/main.go cmd/twist/ \
 && CGO_ENABLED=0 go build -o /pico-emulator ./cmd/twist

FROM scratch
COPY --from=build /pico-emulator /pico-emulator
ENTRYPOINT ["/pico-emulator"]
