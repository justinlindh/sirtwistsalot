# Sir Twists-a-Lot software spec

Software for a machine that reads a 3×3 cube with two cameras and turns it with six stepper motors. It runs on a Raspberry Pi 5 and a Pico 2, and is operated from a start button on the machine and a web page.

This document says what to build and how the pieces talk to each other. The build guide in the 3D design is the authority on wiring and on the machine's safety rules. Section 5 restates those rules as requirements.

## 1. Goals

1. Tap **Start** on the machine and it solves the cube. Hold Start and it scrambles it. Neither needs a network or a browser.
2. Do everything else from a web page: solve, scramble, set the cube to a given scramble, hand over a cube to practice on, turn single faces, watch the cameras, see what was detected, tune, and calibrate.
3. Run the whole thing on a laptop with no hardware, through a mock machine realistic enough to demo and to test against.
4. Never let the web page or the Pi bypass a safety rule. The Pico enforces them alone.

Not goals: logins or user accounts, access from outside the home network, cubes other than 3×3, and turning two axes at once. Anyone on the network may use the machine.

## 2. Decisions

| Topic | Decision | Reason |
|---|---|---|
| Operating system | Raspberry Pi OS Lite, 64-bit | It carries Raspberry Pi's own camera software and Pico flashing tools. Nothing here needs a desktop |
| Pi language | Rust | One fast binary, and it shares code with the Pico |
| Pico language | Rust, `no_std`, on Embassy's hardware crate, without its executor | Safety and motion code is then the same code in the mock and on the Pico. One loop without interrupts has a longest round that can be measured |
| Camera access | Rust, with the `libcamera` crate | It sets exposure, gain, white balance and focus on every single frame, which the short and long exposures need. The `rpicam` command-line tools document no way to change exposure while running |
| Web server | axum, on Tokio | HTTP, WebSocket and embedded files in one process |
| Web page | TypeScript, Svelte 5 and Vite, with three.js for the 3D cube | Compiled into the Rust binary, so there is nothing else to deploy |
| Touchscreen | LVGL in C, around a Rust core | One program for the screen itself and for the mock (section 13) |
| Smart cubes | The Pi's own Bluetooth, through BlueZ with the `bluer` crate, and our own code for what the cubes say (section 14) | It works with the page closed, and nobody needs a phone. A cube's program is a help, and what the cameras see counts |
| Solver | Our own two-phase search | It aims for the shortest turning time, not the fewest turns, and goes from any state to any other. The Rust crates we found are ports with unclear licenses |
| Storage | SQLite, plus image files | Survives a power cut. Easy to back up |
| Start at boot | One systemd service | Restarts after a crash and works before the network is up |

## 3. System overview

```
 Browser ──HTTP/WebSocket──► sirtwist (Rust, on the Pi)
                              │  server    pages, API
                              │  machine   what to do next
                              │  vision    pictures → stickers
                              │  solver    stickers → turns
                              ├──► camera workers ──► top camera, lower camera
                              ├──serial──► touchscreen (its own program)
                              ◄──serial─── speed mats (two jacks, listening only)
                              └──serial──► Pico 2 (Rust)
                                            controller  safety rules
                                            motion      step timing
                                            └──► 6 motors, lights, ring,
                                                 lid, lever, heat, start
```

The Pi decides **what** to turn. The Pico decides **whether** it may turn, and **when** each step happens. Linux is never in the timing path.

### 3.1 Repository layout

| Path | Contents | `no_std` |
|---|---|---|
| `crates/types` | Faces, turns, inputs, ring and stop reasons, shared by everything | yes |
| `crates/api` | Every type the web page sees. The TypeScript types are generated from it | |
| `crates/cube` | Cube state, notation, facelets, validity, patterns | |
| `crates/famous` | The library of famous solves: its format, and the check that turns solve a scramble | |
| `crates/solver` | Two-phase search, tables, choice of the quickest solution | |
| `crates/practice` | The cases of PLL, OLL and F2L, random cubes that have them, and the parts of a solve | |
| `crates/protocol` | Messages between Pi and Pico, and their framing | yes |
| `crates/screen` | Messages between Pi and touchscreen | yes |
| `crates/screen-core` | The touchscreen's logic, for the screen itself and for the mock | yes |
| `crates/mats` | Speed mats: their frames, and what they mean. Has a program to try a real one | |
| `crates/startup` | A small program that tells the touchscreen how the Pi's start goes on, before `sirtwist` runs | |
| `crates/motion` | Speed profiles and step timing | yes |
| `crates/controller` | The safety state machine, square tracking, ring colors | yes |
| `crates/pico` | The Pico's main loop, apart from its pins: feeding the step pulses, the record in flash, the serial line, trying out a new board | yes |
| `crates/vision` | Regions, color reading, sticker assignment | |
| `crates/machine` | Runs, hardware traits, settings, calibration | |
| `crates/sim` | Mock Pico, mock cameras, mock Wi-Fi, virtual cube, fault injection | |
| `crates/wifi` | Getting the machine into a Wi-Fi, and never losing it. The real one goes through NetworkManager | |
| `crates/camera` | The real cameras, through libcamera. Left out of builds without them | |
| `crates/smartcube` | Smart cubes: what they say, mending lost turns, and the connections | |
| `crates/server` | API, WebSocket, storage. Builds the `sirtwist` binary | |
| `web/` | The web page | |
| `firmware/` | Pico program. Thin: pins, timers and flash for `crates/pico` | yes |
| `screen/` | The touchscreen's pages, and its programs for the board and the browser | |
| `deploy/` | systemd unit, package, install notes | |
| `famous/` | The library's file, how to add to it, and its own license note | |

### 3.2 Faces, cameras and motors

Faces are named from the front of the machine: Up, Right, Front, Down, Left, Back.

A cube may be put in any way round. The cameras watch it go in and see which colors end up on top and in front. The solver, the motors and the known cube are relative to the machine, so there `U` means whatever color the upper center has. Everything a person types, paints or picks is the usual way, with white on top and green in front, and is converted by color. The API sends the orientation, so the page can draw the real colors.

| Camera | Sits at | Sees |
|---|---|---|
| `top` | Rear left post, looking down | Up, Left, Back |
| `lower` | Front right column, looking up | Down, Right, Front |

Seen from both cameras, the machine looks the same but for half a turn around an edge of the cube. So the lower camera hangs upside down, and its picture is turned the right way up. Neither is mirrored.

**Which camera is which** depends on the socket of the Pi that its cable is in, and either way is fine. Swapped cameras would show a cube that looks fine but lies another way, so the loading photos are asked: the lid carries the upper motor, so while it's open only the lower camera sees an end tip. Three photos that show it the other way round, and none that shows it right, exchange the cameras for good. What the calibration knows about each one goes with it, unless the cables were swapped after the calibration. It goes to the log, and nobody is asked.

Each motor and tip hides the far corner sticker of its own face from its camera. The expected six are on corners `URF`, `DLF`, `DRB`, `DLB`, `URB` and `ULF`, one per corner, so each follows from the other two stickers on that corner. The list is calibration data, not a constant.

There are two sets of tips. Claws hold robot caps, and corner tips hold the center pieces of an ordinary cube. Whoever uses the machine reads their names by the cube they're for: claws are called **Robot tips**, and corner tips **Standard tips**. The code, the API and this document call them claw and corner. They can be printed in most colors (section 4.7). They hide different places and turn at different speeds, so the software looks which are fitted (section 4.7).

The tips also cover part of the two edge stickers beside each hidden corner, and the rim of the deck's opening covers the lower camera's view of the corner `URF`. What is left of each sticker follows from the camera's position and the sizes in `crates/vision/src/design.rs`, which come from the 3D design.

A motor makes 200 full steps per turn, so a quarter turn is 50 full steps, or 12.5 electrical cycles.

## 4. What happens in a run

```
 open lid ─► load cube ─► close lever, lid ─► READY ─► start
                 │                                        │
          photos of the caps                              ▼
          check loading                 read ─► plan ─► turn ─► check
                                          ▲                       │
                                          └── slower, if wrong ───┘
```

1. **Loading.** While the loop is open, photograph the cube about twice a second, and work out from the four side caps which way round it is. If the photos leave a doubt when the lid closes, take one more. If that doesn't help, refuse to run, and ask the user to open the lid and the lever and take their hands out for a moment.
   **If nobody takes the cube out,** closing the lid is enough, in the middle of a turn too. The machine knew how the cube lay. The first photo comes within 1.5 s, sooner than anybody could swap the cube, and each one after it has to show the cube in the same place. Any other way of putting it in moves every corner and edge, so at most 28 of the 48 stickers around the centers could still agree. Somebody who only turns a layer doesn't matter, and neither does a hand in the way, as long as the last photo is clear. After a jam this doesn't count.
   If a cube is put in with two opposite layers crooked, their corners can hide too many caps. Then the machine asks for the layers to be straightened.
   Some robot caps all look the same and show nothing. Then go by the setting `load_orientation`, run anyway, and show a calm notice that says which color must be on top and which in front.
2. **Ready.** Every condition in rule S1 holds. The ring is blue. The orientation stays good while the loop stays closed, so runs can follow each other with the lid shut.
3. **Start.** The physical button (section 5.2), the touchscreen or the web page (section 5.3).
4. **Read.** Lights on and steady, then a short and a long exposure from both cameras. Turn the pictures into 54 stickers. The lights stay on until the check is done, so that people can watch the cube turn. They go out when the run ends, however it ends, and in the rests of an endurance run. The Pi renews them every few seconds, so they also go out if it hangs.
5. **Plan.** Find a turn list from the detected state to the goal state.
6. **Turn.** Send the whole list to the Pico, which runs it and reports each finished turn. While a set of tips is new, or after a problem, send one step at a time and look at every tip and face in between (section 4.3).
7. **Check.** Motors off, photograph again, and compare with the goal. If it differs, read afresh and repeat at half the speed, twice at most. Then learn from what the run has shown (section 4.4).

Every kind of run is the same pipeline with a different goal:

| Action | Goal state |
|---|---|
| Solve | Solved |
| Scramble | A uniformly random reachable state, whatever the cube looks like now |
| Set to scramble | Solved, with the typed scramble applied |
| Set to state | A state painted or pasted by the user |
| Pattern | A named state, such as checkerboard |
| Apply turns | The current state with the typed turns applied, done literally |
| Practice | A random cube with a chosen case (section 4.8) |
| Solve up to here | The cube solved up to a stage, whichever such cube is the quickest to reach (section 4.8) |
| Solve in a given time | Solved, exactly when the time is up (section 4.9) |
| Repeat a solve | A person's scramble, and then what their own turns make of it (section 4.10) |

Targets, on the Pi:

| Step | Target |
|---|---|
| Start to first movement | 500 ms |
| of which reading | 300 ms |
| of which planning | 100 ms |
| Stop input to motors off, on the Pico | 1 ms |
| Web stop button to motors off | 100 ms on the home network |

### 4.1 Planning

- Search for the time budget (`solver.budget_ms`) and collect solutions. Score each by estimated turning time from `crates/motion`, not by its number of turns, and take the quickest.
- Put two opposite faces that follow each other into one step when `motion.pair_opposite` is on.
- A step never starts until the one before has stopped square.
- Return the best solution so far when the budget runs out. Any valid state must get an answer.

### 4.2 Notation

Accept face turns (`R`, `R'`, `R2`), wide turns (`Rw`, `r`), slices (`M E S`), rotations (`x y z`), brackets with repeats (`(R U R' U')3`), and curly quotes or `i` for prime. The machine can't rotate the cube or turn slices, so convert everything to face turns. If that leaves the cube rotated relative to what the user typed, say how to hold it.

A typed scramble follows the usual convention of white on top and green in front, and so do patterns and painted states. Convert them by color to the way the cube lies in the machine, so the result in the hand is what the user asked for, whichever way it was put in. Only *Just do these turns* is literal: `R` is the motor on the machine's right.

### 4.3 Slack, and keeping square

There is slack between a motor, its tip and its face. So a turn goes past square by the *overshoot*, which brings the face to square. Then the motor comes back by the *return*, which brings the tip to square, and goes on to its own square. The Square step measures both numbers for each set of tips.

| | Overshoot | Return |
|---|---|---|
| Claw tips, until measured | 3.5° | 3.5° |
| Corner tips, until measured | 8° | 13° |

A tip or face that isn't square blocks its neighbors. So the machine looks before the first turn. It also looks after every step until a set of tips has done 3 runs of 6 turns or more without a problem. A problem starts that count again. At a speed that is higher than any that went well so far, it looks after the first 3 steps, reads the cube, and does the rest in one go, since a speed that is too much shows at once.

| After a step | Then |
|---|---|
| Tip within 1.5°, face within 3° | Go on |
| Face 3 to 5° off | Push it to square first |
| Face more than 5° off | Find square again, read the cube, and plan afresh |
| Tip 1.5 to 5° off | Bring it back to square and find out why it was off (section 4.4). Then read the cube, and plan afresh |
| Claw tip more than 5° off, and all six faces measured within 5° | The motor missed steps, but nothing is stuck. As above |
| Tip more than 5° off otherwise, or out of sight | A jam. Stop at once, and let nothing move until the lid has been opened. Ask the user to look for loose pieces, since a jam can break a finger of a corner tip |

**Finding square** after a stop, a power cut or a jam goes in this order, so that no layer is pushed against one beside it that is held off square:

1. Switch the motors on and look, without turning anything.
2. Bring the tips that may be off back to square, the ones that are least off first. They move within their slack, so no face turns. A layer that was stopped in the middle of a turn comes last. How far it has to go shows in the lines between the pieces, since the angle of its tip can't be trusted that far from square. Then look again.
3. Approach each of these faces from both sides. The motor stands halfway between the two results, because the tip lags by the same amount either way. If a tip then still stands crooked, the slack must have changed, so measure it again.

If neither a tip nor its face can be measured, the machine leaves that side alone, and asks for it to be turned straight by hand.

**After a power cut in the middle of a run** nobody knows how many turns were done, and that's one of two places for each motor, 3.6° apart. The Pico holds each of them halfway, 1.8° off (rule S5), and the first picture shows to which side. So the motors that were at rest are done after step 2, and only the side that was turning needs step 3. It takes about 2 to 8 s until the first turn, and about 10 s if two opposite sides were turning. Tips without a rubber ring hang back and don't show it, so with them all six go through step 3, which takes about half a minute.

### 4.4 Keeping the calibration right

The guided steps in section 6.8 are for the first setup, and for after a part was changed. From then on the machine follows its own wear, and never asks anybody to calibrate. What it corrects goes to the log and to the run's history. The user sees no notice.

**A crooked tip.** Hold it with its motor, then bring the motor to square from both sides. How far the motor had to go tells the reason:

| The motor stood | Reason | Then |
|---|---|---|
| Within 0.9° of a multiple of 3.6° off | It missed steps | Go on at half the speed, and see *Speed* |
| Somewhere else, 0.45° or more off | The tip has turned on its shaft | Store its square anew. It may be loose, so look after every 4 steps in the next 50 runs |
| Right | The slack has changed | Measure the overshoot and the return of this face, without turning it on, and use them |

One face may be put right 4 times in a run, and all of them together 10 times. After that the run ends and names the likely cause: a loose tip, a cracked finger, a cube that is too stiff or a cable.

**Slow drift.** The pictures of every good run show how far each tip and the last face stand from square. An error that keeps its sign for 3 runs or more is corrected a little at a time, before it matters:

| What | From | At most, at once | In all |
|---|---|---|---|
| A tip's square, if it's off after turns either way | 0.45° | 0.9° | No limit, since it's measured against the cube each time |
| The overshoot, if faces end short or go too far | 0.7° | 0.5° | 5.5° for claws, 10° for corner tips |
| The return, if tips end off square to the same side of their turn | 0.4° | 0.5° | 7.5° for claws, 18° for corner tips |

