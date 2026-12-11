# Manual test: outputs on real monitors

Some things can only be checked on real hardware: two monitors running at **different refresh rates**, covering
an external monitor without macOS's fullscreen animation, and smooth fades
while the interface is busy. This test uses the `two-outputs` example. It
takes about 20 minutes.

Run it on macOS first, then on Windows and Linux (Wayland and X11) when that
hardware is available. Report problems in an issue.

## What you need

- A computer with **two spare external monitors** (or projectors), ideally at
  **different refresh rates**: for example one at 60 Hz and one at 50 Hz,
  75 Hz, 120 Hz or 144 Hz. Check each monitor's rate in the system display
  settings. On a Mac laptop the built-in display can be the operator's screen.
- The repository checked out, with the pinned Rust toolchain (`rustup` picks
  it up from `rust-toolchain.toml`).
- Optional: GStreamer, to test real video instead of the test pattern (see
  [Building with GStreamer](../gstreamer.md)).

## 1. Build and list the monitors

```bash
cargo build --release -p opal-output --example two-outputs
```

```bash
target/release/examples/two-outputs --list
```

This prints one line per monitor with its index, size, scale and refresh
rate. Note the index of each external monitor (the main display, with the
menu bar on macOS, is marked). Check the refresh rates match what the
system settings say.

## 2. Two outputs at different refresh rates

Replace `1` and `2` with the indexes of your two external monitors:

```bash
target/release/examples/two-outputs --monitor 1 --monitor 2 --auto-advance 3 --seconds 60
```

Check:

- [ ] Each external monitor is completely covered: no menu bar, no Dock or
      task bar, no border, no gap at any edge.
- [ ] On macOS: the outputs appear **at once**, with no slide-in animation
      into a separate Space, and the operator's display keeps its other
      windows. Switching Spaces on the operator's display (Ctrl+Left/Right)
      leaves the outputs where they are.
- [ ] Both outputs show a moving colour pattern with white lyrics on top.
      The 16:9 or 4:3 shape of each monitor is filled (the pattern is cropped,
      never stretched or letterboxed) and the text stays well inside the
      edges.
- [ ] Every 3 seconds both outputs cross-fade to the next slide, at the same
      moment, smoothly, with no flash of black. The last slide has more text
      and is shrunk to fit.
- [ ] The white bar in the pattern sweeps smoothly on both monitors. Judder
      on one monitor only means the other monitor's refresh rate is holding
      it up.

After 60 seconds the example prints a frame-timing report per output, like
this:

```text
output-1: 1920×1080, display 60.00 Hz, 3605 frames (3545 measured after warm-up)
  present interval ms: mean 16.667 p50 16.667 p95 17.010 p99 17.400 max 33.400
  late frames (>1.5 periods) after warm-up: 1; total late 2 (2 missed vsyncs); acquire failures 3
  ...
```

Expected:

- [ ] Each output's **mean present interval** matches **its own** monitor:
      16.67 ms at 60 Hz, 20.00 ms at 50 Hz, 13.33 ms at 75 Hz, 8.33 ms at
      120 Hz, 6.94 ms at 144 Hz. If the faster monitor shows the slower
      monitor's interval, one render thread per output is not doing its job.
- [ ] **Late frames after warm-up** are under 1 % of measured frames on
      each output.

Copy both reports into your results.

## 3. Keys, blanking and screenshots

Run without `--seconds`, then click an output to give it the keyboard:

```bash
target/release/examples/two-outputs --monitor 1 --monitor 2
```

- [ ] Right arrow, Space and Page Down step forward; Left and Page Up step
      back. Both outputs change together.
- [ ] **B** fades both outputs to black; the pattern stops showing too.
      **B** again fades back.
- [ ] **S** prints `screenshot written to …` for each output. Open the PNGs:
      each is the full size of its monitor and shows what that monitor shows
      (`--shots DIR` chooses where they go).
- [ ] **Esc** quits promptly (within a second) and prints the timing report.
      Nothing hangs, on any monitor.

## 4. A busy interface does not stall the outputs

Press **F** in an output window (or the **Freeze 5 s** button in the small
control window). This blocks the thread that runs the interface for five
seconds, as a long task or a hang in the interface would.

- [ ] During the five seconds, the pattern keeps moving smoothly on both
      outputs, and a fade that was under way finishes.
- [ ] Afterwards, the terminal prints, per output, how many frames were
      presented while the interface was frozen. It should be about five
      times the refresh rate (for example about 300 at 60 Hz).

On this Mac's built-in 120 Hz display (the only display tested so far) both
outputs presented 598 frames in the five seconds.

## 5. Unplugging and sleep (optional but useful)

- [ ] Unplug one output's cable while running. Within about a second the
      terminal prints `its monitor was disconnected; hidden until it
      returns`, and nothing of that output (video or words) appears on the
      remaining displays. The other output carries on smoothly.
- [ ] Plug it back in. Within about a second the terminal prints `its
      monitor is back`, and the output covers that monitor again, showing the
      current slide. The keyboard stays with whichever window had it.
- [ ] Rearrange the displays in System Settings (drag the external monitor to
      the other side) while running. The output follows its monitor.
- [ ] Let the displays sleep (or use the display's power button), wake them,
      and note whether the outputs carry on.

## Recording CPU and GPU use (macOS)

`crates/opal-output/examples/measure.sh` runs the example for a fixed time,
samples its CPU use and the GPU's utilisation once a second, and prints them
after the timing report:

```bash
crates/opal-output/examples/measure.sh 60 --monitor 1 --monitor 2 --auto-advance 2
```

## Real video (optional)

Build with the `video` feature (needs GStreamer), and pass any video file:

```bash
cargo build --release -p opal-output --features video --example two-outputs
```

```bash
target/release/examples/two-outputs --monitor 1 --monitor 2 --video ~/Movies/background.mp4
```

The timing report ends with the number of frames decoded and the CPU time per
upload.

## Windows and Linux

The same commands work. Differences to look for:

- **Windows and Linux** use the platform's own borderless fullscreen rather
  than the macOS raised window. Check the task bar is covered and that
  Alt+Tab to the operator window does not minimise the outputs.
- **Wayland** does not let apps choose where windows go, so `--monitor` may be
  ignored by the compositor. Note what happens.
- Note the GPU and driver (the example prints the adapter on its first line).

## Crash and recovery

`apps/opal-presenter/tests/crash.rs` runs the real program headless and
drives it over MCP: a library with songs, the licence number, a service with
unsaved changes and an item live, then a burst of saves. It then kills
Opal outright (no chance to save), starts it again and checks that:

- the library it had open is open again, with every song saved before the
  kill;
- the unsaved service is back, marked as recovered;
- this computer's settings survived.

Damaged caches, half-written item files and stale temporary files are
covered by `opal-library`'s own tests. Outputs keeping their last frame when
the interface stops is still to be tested on real screens.
