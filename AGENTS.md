# Working on Sir Twists-a-Lot

A Rubik's cube machine: Raspberry Pi 5, Pico 2, two cameras, six steppers. This guide is for coding agents and people alike.

Read `docs/spec.md` before changing behavior. It is the authority on what the software does, and section 5 on safety. If code and spec disagree, fix one of them in the same change. For wiring, the build guide in the [3D design](https://claude.ai/artifact/3R4xdr6PnHCqUwSbXdvS4C) wins.

## Commands

| Command | Does |
|---|---|
| `make check` | Everything that must pass before a merge |
| `make rust`, `make pico`, `make web`, `make card` | Each part of it alone |
| `make types` | Regenerates the TypeScript types. Run it after changing `crates/api` or `crates/types` |
| `cargo test -p twist-cube` | The tests of one crate |
| `make camera-test` | Tries the camera workers in a container, with the Pi's camera library and made-up cameras |
| `make demo` | Builds the page and starts the whole program with no hardware |
| `make deb`, `make deb-test` | Builds the package for the Pi in a container, and tries it out there |
| `make screen`, `make screen-test` | Builds the touchscreen for the browser in a container, and drives it through every page |
| `make screen-board`, `make screen-board-test` | Builds the touchscreen's program for its board in a container, and tries it in an emulator |
| `make screen-header` | Writes the C header of `crates/screen-core` anew |
| `deploy/test-power.sh` | Takes the power away from the real Raspberry Pi OS in an emulator. Run it after changing how the card or the data is written. Takes hours |
| `cargo run -p twist-smartcube --example watch` | Shows what a real smart cube says. Uses this computer's Bluetooth |
| `deploy/test-room.sh` | Makes room for the data partition on cards of many sizes, and takes the power away meanwhile. Needs KVM. Run it after changing how that is done |
| `deploy/test-wifi.sh` | Takes the real Raspberry Pi OS from one simulated Wi-Fi to another in an emulator. Run it after changing `crates/wifi/src/nm.rs` or where the networks are stored. Takes an hour or two |
| `make pico-emulator` | Tries the Pico's finished programs in an emulator of the chip. Run it after changing `firmware` or `crates/pico`. Takes minutes |
| `cd web && npm run e2e` | Browser tests of the page, against a stand-in server |

## Where things live

| Path | Owns | Notes |
|---|---|---|
| `crates/types` | Faces, turns, inputs, stop reasons | `no_std` |
| `crates/protocol` | Messages between Pi and Pico, and their framing | `no_std` |
| `crates/screen` | Messages between Pi and touchscreen | `no_std` |
| `crates/screen-core` | The touchscreen's logic | `no_std`. Runs on the screen and in the mock |
| `crates/mats` | Speed mats: bytes to frames, and frames to a state and times | No I/O but opening a port. `examples/listen.rs` tries a real one |
| `crates/startup` | What the touchscreen hears while the Pi starts, before `sirtwist` runs | A small static program |
| `crates/motion` | How long turns take, and when each step happens | `no_std` |
| `crates/controller` | Safety rules, square tracking, ring colors | `no_std`. Runs on the Pico and in the mock |
| `crates/pico` | The Pico's main loop, apart from its pins | `no_std`. The controller's tests run through it too |
| `crates/cube`, `crates/solver` | Cube state, notation, finding turns | |
| `crates/practice` | The cases of PLL, OLL and F2L, random cubes that have them, and the parts of a solve | The names are checked against the cube's geometry |
| `crates/famous` | The library of famous solves: format and check | The file is `famous/solves.json` |
| `crates/vision` | Pictures to stickers | Knows nothing of cameras |
| `crates/machine` | Runs, settings, calibration, hardware traits | |
| `crates/sim` | Mock Pico, mock cameras, mock Wi-Fi, scenarios | |
| `crates/wifi` | The Wi-Fi: when to join, go back, or open its own network | The real one goes through NetworkManager |
| `crates/camera` | The real cameras, through libcamera | Only its worker program needs libcamera, with `--features libcamera`. See its README |
| `crates/smartcube` | Smart cubes: packets, lost turns, connections | Pure, but for `bluez.rs`. That needs libdbus and is left out of the server without `--features bluetooth` |
| `crates/api` | Every type the web page sees | |
| `crates/server` | HTTP, WebSocket, storage, the `sirtwist` program | |
| `famous/` | The library's file | Read its README before adding a solve. Turns only with written consent |
| `web/` | The web page | `src/lib/api` is generated. Never edit it |
| `deploy/` | The package for the Pi, its service, and installing it | See its README |
| `screen/` | The touchscreen's pages, and its programs | C with LVGL. Logic belongs in `screen-core`. See its README |
| `firmware/` | The Pico program, and one for trying out a new board | Thin. Logic belongs in the crates above. See its README |

## What it's for

It's a toy, and the point is ease of use and fun. Whatever makes it less of a joy to use needs the owner's okay before it's built: an extra press, a wait, a confirmation, a reminder, a chore, a warning to dismiss. Say what it costs and what it buys, and propose the smooth way. The machine notices and fixes problems by itself where it can, instead of asking the user to check.

## Rules that must hold

- **Safety lives in `crates/controller`, and nowhere else.** No message may switch a rule off. Each rule has a test named after it, such as `s2_...`, that fails without the rule.
- **Every Solve button solves.** Start, the touchscreen and the web page count the same, with no second press. Nothing moves unless somebody asked since the last stop, and the machine works without the touchscreen.
- **The Pi never times steps.** It sends a whole run, and the Pico carries it out. In Puppet it sends whole steps ahead, and the Pico begins each the moment it can.
- **Nothing above `crates/machine/src/hardware.rs` knows whether the machine is real.** If mock mode needs a special case there, the traits are wrong.
- **The mock's true cube reaches the software only through pictures.** No shortcuts, even in tests of whole runs.
- **`types`, `protocol`, `api` and the hardware traits are contracts.** Say so in the pull request when you change one, and raise `PROTOCOL_VERSION` when a message changes.

## Easy to get wrong

- On the machine, only `/var/lib/sirtwist` and `/etc/sirtwist.conf` outlast a restart. The power can go at any moment, so a file is written to a temporary name, synced and renamed, and then its folder is synced.
- Until a picture has shown the tips, the Standard tips (`Tips::Corner`) count as fitted. Without calibration nothing turns.
- Messages to the Pico are encoded with `postcard`, which can't read enums tagged with `#[serde(tag = ...)]`. That form is fine in `api`, but never in `types` or `protocol`.
- `ts-rs` turns 64-bit numbers into `bigint`, but JSON delivers plain numbers. Mark such fields `#[ts(type = "number")]`.
- There are two face orders: `Face::ALL` for stickers, and `Face::MOTORS` for pins and per-motor arrays. Use `index()` and `motor()`, never a cast.
- `ToScreen::Hello`, `ToScreen::Progress`, `FromScreen::Hello` and the update messages keep their form in every version, and so do the enum places before and at them.
- A quarter turn is 50 full steps, or 12.5 electrical cycles. After an odd number of them, square sits half a cycle further on.
- The self-test after a power-up isn't a job. The machine counts as ready and free meanwhile, so whatever waits there has to go through `pump` or `during`, which end it as soon as anybody wants something.
- Only the machine's own Pi may touch real network settings. `real::radio` asks for a `PiControl` to make sure of that. Try changes in `deploy/test-wifi.sh`, never on your own computer.
- Raspberry Pi OS turns connections whose file name begins with `netplan-` back into files of netplan. The program's own never have such names.
- The FAULT input also reads as a fault whenever the loop is open.
- A frame's exposure is known only by its own metadata. Never by counting frames since a setting was changed.
- In the mock's `World`, a tip stands at `turning + tip_error`. Don't put the same angle in both.
- `vision::read` takes the centers as known, so a cube loaded half a turn round looks possible. Only `check_loading` can catch it, and it needs the long exposures.
- The Pico forgets its settings when it restarts. It sends `HelloAck` unasked, and refuses most commands until it gets `Hello` and `Configure` again.

## Tests

- Tests come with the code. A bug fix starts with a test that fails.
- Simulated or paused clocks, never long sleeps.
- Random tests print their seed.
- Mark slow tests `#[ignore]`, and say how to run them.
- Look at the web page in a real browser, at phone and desktop width, before calling it done.
- Never claim that something works without the command you ran and what it printed.

## Style

- `cargo fmt`, and no Clippy warnings. TypeScript in strict mode.
- Comments say what the code does and why, for a reader who knows nothing of its history. Keep them short. No dates, changelogs, measured results or names of computers.
- Text for users is plain and short: what happened, then what to do.

## Git

- Branch, then pull request. Never commit to `main`.
- One topic per pull request. Leave unrelated files alone.
- Before a branch is pushed, rebase it on `main`. After that, merge `main` into it instead.