The limits in all are what 4° more slack than drawn would need. One picture counts as 1.5° at most, and for a fifth of the mean, so an odd one stays below every limit. Whether a longer return moves a tip forward or back depends on its ring, so the return is only corrected once that has been measured.

**Colors.** A run that came out as planned proves its first and its last pictures right. Each color moves by 30% of the way towards what they show, but by 0.01 at most in the measure of section 10, which is less than the spread between stickers of one color. It never comes within 0.055 of another color, nor further than 0.2 from the ordinary one. A reading that isn't proven changes nothing.

**Light.** The same pictures show if the light has faded or got brighter. When the brightest sticker fills less than half or more than 85% of the short exposure's range, both exposure times change by 5% after the run, up to three times as long or as short as set.

**Speed.** After missed steps, the next runs turn at 0.7 times the speed that missed, but not below 180 °/s. That is the margin of the Speed step. After 10 good runs the machine tries an eighth more. If that misses, it goes back and waits twice as long before the next try, up to 320 runs. The chosen profile stays chosen, and each set of tips has its own limit. The history shows a slower run as, for example, "Fast, held to 1176 °/s".

An overshoot and a return that somebody typed into a profile are used until they leave a tip crooked. Then the measured ones take their place.

### 4.5 Self-test

When the machine starts, it checks by itself what it can. Nobody has to do anything for it or wait for it. When all is well it says nothing, apart from a line in the log.

| What | How | If it's wrong |
|---|---|---|
| Motor controller, power, drivers, lid | Their reports | As at any other time |
| Cameras | They answer, and their first picture isn't blank | "The top camera's picture is blank." |
| Lights | The first loading photo is brighter than one taken just before the lights went on | "The lights inside don't come on." |
| Start | It hasn't been down for longer than `button.stuck_ms`. This one counts at any time | "The Start button is stuck down." |
| Motors and tips | Right after a power-up, each motor goes 2.25° off square and back, one after the other. A picture at the far end shows if its tip has followed by half of that or more | "The right motor doesn't turn its tip.", or "turns the wrong way" |

- **The motors move only if the power has just come on** with the lid and the lever closed, and square is known (section 5.7). It takes about 2 s. If something was open, nothing is made up for later: the first run looks at every tip anyway. A motor that does none of its turns in two tries of a run, 4 or more in all, is named then.
- **It gives way to everything.** Start, a choice, the lid and Stop end it. A run begins as soon as the last motor is back, which takes less than half a second. The touchscreen's Home page doesn't wait for it.
- **The first picture says which tips are on,** and the motors wait for it. If others were put on while the power was off, their square isn't known yet, so the motors aren't tried. The first run looks at every tip.
- **In doubt it looks again,** with the motor going the other way, before it says that a motor doesn't turn.
- **It says no more than it knows.** A corner tip has more room on its motor than the nudge uses up, unless a ring carries it. So unless the Square step has found a ring, several tips that don't follow mean nothing, and only a single one is named.
- **It never keeps the machine from running.** What it says about a motor is a notice. A run that comes out as planned, an opened lid or a guided step takes it back. Dead lights and a blank camera are named instead of a cube that can't be seen, and until a photo shows that they work again.
- **What fixes itself is only logged,** such as a tip that has crept on its shaft. The next run corrects it.

### 4.6 A cube that is still inside

Whoever switches the machine on with a cube inside and the lid closed can start at once. Nobody has to open anything to show the cube again.

- **What is remembered:** the last cube that was read while it was known how it lay, that way, and the turns that a run was about to do from there. It's one small record, stored like the calibration, and written only when it changes. A cube that was just put in gets one look for this when the lid closes, which takes about 0.1 s.
- **What counts is a look.** When the power comes on or the program starts, with the lid closed all the time, the first picture has to show the very same cube, lying the same way. All 42 stickers in view must have the right color, each by itself and all of them together. Any other cube, or the same one lying another way, has at least 2 that differ. An unclear picture gets a second look.
- **The same picture shows the tips,** and is read with what belongs to them. So they may have been swapped while the power was off.
- **After a cut in the middle of a run** the cube may be the one after any of these turns, or after one quarter of a half turn. A side or two opposite ones may stand between positions. Then their angle is measured first, and they count as if turned back to the nearest quarter turn. Of the 16 to 30 stickers that are in view then, one may disagree. If it is on a turning side itself, at least 3 have to disagree with the cube after a half turn of that side, or else somebody may have turned it by hand. That proves how the cube lies, since any other way moves all its corners and edges. The run reads it afresh in any case before it plans.
- **A side counts as turning from 3° on,** since its corners begin to cover the stickers beside them. What they cover isn't looked at, neither for colors nor for the lines between the pieces. Near the middle of a turn that is up to half of the lines.
- **If an angle isn't sure,** the machine tries the most likely explanations one after the other: all sides nearly square, one between positions, or two opposite ones. A wrong angle finds wrong colors, so the cube only counts as recognized if the stickers fit, at least 4 of them on each turning side itself. If they don't fit, that proves nothing, and another picture is taken.
- **Writing down the turns** holds nothing up: they go to the memory card while the first turn begins. If the power goes before they are there, the cube from before still fits until that turn is halfway.
- **After a short time without power** it's the same. The motor supply's capacitors may still be charged, but the drivers were reset when the 5 V went.
- **Puppet** has no turns to write down beforehand. So after a cut in the middle of it somebody opens the lid.
- **If it doesn't fit,** the user is asked to open the machine, as after any loading that wasn't seen.
- **Whoever asks meanwhile** doesn't have to ask again. The run starts as soon as the cube is known, or is refused then. This also covers the first 5 s of a program whose cameras are still starting.
- **When it's forgotten:** as soon as the loop opens. The stored record goes when the loop closes again, or after 2 s, since the loop may also seem to open while the power goes. A jam deletes it as well, so that switching off and on is no way around looking inside.
- **What it can't see** is a cube whose edges and corners all lie where they did, around a core that is turned. That takes slice turns by hand while the machine is off. A run then ends with the centers in the wrong places. Opening the lid once shows the cube anew. If a side stands in the middle of a turn, its corners also hide pieces beside it. So three edges that somebody has swapped by hand may not show then. The cube still lies as remembered, and the run reads it afresh.

### 4.7 Noticing which tips are fitted

Nobody tells the machine which tips are on its motors, and nobody has to do anything before or after a swap. Every picture that is taken anyway is also asked for that: the loading photos, one more photo right after the lid was closed, and every look in a run.

Until a picture has shown them, the limits of Standard tips count, since the speed of Robot tips can break their fingers or a cube. The first picture that shows all of them ends that, and the chosen speed stays if it suits them. If the stored settings are lost, the slowest speed counts until somebody picks one, whichever tips a picture shows meanwhile.

- **How.** Between its two outlines a claw is 21.9 mm wide as its camera sees it, and a corner tip 24.6 mm. The pictures are parted into tip and background once at each width, and the better one counts. Color plays no part. A corner tip more than 14° off square looks as narrow as a claw, so there the answer is "can't tell".
- **All six count together.** At least four must be seen, and all of them alike. In doubt the last known ones stay in use, and the next picture is asked again.
- **Then** the speed last used with these tips, their slack, their calibration and their kind of cube are in use at once. It goes to the log, and the page and the touchscreen name the tips. There is no message.
- **One odd tip.** Two pictures in a row must show it, with the lid closed. Then nothing moves, and the machine says which side has it. A side that stands more than 10° off square doesn't count until it's back, since a tip can look like the other kind from there.
- **The wrong ones in a run.** If a look in a run shows other tips than the ones in use, that comes before any verdict such as a jam. The run changes over, finds square, reads the cube and goes on to the same goal. Nothing that it had learned is kept. The same goes for a run in which no picture confirmed the tips.

**Any color, but not black.** Nothing about the tips is learned or set. Each picture shows their color, and the angle comes from how the light changes around the edge. Matte white, green, violet and light blue plastic work as well as orange and yellow. Black gives back less light than the lamps' reflections on it, and translucent plastic shows what is behind it. Then the kind can still be told, but not the angle, and with translucent tips often not how the cube lies. If two tips or more are plainly there without showing how they stand, nothing moves, and the machine says that it can't measure these tips. It says the same if a run fails over the angle of black ones.

**Square after a swap.** Tips click onto the same hubs, so a motor's square for one set is a fixed angle away from its square for the other. The machine keeps that angle once it knows it. So after a swap it moves each motor by it, looks at all six tips in one picture, corrects those that are more than 1.2° off, and looks again. A tip without a rubber ring hangs back behind its hub, so its hub pushes it. The first time a set is used, the first look gives the angle, and no guided step is needed. If a tip is more than 10° off or a face more than 3°, square is found the thorough way.

### 4.8 Cubes to practice on

The machine hands over a cube that a person goes on with. The case lies on the side away from the cross, whose color can be any of the six, or a random one each time. White is the default.

| Set | The cube comes out with | Cases |
|---|---|---|
| PLL | Only the last layer's places left | 21 |
| OLL | The first two layers done | 57 |
| Last layer | The first two layers done, anything on top but a solved one | – |
| F2L | One pair missing, anything on top | 41 |
| Cross | Anything | – |

- **Practice** takes the cube in any state and picks one of the chosen cases, each as likely as the others. Everything else is random: the side the case is seen from, how the top is turned, which pair is missing, and what comes after. So it is a goal like any other.
- **The cases** have the names and numbers that most cubers use. The numbers of F2L and the letters a and b differ between some lists. The tests work out all cases from the cube's geometry and compare the names, the counts and the chances with that.
- **Solve up to here** stops at the cross, at one, two or three pairs, at F2L or at OLL. It never does more than that: the next stage is always left, so nobody gets a cube that is solved by accident. If a cube is there already, nothing turns. If it is further, it becomes a random cube that fits.
- **How it finds the way.** Any cube that fits will do, so it doesn't go by way of a solved one. Up to three pairs it looks at the cross and the pairs alone, and mostly proves that nothing is quicker. For F2L and OLL it goes in two phases, like the solver, where the second one ignores the last layer. The time budget is the solver's, and its tables are made in memory after the start, in the background. If the result of a run is wrong, it searches again from there.
- **What it leaves** is in the run: the case or the stage, the cube, and how to hold it. That is with the last layer on top, after tipping the cube over once at most, or turning it upside down.

### 4.9 Runs that end at a given time

A run can be given a total time, from the first step of its first turn until its last turn stops moving. It ends then within 50 ms, for any number of turns and up to 15 minutes.

- **Spread evenly.** The turns begin at equal distances. A half turn counts as one turn, and so does a middle turn as a person writes it, whether it takes the motors one step or two. A step that isn't done when the next turn is due holds that one up, and the ones after it catch up as soon as there is room. A single turn comes at the end of its time.
- **Gently, if there is time.** The turns get slower too, down to a third of a second for a quarter turn, as long as the longest one leaves a fifth of its place free. The rest of the time lies between the turns.
- **Too short a time** never changes a limit. The run goes as fast as the speed profile, the tips and the calibration allow. Its plan and its result carry the real time, and say that it was limited.
- **The Pico keeps the time.** It gets the start of every step in advance (`starts_ms` in `LoadRun`). The Pi works out how long each turn takes with the same code as the Pico.
- **Looks on the way,** while tips are new or may be loose, fit between the turns. If there is no room for them, the run takes longer and says so.
- **What it leaves alone.** Such a run is no solve in the statistics, so it's never the machine's best time. If its turns were slower than the speed profile, it changes nothing about the speed, the slack or a tip's square, whether it went well or not. A tip that stood crooked in it still gets a closer look in the next runs.

### 4.10 Repeating a solve

One action takes a scramble, a person's turns, their time and a name. It brings the cube to the scramble, counts down 3, 2, 1 on every page, and does the turns in the real time, in four times as long, or in half of it. Slow motion ends after 15 minutes at the latest. Any stop ends all of it.

- **The turns** may include wide ones, middle ones and ones of the whole cube. They are the person's, for a cube held with white on top and green in front, and are converted by color. The scramble may turn the whole cube as well.
- **A middle turn** is two opposite faces. Robot tips turn both at once, also with `motion.pair_opposite` off, which is about the machine's own solutions. Standard tips turn one after the other.
- **Turning the whole cube** moves no motor. In the middle of a solve it takes a place like any turn. Before the first turn and after the last one it takes no time.
- **The plan** lists the turns as they were written, in their short form such as `r'`, each with its number of steps, next to what the motors do. So a page can show both.
- **Without turns** the machine shows its own way, as fast as it goes.
- The result needn't be a solved cube. A preview tells how it ends.
- **With a time for each turn** (`done_ms`), as a smart cube has them, the solve keeps its own pauses. Each turn is done at the moment when the person had done it. Turns that come closer together than the machine can turn follow each other at once, and what is late catches up in the next pause. So the solve only takes longer if there is no pause left, and then says so. All turns are as slow as they can be without being any later, which is quieter.
- **A middle turn from a smart cube** arrives as two turns of opposite sides. Within 0.12 s they count as one, and robot tips turn both at once.
- **Watch yourself** repeats any kept solve with a smart cube that way, in its real time, in slow motion or at double speed. It takes the same scramble, so whatever cube is inside will do. *Watch it* on one's best solve in the library does the same.
- **Solves of the library** (section 6.12) are repeated like this. Whoever worked out their turns is named wherever the turns are played.

How fast a person's turns can be repeated depends on the profile and the tips. `cargo test -p twist-sim --test pacing -- --ignored --nocapture` works it out for 30, 45 and 60 turns. With half as much time again as the least, every turn begins in its place. Only middle turns with Standard tips need twice the time for that.

### 4.11 Races

- **Levels:** Even, Easy, Hard and Full speed, each with its time in view. The machine ends exactly at that time, or as fast as it can.
- **Even** begins at the session's average of 12, or else of 5, or of the times there are, or at 1:00 without any. Then the first race is its guide. After a race that was quicker than Even it gets 4% quicker, and otherwise it goes back by the same step, so it settles where half of the races are won. A solve that takes a third more or less than Even is far off. If two in a row are, on the same side, Even goes half of the way at once, and the first race of a session needs no second one. One mishap alone moves it no further than any loss.
- **Easy** is 20% slower than Even, and **Hard** 20% quicker. Only races at Even move it.
- **Where it's kept:** each race belongs to the time that it ended with. So each session has its own Even, and deleting a time undoes its race.
- **One cube:** the machine scrambles it, solves it at its level, and scrambles it the same way for the person. *Skip, my turn* ends the machine's part after the turn under way. Its time stays the one to beat.
- **Two cubes:** the machine scrambles the cube inside, which the person takes. The other cube goes in, and *My other cube is in* gives it the same scramble. From the moment the machine is opened, a first turn of the person's cube counts, whatever the machine is doing by then. Then the machine works out its solve, hands it to the Pico and waits (section 5.8). The person's clock starts both. The first motor turns within 150 ms after the program has heard of it. A mat only says so with its next frame, up to 0.2 s after the hands have left it. The machine's time counts from the real start all the same: it catches up in its pauses, and ends at the level's time after the hands have left. Once the person is done, the machine does the rest at full speed. Whoever wants the next race doesn't have to wait for that.
- **Beating a solve** gives the person its scramble, and compares the times. The machine isn't in it, and Even stays as it is.
- **Any clock will do:** the touchscreen's, a mat's, a smart cube's or the web page's (section 8.4). With one cube, one that only hands in its time is enough.
- **Two clocks for one solve** give one time (section 8.4). If the better one comes second, it corrects the result and Even.
- **Any other run ends a race,** and so does a stop. With one cube, a race that only waits for the person survives a restart for an hour.

### 4.12 Puppet

Turn a smart cube in the hand, and the machine turns the cube inside along with it. One tap begins it. It ends by itself after half a minute without a turn, and with anything that stops the machine.

