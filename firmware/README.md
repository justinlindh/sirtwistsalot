# The Pico's program

`src/` holds the pins, timers, serial line, flash and ADC of the Pico 2, and nothing else. The main loop is in `crates/pico`, the safety rules are in `crates/controller`, and both are tested on a computer.

| Command | Does |
|---|---|
| `make pico` | Builds and checks everything. The programs are then in `target/pico` |
| `make pico-emulator` | Tries both programs in an emulator of the whole chip, with an oscilloscope on every pin. Needs Podman or Docker, and takes some minutes |

## How it works

- **One loop, no interrupts.** It asks the controller at least every 0.5 ms, and feeds the watchdog once per round. If a round ever takes longer, the log says so.
- **Steps.** A PIO state machine per motor makes the pulses, in ticks of 20 ns, from words in memory that say when each comes. The loop works these out ahead of time. A motor that catches up with it stands still, and the run ends.
- **All of it runs from RAM.** So writing to flash stops nothing. Only the first few instructions, which copy the program, run from flash.
- **HAL.** Clocks, watchdog, image block and USB are Embassy's `embassy-rp`. There is no executor, since the loop does everything in turn. The rest goes to the registers directly, because counting pulses to the exact one needs them.

**Motors off** is what happens without anybody doing anything. ENABLE is held high by resistors, so it's high while the Pico starts, is reset or is being flashed.

| Cause | ENABLE is high after |
|---|---|
| The loop opens, or a driver reports a fault | One round of the loop |
| The motor voltage falls | 0.3 ms at most, since 32 readings count |
| Start is pressed in a run | 15 ms, for the contact to settle |
| A stop from the Pi | One round after its last byte |
| A panic or a fault in the program | A few instructions |
| A main loop that hangs | 10 ms, by the watchdog |

**Flash:**

| Address | Contents |
|---|---|
| `0x10000000` | The program, at most 1 MB. The Pi writes its first 512 bytes last, and without them the chip starts nothing. So a write that is cut off never leaves half a program |
| `0x10100000` | Two sectors with where the motors stand. Flashing the program leaves them alone |

## The first evening with a new board

`bringup` tries each wire on its own. It isn't part of the package, and it never switches the motors on by itself. Leave `MOTION=mock` in `/etc/sirtwist.conf` until you are through, as it comes: with `real`, the Pi replaces `bringup` by the real program. You need a computer with a USB port, and any program for serial ports, such as `picocom /dev/ttyACM0`.

### 1. Only the Pico, on USB

Before the carrier gets its 5 V or 24 V. The USB cable feeds the Pico alone.

1. Run `make pico-programs`.
2. Hold BOOTSEL on the Pico while you plug in the USB cable. A drive appears.
3. Copy `target/pico/bringup.uf2` onto it. The drive goes away, and a serial port appears.
4. Open the serial port and press Enter. You see a `>`. `help` lists all commands.

### 2. The Pico's pins, still without other power

Leave out the drivers, or unplug them. Put the multimeter's black probe on ground.

| Type | Do | You should see |
|---|---|---|
| `in` | Press and release the start button | *pressed* and *released*, at once |
| `in` | Look at the loop and the voltage | *open*, and close to 0 V |
| `step R`, then `dir R` | Measure at the right driver's STEP, then DIR | 3.3 V for a second, 0 V for a second. Any key ends it |
| The same with `B L F U D` | Each driver in turn | Only the pin of that motor changes |
| `m0`, `m1`, `m2` | Measure at each driver's M0, M1, M2 | 3.3 V. The same command again switches it back to 0 V |

`FAULT` reads *high* here, since its resistor goes to the Pico's own 3.3 V and no driver pulls it low.

### 3. With 5 V on the carrier

Switch the machine on with the MOTORS fuse out. The USB cable may stay in.

| Type | Do | You should see |
|---|---|---|
| `enable` | Nothing | That the resistors hold the motors off. If not, stop here and fix that first |
| `red`, `green`, `blue` | Look at the ring | Each color on its own. The same command again switches it off |
| `lights` | Measure from drain to source of the IRLZ44N | All three light strips are on, and less than 0.3 V |
| `in` | Close the lid and the lever, and plug in HEAT. Open each one alone | *closed* only when all three are |
| `pi` | On the Pi: `picocom -b 921600 /dev/ttyAMA0`, with the program `sirtwist` stopped | A `?` on the Pi every second, and here whatever you type there |

