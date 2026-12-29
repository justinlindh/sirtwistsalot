# The touchscreen's menu, famous solves and races

What the touchscreen becomes. [`mockups/touchscreen.html`](mockups/touchscreen.html) shows every page, and can be clicked through in a browser. It decides how things look and where they are. This text decides what they do. People, solves and times in the mock-up are made up.

As parts are built, their text moves to `spec.md` and goes from here.

## 1. Places

A strip at the left edge always shows four places, so any page can be left for any place with one tap. Inside a place, its button leads back up. While the machine turns or a clock runs, the strip is hidden.

| Place | Holds |
|---|---|
| **Home** | Solve, Scramble, Solve part of it, a small button for *Settings* |
| **Practice** | PLL, OLL, F2L, Cross, Last layer, picking cases |
| **Timer** | The clock, and *Your times* with sessions |
| **Play** | Famous solves, Race the machine, Duel, Patterns, Watch yourself, Puppet |

- **Home is for the cube.** Nothing else is offered there. *Again*, with the last thing used, is the one exception, and only appears once something was used. A solve or scramble doesn't count.
- **Health** is on *Settings*, with speed and the web address. Home speaks of it only when something is wrong: one line, and *See why*.
- **At most two taps** from Home to any page. No menu inside a menu. No confirmations.
- **Places stay.** What can't be used now says what it needs, such as "Needs a smart cube", and keeps its spot.
- **Buttons** are at least 12 mm on each side.
- **One strip along the bottom** holds all short messages, and at its right the signs of what's connected: cube with its battery, mat. Messages never cover anything, and never come up during a run or a running clock.

## 2. Famous solves

A library of well-known solves that the machine repeats turn for turn.

### 2.1 The library

Built. Section 8.6 of the [main spec](spec.md) says what is in it, where it comes from and how it's checked, and section 6.12 describes its page on the web. New entries carry a dot for a week, on the touchscreen too.

### 2.2 The page
One page with five ways to look at it (Records, Players, Competitions, Years, Yours), the groups, the solves of the group, and the chosen solve. Another way keeps the chosen solve. It opens where it was left, at first on the newest record. *Surprise me* picks one with turns and plays it.

- **Watch it:** the cube gets the scramble, 3, 2, 1, then the solve in its real total time with a large clock. The turns are spread evenly over that time. Pauses aren't known, and none are made up.
- **Slow motion:** a quarter of the speed, with each turn's name and what the motors do.
- **Beat it:** the same scramble, then the timer. Both times side by side.
- **The machine's way** is offered afterwards.
- Middle and wide turns and turning the whole cube become turns of the outer sides, as everywhere.

## 3. Runs that end at a given time

Built, with repeating a solve. Sections 4.9 and 4.10 of the [main spec](spec.md) say how. The page shows the time it really took if there was too little: "9.80, as fast as these tips go".

## 4. Race the machine

Built in the machine and on the web page. Sections 4.11 and 5.8 of the [main spec](spec.md) say how. For the page here:

- Each level has its time in view.
- With two cubes, letting go of the timer starts both. The person's clock is large, and the machine is a bar.
- If the machine isn't in it, the page says so.

## 5. Order of the work

1. **Library.** Built.
2. **Pacing.** Built.
3. **Touchscreen:** the new menu and all of its pages, on top of 1 and 2.
4. Watch yourself, Puppet and Duel, as in `practice-spec.md`, with their pages from the mock-up.