- **It begins from any two cubes.** The machine reads its own, asks the solver for the way to the one in the hand, and goes there. The hand needn't wait.
- **Each turn goes to the Pico at once,** as a step of one open run (section 5.9). If nothing moves, it begins at once. Nothing waits for a second turn that might come.
- **What has to wait is joined** with what comes after it: R and R become R2, R and R' become nothing, and with robot tips opposite sides turn together. So only a machine that is behind joins turns.
- **Far behind,** with more than 12 steps to do, the machine asks the solver again and again, and takes its way if that saves 15% of the time or more. The next steps stay as they are while the solver thinks.
- **If the two drift apart,** it catches up without a word. If turns of the hand are lost for good, the solver finds the way from the machine's cube to the hand's. Once the hand has rested for 1.5 s, the machine looks at its own cube, and at the end once more. If that isn't as it should be, it puts it right and goes on, up to five times.
- **Its speed** is that of the profile. Tips that have yet to prove themselves (section 4.3) turn at half of it, and never faster than has gone well.
- **It teaches the machine nothing** about speed or slack, since its pace is the hand's. A motor that lost its place still counts.
- **The way back after a turn** past square is part of every step, also if the next one waits already. Leaving it out would only help between turns of the same axis, which are joined anyway. Before any other side, a tip that isn't back yet blocks its neighbors.

| From the hand to the motor | How long |
|---|---|
| The cube notices, and sends when the radio's turn comes | Only a real cube tells. The program logs it for each connection, and `watch` prints it (section 14.6) |
| The Pi: packet, event, message | A test allows 20 ms with the Pico's part |
| The wire, for a message of about 20 bytes | 0.2 ms |
| The Pico | At most 0.5 ms, and 2.3 ms more after a rest of 2 s, when the motors are off |
| The turn itself | As in any run |

`cargo test -p twist-sim --test puppet -- --ignored --nocapture` prints how far the motors are behind the hand, for each speed and both kinds of tips.

### 4.13 Duel

Two people, a cube each, the same scramble, and a running score.

1. **Duel** mixes the cube inside, which is for the first player. They take it out, and the other cube goes in.
2. **The other cube is in** gives it the same scramble. It's for the second player.
3. Each clock starts and stops by itself. Once both are done, the page says who won and by how much, and shows the scramble.
4. **Again** begins the next round with whichever cube is inside. The score stays until somebody taps *Leave*, or the program restarts.

- **Two taps move the machine,** each for one ordinary run. The clocks never move anything.
- **Any two clocks will do:** speed mats, smart cubes, the web page, and the touchscreen through `Duels::clock`. The mat in the lower jack is the first player's. A smart cube belongs to whoever got it from the machine. A single mat goes to the side that has nothing else. The first clock of a side to start is the one that shows. If a side has two, their times become one, as in section 8.4.
- **A slip** of less than a second doesn't count, and that clock can start again.
- **The scramble stays secret** until both are done. The duel takes the whole Machine page, without the cubes, the pictures and the turns, and without *Solve*, which somebody could tap by accident. Other pages still would, for whoever wants to cheat.
- **Both times are kept** with the player's name, in a session of their own called *Duels*, so they change nobody's averages. A deleted time takes its round out of the score. A better clock corrects it.
- **Equal hundredths** are a draw.
- **Any other run,** a stop or the first cube going back in ends nothing but the round, or only says so. The machine itself doesn't take part.

## 5. Safety

### 5.1 Rules the Pico enforces

These live in `crates/controller`. No message from the Pi can switch one off. Each has at least one test with its number in the name.

| # | Requirement |
|---|---|
| S1 | Motors are off at power-up. They may go on only when the loop input is high, the motor voltage is at least 22 V, and no driver reports a fault. Then somebody has to ask: with a choice on the touchscreen or the web page, or with Start, which must be seen released, then pressed, and acts when released again. The one exception is the self-test right after the power came on (section 5.7) |
| S2 | A stop is the loop opening, a driver fault, the motor voltage falling below 19.5 V, or Start being pressed while the ring is white. On a stop, motors go off, every queued turn is forgotten, and nothing moves until somebody asks again. After a voltage loss or a driver fault, the lid must also be opened and closed, since only that is sure to reset the drivers. The same goes for a Pico that restarts, whether by the watchdog, RUN, a debugger or an update. Only if the chip itself reports a power-on or a brown-out, the drivers were reset as well, since the 5 V that feed it also hold their RESET high. If the reason is unclear, the lid must be opened. The same goes for a loop that was open for less than 5 ms, as with a lid switch that rattles: the Pico may see that although the drivers' RESET, which falls more slowly, never got low enough |
| S3 | If the loop has been open for 5 s and the motor voltage is still above 19.5 V, the motor switch is stuck. Show red and refuse to start until power is removed |
| S4 | Each motor's square position is a saved electrical phase plus a count of odd quarter turns. An odd count moves square by half a cycle |
| S5 | Within 0.3 ms of switching the motors on, step each the short way to its saved phase. If the power went during a run, the odd counts are unknown, so step each to halfway between its two possible phases. Then none jumps by more than 1.8°. Track whether the drivers have forgotten their phase, which happens whenever the loop opens or power goes |
| S6 | A stop during a turn, except in the self-test, a missing count, or a tip seen out of square is a slip. After a slip, only slow square-finding moves are allowed until the cameras confirm square. The hardware watchdog is always on |
| S7 | One step at a time. A step turns one face, or two opposite faces. With corner tips, always one face |
| S8 | Motors go off after every run, and after 2 s without movement. In a run, they go off at once if the next step is more than 2 s away |
| S9 | Speed and acceleration are held to firmware limits for the fitted tips, whatever the Pi asks for |
| S10 | If the Pi goes silent for 500 ms during a run, finish the turn in progress, then stop as in S2. In a pause, stop at once |
| S11 | The Pico drives the ring by itself, so red still shows if the Pi hangs |

A smart cube plays no part in any of these rules. It is never a reason to move, nor a reason not to stop.

### 5.2 The Start button

| Press | Does |
|---|---|
| Tap, under 1 s | Solve |
| Hold until the ring turns purple, 1 to 5 s | Scramble |
| Longer than 5 s | Nothing, since the button may be stuck |

- It acts on release, except for a stop.
- **While the ring is white, a press stops the machine.** The motors go off as soon as the contact has been closed for 15 ms, which keeps a spike on the wire from ending a run. That press starts nothing when it's released. The Pico does this without the Pi.
- The Pico debounces and times the press, and reports which kind it was. The Pi chooses the turns. The two time limits are settings (`button.hold_ms`, `button.stuck_ms`).

### 5.3 Starting from the touchscreen or the web page

A choice there starts at once, like a press of the button. There is no second press, no countdown and no login: whoever can reach the page is trusted, and an open lid or lever keeps the motors off whatever anybody chooses.

- The Pi sends `Go` for each choice. The Pico treats it like a press of Start, under the same conditions. It also ends a stop that doesn't need the lid.
- One request covers all that belongs to it, such as the rounds of an endurance run. It ends with any stop, or after 15 minutes without a movement.
- While the lid is open, a choice is refused and forgotten. Closing the lid never starts anything.
- A choice made while the machine is still looking at a cube that was just loaded goes on as soon as it knows the cube.

### 5.4 Ways to stop

| | Cuts the motors' power | Works if the software hangs |
|---|---|---|
| Lifting the lid, or swinging the lever | Yes, in hardware | Yes |
| The power switch at the back | Yes, everything | Yes |
| Pressing Start during a run | No, the Pico switches the drivers off | Only without the Pi |
| **Stop** on the web page or the touchscreen | No, the Pico switches the drivers off | No |

There is no emergency stop button. A run is over about as fast as anyone could reach one, and the lid and the lever cut the power by themselves. Each **Stop** says next to it that it's no emergency stop.

### 5.5 Ring

| Ring | Meaning |
|---|---|
| Dark | Lid or lever open, or no program running. After a run was cut short, red stays until the loop closes |
| Blue | Ready |
| Blue, blinking | A guided step asks if the motors may move. Start answers it as well |
| Purple | Start has been held for 1 s, so letting go scrambles |
| White | Reading or turning |
| Green | Solved, until the lid opens or another run starts |
| Red | Fault, stuck switch, or a run cut short |

After a scramble, or any goal other than solved, the ring goes back to blue.

The web page uses the same colors for the same states.

### 5.6 Where this differs from the build guide

- **Saving the square counts.** The guide says to store the count after every finished turn. Instead, the Pico writes a "run in progress" mark to flash before a run, and the final counts after it. If power fails in between, the mark is found at the next start and treated as a slip. It gives the same protection with two writes per run, made while no motor is moving. Each record goes to a new page of flash, in two sectors in turn, so if the power fails during a write, the one before still counts. Otherwise all six squares would be lost. A sector is erased once in 16 runs, and ahead of time, so no run waits for it. That lasts for more than a million runs.
- **Lights during a run.** The guide lights the cube only for photos. Then the live pictures would be black, and nobody could watch the cube turn. So the lights stay on from the start signal to the end of the check. They draw about 3 W, which adds little heat in that time.
- **Lights while loading.** The guide lights the cube only for photos. During loading that would flash twice a second in the user's face, so the lights stay on steadily instead, until nothing has moved in the pictures for 2 minutes. So there is time to swap six tips. After that the cameras look once a second without the lights. If something moves by the light of the room, or somebody presses Start or chooses something, the lights come back. All of it ends 20 minutes after the machine was opened. The Pi renews the lights, and the Pico still turns them off by itself after 2 minutes.

### 5.7 Movement in the self-test

The self-test (section 4.5) moves each motor a little way and back without anybody asking. The Pi says which motor and which way with `Nudge`, and the Pico decides about everything else:

- **Only right after a power-up:** within 5 minutes, and only if the loop has been closed all the time. Neither a restart of the Pico alone nor closing the lid allows it.
- **Only while nothing has happened.** Any stop, any press of Start, any choice, any run or calibration move, a second start of the Pi's program in between, and 500 ms of silence from the Pi end it until the next power-up.
- **Only if** the gate of S1 is open and square is known.
- **Each motor twice at most,** one at a time. A motor goes back after 1 s at the latest, and the one before goes back before the next one moves.
- **2.25°,** gently. That is 1¼ full steps:

| Limit | Angle | Why it matters |
|---|---|---|
| Half an electrical cycle | 3.6° | A motor that is cut off closer to square than this goes back to the same square when the motors go on again. So square stays known even if the lid opens or the power goes in the middle, and flash needs no mark. More than half a full step is left as a margin, since a motor without current may settle at its next full step |
| Half the slack of claw tips | 3.5° | A face that is square doesn't move. One that isn't can only be brought closer |
| A finger of a corner tip | 2.5° | Beyond this it touches the layers beside its own |
| What the cameras can be wrong by between two pictures | 0.8° | The angle must be clearly larger |

The nudge gives way to everything. The machine counts as ready meanwhile, and the ring says so. A press of Start isn't a stop then. The motor goes back as soon as the button is down, and letting go starts the run.

### 5.8 Runs with pauses, and runs that wait

**Pauses.** A run may tell the Pico when each step begins. That adds waiting, and no movement:

- No step begins more than 15 minutes after its run, or the run is refused. That is as long as a request lasts.
- In a pause everything that stops a run stops it, at once. The ring stays white, so Start stops it too. Nothing turned, so it's no slip.
- After a pause without current, the motors go on under the same conditions as at the start of a run.
- In shorter pauses the motors hold, for 2 s at most. So a slow run warms them no more than ordinary turning does in the same time, and it's over after 15 minutes. An endurance run goes on for longer.
- A run may be told that it should have begun earlier (`late_ms` in `StartRun`). That only shortens its pauses. The turns stay as they are.
- `EndRun` leaves out the steps that haven't begun. It only ever takes movement away.

**A race with two cubes** is asked for with *Race* and *My other cube is in*. The person's clock doesn't ask for anything. It picks the moment for what was asked before, so a clock alone can never move the machine:

- The run waits on the Pico. `StartRun` needs a request since the last stop, less than 15 minutes ago, like any run.
- The Pi lets go of it after 10 minutes, and with anything else that happens: an opened lid, a stop, a press of Start, another choice, or new settings. A press of Start solves, as always.
- **With the lid open,** the person solves alone, and the page says so. Closing it again brings nothing back. *My other cube is in* does.
- **The wrong cube:** if nobody has taken out the scrambled cube, or it went back in, the page says that it's the person's. Any other cube gets the scramble, whatever state it was in.
- **Nobody starts:** after 10 minutes the machine waits no more, and the page says so.
- **If the machine gives up** on the way, the person goes on alone. The time is kept without a winner.

### 5.9 Open runs

Puppet needs a run whose steps aren't known when it begins. `Follow` begins one, and `Steps` says what comes from a certain step on. It's as safe as a planned run:

- **Somebody asked.** `Follow` needs a request since the last stop, less than 15 minutes ago, like `StartRun`. The tap on *Puppet* is that request. A turn of the cube in the hand never is.
- **`Steps` begins nothing.** It's refused unless this very run is going on. After a stop, an opened lid or the end of the run, no `Steps` can bring it back.
- **Only whole turns.** Each step is checked like those of any run, and held to the Pico's own limits. `Steps` replaces only what hasn't begun, so nothing changes under a turn that moves.
- **If the stream breaks off** in the middle of a turn, the Pico finishes that turn, since it knows all of it. If the Pi goes silent, no other turn begins, and that counts as a stop. If only the hand rests, the machine waits.
- **It ends by itself:** the Pico counts half a minute without a step, and no message makes that longer. After 15 minutes it begins no more steps in any case. That is as long as a request lasts and as long as any other run may take, so the motors get no warmer.
- **In a pause** the motors hold for 2 s at most and then go off, as in section 5.8.
- **Stops** work as in any run. The ring is white, so Start stops it.

## 6. Web page

### 6.1 Overall

- Works on a phone and on a desktop. The phone layout is one column with the actions first.
- Dark by default, matching the machine: charcoal surfaces, warm white text, and one orange accent. The six sticker colors are used only for stickers. Each sticker can also show its letter, for color-blind users.
- State comes over a WebSocket and is never guessed in the browser. If the connection drops, the page grays out, disables its buttons and says so.
- A button that can't work now is disabled and says why, for example "Close the lid".
- Esc is Stop, on every page.

Every page has this bar on top. On a phone the first four pages are at the bottom, and *More* beside them opens a list of the others:

```
┌──────────────────────────────────────────────────────────────────────┐
│ Sir Twists-a-Lot  ● READY  Lid ✓ Lever ✓ Heat ✓ 24.1 V ✓   [ STOP ]  │
│ Machine  Times  Practice  Cube  History  Famous solves  Cameras  …   │
└──────────────────────────────────────────────────────────────────────┘
```

### 6.2 Machine

The page for daily use.

```
┌───────────────────────────────────┬──────────────────────────────────┐
│                                   │  [        SOLVE        ]         │
│                                   │  Scramble Set to Pattern Turn    │
│          3D cube, live            │  [ Race it     ]  [ Duel       ] │
│       drag to look around         │                                  │
│                                   │  Speed  Careful ▼                │
│                                   │  Robot tips, for cubes with r…   │
│                                   ├──────────────────────────────────┤
│                                   │  Top camera     Lower camera     │
│                                   │  [ picture ]    [ picture ]      │
├───────────────────────────────────┴──────────────────────────────────┤
│ R U2 F' │ L D' B2 R' U ... 8 of 19      read 0.24  plan 0.09  turn … │
└──────────────────────────────────────────────────────────────────────┘
```

