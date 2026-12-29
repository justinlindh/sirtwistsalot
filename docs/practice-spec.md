# Practice, smart cubes and speed mats

A proposal for the next part of Sir Twists-a-Lot: one box that scrambles, times, teaches and shows off. The [main spec](spec.md) says how the machine works today. The full list of ideas is in [ideas.md](ideas.md), and the numbers here are the ones used there.

## 1. What it should feel like

> Put the cube in. Tap **Next**. Two seconds later, take it out: it has the case you're practicing. Hands on the mat, solve, hands down. The time is in your list, split into its parts. Put the cube back in.

- **One tap between two solves.** Everything else happens by itself or can wait.
- **Use what's there.** No smart cube? Time with the mat. No mat? Use the touchscreen. Nothing is a requirement, and nothing asks to be connected.
- **The machine does what an app can't:** it hands over the real cube in the right state.
- **Nothing nags.** No streaks, no reminders, no goals that weren't asked for.
- **It works without a network,** like the rest of the machine.

## 2. What comes in which order

| Step | Contents | Ideas | Needs |
|---|---|---|---|
| 1 | Times: storage, sessions, averages, graph | 1, 2 | Nothing new |
| 2 | Practice: cases on the real cube, "solve up to here" | 7, 8 | Nothing new |
| 3 | Speed mats | 20 | A jack, a transistor and three resistors per mat |
| 4 | Smart cube: connection and a live cube on the screen | (groundwork) | A GAN cube |
| 5 | A clock that runs by itself, and a solve in four bars | 11, 12 | Steps 1 and 4 |
| 6 | Watch yourself, then Puppet | 13, 15 | Step 4, a new message to the Pico |
| 7 | Duel: two people, two cubes, the same scramble | 22 | Steps 1 and 3, a second mat or something that stands in for it |

Steps 1 to 4 don't depend on each other and can be built at the same time, once section 4 is agreed. Left for later, but allowed for: inspection, +2 and DNF, players, the coach and the rest of the list.

## 3. Decisions

| Topic | Choice | Why |
|---|---|---|
| Whose code | Our own. Code from others only under MIT, BSD or Apache, with its notice | A clean room towards csTimer (GPL) and other timers. Whoever builds this doesn't open their source |
| Who talks to cubes and mats | The Pi | One place for all times. It works with the page closed. A phone or browser isn't needed |
| The touchscreen's radio | Stays off | It would be a second way in, with its own program to update. The Pi's Bluetooth is enough until a test shows otherwise |
| Who measures a time | Whatever is nearest to the hand: the cube's own clock, the mat, or the touchscreen | Then no wire or radio adds to it |
| What's true about the cube | The cameras. A smart cube is a help | Its idea of "solved" can be off from the stickers |
| Safety | Unchanged. A smart cube is never a reason to move or not to stop | See section 5 of the main spec |

## 4. Shared by all: a time

Every source hands in the same thing, through one function on the Pi, `add_time`. The touchscreen, a mat and a smart cube differ only in what they can fill in.

| Field | Contents |
|---|---|
| `at`, `ms` | When it ended, and how long it took |
| `session` | The one chosen at that moment |
| `source` | Touchscreen, mat, smart cube, or typed |
| `scramble` | In ordinary notation, if there was one |
| `case` | Such as "PLL T", if it was practice |
| `splits` | Up to eight, with names. Empty if unknown |
| `turns` | From a smart cube: each turn with its time. Empty otherwise |
| `penalty` | None, +2 or DNF. Nothing sets it yet |
| `player` | Empty. Nothing sets it yet |

- The scramble comes from the last thing the machine did to the cube. If the cube was turned or swapped in between, a wrong scramble is worse than none, so it's only filled in if the cube went from the machine into the hands.
- **Two sources for one solve,** such as a mat and a smart cube, make one time. The mat's counts if there is one, since that's how competitions do it, and the cube adds the splits.
- A person's times and the machine's runs stay apart. The history of runs is as it was.
- Deleting shows **Undo** for ten seconds, and asks nothing.

## 5. Step 1: Times

**On the touchscreen,** the timer shows the last time large, and below it the current average of 5 and 12 and the best. A tap on the session's name lists the sessions, with **New** at the end. A new one is named by its date and can be renamed on the web page.

**On the web page,** a page called *Times*:

```
┌──────────────────────────────────────────────────────────┐
│ Times      [ New cube ▾ ]  [ + ]                         │
│                                                          │
│   Best 18.42     Average of 5  21.07     of 12  22.31    │
│                                                          │
│   ▁▃▅▄▆▅▃▄▂▃▂▂▁▂   (last 100, with the average of 12)    │
│                                                          │
│ 41  20.33  R2 F U' …                     mat        ✕    │
│ 40  21.90  PLL T                         cube  ▤    ✕    │
└──────────────────────────────────────────────────────────┘
```

