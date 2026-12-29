<p align="center">
  <img src="docs/images/name-plate.svg" width="560" alt="Sir Twists-a-Lot">
</p>

<p align="center">
  A Rubik's cube machine that looks at a cube, works out the turns, and solves it. Or scrambles it.
</p>

![The machine: a black base with a touchscreen, a white frame, and six motors around a cube](docs/images/machine.jpg)

Set a cube inside, close the lid and tap the button. Two cameras read all six faces, the software finds a short solution, and six motors turn it. The design aims for a little over a second of turning.

- **Tap** the button to solve.
- **Hold** it until the ring turns purple, then let go to scramble.
- **Press** it while the cube turns to stop.
- **Put the cube in any way round.** The cameras watch it go in.
- **Use the touchscreen** for all of this without a phone: practice, races, duels, famous solves and your times.
- **Use the web page** for everything else: set the cube to a scramble you type in, watch what the cameras see, tune the speed, and look back at past solves.

## How it works

![Six motors grip the centers of a cube](docs/images/drive.jpg)

Each motor holds the center of one face, so nothing ever has to let go of the cube. A lever slides the four side motors back to load it, and the top motor lifts away with the lid.

The two cameras sit at opposite corners and see three faces each. The motors hide six corner stickers. Each of those follows from the other two on its corner.

```mermaid
flowchart LR
    Page[Web page] <--> Pi
    Screen[Touchscreen] <-->|serial| Pi
    Cameras[Two cameras] --> Pi
    subgraph Pi[Raspberry Pi 5]
        See[Read stickers] --> Solve[Find the quickest turns]
    end
    Pi <-->|serial| Pico
    subgraph Pico[Pico 2]
        Safety[Safety rules] --> Steps[Step timing]
    end
    Button[Start button] --> Pico
    Pico --> Motors[Six motors]
    Switches[Lid, lever, heat] -->|cut the power| Motors
    Switches --> Pico
```

The Pi decides what to turn. The Pico decides whether it's safe, and times every step. No bug on the Pi, in the web page or on the touchscreen can get past the Pico's safety rules.

## The machine

| Part | What it is |
|---|---|
| Motors | Six NEMA 17 steppers, 17HS19-2004S1, on DRV8825 drivers at 24 V |
| Controllers | Raspberry Pi 5 and Raspberry Pi Pico 2 |
| Cameras | Two Raspberry Pi Camera Module 3 |
| Touchscreen | Waveshare ESP32-P4-WIFI6-Touch-LCD-4.3, which tilts up to 30°. It only chooses and shows things. What you pick there waits for the start button |
| Cube | A 56 mm GAN with robot caps, held by robot tips. Standard tips fit ordinary cubes, at a slower pace |
| Cutoffs | Lid, lever and heat switch each cut the motors' power in hardware |
| Power switch | On the back. It turns everything off |
| Frame | 3D printed, with clear polycarbonate panes |

![The back of the machine, with the power switch and socket](docs/images/back.jpg)

**[See the design in 3D](https://claude.ai/artifact/3R4xdr6PnHCqUwSbXdvS4C)**, with the parts list, wiring and step-by-step build guide.

> [!WARNING]
> The motors are strong enough to hurt fingers and throw pieces of a cube. Fit the panes before running fast. Test every cutoff before the first cube goes in. Times and forces in the design are estimates until your own machine proves them.

## The software

![The web page during a solve, with the live cube and both cameras](docs/images/web-page.png)

Rust on the Pi and the Pico, with a Svelte web page. It starts at boot and works without a network.

![Four pages of the touchscreen: home, running, what there is to play, and a race against the machine](docs/images/touchscreen.png)

The touchscreen has its own program, drawn with LVGL around the same Rust. The mock runs it in the browser.

A mock mode runs all of it with no hardware. A simulated Pico runs the real safety code, and simulated cameras draw pictures that the real vision code has to read.

| Folder | Contents |
|---|---|
| [`docs/spec.md`](docs/spec.md) | What everything does, and why |
| [`docs/ideas.md`](docs/ideas.md) | What it could do next |
| [`docs/touchscreen-spec.md`](docs/touchscreen-spec.md) | What the touchscreen's menu is to be. What is built is in the spec. [`docs/mockups/touchscreen.html`](docs/mockups/touchscreen.html) shows its pages |
| [`crates/`](crates) | Cube, solver, vision, safety, motion, mock machine and server |
| [`web/`](web) | The web page |
| [`famous/`](famous) | The library of famous solves, and how to add to it |
| [`screen/`](screen) | The touchscreen |
| [`deploy/`](deploy) | The package for the Raspberry Pi |
| [`AGENTS.md`](AGENTS.md) | How to work on the code, for people and coding agents |

### Try it without the machine

You need a current stable Rust, and Node.js.

```
make demo
```

Then open <http://127.0.0.1:8080> and press **Play the demo**. The **MOCK** button opens a panel for everything you would do by hand: open the lid, put in a cube, blow a fuse, or cut the power in the middle of a turn. It has the touchscreen too, once `make screen` has built it.

`make check` runs every check. It needs the headers of libdbus, which are in `libdbus-1-dev` on Debian and Ubuntu.

## License

[MIT](LICENSE). The web page includes the Archivo font under the SIL Open Font License, and three.js and Svelte under MIT. Their notices are in [`web/public/licenses`](web/public/licenses). What smart cubes say is read after gan-web-bluetooth, smartcube-web-bluetooth and gan-sdk-ts, all under MIT, and BlueR connects them, under the BSD 2-clause license. Their notices are in [`crates/smartcube/licenses`](crates/smartcube/licenses). The touchscreen contains LVGL under MIT and ESP-IDF under Apache 2.0, and its builds put all notices beside it. The package for the Pi collects those of everything else in it, such as the Rust crates, in `/usr/share/doc/sirtwist/licenses.txt`. The library of famous solves isn't under MIT. [`famous/README.md`](famous/README.md) has its license.