- The 3D cube shows the last known state and animates each turn as the Pico reports it. Before the first reading it is gray.
- Below *Solve*, a quiet row of four buttons is about what to do with a cube. Two larger ones below them, *Race it* and *Duel*, are for playing, and say in a few words what they are.
- **Scramble** shows the sequence first, with *Another* and *Go*.
- **Set to...** opens the Cube page.
- **Turn faces** has 18 buttons, for each face clockwise, counterclockwise and half.
- **Race it** has the levels with their times, one cube or two, and a clock to start and stop with a tap.
- **Duel** asks for two names, if somebody wants to give any. From then on the page shows the score, what to do next, and a large clock for each of the two (section 4.13). If the machine is used for something else between two rounds, the page shows that.
- **Puppet** stands beside the small cube while that is in somebody's hand. It takes one tap (section 4.12). From then on the page shows two cubes of the same size, both with white up and green in front: the one in the hand, and the one in the machine. Below them are the live pictures of both cameras, and nothing else. A small check mark says that they are alike. If the machine is behind for more than a moment, the number of turns stands there instead. On a phone the pictures are one below the other. Cubes and pictures are all in view without scrolling.
- A repeated solve shows its turns as they were written, which motors turn, and who worked the turns out. Its cube is held as the person held it, and turns as a whole where they turned it.
- The bottom strip shows the turn list, the current turn and the time each stage took. After a run it shows the total, and a link to the run.
- A failed run shows one plain sentence about what happened and what to do next.
- While a speed mat is plugged in, its clock stands above all this, and above *Times* (section 8.5). Without one, there is no trace of it. While the page itself has a clock for each person, in a duel or a live race, the mat's isn't shown again.
- While a smart cube is connected, a small cube beside the large one, or above it on a phone, follows each of its turns, and how it's held if it has a gyroscope. Below it stand its name, its battery, and whether it's in the hand or in the machine. Without a smart cube, the page says nothing about them.

### 6.3 Times

A person's own times, however they were measured (section 8.4).

```
┌──────────────────────────────────────────────────────────┐
│ Times       [ New cube (41) ▾ ] [Edit] [New session]     │
│                                                          │
│ Best      Average of 5   Average of 12   Average of 50   │
│ 18.42     21.07          22.31           23.02           │
│           best 19.80     best 21.90      best 22.75      │
│                                                          │
│    ·  ·. · ─── · ··  (last 100, with the average of 12)  │
│                                                          │
│ 41  20.33   Mat           Today 9:41            Delete   │
│ 40  21.90   Smart cube    Today 9:39            Delete   │
└──────────────────────────────────────────────────────────┘
```

- **Sessions.** What is chosen here is where new times go, on the touchscreen too. A new one is named by its date. *Edit* renames or deletes one, and there is always one left, if need be a fresh one. If the chosen one is still unused, it becomes the new one. An empty one without a name of its own leaves the list once another is chosen. The one used last comes first.
- **Averages** as cubers count them. Of 5: without the best and the worst. Of 12: without one at each end. Of 50 and 100: without 5% at each end, rounded up. Now and best for each, once there are enough times. Times count in hundredths, cut and not rounded, and an average is rounded to the nearest hundredth. So adding up what the page shows gives the same.
- **The graph** fits the usual times. A few that are far off stand at its edge, as small triangles, and don't squash the rest. Touching or pointing at it, or the arrow keys, read single times.
- **A tap on a time** shows whatever is known: the exact time, scramble, the machine's time after a race, and splits as bars, grey for looking and orange for turning. With turns from a smart cube, it says how many there were and how many per second, and with the scramble it can be replayed on the page or, with *Watch yourself*, on the real cube (section 4.10). A time that is only nearly known looks like `~18.4`.
- **A time can be typed in,** such as 20.33 or 1:02.45, with its scramble if somebody wants. It never gets the scramble of the cube that left the machine last, since nobody knows when it was solved.
- **Delete** asks nothing. *Undo* stays for ten seconds, and takes back everything deleted since it appeared.
- **Cases** is a part of its own for practice, from all sessions, and only there once there is some. It lists each case with its best and averages, and a tap shows its times. These don't count in any session.
- A change shows on every open page at once.

### 6.4 Practice

For getting the next cube with one tap.

```
┌──────────────────────────────────────────────────────────────────────┐
│ Practice                                    Cross  ■ ■ ■ ■ ■ ■ ▨     │
│ [PLL] [OLL] [Last layer] [F2L] [Cross]  │                            │
│ [Aa] [Ab] [E ] [F ] [Ga] [Gb] ...       │   3D cube, live            │
│ [H ] [Ja] [Jb] [Na] [Nb] [Ra] ...       │   Take it out like this:   │
│ Only the last places are left.          │   yellow on top, ...       │
│ 4 of 21 picked.                         │ [     NEXT     ] [Which?]  │
├─────────────────────────────────────────┴────────────────────────────┤
│ Solve up to here                                                     │
│ [Cross] [One pair] ... [F2L] [OLL]          3D cube, live            │
│ The last layer is yours.  [ Solve up to F2L ]                        │
└──────────────────────────────────────────────────────────────────────┘
```

- Each case is a button with a small drawing: from above for PLL and OLL, and from a corner for F2L, since its pair may be further down. No case chosen means all of them.
- The choice stays, on every device, until somebody changes it.
- The cube is the machine's own while it turns. Then it tips over to how it should be held, and stays in view until the next run has read a cube.
- The page doesn't say which case it is. **Which case?** shows it. The history names it.
- Once the cube is solved and timed, its time takes the place of how to hold it, with the average of the last five with this case, or the best while there are fewer. The case is no secret any more. This goes for a cube that was solved up to a stage as well. With a smart cube, its clock runs there meanwhile, and the time comes with how long the first turn took (section 14.7).

### 6.5 Cameras

For seeing what the machine sees.

- Both cameras large, live, with a *Lights on for 30 s* button.
- Overlays that can be switched on and off: the nine regions per face, the detected color, the confidence, and the hidden stickers.
- Choice of picture: live, last short exposure, last long exposure, or both combined.
- An unfolded cube beside them with the detected stickers. Clicking a sticker highlights its region in the picture, and lists its measured color, the distance to each reference color, and how sure the reading is.
- *Read now* does a reading without moving anything.
- Click a sticker to correct it. A corrected reading can be used for the next run.
- **A bench,** at `/bench`, for whoever sets up the cameras or collects pictures for the vision. It works before anything is calibrated. It shows both live pictures with exposure, gain, focus and sharpness, lines where the faces should be, and what the vision makes of them. One tap saves a set: both exposures of both cameras, without and with the lights, as PNG files, with everything about how they were taken. The sets are in the folder `test-pictures` with the other data, and can be downloaded.

### 6.6 Cube

For choosing a goal state.

- A text box for a scramble, checked while typing, with the exact spot of any mistake marked.
- Two choices: **Make this scramble** (the result is a solved cube with it applied, whatever the cube looks like now) and **Just do these turns**.
- An unfolded cube to paint, with a palette. It says at once if a state is impossible, and why: wrong color count, twisted corner, flipped edge, or two swapped pieces.
- A box to paste or copy the state as 54 letters.
- Patterns, each with a picture.
- Everything here is for a cube held with white on top and green in front, whichever way it lies in the machine.
- A 3D preview of the result, the planned turns, and the estimated time. Then *Go*.

### 6.7 Tune

All settings, grouped as in section 7. Each has its unit, its allowed range, its default, and one line on what it does.

- Named speed profiles: choose, copy, edit, rename, delete. The built-in ones can only be copied.
- A small graph shows speed over time for a quarter and a half turn, with the resulting time, and it updates as values change.
- *Try it* runs a short test: one face back and forth, or all six in turn, and then a camera check that every tip is square.
- Unsaved changes are marked. Saved versions are kept, so an earlier one can be restored.
- Settings that could damage the machine ask for confirmation, with the reason.

### 6.8 Calibrate

A checklist of guided steps. Each shows whether it's done, when, and its result.

| Step | What it does |
|---|---|
| 1. Cutoffs | Walks through lid, lever and heat plug, and sees to it that each one alone cuts the motor voltage |
| 2. Directions | Turns each motor slowly, asks which way it went, and stores a flip if needed |
| 3. Square | With a cube inside, brings each motor to square from both sides. Then turns each face slowly by a quarter and back, and measures the overshoot from when the face starts to move, and the return that leaves the tip square in the end. If the cameras can't measure that, offers the usual values |
| 4. Cameras | Sets focus, and lets the user drag the corners of each face over the picture |
| 5. Colors | With a solved cube loaded any way round, finds the white balance from its white stickers, and stores the six reference colors and each region's brightness |
| 6. Speed | Raises speed in small steps, checking square after each, and stops at the first miss. Suggests a profile with a margin |

- Until steps 1 to 3 are done, the machine turns nothing except in these steps. That also holds after the calibration was lost.
- Steps 3 and 6, the slack and the speed profile belong to one set of tips. Each set keeps its own, so a swap switches to what was saved for them.
- Step 3 can be done before steps 4 and 5, but then it can't measure the slack. The machine does that by itself once the usual values don't fit.
- Which tips are fitted shows in the pictures, even before step 4. So no step asks for it.
- Once steps 4 and 5 are done, a second set of tips needs no guided step. The machine finds its square in the first run, and its slack after that.

### 6.9 History

- A list of runs: time, action, result, number of turns, and total time. Filter by result.
- One run shows its pictures, detected stickers, turn list, time per stage, time per turn, settings used, and events. *Replay* plays it on the 3D cube.
- Statistics: best, average, average of the last 5 and 12, success rate, and a chart over time.
- *Endurance* repeats scramble and solve for a number of rounds or minutes. It rests between rounds so the motors stay cool, and stops at the first failure, and reminds the user to do the heat check afterwards.

### 6.10 System

- Wi-Fi (section 6.13).
- Versions, uptime, Pi temperature, power warnings, free space, link quality to the Pico and cameras, and whether the jacks for speed mats and Bluetooth are ready.
- Live log with a level filter, and a download of everything needed for a bug report.
- The machine gives the Pico its program by itself (section 11). If that doesn't work, the page says what to check, and *Flash the Pico* tries again.
- Back up and restore settings, calibration and solves of one's own.
- The smart cubes that the machine knows, with *It's solved now* and *Forget*, and others nearby to choose from.
- *Restart program*, *Restart Pi* and *Shut down Pi*. The machine may be switched off at any moment without shutting down. If the memory card isn't protected, for example during maintenance, the page says so.

### 6.11 Access

There is no login. The page is plain HTTP for a trusted home network.

The server refuses requests that a browser sends on behalf of another website, by checking their origin. Otherwise any page the user visits could start the machine. Nobody using the machine's own page ever notices this.

### 6.12 Famous solves

The library of section 8.6, and the solves that people added here.

```
┌──────────────────────────────────────────────────────────────────────┐
│ Famous solves                        [ Surprise me ] [ Add your own ]│
│ ● 2 new since last week                                              │
│ [ Records | Players | Competitions | Years | Yours ]                 │
│ Groups      │ 9.41  Somebody  ▶ 2017 │ Somebody            0.00      │
│ with their  │ 9.86  Somebody  ▶ 2012 │ Where, when        3D cube    │
│ number of   │       One-handed       │ 9.41               ────●────  │
│ solves      │ ...                    │ 43 turns, by whom  [Play here]│
└──────────────────────────────────────────────────────────────────────┘
```

- **Five ways to look.** Records and Yours are one list each, the others have groups. Another way keeps the chosen solve. The page opens where it was left, at first on the newest record. On a phone, the list and the solve take turns, and going back finds the same place in the list.
- **One solve** shows all that's known of it, and who worked out the turns. *Play here* plays it on the 3D cube in the time it really took, with a clock, or slowly. The turns are spread evenly over that time. Pauses aren't known, and none are made up. A smart cube knows them, so there they are right. The cube turns along with middle and wide turns, as in the person's hands.
- **On the real cube:** *Watch it*, *Slow motion*, *Beat it* and *The machine's way* start at once and go to the Machine page (sections 4.10 and 4.11). If the tips or the speed don't allow the person's time, the page says so before the tap: "Takes about 40 s with Standard tips". The first two need the turns, and all of them the scramble.
- **In a list,** a small play sign marks the solves that have turns. Averages and one-handed solves are marked in words.
- **Without turns** a solve says *Turns not here yet*, and shows the scramble if there is one.
- **Yours** has the best solve with a smart cube first, then those that were typed in. The form checks while somebody types, and says in a sentence what's missing or wrong. **Delete** asks nothing, and *Undo* stays for ten seconds.
- *Surprise me* picks one with turns and plays it.
- The notice of the World Cube Association stands at the bottom.

### 6.13 Wi-Fi

The first part of the System page. It shows the network in use, its strength and the machine's addresses.

- **Networks nearby,** the strongest first and each name once, with a lock where one needs a password. Tap one, type the password in plain sight, *Connect*. A known one and an open one need no password. One that doesn't tell its name can be typed in. One that wants more than a password, such as a user name, can't be chosen.
- **Known networks,** each with *Forget*. The one in use can't be forgotten, unless a cable connects the machine, since that would cut off whoever asks.
- **Before connecting** the page says that it may lose the machine, and at which address it is found afterwards. When it does lose it, it says so again, with the name of the network.
- **After a failure** it says why, and opens the same row again with what was typed.
- **Its own network:** the name, the password and a QR code for joining it, always, so that somebody without a touchscreen can note them at home. *Use its own network here* opens it on purpose, for places whose Wi-Fi wants a login page or keeps devices from seeing each other. It then stays until somebody chooses another network that works, also after switching off and on, and beside a network cable.

A phone that has joined the machine's own network gets a page with nothing but this, at `#/wifi`. The rest of the page works there as well.

## 7. Settings

Every setting is defined once, in Rust, with its type, unit, range, default and help text. The web page builds its forms from that definition.

| Setting | Default | Range | Meaning |
|---|---|---|---|
| `load_orientation` | White up, green front | 24 | How a cube is put in whose caps all look the same. Not used for any other cube |
| `motion.profile` | First run | – | Speed profile in use. Each set of tips remembers its own |
| `motion.pair_opposite` | Off | – | Turn opposite faces together |
| `motion.microsteps` | 8 | 1–32 | Microsteps per full step |
| `profile.speed` | 180 °/s | 45–9000 | Top speed |
| `profile.accel` | 1000 °/s² | 200–300 000 | Acceleration |
| `profile.settle_ms` | 350 | 0–1000 | Wait after a turn |
| `profile.overshoot_deg` | 0 | 0–20 | How far to turn past square. With 0 here and in the return, the measured values are used |
| `profile.return_deg` | 0 | 0–20 | How far to come back after that |
| `solver.budget_ms` | 80 | 10–5000 | Search time |
| `vision.short_us`, `vision.long_us` | 4000, 32 000 | 50–200 000 | Exposure times |
| `vision.gain` | 1.0 | 1–16 | Sensor gain |
| `vision.min_confidence` | 0.6 | 0–1 | Below this, ask instead of guessing |
| `run.retries` | 2 | 0–5 | Slower repeats after a wrong result, each at half the speed of the one before |
| `run.keep` | 200 | 10–5000 | Runs whose pictures are kept |
| `endurance.rest_s` | 10 | 5–600 | Rest after each scramble and solve |
| `button.hold_ms` | 1000 | 500–2000 | Press this long to scramble |
| `button.stuck_ms` | 5000 | 3000–10 000 | Ignore a press longer than this |

Built-in profiles. The numbers are starting points from the design's estimate, to be replaced by calibration.

| Profile | Speed | Acceleration | Settle | Quarter turn |
|---|---|---|---|---|
| First run | 180 °/s | 1000 °/s² | 350 ms | 0.68 s |
| Standard tips | 200 °/s | 800 °/s² | 80 ms | 0.70 s |
| Careful | 720 °/s | 8000 °/s² | 60 ms | 0.22 s |
| Fast | 2400 °/s | 60 000 °/s² | 15 ms | 0.08 s |
| Full | 4500 °/s | 220 000 °/s² | 8 ms | 0.04 s |

