<p align="center">
  <img src="docs/images/name-plate.svg" width="560" alt="Sir Twists-a-Lot">
</p>

<p align="center">
  A Rubik's cube machine that looks at a cube, works out the turns, and solves it. Or scrambles it.
</p>

![The machine: a black base, a white frame, and six motors around a cube](docs/images/machine.jpg)

Set a cube inside, close the lid and tap the button. Two cameras read all six faces, the software finds a short solution, and six motors turn it. The design aims for a little over a second of turning.

- **Tap** the button to solve.
- **Hold** it until the ring turns purple, then let go to scramble.
- **Put the cube in any way round.** The cameras watch it go in.
- **Use the web page** for everything else: set the cube to a scramble you type in, watch what the cameras see, tune the speed, and look back at past solves.

## How it works

![Six motors grip the centers of a cube](docs/images/drive.jpg)

Each motor holds the center of one face, so nothing ever has to let go of the cube. A lever slides the four side motors back to load it, and the top motor lifts away with the lid.

The two cameras sit at opposite corners and see three faces each. The motors hide six corner stickers. Each of those follows from the other two on its corner.

```mermaid
flowchart LR
    Page[Web page] <--> Pi
    Cameras[Two cameras] --> Pi
    subgraph Pi[Raspberry Pi 5]
        See[Read stickers] --> Solve[Find the quickest turns]
    end
    Pi <-->|serial| Pico
    subgraph Pico[Pico 2]
        Safety[Safety rules] --> Steps[Step timing]
    end
    Switches[Lid, lever, heat, button] --> Pico
    Pico --> Motors[Six motors]
```

The Pi decides what to turn. The Pico decides whether it's safe, and times every step. No bug on the Pi or in the web page can get past the Pico's safety rules.

## The machine

| Part | What it is |
|---|---|
| Motors | Six NEMA 17 steppers, 17HS19-2004S1, on DRV8825 drivers at 24 V |
| Controllers | Raspberry Pi 5 and Raspberry Pi Pico 2 |
| Cameras | Two Raspberry Pi Camera Module 3 |
| Cube | A 56 mm GAN with robot caps, held by claw tips. Corner tips fit ordinary cubes, at a slower pace |
| Cutoffs | Lid, lever, heat switch and a red stop button all cut the motors' power in hardware |
| Frame | 3D printed, with clear polycarbonate panes |

**[See the design in 3D](https://claude.ai/artifact/3R4xdr6PnHCqUwSbXdvS4C)**, with the parts list, wiring and step-by-step build guide.

> [!WARNING]
> The motors are strong enough to hurt fingers and throw pieces of a cube. Fit the panes before running fast, and test every cutoff before the first cube goes in. Times and forces in the design are estimates until your own machine proves them.

## The software

![The web page during a solve, with the live cube and both cameras](docs/images/web-page.png)

Rust on the Pi and the Pico, with a Svelte web page. It starts at boot and works without a network.

A mock mode runs all of it with no hardware. A simulated Pico runs the real safety code, and simulated cameras draw pictures that the real vision code has to read.

| Folder | Contents |
|---|---|
| [`docs/spec.md`](docs/spec.md) | What everything does, and why |
| [`crates/`](crates) | Cube, solver, vision, safety, motion, mock machine and server |
| [`web/`](web) | The web page |
| [`AGENTS.md`](AGENTS.md) | How to work on the code, for people and coding agents |

### Try it without the machine

You need a current stable Rust, and Node.js.

```
make demo
```

Then open <http://127.0.0.1:8080> and press **Play the demo**. The **MOCK** button opens a panel for everything you would do by hand: open the lid, put in a cube, press the red button, or cut the power in the middle of a turn.

`make check` runs every check.

## License

[MIT](LICENSE). The web page includes the Archivo font under the SIL Open Font License, and three.js and Svelte under MIT. Their notices are in [`web/public/licenses`](web/public/licenses). The touchscreen contains LVGL under MIT and ESP-IDF under Apache 2.0, and its builds put all notices beside it.