### 4. With 24 V, before any motor is plugged in

Fit the MOTORS fuse and the drivers, and set their current as the build guide says.

| Type | Do | You should see |
|---|---|---|
| `in` | Close everything | About 24 V, within 0.5 V of the multimeter at the big capacitor. FAULT is *high* |
| `in` | Open the lid | The voltage falls slowly. FAULT goes *low* together with the loop, because sleeping drivers pull it low |

### 5. One motor, then the others

Switch off, wait a minute, and plug in one motor. No cube yet.

| Type | Do | You should see |
|---|---|---|
| `turn R` | Look at the shaft | A quarter turn in 2 s, and back to the same place. If it only trembles, one coil is open or the pairs are mixed up |
| | Read the last line | *Short drops* of 0. Anything else is noise on the wire of the loop or FAULT, and would stop a run |
| `turn R` | Open the lid meanwhile | It stops at once, and says why |
| `cutoff R` | Open the lid, swing the lever, or pull HEAT, one at a time | The motor goes limp although the program goes on. This is the test in the build guide with the jumper on TEST |

**Flick the switch.** After a short loss of power the Pico takes the drivers for reset. This shows whether they are. Pull out the USB cable, since it would keep the Pico going. Without it the ring and the Start button take over. Stick a strip of paper on the motor's shaft, so that its end is 10 cm out.

1. Open the lid for a moment, and close it. That resets the drivers.
2. Press Start. The motor turns by 2.7° and lets go, and the ring turns blue.
3. Switch the machine off and on again as fast as you can.
4. Look at the ring. Press Start, and watch the end of the paper: it stays where it is, or jumps by 5 mm.

| Ring after the flick | Motor | What it means |
|---|---|---|
| Green: the Pico takes the drivers for reset | Jumps | They were. All is well |
| Green | Stays | They weren't. With the real program a motor could jump by up to 3.6° once, right after such a flick. 470 Ω from LID to ground instead of 1 kΩ makes that rarer |
| Blue: the Pico didn't notice | Either | All is well. The real program notices that the loop or the motors' power was gone, and asks for the lid |
| Red: it restarted, but not only from lack of power | Either | All is well. The real program asks for the lid |

Do that some twenty times, also a little slower each time. The ring is white while you press Start if the motors aren't ready, so wait a second after switching on. For practice, press Start twice without a flick: the motor stays.

With a scope you can see it directly. Put two channels on the LID point, which is the drivers' RESET, and on the Pico's 3V3 pin. The trigger is 3V3 falling through 2 V. All is well if LID is below 0.7 V whenever 3V3 comes back from less than 1 V.

Plug in USB again, and the first line of `bringup` says why it has started, with the register `CHIP_RESET`. `0x00010000` is a power-on and `0x00020000` a brown-out. Any other number means that the real program would ask for the lid.

Which way each motor turns doesn't matter here. The guided steps on the web page find that out.

### 6. The real program

Copy `target/pico/sirtwist-pico.uf2` onto the drive, as in step 1. Then do the last cutoff test of the build guide with it: with the jumper on TEST and the lid open, the ring is red after 5 s.

From then on nobody has to. With `MOTION=real` in `/etc/sirtwist.conf` the Pi writes the program over the debug wires by itself, also into a new Pico that has none, so this step may even be left out. *Flash the Pico* on the System page does it at once, and so does this on the Pi:

```
openocd -f /usr/lib/sirtwist/pico.cfg -c "flash_pico /usr/lib/sirtwist"
```

A Pico that is flashed while the motors have power can't know where the drivers stand. So it asks for the lid to be opened once.

## In an emulator

`emulator/` builds [rp2350sim](https://github.com/akhenakh/rp2350sim), fixed to one version, with a patch: a flash chip on the direct bus, and three corrections, to the ADC's pace, to a register of the flash bus, and to an FPU instruction. A test in `crates/pico/tests/emulator.rs` drives it.

In it each instruction takes one cycle, so its times for the main loop are shorter than the real ones. The pulses don't depend on that.