The times are for the quarter turn alone, without overshoot, return and settling. With them, *Standard tips* does a little less than one quarter turn per second. In stored settings, *Corner tips* means the same profile.

With corner tips the firmware limits speed to 360 °/s, and always turns one face at a time. Only profiles within the limits of the fitted tips can be chosen.

Motor current is set by hand on the drivers. The page shows the target of 0.75 V as a reminder, and has no control for it.

## 8. Interfaces

### 8.1 Hardware traits

The Wi-Fi has a trait of its own, `Radio` in `crates/wifi`, since no run depends on it. Everything above these traits is the same code in the mock and on the real machine. Signatures are a guide, and the crate is the authority.

```rust
pub trait MotionLink: Send + Sync {
    async fn send(&self, cmd: ToPico) -> Result<(), LinkError>;
    fn events(&self) -> broadcast::Receiver<FromPico>;
}

pub trait CameraSource: Send + Sync {
    /// Short and long exposures from both cameras, lights already on. No row of them saw light from before the
    /// call or from after its end.
    async fn read(&self) -> Result<ReadingFrames, CameraError>;
    fn preview(&self, camera: CameraId) -> watch::Receiver<Option<Arc<[u8]>>>;
    async fn configure(&self, config: CameraConfig) -> Result<(), CameraError>;
    fn is_up(&self, camera: CameraId) -> watch::Receiver<bool>;
    /// The pictures have shown that the cables are swapped.
    fn swap(&self);
    /// How the latest pictures were taken, for people.
    fn shutters(&self) -> Shutters;
}

pub trait ScreenPort: Send + Sync {
    /// Waits until there is a wire to the touchscreen. It lasts until reading or writing fails.
    async fn open(&self) -> Box<dyn Wire>; // AsyncRead + AsyncWrite
}

pub trait MatPort: Send + Sync {
    /// The same for a speed mat, whose wire is only read. There is a wire whether or not a mat is at its end.
    async fn open(&self) -> Box<dyn AsyncRead>;
}
```

### 8.2 Pi to Pico

Serial on the Pi's pins 8 and 10, at 921 600 baud. Messages are `postcard`-encoded, with a sequence number and a CRC, in COBS frames. Commands are acknowledged, and repeated if not, three times at most. With another protocol version nothing runs until the Pico has the right program, which the Pi sees to by itself (section 11). The port may be missing or go away at any time. The Pi looks for it twice a second, and the link counts as down after 500 ms without a frame.

| To the Pico | Purpose |
|---|---|
| `Hello`, `Heartbeat` | Versions, and proof that the Pi is alive |
| `Configure` | Tips, microsteps, directions |
| `LoadRun` | Run number, speed profile, up to 64 steps, and when each begins |
| `Go` | Somebody chose something on the touchscreen or the web page. Counts like a press of Start |
| `StartRun` | Start the loaded run, and say how late it is. Refused unless somebody has asked since the last stop |
| `EndRun` | Leave out the steps of a run that haven't begun. Not a stop |
| `Follow` | Begin an open run (section 5.9) |
| `Steps` | What an open run does from this step on. Replaces what hasn't begun |
| `Stop` | Stop now |
| `Jog` | Move one motor by microsteps, slowly. For calibration |
| `SetSquare` | Store the present phase as square |
| `Lights` | On for a limited time |
| `Activity` | Reading, idle, asking to go on, goal reached, or failed. For the ring |
| `Nudge` | Move one motor a little way off square and hold it there, for the self-test (section 5.7) |
| `EndNudges` | The self-test is over. Bring back the last motor |

| From the Pico | Purpose |
|---|---|
| `HelloAck` | Versions, reset reason, and whether square is known |
| `Status` | Inputs, voltage, state, and whether the motors may be nudged. 20 times a second, and at once on a change |
| `StartButton` | Tap, hold reached, hold released, or stuck |
| `StepDone` | Run number, step, and time on the Pico's clock |
| `StepBegun` | Only in an open run: which step begins now, and what it is |
| `RunEnded` | Finished, or stopped with a reason |
| `Nudged` | This motor stands off square now |
| `Refused` | Which command, and which rule |
| `Log` | Text for the log |

**Pins on the Pico.** The build guide is the authority.

| Pin | Direction | Use |
|---|---|---|
| GP0, GP1 | UART TX, RX | To the Pi's pins 10 and 8 |
| GP2–GP7 | out | STEP for right, back, left, front, up, down |
| GP8–GP13 | out | DIR, in the same order |
| GP14, GP15, GP16 | out | Microstep mode M0, M1, M2, shared by all six |
| GP17 | out | ENABLE for all six. High is off |
| GP18 | in, pull-up | Start. Low is pressed |
| GP19 | out | Lights |
| GP20 | in | FAULT. Low when a driver has tripped, and also whenever the loop is open |
| GP21, GP27, GP28 | out | Ring blue, red, green. No PWM on GP21, which shares its channel with a STEP pin |
| GP22 | in | Loop. High when lid, lever and heat are all closed |
| GP26 | analog in | Motor voltage divided by 13 |

**Overshoot and return.** A face lags behind its motor by half of the slack between them. So a run has an overshoot, by which each turn goes too far, and a return, by which it comes back. The motor then goes on to its own square, so its electrical phase stays right. `Drive` in `crates/motion` lists where motor, tip and face end. Both are at most 20°, which covers all the slack that the parts allow.

| Tips | Overshoot | Return | Why |
|---|---|---|---|
| Claw | 3.5° | 3.5° | Half of the slack. Without it every face ends short |
| Corner | 8° | 13° | Leaves the tip square if a ring carries it, and within 2° if not, with the slack as drawn. The Square step finds the right value |

STEP pulses are 2 µs high and at least 2 µs low. The DRV8825 needs 1.9 µs of each. The Pico's PIO times them to 20 ns. The fastest that the limits allow is 160 000 a second on each of two motors, and the profile *Full* at 1/32 step takes 80 000. The Pico can't reset the drivers or put them to sleep: those pins follow the loop.

### 8.3 Browser to Pi

JSON. The TypeScript types are generated from the Rust ones, and a test fails if they are out of date.

| Request | Purpose |
|---|---|
| `GET /api/state` | Everything the page needs to draw itself |
| `POST /api/actions` | Start a run: `solve`, `scramble`, `set_scramble`, `set_state`, `pattern`, `turns`, `endurance`, `practice`, `solve_up_to`, `solve_in`, `repeat` |
| `POST /api/actions/preview` | The same, returning the plan without moving |
| `GET /api/practice`, `PUT /api/practice/choice` | The cases, and what was chosen last |
| `POST /api/stop` | Stop |
| `POST /api/read` | Read the cube without moving |
| `PUT /api/reading/stickers` | Correct a reading |
| `GET /api/cameras/{top,lower}/stream` | Live picture, as MJPEG, at most about 20 a second |
| `GET /api/cameras/{top,lower}/last/{short,long,merged}` | Pictures from the last reading |
| `POST /api/lights` | Lights on for a limited time |
| `GET`, `PUT /api/settings`, `GET /api/settings/schema` | Settings and their definitions |
| `GET /api/settings/versions`, `POST .../restore` | Earlier settings |
| `GET`, `POST /api/calibration/{step}/...` | Guided steps |
| `GET /api/runs`, `/api/runs/{id}` | History |
| `GET /api/times`, `/api/times/practice`, `/api/times/{id}` | The chosen session with its averages, the times of one case, and all of one time |
| `POST /api/times` | Keep a typed time |
| `DELETE /api/times/{id}`, `POST .../restore` | Delete a time, or take it back |
| `POST /api/times/{id}/watch` | Repeat a solve with a smart cube on the machine, at a `pace` (section 4.10) |
| `POST /api/sessions`, `POST /api/sessions/{id}/choose`, `PUT /api/sessions/{id}` | Make, choose and rename sessions |
| `DELETE /api/sessions/{id}`, `POST .../restore` | Delete a session with its times, or take it back |
| `POST`, `DELETE /api/duel` | Begin a round of a duel, or leave it (section 4.13) |
| `POST /api/duel/{swapped,clock}` | The other cube is in, and a clock that the web page runs for one side |
| `POST /api/puppet` | Follow the smart cube in somebody's hand (section 4.12) |
| `POST /api/race`, `/api/race/beat` | Race the machine at a level, or beat somebody's solve |
| `POST /api/race/{swapped,skip,clock}` | The other cube is in, leave out the machine's part, and the web page's own clock |
| `POST /api/smart-cubes/{id}/{take,forget,solved}` | Connect to a smart cube, let go of it, or say that it's solved |
| `GET`, `POST /api/famous/{id}/play` | How long the machine would take to show a solve, and show it: `watch`, `slow` or `own` |
| `POST /api/famous/{id}/beat` | Give somebody its scramble, with its time to beat |
| `GET /api/famous`, `/api/famous/{id}` | The library with what's new since last week, and all of one solve |
| `POST /api/famous/check`, `POST /api/famous` | Check typed turns, and add a solve of one's own |
| `DELETE /api/famous/{id}`, `POST .../restore` | Delete a solve of one's own, or take it back |
| `GET /api/wifi` | The Wi-Fi: the network in use, those nearby and those known. Asking for it keeps the list fresh. The only password in it is that of the machine's own network |
| `POST /api/wifi/join`, `/own`, `/forget` | Join a network, or use the machine's own. Both are answered before the machine leaves the present one. Forget one |
| `GET /api/system`, `POST /api/system/{restart,reboot,shutdown,flash}` | System |
| `GET /api/ws` | Live events |
| `/api/mock/...` | Mock only (section 9). Absent on the real machine |
| `GET /api/mock/screen` | The wire of the mock touchscreen, as a WebSocket (section 13.5) |

WebSocket events: `state` (full, on connecting), `status`, `run_started`, `stage`, `step_done`, `run_ended`, `reading`, `settings`, `calibration`, `mats`, `smart_cubes`, `smart_clocks`, `smart_turn`, `smart_held`, `log`, `times_changed`, `race`, `duel`, `famous_changed`, `practice_changed`.

Errors have a fixed code, a sentence for the user, and what to do about it. The page shows the sentence and never a bare code.

### 8.4 Times of solves by hand

The touchscreen, a mat and a smart cube all hand in a time through one function, `add_time` in `crates/server/src/store/times.rs`. They differ only in what they can fill in.

| Field | Contents |
|---|---|
| `at`, `ms` | When it ended, and how long it took |
| `session` | The one chosen at that moment |
| `source` | Touchscreen, mat, smart cube, web page, or typed |
| `scramble` | In ordinary notation, if it's certain |
| `case` | Such as "PLL T", if it was practice |
| `splits` | Up to eight parts with their names, and how much of each was looking. Empty if unknown |
| `unsure_ms` | By how much the time may be wrong, if a smart cube's turn got lost (section 14.7) |
| `look_ms` | From opening the machine to the first turn, from a smart cube |
| `turns` | From a smart cube: each turn with its time. Empty otherwise |
| `machine_ms` | What the machine took for the same scramble, after a race |
| `player` | Who it was, in a duel (section 4.13) |
| `penalty` | Nothing sets it yet |

- A source gives what it measured. The Pi adds session, scramble and case.
- The scramble comes from the last run, and a wrong one is worse than none. So a time gets it only if the solve began after the machine was opened, and if no other cube was seen inside since. It's good for one time. If that one is deleted before the next, the cube is taken as still scrambled.
- **Two sources for one solve make one time,** if they overlap by more than half of the shorter one. The mat's counts if there is one, as in competitions, then the touchscreen's. A smart cube adds its splits and turns. Two times from the same kind of source are always two solves.
- A source that repeats a time until it gets an answer gives it a number. The repeat makes no second time.
- A time is on disk before anything shows it.
- These times and the machine's runs stay apart.
- **While a clock runs:** whatever measures a time also calls `Races::clock` in `crates/server/src/race/mod.rs` the moment its clock starts and the moment it stops. That starts a race with two cubes. With the start it says how long ago that was, as far as it can tell: a mat shows it in its frame, which is itself 0.1 s old by then. A smart cube starts it with its first turn. If that one was lost on the way and came together with later ones, the cube's own clock tells how long ago it was. It returns at once and does nothing if no race waits. If several clocks measure the same solve, the first one to start counts. The time still goes through `add_time`.

### 8.5 Speed mats

**What the person does:** plugs the mat into the machine. Its clock appears on the page, runs along, and shows the time. Unplugging needs nothing either.

**The wire.** Most timers with a socket send their display as text, over and over, about nine times a second: 1200 baud, 8 data bits, no parity, one stop bit.

```
 I 0 1 2 3 4 J LF CR        0:12.34, in hundredths
 I 0 1 2 3 4 5 O LF CR      0:12.345, in thousandths
```

A letter, the digits, a checksum of 64 plus the sum of the digits, and a line end in either order. The letters are `I` for reset, `L`, `R` and `C` for the left, right and both hands, `A` for ready, a space for running, and `S` for stopped.

The signal rests low, so it's upside down for the Pi's serial port. One transistor per mat turns it round, and keeps the mat's voltage away from the Pi.

```
 mat's jack                          3.3 V
   tip ──[10 k]──┬── base              │
                 │     ┌── collector ──┼─[10 k]
              [10 k]   │               │
                 │   NPN (BC337)       └── to the Pi's receive pin
   sleeve ───────┴── emitter ── ground
   ring: not connected
```

| | First mat | Second mat |
|---|---|---|
| Pi | UART 2, GPIO 5, pin 29 | UART 3, GPIO 9, pin 21 |
| Overlay | `uart2-pi5` | `uart3-pi5` |
| Port | `/dev/ttyAMA2` | `/dev/ttyAMA3` |

- Two 3.5 mm panel jacks at the back of the case. Speed Stacks timers need a cable from 2.5 to 3.5 mm.
- With nothing plugged in, the line rests as a serial port expects, so nothing has to detect a plug. A mat is there when whole frames come, and gone after a second without one.
- The Pi only listens. A port that is missing is looked for again every 2 s, and nothing else depends on it.
- In the machine, the jacks are always listened to, also beside a mock and its mat. `MATS=off` in `/etc/sirtwist.conf` ends that.
- On any other computer they are off. There, `sirtwist serve --mat <port>` listens to another port, such as a USB adapter's.
- With more than one mat, the page numbers them by jack, and calls the one in the mock panel *mock*.

**What it means.** The letters alone don't tell. Some mats say `I` while a finished time stands on the display, and some say `S` while they count. So the digits decide, and a letter only makes it quicker.

| The mat sends | The page shows |
|---|---|
| Hands, ready, running, stopped | Red, then green, a running clock, the time |
| Running and stopped | A running clock, the time |
| Only a time | A clock while it rises, and the time once it stands still |

- The clock on the page runs by itself and is corrected with every frame. It appears within about 0.3 s after the hands leave the mat, since that's how long the mat takes to say so. The time that counts is always the mat's own, to its last digit.
- A time counts once it came twice from a mat that said that it stopped, or three times from any other. That takes up to 0.4 s, and keeps out a frame that was damaged without spoiling its checksum.
- Less than a second was a slip of the hand, and doesn't count.
- Once a newer time has come from elsewhere, or after a minute, the time on the mat shrinks to a small line.
- It counts once, and only after it was seen rising. So an old time still on the display adds nothing, and neither does leafing through old times.
- A frame that doesn't go with the ones before counts only if the next one goes with it.
- It goes into the chosen session through `add_time` (section 8.4), with the moment when the mat first showed it.

**To try a real mat:** `cargo run -p twist-mats --example listen -- <port>` prints what comes. With `--sound` it listens to a sound input, so a plain cable will do. `--help` shows what to wire.

