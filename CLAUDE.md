# Sir Twists-a-Lot

A Rubik's cube machine: Raspberry Pi 5, Pico 2, two cameras, six steppers. Read `docs/spec.md` first. It is the authority on behavior, and section 5 on safety.

## Commands

- `make check`: everything that must pass before a merge.
- `make types`: regenerate the TypeScript types after changing `crates/api` or `crates/types`.
- `cargo run --bin sirtwist -- serve --mock`: the whole program with no hardware.

## Rules

- `types`, `protocol`, `motion` and `controller` are `no_std` and must build for the Pico.
- Safety rules live in `crates/controller` only. Each has a test named after it, such as `s2_...`.
- Nothing above the traits in `crates/machine/src/hardware.rs` may know whether the machine is real.
- The mock's true cube never reaches the software except through pictures.
- Don't change `types`, `protocol`, `api` or the hardware traits without saying so in your report, since other work depends on them.
- Comments say what the code does and why, for a reader who knows nothing of its history. No dates, no changelog, no measured results, no names of computers.
- Text for users is plain and short: what happened, then what to do.
- Work on a branch. Never commit to `main` directly after the first commit.
- Claim something works only with the command you ran and its output.
