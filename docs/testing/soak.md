# The soak test

The soak test checks that Opal runs a long service without slowing down,
failing or growing its memory use. It needs no one at the controls.

```bash
cargo build --release -p opal-cli
target/release/opal-cli soak --minutes 240 --report soak.txt
```

## What it does

It makes a throwaway library of 60 made-up songs and a service of 12 of
them, then starts a headless Opal with a 1920 × 1080 output. It goes round
the service quickly until the time is up:

- each item goes live, and its slides are stepped through (sometimes one
  back);
- every fourth round, the output is blanked (black, the background or the
  logo) and unblanked;
- every fifth round, an alert comes and goes;
- every third round, the library is searched;
- every tenth round, a song is changed and the change undone;
- every 25th round, the panels are rearranged;
- every other round, the output is captured as a screenshot, which draws
  the slide on the GPU. Without a GPU, this step is skipped.

Every action is a command through the core, as the interface's and MCP's
are.

## Passing

The run passes when all three hold:

- **No command failed.**
- **Slide changes stayed quick:** 99 in 100 under 50 ms.
- **Memory settled:** after warming up (the first tenth of the run, or one
  minute at most), memory in use grew by no more than 64 MB. This compares
  the middle of the first three readings after warming up with the middle
  of the last three.

The report gives the counts, slide and screenshot timings and memory at the
start and end, and lists the first errors if there were any. The command
exits with an error when the run fails.

A six-second run is part of the test suite.