### 8.6 Famous solves

`famous/solves.json` is the library. `famous/README.md` describes its fields, what may be in it, and its license, which isn't the program's.

- **An entry** has a player, a time, a competition, a date, and maybe a record, a line on why it's known, a scramble, turns, who worked out the turns, and a link. It's a single solve, or an average of five, which has no turns.
- **Rights.** Results and scrambles come from the World Cube Association's export, and its notice is shown with them. Turns are only in there with the written consent of whoever worked them out, and name them.
- **Checked where it's used.** `crates/famous` reads the file. Scramble and turns have to end in a solved cube, held any way round. Text has a longest length and no hidden characters, and links are `https`. An entry that doesn't fit is left out and logged, without its turns. `make check` runs a stricter check over the file.
- **Built in,** so the library is full without a network. Of the built-in and the fetched list, the one with the later `updated` counts.
- **Updates.** With a network, the machine fetches the file from the repository's `main` about once a day, at a time that differs from machine to machine. The address is fixed, only `https` counts, and nothing over 512 kB is read. The request says the program's name and version, and which list is known. Whatever fails, is older, needs a newer program or makes no sense leaves the list as it is. The last good list is in the database, so a power cut leaves the old or the new. `FAMOUS_UPDATES=off` in `/etc/sirtwist.conf` switches this off.
- **New** is, for a week, what wasn't there before, and what has got its turns. The list that a machine begins with isn't new.
- **One's own** are up to 500 solves in the database. They are part of the backup. Restoring one adds what's missing, and deletes nothing.

## 9. Mock mode

`sirtwist serve --mock` runs everything on a normal computer.

### 9.1 What is real and what is simulated

| Real | Simulated |
|---|---|
| Web page, API, storage | The Pico's pins, clock and flash |
| Runs, planning, solver | Motors, power, switches and buttons |
| Vision, on rendered pictures | Cameras and lights |
| Safety rules: the same `controller` crate | The cube and the user's hands |
| Pi–Pico messages, encoded and decoded | The serial cable |
| What the frames of a speed mat mean | The mat, and its cable |
| The packets of smart cubes, encrypted and decrypted | The cubes and the radio |
| What to do about the Wi-Fi | The networks around, which are made up |

The two halves can be mixed: `--motion mock --cameras real`, and the reverse. That allows bench tests with part of the hardware. With any mock half, `--screen` chooses between the real touchscreen and the one in the mock panel.

**Real mats and smart cubes beside the mock ones.** In the machine, both are on whatever the motors and cameras are. On any other computer they are off, so that a demo never uses its Bluetooth unasked. `--mats` and `--smart-cubes`, and `MATS` and `SMART_CUBES` in `/etc/sirtwist.conf`, take `auto`, `on` or `off`, and `auto` is the default. Smart cubes need a program built with `--features bluetooth`.

- The real jacks come first, and the mock mat after them.
- Each radio looks for its own cubes, by the rules of section 14.1. So a real cube never waits for a mock one, and if one radio is missing, the other goes on.
- What is missing stands in the log once and on the System page, and nowhere else.

### 9.2 Virtual machine

- It holds a cube with true sticker positions, and turns it at the speed that the profile implies. `--mock-speed` scales time.
- A cube comes scrambled. Its true state is hidden from the software, which has to read it from the pictures.
- The cube is either stickerless, of solid colored plastic with thin gaps between the pieces, or black with stickers. The mock starts with the stickerless one.
- Cameras render the cube in perspective from the two real viewpoints. The pictures include tips and motors that hide what they really hide, uneven light with the bottom at about an eighth of the front, sensor noise, slight blur, and glossy highlights. Both exposures behave as on the machine: too bright in one, too dark in the other.
- Motors have an electrical phase, so the square logic is exercised. Acceleration above a set limit makes a motor slip.
- Either kind of tips can be fitted, whatever the software believes. Both have slack, from side to side: 7° between tip and face for claws, and for corner tips 11° there plus 4° between the motor's hub and the tip. A rubber ring may carry the tip along with the hub. The mock can be set to any of this.
- The tips can be of another color: matte black, white, avocado green, violet or baby blue, translucent blue, or black with a slight shine. One motor can have a tip of the other kind.
- Things wear, on request: tips creep around their shafts or slip back with every turn, slack grows, motors miss steps above a top speed, and the light and the cube's shades change. `crates/sim/tests/healing.rs` counts how many runs in a row the software manages then.
- A corner tip more than 2.5° from square catches the layers beside it. A layer up to 5° from square is pulled into line when a face beside it turns, if its own motor leaves it room. Beyond either limit the motor slips instead, and the mock says so in its log.

### 9.3 Mock panel

A drawer on every page, only in mock mode, for the things a person would do by hand:

```
┌─ MOCK MACHINE ─────────────────────────────── [Own window] [Close] ──┐
│ Lid [open|closed]   Lever [out|in]   Heat [ok|tripped]  (START)      │
│ Power [on|off]    Ring ●                                             │
│ Cube  [Take out] [Put in solved] [Put in scrambled] [Turn by hand]   │
│ Load it  Up [any ▼]  Front [any ▼]                                   │
│ Tips [robot|standard]  Printed in [orange or yellow ▼]               │
│ Smart cube [GAN i3 ▼]  [Turn it] [Hold another way] [Put it in]      │
│         [Fall asleep] [Cut it off] [Lose packets] [Confuse it]       │
│         [Battery]                                                    │
│ [Take it somewhere else]                                             │
│ Faults  [Stall Right] [Trip driver] [Blow MOTORS fuse]               │
│         [Stick motor switch] [Unplug top camera] [Cover top camera]  │
│         [Dim lights] [Cut lights] [Misread sticker] [Freeze Pi link] │
│         [Odd left tip] [Unplug Bluetooth] [Cut power now]            │
│ Scenario [First power-up ▼] [Play]                                   │
│ Speed mat   [Plug in mat] [Tells start and stop ▼] [Thousandths]     │
│             [Noisy cable] [Reset]   (two pads and a display)         │
│ Network [New famous solve]                                           │
│ Touchscreen [Plug in] [Own window]                                   │
│             [Switch off and on] [Restart Pi] [Shut down Pi]          │
│             [The next start works ▼]   (its picture)                 │
└──────────────────────────────────────────────────────────────────────┘
```

- START works like the real one: click to tap, press and hold to scramble, and press during a run to stop.
- *New famous solve* acts as if the library had been updated. A mock asks nobody on the network, unless the program is started with `--famous-updates on`. A few solves with made-up names stand in its library, so that there are some with turns.
- **The power switch and the Pi** act like the real ones. When the power goes, the machine's part of the program ends in the middle of whatever it does, and nothing of that is stored. With the power back it begins anew from what is stored, once the mock's Raspberry Pi has started, in about 7 s. *Restart Pi* and *Shut down Pi* let it end tidily first. The server and the page with this panel go on, and say "The machine is switched off." or "The machine is starting." A race whose machine part is over goes on afterwards. Any other race, and a duel, are gone. *Blow MOTORS fuse* only takes the motors' power.
- **Its upper edge can be dragged,** or moved with the arrow keys. The browser remembers the height, and a double-click brings back the usual one.
- **Own window** takes the whole panel out of the page, or only the touchscreen, which is then as large as the real one and grows with its window. Closing the window or *Bring it back* puts the part into the page again. All pages of one browser know about these windows, so that no two of them fight over the touchscreen's wire.
- A **MOCK** badge is always visible in the top bar.
- The speed mat sends the bytes of a real one, as slowly. Hold it with the mouse, a finger or the space bar until it's green, and let go to start. It can be any of the three kinds in section 8.5, count hundredths, have a noisy cable, and be pulled out at any time.
- A cube goes in any way round. What isn't chosen is picked at random.
- *Take it somewhere else* puts the machine where it knows no Wi-Fi. It then opens its own network, within 15 s instead of a minute, and the same button takes it home. The password of every made-up network is "speedcube". One of them gives no address, and one vanishes when it is wanted.
- The tips can be swapped, and their color changed, only while the lid and lever are open and there is no cube inside. The software finds out from the pictures.
- *Demo* loads a scrambled cube any way round, closes the lever and lid and presses Start, so a visitor sees a solve with one click.
- Scenarios are scripts of these same actions. The automated tests use them too.

### 9.4 Mock mode is done when

1. After starting one command, a new visitor can watch a solve within 10 s, by pressing *Demo*.
2. Every action in section 4 reaches its goal from 1000 random states, with the cube read from pictures alone.
3. Every fault in the panel gives a clear message, the right ring color and a way back to ready.
4. Every rule in section 5.1 has a test that fails when the rule is removed.
5. The page works at 390 px and at 1440 px wide.

## 10. Vision

Letters mean two things here. A **color** is named by its usual face, so white is U and green is F. A **place** is named by the machine's face. Colors come out of the pictures, but the cube that goes to the solver is made of places: each sticker is named by the machine's face whose center has its color.

**How the cube lies.** The four side caps show it while the lever is open. Every loading photo counts, since hands get in the way, but photos are only combined while the stickers around the caps show that the cube hasn't moved. All caps that can be seen must agree. If all four look the same, the setting `load_orientation` decides.

1. **Regions.** Four corners per face, from calibration, give the position of each camera. From that and the design's sizes follows the part of each sticker that no tip, motor or rim covers, with a margin for tips a few degrees off square and corners a few pixels off. Only that part is sampled, and shown on the page.
2. **Combine exposures.** Work in linear light. Ignore clipped pixels, and take each region from the exposure that suits it. Glare adds white light, so go by the darker part of a region, and allow for glare where the brightness varies.
3. **Correct.** Divide by the region's brightness from calibration, which removes the uneven light.
4. **Compare.** Measure the distance to the six reference colors, mostly by hue and saturation. Red against orange is the hard pair, so test it on its own. Other cubes have other shades. If the learned colors give no clear result, work out this cube's own from its stickers, since each color is on nine of them. That counts only if every sticker then lies within 0.05 of its color, and no color is more than 0.13 from the learned one. The loading photos do the same for the caps.
5. **Assign together.** Centers are known from the loading photos, which show which way round the cube is. Choose the best overall assignment in which every edge and corner is a real piece used once, instead of taking the nearest color sticker by sticker.
6. **Fill in** the six hidden stickers from their corners.
7. **Check** that the state is possible, and give each sticker a confidence from the gap between its best and second-best color.

If the state is impossible or a confidence is below `vision.min_confidence`, take new pictures once. If that fails too, don't move. Show the doubtful stickers and let the user correct them.

The tips cover the centers during a run, so a reading can't tell which way round the cube is. A wrong orientation could still look possible. Only the loading photos show it, so no run starts without them, unless the cube is the one that was inside before (section 4.6).

The tips' own color doesn't matter. White light on top of it counts as glare, and so does anything much brighter than the rest of a flat side. Tips are checked with the same pictures: the way brightness changes around each tip's edge gives how far it is from square. Tips have play, so the faces are measured on their own, from the dark borders or gaps between the pieces. A reading allows for faces up to 5° and tips up to 10° off square.

## 11. On the Raspberry Pi

- **Service.** `sirtwist.service` starts at boot, doesn't wait for the network, restarts after a crash, and uses systemd's watchdog. It runs as its own user, with access to the serial port, the cameras and the pins that the Pico is flashed over. Beyond that it may only restart and shut down the Pi, and ask NetworkManager for what the Wi-Fi needs.
- **Address.** `http://sirtwist.local`, on port 80.
- **Files.** Program in `/usr/bin`, data in `/var/lib/sirtwist`: the database, pictures and copies of the settings. The mock and the real machine keep separate databases and pictures there. The solver tables belong to the program, in `/usr/lib/sirtwist`.
- **Mock or real.** `/etc/sirtwist.conf` chooses it for the motors, for the cameras and for the touchscreen. Real speed mats and smart cubes work with either (section 9). Updates leave the file alone. It also switches off the updates of the library (section 8.6).
- **Boot settings.** Installing switches on the serial port on pins 8 and 10, keeps the login console off it, switches on the ones for the touchscreen on pins 32 and 33 and for two speed mats on pins 29 and 21, and lets the Pi find both cameras.
- **First start** creates the solver tables, about 100 MB, if they aren't there. The package ships them, so this takes no time on the machine.
- **Cameras.** Raspberry Pi's documentation runs two cameras from separate processes. So each has a worker, `sirtwist-camera`, that hands over frames through shared memory. Only the worker needs the camera library, so whatever goes wrong with a camera or the library ends there. A worker that crashes, or whose camera sends nothing for a second, is started again without stopping the rest.
  - **Always running,** with a short and a long exposure by turns and the same time from frame to frame. A reading waits for the next two that began after the question, which takes about 0.1 s.
  - **What a frame shows** is known only by what came with it: the exposure and gain that the sensor wrote into it, where the lens was, and when its first row was sent. Settings count some frames after they were asked for, so nothing is counted. Each row's light is from before it is sent, and the last row is sent 17 ms after the first.
  - **Nothing is left to the camera:** exposure, gain, white balance and focus are set by hand. The image processor's settings come from the library's own for this sensor, without whatever makes a picture depend on what is in it or on the one before: noise reduction over time, adaptive contrast, adaptive shading and sharpening. The brightness curve is that of sRGB.
- **Updates.** One command builds a package on the development computer, in a container with the Pi's libcamera, and installs it over SSH. The earlier package is kept, for going back. What is to be installed is noted first, so an update that a power cut interrupts is finished at the next start.
- **Bluetooth.** For smart cubes, the program is built with `--features bluetooth` and talks to BlueZ over the system's message bus. Its user belongs to the group `bluetooth`. The package sees to it that the radio is on before BlueZ starts. The program never switches it on itself, and works the same without one. What BlueZ remembers of a cube is gone after a restart, and nothing needs it.
- **Power cuts** are normal. The rocker switch in the back wall cuts everything at once, the touchscreen included, and nobody shuts the Pi down first.
  - The boot and root partitions are never written, except by an update or after `sirtwist-card open`. An overlay in memory lies over the root, so every service of Raspberry Pi OS works unchanged.
  - Everything that must last is on an ext4 data partition: the database, pictures, `/etc/sirtwist.conf`, the Wi-Fi networks and the packages. The database runs with full sync. Files are written to a temporary name, synced and renamed, and then the folder is synced.
  - The machine always starts. A damaged data partition is repaired, or else made anew. A damaged database is set aside for a new one. Settings and calibration then come back from their copy, one next to the database and two outside of any file system. So do the networks, from the latter. The page tells the user.
  - Without a network the Pi doesn't know the time. The program goes on from the latest time it has stored, so the history stays in order.
  - The installation makes the data partition, by shrinking the root before it's mounted. That happens in a snapshot, which is checked and then merged, so a power cut at any point leaves a card that starts. A card with an unexpected layout isn't touched.
  - The snapshot keeps its changes in blocks of the root itself that nothing uses. The installation reserves as many as the files beyond the new end need, however many those are. Before the merge it checks that none of the changes belongs into these blocks. The system's swap file goes for good, since a protected root swaps to compressed memory only.
