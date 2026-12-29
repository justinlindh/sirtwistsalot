# Famous solves

`solves.json` is the library of famous solves. It's built into the program, and machines with a network fetch the newest one from here about once a day. So whatever is merged to `main` reaches every machine without an update.

## Adding one

1. Add an entry to `solves`, in the form below. Leave out what isn't known.
2. Set `updated` to today. Of two lists, a machine keeps the later one.
3. If results come from a newer export of the World Cube Association, set `export` and the date in `notice`.
4. Run `cargo test -p twist-famous`. It says what's wrong, and `make check` runs it too.

| Field | Contents |
|---|---|
| `id` | Small letters, digits and dashes. Never change it, and never use it for another solve |
| `player`, `time`, `competition` | As the World Cube Association has them. Times look like `"9.86"` or `"1:02.45"` |
| `event` | `"3x3"` or `"one-handed"` |
| `date`, `until` | Such as `"2018-11-24"`. If only the days of the competition are known, its first and last day |
| `round`, `attempt` | Such as `"Final"` and `4` |
| `times` | Only for an average: its five times. It has no scramble and no turns |
| `of_average` | For a solve that's known as a part of an average: the time of that average |
| `record` | `WR` for the world, `AfR`, `AsR`, `ER`, `NAR`, `OcR` or `SAR` for a continent, `NR` for a country. The highest that it was, even if it's beaten by now |
| `first_under` | `5` for the first one under 5 seconds |
| `why` | One line on why it's known. Write it so that it stays true: "Set the world record", not "Holds" |
| `results` | The page of the competition's results |
| `link` | A page about this solve |
| `scramble` | Only if it's certain that it was the one for this attempt. Groups in a round have different ones |
| `turns` | As the player made them. Middle turns (`M`), wide turns (`r`), turning the whole cube (`x`) and comments after `//` all work |
| `turns_by` | Who worked out the turns |

A new kind of field is ignored by older programs. If an older program could get something wrong because of a change, raise `format` instead. Then it keeps the list it has.

## What may go in

- **Results** (times, players, competitions, dates, scrambles) from the [export of the World Cube Association](https://www.worldcubeassociation.org/export/results).
- **Only facts about the solve.** Some of the players are children. Nothing about age, health, family or looks, no pictures, and nothing that isn't in the results or said about the solve itself. The tone is respectful.
- **Turns only with written consent** of whoever worked them out. That a page shows them to everybody isn't consent. An entry without turns is welcome, and can link to that page.
- If a player or whoever worked out the turns wants something gone, it goes.

### Asking for turns

The answer has to cover all of this:

> May I add the turns that you worked out for (solve) to the library of Sir Twists-a-Lot? It's a machine that repeats solves on a real cube. The turns would be in its public repository, for anybody to copy together with the program, and in every machine that runs it, also if one is ever sold. Your name stands with them wherever they are shown.

Say in the pull request who gave consent, when and where. Leave out private addresses.

## Credit

`turns_by` is the name that person asked for. Every page that shows or plays the turns shows it. An entry with turns and without that name fails the check.

## License

The MIT license of the program doesn't cover this folder.

- **Results:** This information is based on competition results owned and maintained by the World Cube Association, published at https://worldcubeassociation.org/results. They may be published again with the notice that is in `solves.json`, and with the date of the export.
- **Turns** belong to whoever worked them out, named in `turns_by`. They are here with that person's consent, as a part of this library. Ask them before you use the turns for anything else.
