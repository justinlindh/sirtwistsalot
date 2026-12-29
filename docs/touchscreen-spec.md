# The touchscreen's menu, famous solves and races

What the touchscreen becomes. [`mockups/touchscreen.html`](mockups/touchscreen.html) shows every page, and can be clicked through in a browser. It decides how things look and where they are. This text decides what they do. People, solves and times in the mock-up are made up.

As parts are built, their text moves to `spec.md` and goes from here.

## 1. Places

Built, with Home, Solve part of it, *Again*, Settings, Practice, Pick cases, Famous solves, Timer, Your times, Patterns and the strip for messages. Section 13.2 of the [main spec](spec.md) says how. Still to come:

| Place | Gets |
|---|---|
| **Play** | The levels of a race, Duel, Watch yourself, Puppet |

- **Home is for the cube.** Nothing else is offered there. *Again* is the one exception.
- **A place stays free** until what belongs there works, so nothing moves later. What is built but can't be used now says what it needs, such as "Needs a smart cube", and keeps its spot.
- **At most two taps** from Home to any page. No menu inside a menu. No confirmations.

## 2. Famous solves

A library of well-known solves that the machine repeats turn for turn.

### 2.1 The library

Built. Section 8.6 of the [main spec](spec.md) says what is in it, where it comes from and how it's checked, and section 6.12 describes its page on the web. New entries carry a dot for a week.

### 2.2 The page

Built. Section 13.9 of the [main spec](spec.md) says how.

## 3. Runs that end at a given time

Built, with repeating a solve. Sections 4.9 and 4.10 of the [main spec](spec.md) say how.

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