- **Wi-Fi.** The program asks NetworkManager over D-Bus. On any computer but the machine's own Pi it uses made-up networks or none, and never touches the real ones.
  - **Joining.** A new network is only in memory while it's tried. If it doesn't work within 30 s, it is removed, and the machine goes back to the one before. Once it works, it's saved and written to the card before an older one of the same name is deleted. So a power cut leaves the old or the new. The latest choice comes first at the next start.
  - **Its own network.** Without any network for a minute, the machine opens its own, "Sir Twists-a-Lot". If it knows none at all, that takes 15 s. The password is random, made once, and kept with the networks. In this network every name on the internet leads to the machine, so a phone that joins shows the Wi-Fi page by itself.
  - **Chosen on purpose,** it comes before all others. That's noted in its connection, so NetworkManager opens it at the start by itself. Then the machine doesn't look for known ones, and a cable doesn't end it.
  - **Looking for known ones.** The radio can't listen while its own network is open. So every 4 minutes the machine closes it for a few seconds, unless somebody is using it. A phone that is in it, but hasn't asked for anything for 10 minutes, doesn't count, since phones join by themselves.
  - **With a network cable** that gives the machine an address, it never opens its own network, unless somebody chooses it. The Wi-Fi goes on beside it.
  - **Storage.** `/etc/NetworkManager/system-connections` leads to `network` on the data partition, for root only. The first time, the Wi-Fi from Raspberry Pi Imager is taken over. Afterwards only the data partition counts, so what was forgotten stays forgotten.
  - **Passwords** can be sent to the program but never come back out. They aren't in the log, the bug report, the backup or the history. There is one exception: the touchscreen and the System page show the one of the machine's own network. It's made to be shown, and there is no login on a trusted network anyway.
- **Pico.** The package carries its program and that program's version, which only changes when the program does. The Pi writes it over the debug wires with OpenOCD, by itself, so nobody needs to know that the Pico has a program. An update takes about as long as the machine's start, and a new Pico some ten seconds.
  - **When.** At once if the Pico speaks another protocol version, or nothing at all. If only the program is another one, the machine works with it. Then it's replaced while the machine starts after an update, or else as soon as the lid is open and the lights are off, since then nobody is there. Never during a run, a race, a duel or Puppet, and never if somebody has put a program of their own on it.
  - **Silence.** After 5 s without a word the Pi pulls the Pico's RUN low for 20 ms, over its pin 16 (GPIO 23), which is enough if the program hangs. Only if that doesn't help does it look at the program. The pin listens at all other times, also while the Pi starts or is off, and it's never driven high.
  - **Meanwhile** nothing can begin, and everybody who asks reads that the motor controller is getting its program. Orders to restart or shut down wait until it's done.
  - **A power cut** in the middle is no harm. The first 512 bytes, without which the chip starts nothing, are erased first and written last, after the rest was compared. So the Pico has a whole program or none, and the next start writes it.
  - **Trouble.** A write that fails is tried three times for one version, also through restarts. Then the page says that the Pico doesn't take its program. Nothing is written if the debug wires reach no Pico, so that costs no tries: the page says which plug to check, and the Pi looks again every 10 s. If the program is there but the Pico is never heard, the serial wires are to blame, and the page names them.
  - **Afterwards** the lid has to be opened once if the motors had power, since the drivers weren't reset. The record of the motors' square stays.

## 12. Building it

Agree on the shared crates first, then work in parallel. Each package owns its folders, and changes to someone else's go through the owner.

| Package | Owns | Done when |
|---|---|---|
| 0. Foundation | Workspace, shared types, traits, protocol messages, settings definitions, CI | Everything compiles with stubs, and the page shows live mock state |
| A. Cube and solver | `cube`, `solver` | Notation, validity and goal-state tests pass. 10 000 random pairs are solved within the time budget |
| B. Controller and motion | `controller`, `motion`, the mock Pico in `sim` | A test for each safety rule. The code builds for the Pico as well |
| C. Vision and mock cameras | `vision`, the mock cameras in `sim` | 1000 random cubes read without an error from rendered pictures, noise included |
| D. Machine and server | `machine`, `server` | Every action works through the API in mock mode, and history survives a restart |
| E. Web page | `web` | All pages, both widths, tested in a real browser against the mock |
| 1. Integration | – | Section 9.4 is met |

A, B, C, D and E run at the same time after package 0. These wait for the hardware:

| Package | Owns | Done when |
|---|---|---|
| F. Pico program | `firmware` | The cutoff tests in the build guide pass with no cube |
| I. Touchscreen on its board | `screen/board` | It starts by itself with the machine, survives being unplugged, and takes an update from the Pi |
| G. Real cameras | `crates/camera` | Both exposures from both cameras within the reading target |
| H. Deployment | `deploy` | A fresh card runs the machine after one command, and it survives ten power cuts |

Rules for all packages:

- Tests come with the code. CI runs formatting, lints, Rust tests, web tests, and a browser test against the mock.
- `controller`, `motion` and `protocol` also build for the Pico in CI, so that nothing drifts.
- Work on branches, merge by pull request.

## 13. Touchscreen

A Waveshare ESP32-P4-WIFI6-Touch-LCD-4.3 on the front, without a camera. It tilts up to 30° on a friction hinge. It is a small computer with its own program, because both of the Pi's display sockets are taken by cameras. The build guide is the authority on its wiring.

### 13.1 Rules

- **A choice starts at once,** as on the web page (section 5.3).
- **Nothing depends on it.** The Pi never waits for it. Without it, solving and scrambling from Start work as before. The web page shows a missing screen on the System page, and nowhere else.
- **It is unchecked input.** What it sends goes through the same checks as a request from the web page. A damaged or unknown message is dropped.
- **It has no Wi-Fi.** The radio stays off. Everything comes from the Pi over the wire.

### 13.2 What it shows

800 × 480, lying down, with the picture turned so that the 40-pin socket is at the top.

**Places.** A strip at the left edge leads to each place with one tap, from any page. Inside a place, its button leads back up. So no page is more than two taps from Home, and a test counts that. While the machine turns or a clock runs, the strip is hidden.

| Place | Page | Contents |
|---|---|---|
| Home | Home | What the machine is doing, in the ring's color, and what to do next. The time, large, and the cube. **Solve**, **Scramble** and **Solve part of it**. **Again**, once there is something to do again |
| | Solve part of it | Six places to stop: Cross, One pair, Two pairs, Three pairs, F2L and OLL. A tap solves up to there (section 4.8), and the page says how to hold the cube and what is left |
| | Settings | The speed profiles, how the machine is, and the web address as text and as a QR code. Calibration and pictures are there |
| | Wi-Fi | While the machine's own network is open: its name and password as text, and a QR code that lets a phone join. Below that, why the last try failed. Otherwise the name of the network and the machine's address |
| Practice | Practice | PLL, OLL, F2L, Cross and Last layer. A tap on one brings a cube to practice it, and **Next** another one. **Which case?** tells its name |
| | Pick cases | Each PLL. For OLL and F2L there are groups, and the single cases are on the web page |
| Timer | Timer | For solving by hand (section 13.7) |
| | Your times | The sessions, with **New session** at the end. The best time and the averages of the chosen one, and all of its times, each with **Delete**, and with a play sign if the machine can repeat it. Practice shows its case |
| Play | Play | What there is besides solving: Famous solves, Race the machine, Duel, Watch yourself, Patterns and Puppet |
| | Famous solves | The library of section 8.6, by Records, Players, Competitions, Years and Yours. **Watch it**, **Beat it** and **Slow motion** for the chosen solve, and **Surprise me** |
| | After a solve was shown | **Beat it**, **Again**, **Machine's way** and **All solves** |
| | Beat it | The timer, with the person's time beside the one to beat |
| | Watch yourself | The last solve with a smart cube, or the one that was picked from the times: its time, its turns and where the time went. **Watch**, **Slow motion** and **Twice as fast** (section 4.10) |
| | Duel | Both players' times and wins side by side, and the next step (section 13.11) |
| | Puppet | The smart cube in the hand, and the one in the machine that copies it (section 4.12) |
| | Race the machine | The levels with their times, one cube or two, and both times side by side (section 13.7) |
| | Patterns | Each with its front, to pick |

These have no place, and cover everything:

| Page | Contents |
|---|---|
| Startup | The name plate, and six stickers that get their colors one by one (section 13.6). It leaves by itself |
| Running | What it's about, the stage, the time counting, the cube, the turns done, and **Stop**, labeled as a convenience |
| Idle | The cube as the machine last knew it, turning slowly, with the time of day and the best times of both. A fault that needs somebody shows as well. It comes up by itself |

- **Wi-Fi** is under Settings, behind the QR code. While the machine's own network is open, Settings shows its code in the place of the web address, which nobody could open then, and a message says once that it's there. It never comes up by itself, since the machine solves without any network. All of it comes from `Keeper::status` in `crates/wifi`: `now`, `failed`, `ip`, and `own` with the name, the password and `joining_code()` for the QR code. `own_open` says whether it's open, and stays true while the machine looks for known networks for a moment. `own_chosen` says whether somebody chose it, and `Keeper::use_own` does that. The page offers it with the same button as the System page.
- **A tap shows its page at once,** also if the Pi is slow. What isn't here yet stays blank until it comes.
- **Home speaks of health** only if something is wrong: one line, and *See why* in the place of the button for Settings. There, one line says what is worst. Below it are the Pi's temperature, motor voltage, motor controller, cameras, free space, tips, runs and turns, and version. What can be good or bad has a green or a red dot. The motors have no sensors, so there is no temperature for them.
- **One strip along the bottom** holds every short message: a refusal, or what has connected (section 13.12). It goes by itself after 4 to 8 s, or with a tap, and covers nothing. None comes up during a run or a running clock. At its right are small signs of the mats and the smart cube that are connected, with the cube's battery, in yellow from 15 % down.
- On Running the cube turns its sides. The Pi only sends how it stands, and `screen-core` finds the turn by comparing. If it's more than two turns at once, the cube jumps.
- Running comes up by itself, whatever page is open. Afterwards comes Home, or the page that the cube is for: the timer, Practice, Solve part of it, one of the two after a famous solve, one's own solve, the race or the duel. Home also comes up when a problem begins to block the machine or gives way to another, but the other pages can be opened again meanwhile.
- An open lid or lever leaves the pages up that a cube comes out for. A fault brings up Home instead of them, and only the timer stays even then.
- For 0.4 s after a page came up by itself, touches do nothing, since they may be meant for the page before.
- Buttons are just under 12 mm on each side, or more.
- With the lever open, its handle hangs over the top edge, right of the middle. On the pages that are used while the cube comes out, nothing to read stands in the top 60 pixels between 400 and 640 across.
- When a Pi whose program ran is silent for 3.5 s it says so, and that Start may still work. It shows no old state as if it were present.
- After 3 minutes without a touch or a run, Idle covers the page and the light goes down a little. After 20 minutes it dims further, and after 60 it goes dark and draws nothing. Only the startup page never goes dark, because the start may need somebody. Everything on Idle wanders by a few pixels, so that nothing burns in.
- A touch, a run, an opened lid or a new problem brings back the page that was there. The touch does nothing else.
- The screen has no clock. The Pi sends the time of day in its own time zone, and only once a network has set its clock. Until then there is none on Idle. Hours count up to twelve where people mostly do that, judged by the country of the time zone.

### 13.3 The wire

Serial on the Pi's pins 32 and 33, `/dev/ttyAMA4`, at 921 600 baud. The messages are in `crates/screen`, in the same frames as the Pico's, with a protocol version of their own.

- `Progress` says how the machine starts or ends, about once a second. While the Pi starts, nobody there listens to the screen. So its form never changes, it needs no greeting, and it counts with any version.
- Whoever starts sends `Hello`. The Pi answers with its own, the address, a `Table` for each list and a `View`.
- **Lists have any length.** A `Table` says how long a list is now, which entry is the present one, and its revision. The Pi sends it on a change, and every 5 s in case one got lost. The screen asks for the rows that it shows, and a few around them, with `Want`. It gets four of them in a message, `Rows`. It keeps the 32 rows of each list that it used last, so its memory doesn't grow with the list. Lost rows are asked for again after half a second. So it is with the patterns, the speeds, the sessions, the times, the cases, and the groups and solves of the library.
- **Nothing old is picked.** A touch names the revision that was drawn. An older one counts only as long as every row has stood for the same thing since, so that several cases can be tapped quickly. Until new rows are here the old ones may still show, but can't be tapped.
- A `View` holds everything that changes. The Pi sends one on every change, at most 10 times a second, and at least once a second. So a lost one does no harm, and none is repeated.
- `Yours` holds the person's newest time, the averages and the session, `Splits` where the newest of them went, `Practice` what there is to practice and the cube that was left to a person, `Again` what was used last, `Famous` the chosen solve of the library, `Shown` what the last run has shown, `Contest` the race that is on, `Puppet` the cube in somebody's hand, and `Health` the state of the machine. The Pi sends each on a change, and every 5 s in case one got lost. Changes of `Health` go out once a second at most.
- `Gadgets` says which mats and smart cubes there are, and why a cube has gone. The Pi sends it on a change and every 5 s. It says nothing about notices: the screen decides on those.
- `Choose`, `SetSpeed`, `SetSession`, `NewSession`, `Keep`, `SetPractice`, `PickCase`, `ClearCases`, `LookBy`, `PickGroup`, `PickSolve`, `PickAny` and `SetRace` get an `Answer`. Without one for 2 s the screen says that it didn't work, and doesn't try again by itself.
- `ByHand` brings a time from the timer. The screen repeats it every 2 s until there is an `Answer`, however long that takes, and says nothing about it. Its number tells the Pi a repeat from another time, and it says how long ago the solve ended.
- `SetSpeed` is refused while anything is going on.
- The Pi drops what comes faster than a person can tap or scroll, without an answer. It never drops `Stop`.
- With another protocol version, only `Hello`, `Progress` and the update messages count.

### 13.4 Its program

| Part | Language | Does |
|---|---|---|
| `crates/screen-core` | Rust, `no_std` | Frames, greeting, timeouts, which page is due, and what each touch sends. Offered to C as a small library |
| `screen/ui` | C, with LVGL 9 | Draws the pages, and the turning cube with a few filled shapes of its own. No logic beyond that |
| `screen/board` | C, with ESP-IDF | Panel, touch, serial port, backlight and updates |
| `screen/web` | C, with Emscripten | The same core and pages on a canvas |

- C for the drawing, since LVGL is what the board's maker supports, and Slint's free license doesn't cover devices.
- **Updates.** The first program goes in over the screen's USB socket. After that the package for the Pi carries the program, and the Pi sends it over the wire when the versions differ and the machine is idle. The screen checks the whole of it before it changes over, and goes back to the old one if the new one crashes, loses power or hasn't met the Pi within 90 s. Chips before and after revision 3 need different builds, so the package carries both and `Hello` says which. They lie in `/usr/lib/sirtwist` as `screen*.bin`. Version and chip are read from the file itself, where ESP-IDF puts them. An update waits while the machine is in use, and goes on where it was after a lost connection. The Pi tries a version five times at most, until it's started again.

### 13.5 In mock mode

The mock panel has a **Touchscreen** that runs the real core and pages as WebAssembly. It talks to the program over `/api/mock/screen`, a WebSocket that carries the bytes of the wire. It can be unplugged there. There is one screen at a time, and a second one takes over. So only the board's own part stays untested without the hardware.

The mock's Raspberry Pi starts whenever the power comes on, in about a third of the real time. Until its program would run, the touchscreen hears only what the real one would, and the machine's part of the program doesn't run either (section 9.3). The panel can make any step slow, fail or fall silent, and can restart the Pi or shut it down.

It is done when:

- every page can be reached and used by touch in a real browser,
- each choice runs on the mock at once, and
- unplugging the screen in the middle of a run changes nothing about the run.

### 13.6 Start and end of the machine

The screen has a picture long before the Pi does. So it shows the start as six stickers. The one under way moves, and shows its seconds once it takes longer than 4 s.

| Step | Done when | Told by |
|---|---|---|
| Power | The screen runs | The screen |
| Raspberry Pi | Its first word comes | The screen |
| Memory card | The Pi has checked it, and repaired it if needed | `sirtwist-startup` |
| Program | It has loaded everything | `sirtwist-startup`, then `sirtwist` |
| Motors, Cameras | They answer | `sirtwist` |

