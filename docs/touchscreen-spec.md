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

### 2.1 What an entry holds
Player, time, competition, date, single or one of an average, one-handed or not, kind of record if any, a line on why it's known, scramble, turns, who worked out the turns, a link.

- **Turns may be missing.** Such an entry is in the list with *Turns not here yet*. With a scramble it can still be tried by hand (*Beat it*).
- **Every entry is checked** where it's used, not only where it's made: scramble and turns have to end in a solved cube, held any way round. One that doesn't is left out and logged.
- **One-handed solves and averages** stand among the others with a small mark.

### 2.2 Where they come from
- **`famous/solves.json`** in this repository. It ships with the program, so the library is full without a network.
- **Updates:** a machine with a network fetches the same file from the repository's `main` about once a day, and at most a few hundred kB. It says who's asking with nothing but the program's name and version. What fails or doesn't fit the format is ignored, and the last good list stays. New entries carry a dot for a week. Nobody has to press anything.
- **Rights.** Times, players, competitions, dates and scrambles come from the World Cube Association's export, and its notice is shown with the library, with the date of the export. Turns only go into the repository with the written consent of whoever worked them out, and name them. The solves have a license note of their own, apart from the code's.
- **Your own:** the web page has a form for a scramble, turns and a time, checked while typing. They stay on the machine, are part of its backup, and stand under *Yours*, next to the person's best solve from a smart cube.

### 2.3 The page
One page with five ways to look at it (Records, Players, Competitions, Years, Yours), the groups, the solves of the group, and the chosen solve. Another way keeps the chosen solve. It opens where it was left, at first on the newest record. *Surprise me* picks one with turns and plays it.

- **Watch it:** the cube gets the scramble, 3, 2, 1, then the solve in its real total time with a large clock. The turns are spread evenly over that time. Pauses aren't known, and none are made up.
- **Slow motion:** a quarter of the speed, with each turn's name and what the motors do.
- **Beat it:** the same scramble, then the timer. Both times side by side.
- **The machine's way** is offered afterwards.
- Middle and wide turns and turning the whole cube become turns of the outer sides, as everywhere.

## 3. Runs that end at a given time

A run can be given a total time from its first to its last turn. The machine spreads the turns so that it ends then, within 50 ms.

- Limits of speed, tips and calibration stay in force. If they don't allow that time, it goes as fast as they do, and the page shows the time it really took: "9.80, as fast as these tips go".
- In a slow run, the turns themselves get slower too, up to about a third of a second for a quarter turn, so that it's quiet. The rest of the time is spread between the turns.
- Nothing about timing moves to the Pi. The Pico still gets the whole run in advance.

## 4. Race the machine

- **Levels:** Even, Easy, Hard and Full speed, each with its time in view. The machine ends exactly at that time.
- **Even** begins at the session's average of 12, or of 5, or at 1:00 without times, and then takes the first race as its guide. After a win it gets 4% quicker, after a loss 4% slower. If it's far off, it goes half of the way at once. Easy is 20% slower than Even, Hard 20% quicker. Races on other levels don't move it. Each session has its own.
- **One cube:** the machine goes first, and then the person gets the same scramble. *Skip, my turn* ends the machine's part.
- **Two cubes:** both go at once. The machine scrambles the cube inside, which the person takes. The other cube goes in, and *My other cube is in* has it scrambled the same way. Letting go of the timer, on the screen, a mat or a smart cube, starts both. The person's clock is large, and the machine is a bar.
- The machine starts within 150 ms of the person's clock. Lid and lever have to be closed, or it's the person's solve alone, and the page says so.
- A person's time from a race is kept in the session like any other.

## 5. Order of the work

1. **Library:** format, check, the file with its first entries, updates, storage for one's own, API, and its page on the web.
2. **Pacing:** runs that end at a given time, repeating a person's turns, race levels and the live race, in the machine and its mock, with an API.
3. **Touchscreen:** the new menu and all of its pages, on top of 1 and 2.
4. Watch yourself, Puppet and Duel, as in `practice-spec.md`, with their pages from the mock-up.
