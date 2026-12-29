# The cameras

Two Raspberry Pi Camera Module 3 on a Raspberry Pi 5, through [libcamera](https://libcamera.org). Without the hardware, use the mock cameras.

## The first evening with the cameras

You need the Pi with Raspberry Pi OS, the package ([how to install it](../../deploy/README.md)) and one or both cameras. The motors, the Pico and the case can wait.

1. **Plug in.** Power off first. Each camera goes into one of the Pi's two camera sockets, and it doesn't matter which. The contacts of the ribbon face the board of the camera.
2. **See if the Pi finds them:**

   ```sh
   sudo systemctl stop sirtwist
   sudo /usr/lib/sirtwist/sirtwist-camera list
   ```

   There should be two entries with `imx708`. `i2c@88000` is the socket CAM/DISP 0, and `i2c@80000` is CAM/DISP 1. If one is missing, check its ribbon at both ends with the power off, and start the Pi again. It only looks for cameras when it starts.
3. **Measure how quick they are:**

   ```sh
   sudo /usr/lib/sirtwist/sirtwist-camera measure
   ```

   It asks for pictures 100 times and shows where the time goes. *All* should be about 100 ms on average.
4. **Use them.** Set `CAMERAS=real` in `/etc/sirtwist.conf`. `MOTION=mock` can stay until the Pico works. Then:

   ```sh
   sudo systemctl start sirtwist
   ```
5. **Open `http://sirtwist.local/bench`** on a phone or computer. It shows both live pictures.
   - **The right way up?** In the machine, the top camera shows the cube from above and the lower one from below, both upright. If both are upside down, their cables are swapped. The machine finds that out by itself once it's calibrated and a cube is put in. If only one is upside down, it's mounted another way than drawn, and [`src/mount.rs`](src/mount.rs) is the place to say so.
   - **Sharp?** *Focus* is the distance that the lens is set to. Step 4 on the Calibrate page finds the best one by itself.
   - **In the right place?** Press *Look*. The lines show where the faces of the cube should be by the drawings.
6. **Save pictures.** Say what is in the picture, and tap *Save a set of pictures*. That's all. Each set has eight pictures: both exposures of both cameras, without and with the lights, as the vision gets them. While the motors are simulated, nobody switches the real lights, so switch them by hand and save a set with each.

The sets are on the Pi in `/var/lib/sirtwist/motion-…-cameras-real/test-pictures`, one folder for each. The page has links to download one or all of them.

**What helps the vision most,** a set of each:

- The empty machine, with the lid open and closed
- A solved cube and a scrambled one, of each kind you have: robot caps, ordinary, with stickers and without
- With the lid open, with only the lever open, and all closed
- With daylight in the room, and at night
- With each kind and color of tips, square and a little off

## If something is wrong

The page says which camera isn't answering, and the machine tries again by itself. The log says more: `journalctl -u sirtwist | grep -i camera`.

| The log says | Then |
|---|---|
| `no camera found` | The ribbon, or a Pi that was on when the camera was plugged in |
| `Camera frontend has timed out` | The Pi knows the camera but gets no pictures. Mostly the ribbon |
| `another program has the camera` | Something else is using it, such as `rpicam-hello` |
| `The cameras go on with ordinary colors` | The library's settings for this camera weren't found. Pictures work, but colors are harder to read |
| `The camera is in its HDR mode` | Another program has switched it on, such as `rpicam-hello --hdr`. Restart the Pi |
| `the camera doesn't take the settings` | An exposure or gain on the Tune page that the camera can't do |

## How it works

`sirtwist` starts a worker for each camera, `sirtwist-camera work`. Only this program uses libcamera. If it crashes or gets stuck, it is started again, and nothing else notices.

The worker keeps its camera running and asks for a short and a long exposure by turns. When the program asks for a reading, the worker picks the next frame of each kind whose exposure began after the question. So a picture never shows light from before the lights were switched. Each picture is copied once into memory that both programs share.

| File | What it does |
|---|---|
| `src/mount.rs` | Which way up each camera hangs, and which socket is which |
| `src/shots.rs` | Which frame answers which question |
| `src/tuning.rs` | The image processor's settings, made from the library's own |
| `src/real.rs` | Starts the workers, asks them, and starts them again |
| `src/worker.rs`, `src/pixels.rs`, `src/wire.rs` | The worker's part that doesn't need libcamera |
| `src/bin/sirtwist-camera` | The worker program, and its commands `list` and `measure` |

**Things to know about this sensor on a Pi 5:**

- Exposure, gain and frame length count two to three frames after they were set. The sensor writes the exposure and gain that it really used into every frame, and only these count here.
- The time from frame to frame must stay the same. Shortening it for the short exposure would make the sensor's driver cut off the long one that is still going on.
- The lowest gain is 1.12, so a gain of 1 on the Tune page means that.
- For small pictures the library would choose a mode of the sensor that sees only the middle of the scene. So the mode with 2304 × 1296 pixels is asked for by name. It does 56 frames a second at most.
- The time of a frame is when its first row was sent, which is the end of that row's exposure. The last row follows about 17 ms later.

## Testing

- `cargo test -p twist-camera` needs no camera and no libcamera. A stand-in for the worker has a sensor like the real one, with late settings, a rolling shutter and a lamp.
- `make camera-test` builds the real worker in a container, with the same version of the library as on the Pi. The library's own made-up cameras send pictures, two at once.