- **It holds nobody up.** Home comes the moment the last step is done. If the motor controller or a camera is still missing 3 s after the program's start, Home comes anyway and says so. A run never waits for the page, and there is nothing to dismiss.
- **Trouble that fixes itself gets no message.** A program that fails once is started again, and only the second time is it said. A first word that comes late makes the message about it go away.
- **Silence.** Without a word for 60 s after the power came on: "The Raspberry Pi isn't starting." Once the Pi has begun, after 15 s: the step at which it stopped.
- **Who speaks.** The scripts that start the Pi leave a note about the present step in `/run/sirtwist-startup`. `sirtwist-startup speak` runs beside them and repeats it. The port may appear later than the scripts, so it keeps looking for it. `sirtwist-startup release` ends it right before `sirtwist` starts. No part of the start waits for any of this, or fails without it.
- **Restart and shut down.** The screen says "Restarting" or "Shutting down" as soon as the web page's button has worked. "Shut down" comes from systemd's very last step. The machine can be switched off at any time all the same, so neither page asks anyone to wait.

### 13.7 Timer and race

It works like the timers of speedcubers:

1. Hold a finger on the large area. It turns red, and green after half a second.
2. Let go. The time starts.
3. Touch anywhere. The time stops, and that touch does nothing else.

- The screen measures by itself, so no wire delays it. It reads the finger about every 10 ms, and between two pictures.
- **Nothing interrupts it.** While a finger rests or the time runs, no other page, message or Idle comes up, and it works without the Pi. After an hour it ends by itself, with no result.
- An open lid leaves this page up, since that is how the cube gets out. So does a run that ends well, so that the machine can scramble between two solves.
- Less than a second was a slip of the finger, and doesn't count.
- On the large area are the session's name, its averages of 5 and 12 and the best.
- **Next scramble** has the machine scramble the cube inside, and makes room for the next time.
- **A time from elsewhere,** such as a mat, shows here as soon as it's in, and wakes the screen. It never disturbs a solve that the timer measures. If both measured the same solve, the page takes over the one that counts (section 8.4).
- **A smart cube** runs the clock by itself (section 14.7). With its first turn the large clock comes up, whatever page is open, and with its last one the time stands there. A touch puts the clock away, and the time is kept all the same. A cube that is put down half solved holds the screen for 15 minutes at most.
- **A time that is only nearly known** shows as `~18.4`, here and in the lists.
- **Bars** beside the time show where it went, grey for looking and orange for turning, if a smart cube has told.
- After practice the page names the case.
- **Delete** in *Your times* takes one tap and asks nothing. The time keeps its place there with **Undo**, until the page closes or a new time comes.
- The Pi keeps the times apart from the machine's runs (section 8.4).

**Race the machine** has a page of its own on Play. Section 4.11 says how a race goes.

- **Each level has its time in view,** and is chosen with a tap, like one cube or two. The Pi remembers both, also over a restart. They count from the next race on.
- **With one cube** the machine goes first. The page says what it aims at, and **Skip, my turn** ends its part.
- **With two cubes** the page asks for the other one. Letting go of the large area starts both. The machine turns beside the clock, and its running page doesn't come up.
- **While the clock runs,** the person's time is large, and the machine is a bar below it. It's the same with a mat, a smart cube or the web page as the clock. If the machine isn't in it, that stands there instead of the bar.
- **Afterwards** the page says by how much, what Even is from now on, and who won the last ten. The next race can begin at once, even while the machine still finishes its cube. Until it has, **STOP** is there.
- **A finger that rests too early** is told what is missing, such as "Tap Race first."
- A race that was started on the web page brings this page up when it's the person's turn.
- `Clock` tells the Pi the moment that the finger lifts, and the moment that it stops. The time itself comes with `ByHand` as always, so a lost `Clock` loses no time.

### 13.8 Practice, and again

- **Practice** shares its choice with the web page (section 6.4), so what is picked on one shows on the other at once. The color of the cross is chosen on the web page.
- **With the lid open** the cubes can't turn, but another kind and its cases can be picked. The next cube comes with **Next**.
- **The page** shows the cube as the person should hold it. Once it's solved and timed, their time stands there, with the name of the case. The next run takes both away.
- **Groups.** OLL has Dot, Line, L shape and Cross, by the edges that already lie right. F2L has the four that go in with three turns, and else goes by which of the two pieces are on top. A tap picks a whole group. One of which only a part is picked has an orange edge, and says how many.
- **Again** on Home does what was used last, with one tap, and then shows its page. That is a kind of practice, a part of a solve, a pattern, a scramble for the timer or a race, from any screen. Solving and scrambling don't count, as they have buttons there. The Pi remembers it, also over a restart.

### 13.9 Famous solves

- **The page opens where it was left,** at first at the newest record. Another way to look keeps the chosen solve and shows what stands around it. All of that is kept by the Pi, and the screen only asks for the rows that it shows.
- **Watch it** brings the cube to the scramble, counts 3, 2, 1, and repeats the solve in its own time (section 4.10). *Slow motion* takes four times as long, and shows each turn and its motors in large letters. A turn of the whole cube moves no motor, so it stands before the turn that follows.
- **The turns are the person's own** on that page, and the clock begins with the first of them.
- **Whoever worked out the turns** is named beside the solve, while it's played, and afterwards. If there isn't room for that and the record, the record is left out.
- **If the machine takes longer** than the person did, the page says so before the tap: "Takes 42 s here".
- **Without turns** a solve can only be beaten.
- **Surprise me** picks one with turns and plays it. While nothing can turn, or no solve has turns, it picks one to look at.
- **Beat it** gives the person the same scramble. The timer, a mat or a smart cube measures it, and *Same again* brings the scramble back.
- **Adding one** is done on a phone. *Add one* shows the way there as a QR code.
- **A play sign** marks the solves that have turns.
- The notice of the World Cube Association stands in full at the end of Records. The narrow lists end with *Where the results are from*, and a tap shows it beside them.

### 13.10 Puppet

- Both cubes are drawn with white on top and green in front, whatever way they really are, so that they can be compared.
- **Each turn of the hand** goes to the screen as soon as the Pi hears of it, without waiting for the next `View`.
- **While it's on,** its page stays instead of Running, with **Let go** as the way out. It comes up by itself if it was begun on the web page.
- "3 turns behind" is only said after a third of a second. A turn or two that is done at once is no news.
- **Let go** is a stop, but leads to no other page. A fault does, as everywhere.
- Without a smart cube the page says what it needs.

### 13.11 Duel

The rules are in section 4.13. The names come from the web page, or are Player 1 and Player 2.

- **Each half of the screen is a clock,** for whoever has no other. As on the timer, a finger rests until its half turns green, and letting go starts it. A touch anywhere in one's own half stops it.
- **Two fingers count at the same time,** so two people without any mat or smart cube can use it. On all other pages only the first finger counts.
- **A time goes to the Pi like those of the timer:** the screen sends it until there is an answer. `side` tells whose it is.
- **The scramble stays secret.** While the machine mixes the cubes, the duel's page stays instead of Running, with **STOP**, and also after that. If Idle comes up before both are done, it shows a solved cube.
- **It comes up by itself** when a cube has to be changed and when both can begin, wherever that was asked for.
- While any clock runs, the page has no buttons.

### 13.12 What connects

`gadgets.rs` in `screen-core` decides what is worth a notice.

- It wakes the idle screen. It never comes up during a run, instead of another message, or while a clock runs, on the screen or on a mat. Then it comes afterwards, or not at all if it's older than 10 s.
- What is there when the Pi speaks for the first time is no news.
- A tap on it opens the timer for a mat. Nothing has to be confirmed.
- **One word for a loose plug.** What comes back within a minute comes back without a notice.
- A cube that the machine had let go of comes back without a notice, however long that took. Falling asleep is never said.
- What is lost for 3 s in the middle of a timed solve is said once, and so is its return.
- A new cube's notice waits up to 1.5 s for its battery.

## 14. Smart cubes

A smart cube tells over Bluetooth how it's turned. The machine works with GAN's cubes of generation 2, such as the i3, and generation 4, such as the i Carry 4. A smart cube is a help and never a requirement, and nothing asks for one. What the cameras see counts more than what a cube says.

### 14.1 Connecting

- **By itself.** The machine looks for cubes all the time, for 2 s with a rest in between, and connects within a few seconds after a side is turned. There is no pairing. While a cube is being turned, the machine doesn't look for others, so the radio belongs to that cube.
- **A new cube** is taken if it's the only one near and none is connected. If there are more, the System page lists them, and somebody picks one. A cube too weak to be in the same room isn't taken.
- **Several at once** can be connected. The page shows the one that was turned last.
- **Forgotten cubes** are only taken again if somebody picks them. Otherwise *Forget* would last for seconds.
- **Left alone for 5 minutes,** a cube is let go, to spare its battery and so that a phone can have it. Nobody is told. A cube in the machine is kept while a run goes on, and through the rests of an endurance run.
- **It comes back with the next turn.** A cube that was let go stays awake for a while, so hearing it means nothing at first. If three searches in a row don't hear it, it was asleep, and only a turn can have woken it. If it's turned before it falls asleep, there is no such silence. So the machine looks at it for 2 s, after 30 s at first and then ever more rarely, up to 8 minutes. If the cube has changed or is being turned, it's back. If not, it's let go again without a word.
- **A cube that a phone uses** can't be heard, so it's simply not there.
- **After a loss** it comes back by itself. If a cube can't be connected, the next tries wait longer, up to 30 s.
- **A low battery** is said once, in a line that goes away after 10 s.
- **Without Bluetooth,** only the System page mentions it. The machine never notices.

| Cube | Reports | Peculiarities |
|---|---|---|
| Generation 2 | Turns with times, state, battery, and how it's held if it can | Each report repeats the last 7 turns with their times, so lost ones are mended exactly |
| Generation 4 | Turns with times, state, battery | Lost turns can be asked for again, without their times. The i Carry 4 always says 0 for the counter in its state, so counting begins with its first live turn |

### 14.2 No turn gets lost

`Session` in `crates/smartcube` turns packets into quarter turns without gaps:

- Each turn has a number. After a jump, generation 2 fills the gap from the repeats. Generation 4 is asked for the missing turns, and later ones wait for them.
- A turn that nothing follows can't leave a gap. So 1 s after the last turn, the cube is asked for its whole state once. Up to three missing turns are worked out from the difference.
- If that isn't enough, the whole state replaces the turns.
- Where one packet got lost, the next one may have as well. So the cube is asked once more after each turn that was mended that way.
- Times come from the cube's own clock, so the radio adds nothing to them.
- **A mended turn without a time** gets the likeliest one, and says how far off that may be. It can't be earlier than the turn before it, or than the last moment when the cube still said that nothing had changed. It can't be later than the turn after it. In between, it's placed as far from the turn next to it as people usually take, 0.2 s.
- **While somebody's time depends on it,** from the moment they can take the cube out until it's solved, the cube is asked for its state 0.15 s after each turn and every 0.4 s from then on. So a lost first turn is known to within 0.45 s even after a long look, and a lost last one is noticed within about half a second. If nobody turns it for three minutes, the asking ends.

### 14.3 What the cube believes

A smart cube only counts turns from a state that it took for solved, and can be wrong. The difference between what it believes and how it is stays the same however it's turned. The machine stores that difference for each cube and corrects every report with it.

It's found without a word in these ways:

- **By the cameras.** If the last turns of a cube are the ones that the machine has just done, it's the one inside. After a good run, what the cameras saw is how it is. At least three steps must agree.
- **By a solve.** After 12 turns or more, a cube that rests in a state which is solved by an earlier difference, or by its own idea, is solved.
- **By hand,** with *It's solved now*.

### 14.4 The events

`Cubes::events` in `crates/server` is one stream, and everything that uses a smart cube needs nothing else. Another brand of cube needs only its own decoder. Each event names its cube and the time on our clock.

| Event | Contents |
|---|---|
| `Connected` | The cube's name. Its state follows at once |
| `Turned` | One quarter turn by color, the cube's clock in ms, by how much that may be wrong, and the cube after it |
| `Is` | How the cube is now, if no turn explains it: at the beginning, after turns lost for good, and after a correction |
| `Solved` | Right after the turn or the correction that solved it |
| `Held` | How it's held, as a rotation |
| `Battery` | In percent |
| `InMachine` | True once the machine is seen to turn it, false as soon as the lid or the lever opens |
| `Gone` | It fell asleep, it was lost, or the machine let go of it |

All cubes are the usual way and corrected. Turns never wait behind `Held`, which is left out if somebody reads too slowly.

**What this has to carry:**

| Wish | How the events carry it |
|---|---|
| A clock that shows on its own, and four bars | Built. See section 14.7 |
| A stored time | Splits and turns are differences of the cube's clock, counted from the first turn |
| Watch yourself | Built. See section 4.10. Two quarter turns of one side in a row make a half turn, done with the second |
| Puppet | Built. See below and section 4.12 |

**Puppet has two cubes:** the one in the hand is known from its events, and the one in the machine from the cameras. The second needs no Bluetooth. If it has it, its events carry another name. Section 4.12 says how the machine follows.

- An M slice arrives as turns of two opposite sides. The colors of the centers name the motors, so the result is right. Turning the whole cube in the hand sends nothing and changes no colors, so the machine stays as it is.
- Runs that copy the hand never go to `Follower::machine_turned`, or the hand's cube would seem to be the one inside.
- A cube that is only out of reach may come back, and says how it is then. One that falls asleep ends Puppet.
- While Puppet runs, the radio looks for no other cube, not even in a pause.

### 14.5 In mock mode

The mock has an i3 and an i Carry 4, which speak the real packets, with their peculiarities. Either is turned in the mock panel, or by the machine when it's inside. It can fall asleep, lose its connection, lose every fifth packet, and be wrong about itself.

### 14.6 Trying a real cube

`cargo run -p twist-smartcube --example watch` finds a cube, connects, and prints its turns, state and battery until Ctrl-C. It says nothing about other devices, doesn't pair, and leaves nothing behind on the computer. For each turn it prints how much later than the quickest one it came. At the end it adds how long the quickest one was on its way, as about half of the time that a question with its answer took. The program writes the same into its log whenever a cube goes.

### 14.7 A clock that runs by itself

`solves.rs` in `crates/server` runs the clock of each smart cube that the machine has mixed. No hand has to touch anything else.

- **Ready** once the machine is open and the cube is still as the machine left it. **It starts** with the first turn and **stops** with the turn that solves the cube. It shows on the Machine page next to the cube, with *Watch yourself* once it has stopped, on the Times page, and for a case on the Practice page.
- **A slip** on taking it out, such as one turn there and back, starts nothing.
- **A practice case** ends when it's done, also if the rest isn't: the cross, the first two layers, or the last layer facing up. It also says how long after opening the machine the first turn came, which is how long it took to recognize.
- **A solve survives a lost connection** of up to 30 s, and turns that are lost for good. Then its turns aren't kept, and there are no bars.
- **How sure a time is** is kept with it, as `unsure_ms`. A time that may be off by a hundredth or more shows only what is known, as `~18.4`, and says why when it's opened. Nothing else is said about it.

**The four parts** are cross, F2L, OLL and PLL, found by `stages.rs` in `crates/practice`.

- The bottom is the side whose first two layers are done first. The cross is done when that side's four edges are, F2L with the fourth pair, OLL when the top has one color, and PLL when all is solved.
- Looking is the pause before the first turn of a part, and in F2L before each pair. The rest is turning.
- **Another way of solving has no parts,** instead of wrong ones. That is so if more than two pairs were done along with the cross, if the last layer was solved together with the first two, or if its pieces were turned where they are at the end.
- What was done from the beginning isn't listed, and a single part isn't either.

## 15. Later

- Hold Start for 5 s with the lid open to shut the Pi down.
- Step through a run one turn at a time, with a photo after each.
- Time-lapse or slow-motion video of a solve.
- A big-screen page with only the cube and a timer.