- Averages the way cubers count them. Of 5: without the best and the worst. Of 12: without one at each end. Of 50 and 100: without 5% at each end, rounded up. Best and current for each, and only once there are enough times.
- A tap on a time shows its scramble, splits and replay, whatever there is.
- Practice times are listed by case and don't count in a session's averages.

**Done when** 10 000 times load in under half a second on the Pi, all averages match examples worked out by hand, and every time survives a power cut the moment it's shown.

## 6. Step 2: Practice

### 6.1 Cases

A page called *Practice*, and the same on the touchscreen:

| Set | The cube comes out with | Cases |
|---|---|---|
| PLL | Only the last layer's places left | 21 |
| OLL | The first two layers done | 57 |
| Last layer | The first two layers done, anything on top | – |
| F2L | One pair missing, anything on top | 41 |
| Cross | Anything | – |

- Pick a whole set, or tap single cases. The choice stays.
- **Next** takes the cube in any state, solved or not, and picks a case at random from the choice. It doesn't say which one unless asked, since recognizing it is half of the practice.
- Everything that isn't the case is random: the angle it's seen from, how the top is turned, and what comes after it.
- The color of the cross is a setting: white at first, any single color, or a random one.
- The screen shows how to hold the cube when it comes out, as a small picture.
- **How long it takes** is the machine's usual time for about 20 turns or fewer.

### 6.2 Solve up to here

Next to **Solve**, a choice of where to stop: cross, one to three pairs, F2L, or OLL. The rest is left for the person. The last choice stays, but Solve always solves.

### 6.3 Inside

- New actions `Practice { set, cases, color }` and `SolveUpTo { stage, color }`. Both work out a goal and then use what exists: read, plan, turn, check, history.
- The solver goes from one cube to one goal. Here, many goals would do. For *Solve up to here*, a search finds the quickest way to any of them. For cases, a random fitting goal is picked, since variety matters more there than speed.
- The tables of cases are worked out from the cube's geometry by our own code, and checked by their counts, by their chances, and by each being possible.

**Done when** each of the 119 single cases comes out right on the mock with the real vision code, 1 000 random picks spread as they should, and *Solve up to here* never takes more turns than a full solve.

## 7. Step 3: Speed mats

**What the person does:** plugs the mat into the machine. That's all. Its clock appears on the timer page, runs along, and the time goes into the session. Unplugging needs nothing either.

### 7.1 The wire

Most timers with a socket send their display as text, over and over: 1200 baud, one state letter, the digits, a checksum and a line end. The signal rests low, so it's upside down for an ordinary serial port. One transistor per mat turns it round and keeps the mat's voltage away from the Pi.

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

- A 3.5 mm panel jack per mat, on the case. Speed Stacks timers need a 2.5 to 3.5 mm cable.
- With nothing plugged in, the line rests as a serial port expects, so no detection is needed. A mat is there when valid frames come, and gone after a second without one.
- The circuit is drawn from other people's measurements. Before it's soldered for good, the signal of each mat gets looked at with a scope: levels, and which states it sends.

### 7.2 What each mat can show

Not every mat says when hands are on it, and some only send a time. So the timer page shows what the mat gives, and never pretends:

| The mat sends | The timer page shows |
|---|---|
| Hands, ready, running, stopped | Red, then green, a running clock, the time |
| Running and stopped | A running clock, the time |
| Only a time | A clock while it rises, and the time once it stands still |

- The clock on the screen runs by itself and is corrected with every frame. The time that's kept is always the mat's own, to its last digit.
- It appears within about 0.3 s after the hands come down. That's how long the mat takes to say it.
- A time is only kept after it was seen running. So plugging in a mat that still shows an old time adds nothing.
- Anything that fails its checksum is ignored.

### 7.3 Others

Bluetooth timers from GAN use an open, unencrypted protocol and can come later. For those from QiYi, the cable is the way.

**Done when** 100 times in a row arrive exactly as the mat shows them, for each mat that's supported, and plugging in and out never needs a restart. The mock gets a mat too, with each of the three kinds above.

## 8. Step 4: Smart cubes

### 8.1 Connecting

- The machine looks for cubes that it knows, all the time, and connects within a few seconds after a side is turned. There is no pairing.
- A new cube is taken if it's the only one near. If there are more, a list on the System page shows them once.
- A small cube on the timer page shows that one is there, and follows every turn. If the cube has a gyroscope, it follows how it's held as well.
- A low battery is said once, in a line that goes away by itself.

