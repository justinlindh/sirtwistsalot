# Web page

What each page does is in section 6 of `docs/spec.md`.

| Command | Does |
|---|---|
| `npm run mock` | Runs a stand-in machine on port 8080. `-- --port 8090 --speed 4 --fresh --no-history` change how it begins |
| `npm run dev` | Serves the page and passes `/api` on to port 8080. Set `TWIST_API` to use another address |
| `npm run build` | Writes the page to `dist` |
| `npm run check`, `npm test` | Types and unit tests |
| `npm run e2e` | Builds, then tests in a browser. The first time, run `npx playwright install chromium --only-shell` |
| `npm run icons` | Cuts the tab and home screen icons out of the name plate |
| `npm run shots -- <folder> [name]` | Takes pictures of every page and state at 390 and 1440 px |

- `src/lib/api` is generated from Rust by `make types`. Don't edit it.
- State arrives over the WebSocket and goes through `src/lib/state/reduce.ts`. Requests only ask for things to happen.
- `dev` is the stand-in machine. It isn't part of the built page, and a test keeps it out.
