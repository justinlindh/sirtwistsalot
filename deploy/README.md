# On the Raspberry Pi

The Pi runs ordinary Raspberry Pi OS Lite. One command on your computer builds the software as a package, in a container, and installs it over SSH. You need Podman or Docker, an x86-64 Linux computer, and an SSH key or password for the Pi.

## Prepare the card

In [Raspberry Pi Imager](https://www.raspberrypi.com/software/):

| Tab | Choose |
|---|---|
| Device | Raspberry Pi 5 |
| OS | Raspberry Pi OS (other), then Raspberry Pi OS Lite (64-bit) |
| Storage | The microSD card. Everything on it is erased |
| Customisation | Hostname `sirtwist`, your time zone, a user name and password, your Wi-Fi, and SSH switched on. A public key saves typing the password |

Put the card in the Pi, switch it on and wait until `ssh <user>@sirtwist.local` works.

## Install and update

```
deploy/install.sh <user>@sirtwist.local
```

Then open <http://sirtwist.local>. With another hostname, the address is that name with `.local`.

The script restarts the Pi as often as it needs to, and ends when the machine runs again. The first time that takes several restarts, since it also prepares the card. If the power goes in between, nothing breaks. Run the command again.

It also switches on the serial ports for the Pico, on pins 8 and 10, for the touchscreen, on pins 32 and 33, and for two speed mats, on pins 29 and 21. It keeps the login console off them, and lets the Pi find both cameras.

The same command updates it. Settings, history and `/etc/sirtwist.conf` stay. If the power is cut during an update, the Pi finishes it at the next start.

`make deb` only builds the package. It carries the program for the touchscreen, whose tools are a download of several GB. With `SCREEN_PROGRAM=no` in front, `make deb` and `deploy/install.sh` leave it out, and the touchscreen keeps the program that it has. `make deb-test` also tries it out in a container, and needs Podman.

## Switching off

Just switch the machine off, at any moment. Nothing writes to the system on the card, and what the machine has to remember is on a partition of its own that is made for power cuts.

| Partition | Contents | Written |
|---|---|---|
| 1 | Boot files | Only by updates |
| 2 | Raspberry Pi OS and the program | Only by updates |
| 3 | Settings, history, pictures, Wi-Fi networks, the latest two packages, `/etc/sirtwist.conf` | While the machine is used |
| 4 | Copies of the settings, calibration and networks, in case partition 3 is lost | When they change |

If partition 3 is damaged, the Pi repairs it. If that fails, it makes the partition anew, puts the settings, calibration and networks back, and says so on the web page.

The installation makes partitions 3 and 4 by taking a quarter of the card from partition 2, but at most 8 GB. It needs a card that Raspberry Pi Imager has written, of 8 GB or more. On any other card it changes nothing and says why. It also removes the system's swap file, which would only wear out the card. From then on the Pi swaps to compressed memory. The machine then works, but has to be shut down on the System page before it's switched off. `sudo sirtwist-card status` on the Pi tells which it is.

## Another Wi-Fi

Choose it on the System page. It's kept at once, and the machine goes back to the old one if the new one doesn't work.

At a place where the machine knows no network, it opens its own after about a minute: "Sir Twists-a-Lot", with a password that the touchscreen shows. Join it with a phone, and the page to choose a network comes up. The System page shows the password and its QR code too, and it stays the same, so without a touchscreen note it at home. Or plug in a network cable.

Where the Wi-Fi wants a login page or keeps devices from seeing each other, as at many competitions, press *Use its own network here* on the System page. It then stays with its own network, also after switching off and on, until you choose another one.

`nmcli` and `nmtui` on the Pi work too, and what they change lasts.

## Change something on the Pi

Whatever you change on the Pi is gone after the next restart, unless you open it for changes first:

```
sudo sirtwist-card open
```

The Pi restarts. Now `apt` and `raspi-config` last. The next restart protects it again, or run `sudo sirtwist-card close` to do that now. Don't switch the machine off while it's open, above all not during `apt upgrade`.

## Go back

```
deploy/install.sh --rollback <user>@sirtwist.local
```

This puts the earlier package back in. The Pi keeps the two latest ones, so doing it twice brings the newer one back. If a newer version has changed how the data is stored, the earlier one can't read it. The log says so.

## Read the log

```
ssh -t <user>@sirtwist.local sudo journalctl -u sirtwist -f
```

Leave out `-f` to see all of it. The log is in memory, so it begins at the last start of the Pi. The System page shows the latest lines too. Warnings and errors of earlier starts are in the bug report on that page.

## Switch from mock to real

A new installation runs the mock machine. `/etc/sirtwist.conf` chooses the motors, the cameras and the touchscreen separately:

```
MOTION=real
CAMERAS=real
SCREEN=real
```

Change it on the Pi with `sudo nano /etc/sirtwist.conf`, then run `sudo systemctl restart sirtwist`. This file lasts without opening the Pi for changes.

Speed mats and smart cubes need nothing. On the Pi, real ones work from the start, also beside a mock machine and next to the mock ones in its panel. The System page says whether each jack and Bluetooth are ready. `MATS=off` and `SMART_CUBES=off` switch them off.

A file from an earlier version may have no `SCREEN` line. Add it to use the real touchscreen with a mock. With real motors and cameras, the real one is always used. It may be missing.

> [!NOTE]
> Each half can be real on its own. Begin with [the first evening with the Pico](../firmware/README.md) and [the first evening with the cameras](../crates/camera/README.md).

`FAMOUS_UPDATES=off` in the same file stops the machine from fetching new famous solves. Nothing else is fetched by the program itself.

Each combination has its own settings and history in `/var/lib/sirtwist`, so nothing learned from the mock reaches the real machine.

## Remove

Run `sudo sirtwist-card open`, then `sudo apt purge sirtwist`. The Pi is an ordinary one again, and partition 3 keeps its contents. The boot files from before are next to the present ones in `/boot/firmware`, with names ending in `.before-sirtwist`. To start all over, write the card again with Raspberry Pi Imager.

## What is where

| Path | Contents |
|---|---|
| `build.sh`, `container/` | Building the package, with the notices of all that it contains |
| `install.sh`, `on-pi.sh` | Installing it, and going back |
| `debian/` | The package: the service, its user, and what goes where |
| `../firmware/` | The Pico's program, which the package carries in two parts, `pico-start.bin` and `pico-rest.bin`, with its version beside them. The machine writes it to the Pico by itself |
| `files/` | The settings file, boot settings, permissions, the wires for flashing the Pico, switching Bluetooth on, where names lead in the machine's own Wi-Fi, and `sirtwist-card`, which looks after the memory card |
| `initramfs/` | What runs before the system starts: making room for the data partition, once, and protecting the root |
| `test.sh`, `test/` | Trying the package in a container |
| `test/card.sh` | What `sirtwist-card` can do without a card. Part of `make check` |
| `test-room.sh`, `test/room/` | Making room for partitions 3 and 4 on cards of many sizes, with power cuts, in a virtual PC |
| `test-wifi.sh`, `test/wifi/` | Changing the Wi-Fi on the real Raspberry Pi OS, in an emulated Pi with simulated radios |
| `test-power.sh`, `test/power/` | Power cuts on the real Raspberry Pi OS, in an emulated Pi |