| Cube | Reports | Peculiarities |
|---|---|---|
| GAN i3 | Turns with times, state, battery, how it's held | Repeats the last turns, so lost ones are mended |
| GAN i Carry 4 | Turns with times, state, battery | Its counter doesn't work in state reports. No gyroscope |

### 8.2 What the cube believes

A smart cube counts turns from a state that it takes for solved, and can be wrong. The software keeps the difference, and corrects it without a word whenever the cameras have read that very cube. Outside the machine, a solve that ends in a state that's the usual distance away counts as solved, and corrects it as well.

### 8.3 For others to build on

One stream of events: connected, turned (side, direction, the cube's time, our time), state, solved, held, battery, gone. Everything in steps 5 and 6 uses that and nothing else, so another brand of cube needs only its own decoder.

### 8.4 In mock mode

A simulated cube that speaks the real packets. It's turned in the mock panel, or by the machine when it's inside. It can lose packets, lose the connection, fall asleep, and have a wrong idea of solved.

**Done when** the owner's cube connects by itself ten times in a row, 1 000 turns by hand arrive without a gap, and pulling out the Bluetooth adapter changes nothing about the rest of the machine.

## 9. Step 5: A clock that runs by itself

- After a scramble, the clock is ready as soon as the cube is lifted out. It starts with the first turn and stops when the cube is solved. No hand has to touch anything else.
- **Four bars** show where the time went: cross, F2L, OLL, PLL. Each is split into looking and turning. Below: the number of turns, and turns per second.
- The stages are found from the turns by our own code. A solve that isn't done this way shows its total and no bars, instead of wrong ones.
- A practice case is timed the same way, and shows how long it took to recognize.

**Done when** the parts of 50 recorded solves match what a person finds by watching them.

## 10. Step 6: Watch yourself, and Puppet

**Watch yourself.** After a solve with a smart cube, put it back in and tap **Watch**. The machine goes to the same scramble and repeats the solve on the real cube, turn for turn, at the same pace or slower or faster. If the person turned faster than the motors may, it stays as close as it can.

- Needs the pause before each turn, which a run can't carry today. That's a new version of the message that loads a run, and changes no safety rule. A run holds 64 steps, so long solves take several.

**Puppet.** Turn a smart cube in the hand, and the machine turns the cube inside along with it.

- The person starts it with one tap, and it ends by itself after half a minute without a turn, with any stop, or with an opened lid.
- Every turn goes out as a short run of its own. If the hand is quicker, the machine catches up and joins turns of the same side.
- It aims at a quarter of a second from hand to motor. A test with the first real cube says if that's within reach, before the rest gets built.
- Both cubes begin solved, or the machine first brings its own to the state of the one in the hand.

## 11. Step 7: Duel

1. Tap **Duel** and put in the first cube. The machine scrambles it.
2. Take it out, put in the second one. It gets the very same scramble.
3. Both players put their hands down. Each clock starts when that player lets go, and stops at that player's touch.
4. The screen shows both times side by side, and who won. **Again** begins the next round, and the score stays until somebody leaves.

- Each player needs a clock: a mat, a smart cube, or half of the touchscreen.
- The scramble stays off the screen until both are done, so nobody gets a head start by looking at it.
- Both times are kept with a player's name if there is one. The machine can join as a third, and shows its time last.

**Done when** two mats in the mock run a duel of ten rounds without a time landing on the wrong side.

## 12. Who builds what

| Package | Owns | Must not touch |
|---|---|---|
| T. Times | `times` table and `add_time` in `server`, the page *Times*, averages | The touchscreen, until its present changes are merged |
| P. Practice | A new crate `practice`, the actions, the page *Practice* | `vision`, `controller` |
| M. Mats | A new crate `mats`, the mat in the mock | `deploy`, but lists the overlays and rights it needs |
| C. Smart cubes | A new crate `smartcube`, the connection, the simulated cube, the live cube | `deploy`, but lists what the package for the Pi needs |
| S. Touchscreen | The pages of all four on the touchscreen, one after the other | – |
| B. Bars and playback | Steps 5 and 6 | Starts when T and C are merged |
| D. Duel | Step 7 | Starts when T, M and the touchscreen's part of T are merged |

Section 4 comes first, as a small change of its own, since T, P, M and C all rely on it. The rules for working are those in [AGENTS.md](../AGENTS.md).

## 13. To decide

1. **The mat's time or the cube's,** if both are there? Proposed: the mat's, as in competitions.
2. **Should practice say the case's name** before the solve? Proposed: no, but one tap shows it.
3. **The cross:** white, or another color?
4. **Which mats?** Brand and model, and whether they have a round socket for a cable. That decides the cable, and what the timer page can show.
