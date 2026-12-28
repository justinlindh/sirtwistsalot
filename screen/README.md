# Touchscreen

What each page does is in section 13 of `docs/spec.md`. What happens on a touch, and which page is up, is decided in `crates/screen-core`. The C here only draws and reports touches.

| Folder | Contents |
|---|---|
| `ui/` | The pages, for the board and the browser alike. `ui.h` is all that a program needs |
| `ui/assets/` | Fonts and logos. `make.sh` makes them anew, `embed.py` turns them into C for a build |
| `web/` | The program for the browser, and its tests |
| `container/` | The tools for the browser's program |

| Command | Does |
|---|---|
| `make screen` | Builds `web/public/screen` in a container. Needs Podman or Docker, and nothing else |
| `make screen-test` | Builds it, then goes through every page in a browser. Leaves pictures in `target/screen/shots`. The first time, run `npx playwright install chromium --only-shell` in `web` |
| `make screen-header` | Writes `crates/screen-core/include/screen_core.h` anew after a change to the functions for C |

## In the browser

```js
import createScreen from '/screen/screen.js';
const screen = await createScreen({ canvas, send }); // send(bytes) gets what goes to the Pi.
screen.receive(bytes); // What comes from the Pi.
screen.destroy();
```

`screen.js` fetches `screen.wasm` from beside it. A content security policy would have to allow `wasm-unsafe-eval`.

## On another display

1. Compile `ui/*.c`, the file that `embed.py` writes, LVGL with `ui/lv_conf.h`, and `twist-screen-core` as a static library with the feature `panic-handler`. `container/build.sh` and `web/Makefile` show how, for the board's chip as well.
2. Call `lv_init`, create a display of 800 × 480 in RGB565, and call `ui_start`.
3. In one task: pass on touches with `ui_touch`, bytes with `screen_receive` and `screen_send`, and call `ui_run` for each picture. Turn the light down while `ui_dimmed` says so.

LVGL takes its memory from `malloc`. A panel that stands upright turns the picture in its own flush function.

## Drawing

- Buttons are at least 104 pixels on each side, which is 12 mm. `button` in `parts.c` refuses smaller ones.
- Nothing goes into the top 60 pixels between 400 and 640 across. The browser test looks at every page there.
- The panel shows 65 536 colors. Use `tone`, or dark grays turn green.
- Text from the Pi can be as long as its field. Fit it with `fit_text`, and look at the longest.

## Licenses

LVGL is under MIT, and so are the parts of other projects inside it. Their notices have to go wherever the program goes. `container/build.sh` collects them, with those of the font, Emscripten and the Rust crates, from the very sources it builds from. They end up as `licenses.txt` beside `screen.wasm`, so the page and the package for the Pi carry them. `screen.js` begins by pointing there. The board's program has to bring the same notices, beside its file in the package.
