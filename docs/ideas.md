# Ideas

What the machine could become: one box for everything to do with a 3x3. This is a list to pick from, not a promise. An idea that gets built moves to the [spec](spec.md) and leaves this list.

Everything here is our own work. Other timers show which features people like, but no code comes from them unless its license allows that, and then with its notice.

Sizes are for the whole idea: S is a small job, M a medium one, L a big one. ★ marks what comes first.

## Timer

| # | Idea | Size |
|---|---|---|
| 1 ★ | More averages (12, 50, 100) and a graph of the progress | S |
| 2 ★ | Sessions, such as "new cube" or "one-handed" | S |
| 3 | A 15-second inspection countdown, off by default | S |
| 4 | +2 and DNF on a finished time | S |
| 5 | Players, so that friends and family have times of their own | S |
| 6 | Scrambles on the screen for other puzzles, turned by hand | M |

## Practice, with any cube

| # | Idea | Size |
|---|---|---|
| 7 ★ | Pick a case, such as one PLL, and get the real cube back in it | M |
| 8 ★ | Solve up to here: stop at the cross, F2L or OLL, and the person goes on | M |
| 9 | Undo: back to the scramble after getting lost | S |
| 10 | A slow lesson that solves the beginner's way and explains each step | L |

## Smart cubes

All of these need one job first: the Pi talks to the cube by Bluetooth, with no phone or browser.

| # | Idea | Size |
|---|---|---|
| 11 ★ | The clock starts with the first turn and stops when the cube is solved | S |
| 12 ★ | A solve split into cross, F2L, OLL and PLL | M |
| 13 ★ | Watch yourself: the machine repeats a person's own solve, turn for turn | M |
| 14 | A coach that gives the slowest cases more often, when asked | M |
| 15 ★ | Puppet: turn one cube by hand, and the machine turns another along with it | M to L |
| 16 | Secret turns: the machine makes one to three, the person undoes them | S |
| 17 | Finish it for me: start by hand, get stuck, and the machine does the rest | S |
| 18 | Ready at once: the cube tells its state, so a solve needs no reading | M |
| 19 | A missed turn stops the run and is put right at once. A help, never a safety rule | M to L |

## Speed mats and timers

| # | Idea | Size |
|---|---|---|
| 20 ★ | Plug in a speed timer or mat, and its times arrive by themselves | M |
| 21 | Bluetooth timers | M |
| 22 ★ | Duel: the machine scrambles two cubes the same way, one after the other. Two people race on two mats, and the screen shows who won. A smart cube or the touchscreen can stand in for a mat | M |

## For fun

| # | Idea | Size |
|---|---|---|
| 23 | Robot duel: an old GAN robot, driven by the Pi over Bluetooth, gets the same scramble | M |
| 24 | Draw a picture for one side of the cube | M |
| 25 | Mystery pattern, with its name at the end | S |
| 26 | Cube of the day, without streaks or reminders | S |
| 27 | Turning to a beat | M |
| 32 | Famous solves: paste a scramble and the turns somebody made, such as a world record. The machine makes the scramble and repeats the solve in the time it really took. Then try to beat it on the same scramble. Collections of such solves exist, so ask before copying a whole one | M |

## For competitions

| # | Idea | Size |
|---|---|---|
| 29 | Scramble checker: somebody scrambles a cube by hand and puts it in, and the cameras say right or wrong within a second or so. If it's wrong, the screen shows where. Nothing grips the cube, so any brand works and nothing can break | M |
| 30 | A checker of its own: only cameras, lights and a screen, with no motors | L |
| 31 | Scramble a whole round: cube after cube from a list of official scrambles, each one checked | M |

- The scrambles come from a list or a code on the sheet, since typing them would bring back the mistakes. They're never shown where a competitor could see them.
- Whether official competitions may use such a machine is a question for the WCA's Regulations Committee, before anything gets built for them.

## Other programs

| # | Idea | Size |
|---|---|---|
| 28 | Export times to csTimer | S |

## Left out

- **A second timer inside the page,** such as csTimer in a frame. It would keep a history of its own.
- **Duels over the internet.** They need accounts and a server.
- **Turning by itself on the hour.** Noisy, and a cube has to stay inside.
