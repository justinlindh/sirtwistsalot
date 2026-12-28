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

The first time, restart the Pi once when it says that the boot settings changed: `ssh -t <user>@sirtwist.local sudo reboot`. They free the serial port on pins 8 and 10 from the login console and switch it on, switch on the one for the touchscreen on pins 32 and 33, and let the Pi find both cameras. The mock machine runs without that.

The same command updates it. Settings, history and `/etc/sirtwist.conf` stay.

`make deb` only builds the package. It carries the program for the touchscreen, whose tools are a download of several GB. With `SCREEN_PROGRAM=no` in front, `make deb` and `deploy/install.sh` leave it out, and the touchscreen keeps the program that it has. `make deb-test` also tries it out in a container, and needs Podman.

## Go back

```
deploy/install.sh --rollback <user>@sirtwist.local
```

This puts the earlier package back in. The Pi keeps the two latest ones, so doing it twice brings the newer one back. If a newer version has changed how the data is stored, the earlier one can't read it. The log says so.

## Read the log

```
ssh -t <user>@sirtwist.local sudo journalctl -u sirtwist -f
```

Leave out `-f` to see all of it. Raspberry Pi OS keeps the log in memory, so it begins at the last start of the Pi. The System page shows the latest lines too.

## Switch from mock to real

A new installation runs the mock machine. `/etc/sirtwist.conf` chooses the motors, the cameras and the touchscreen separately:

```
MOTION=real
CAMERAS=real
SCREEN=real
```

Change it on the Pi with `sudo nano /etc/sirtwist.conf`, then run `sudo systemctl restart sirtwist`.

A file from an earlier version may have no `SCREEN` line. Add it to use the real touchscreen with a mock. With real motors and cameras, the real one is always used. It may be missing.

> [!NOTE]
> This version has no program for the Pico and no support for the real cameras. With `real`, it only writes that to the log, and there is no web page until you change it back to `mock`.

Each combination has its own settings and history in `/var/lib/sirtwist`, so nothing learned from the mock reaches the real machine.

## Remove

`sudo apt remove sirtwist` keeps the settings and history. `sudo apt purge sirtwist` deletes them too. The boot files from before are next to the present ones in `/boot/firmware`, with names ending in `.before-sirtwist`.

## What is where

| Path | Contents |
|---|---|
| `build.sh`, `container/` | Building the package |
| `install.sh`, `on-pi.sh` | Installing it, and going back |
| `debian/` | The package: the service, its user, and what goes where |
| `files/` | The settings file, boot settings, permissions, and the wires for flashing the Pico |
| `test.sh`, `test/` | Trying the package in a container |
