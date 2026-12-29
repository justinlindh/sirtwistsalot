# Touchscreen

What each page does is in section 13 of `docs/spec.md`. What happens on a touch, and which page is up, is decided in `crates/screen-core`. The C here only draws and reports touches.

| Folder | Contents |
|---|---|
| `ui/` | The pages, for the board and the browser alike. `ui.h` is all that a program needs |
| `ui/assets/` | Fonts and logos. `make.sh` makes them anew, `embed.py` turns them into C for a build |
| `web/` | The program for the browser, and its tests |
| `board/` | The program for the board, with ESP-IDF, and its tests |
| `container/` | The tools for both |

| Command | Does |
|---|---|
| `make screen` | Builds `web/public/screen` in a container. Needs Podman or Docker, and nothing else |
| `make screen-test` | Builds it, then goes through every page in a browser. Leaves pictures in `target/screen/shots`. The first time, run `npx playwright install chromium --only-shell` in `web` |
| `make screen-board` | Builds the board's program for both kinds of chip, into `target/screen-board`. The first time it fetches ESP-IDF, which takes about 10 GB |
| `make screen-board-test` | Runs that program in an emulator, and updates it, cuts its power and sends it bad programs |
| `make screen-header` | Writes `crates/screen-core/include/screen_core.h` anew after a change to the functions for C |

## In the browser

```js
import createScreen from '/screen/screen.js';
const screen = await createScreen({ canvas, send }); // send(bytes) gets what goes to the Pi.
screen.receive(bytes); // What comes from the Pi.
screen.destroy();
```

`screen.js` fetches `screen.wasm` from beside it. A content security policy would have to allow `wasm-unsafe-eval`.

## The first program on a new screen

This is needed once per screen. After that the Pi sends updates over the wire by itself. You need a computer with Linux or macOS, this project, [uv](https://docs.astral.sh/uv/getting-started/installation), and a USB-C cable that carries data.

> [!WARNING]
> Never power the screen from USB and from the machine at the same time. Take the cable off its 40-pin socket before you plug in USB, and unplug USB before you put it back. If a battery is on the socket called BAT, take that off as well.

1. Build the program: `make screen-board`.
2. Plug USB into the socket called **USB TO UART**. It's one of the two on the same edge, and the name is printed on the board beside it. The other one, called USB, won't do.
3. Run `screen/first-load.sh`. It finds the screen, asks its chip which revision it is, and writes the program for that one.
4. The screen says "Starting", and after a minute "The Raspberry Pi isn't starting". That is right, since there is no machine yet. Unplug USB, and connect the machine.

| If | Then |
|---|---|
| It finds no screen | Try another cable. Many only charge. If the light marked PWR on the board is off, press POWER once |
| It says that permission is denied | On Linux, run `sudo usermod -aG dialout $USER` (`uucp` instead of `dialout` on Arch), then log out and in again |
| The chip doesn't answer | Hold BOOT, press RESET, let go of BOOT, and run it again |
| The picture is upside down | Set `CONFIG_SCREEN_TURNED=y` in `board/sdkconfig.defaults`, commit it, and repeat from step 1 |
| It stays dark | Read what it says: `uvx --from pyserial pyserial-miniterm /dev/ttyACM0 115200`, then press RESET |

To see the revision yourself, run `uvx esptool --chip esp32p4 read-mac`. It prints a line such as `Chip type: ESP32-P4 (revision v3.1)`. Everything from 3.0 on takes `first-load-rev3.bin`, and 1.x takes `first-load-rev1.bin`. By hand, that is `uvx esptool --chip esp32p4 write-flash 0x0 target/screen-board/first-load-rev3.bin`.

## The program on the board

One task does everything, about every 10 ms: it reads the wire, asks the touch controller for a finger, draws, and answers.

| Pin | Use |
|---|---|
| GPIO 5, pin 11 of the 40-pin socket | To the Pi, 921 600 baud |
| GPIO 3, pin 12 | From the Pi |
| GPIO 37 and 38 | The log, on the socket called USB TO UART, 115 200 baud |
| GPIO 7 and 8 | I2C to the touch controller |
| GPIO 26, 27 | Light and reset of the panel |
| GPIO 54 | Holds the radio's chip in reset |

- **Updates** go into the place that isn't running, and the core checks them. ESP-IDF checks them again, with their hash and the chip's revision. The new program is on trial until it has met the Pi. If it doesn't within 90 s, crashes, hangs or loses power before that, the old one comes back.
- **Its log** says once a minute how many pictures it drew, how long each took with the wait for the panel, and how much memory is left.
- **A hang** for 5 s, or a crash, restarts the program.
- **Two kinds of chip.** ESP-IDF builds either for chips before revision 3 or for later ones. `sdkconfig.rev1` and `sdkconfig.rev3` hold the difference.
- **The version** in the program is the last commit that touched the screen's sources. The Pi compares it, so commit before you build for the machine.
- **Waveshare's board package** isn't used, since it is tied to another LVGL and brings sound and USB along. The panel's setup and the pins come from it.
- **The emulator** has no panel, no touch controller and no PSRAM, and knows only chips from revision 3 on.

## Drawing

- Buttons are at least 100 pixels on each side, just under 12 mm. `button` in `parts.c` refuses smaller ones.
- On the pages that are used while the cube comes out (timer, practice, solving a part, beating a solve, races), nothing to read goes into the top 60 pixels between 400 and 640 across. The browser test looks there.
- `SMALL_LETTERS` in `parts.h` is the height of the smallest letters. The test goes through the pages with 18, 20 and 22, and says which text is cut off or covers something. It looks with `web/tight.c`.
- Lists go through `shelf.c`. It has a few items that are used again and again, and asks the core for the row that belongs into each.
- What moves by itself goes into a page's `move`. It runs all the time, so it changes only what looks different.
- The panel shows 65 536 colors. Use `tone`, or dark grays turn green.
- Text from the Pi can be as long as its field. Fit it with `fit_text`, and look at the longest.

## Licenses

LVGL is under MIT, and so are the parts of other projects inside it. Their notices have to go wherever the program goes. The builds collect them, with those of the font, the Rust crates, Emscripten or ESP-IDF, from the very sources they build from.

| Program | Its notices |
|---|---|
| Browser | `licenses.txt` beside `screen.wasm`, in the page and in the package. `screen.js` begins by pointing there |
| Board | `target/screen-board/screen-licenses.txt`. The package for the Pi installs it along with the programs |
