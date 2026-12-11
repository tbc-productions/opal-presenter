# Building with GStreamer

Video and sound use GStreamer, behind features that are off by default
(`opal-media/gstreamer` and `opal-output`'s `video` feature). Without them,
building needs only Rust and a C toolchain. The installers bring their own
GStreamer: `cargo xtask dist` downloads it, so none of this is needed to
package Opal.

gstreamer-rs finds GStreamer through `pkg-config`. Install the development
files and enough plugins for `playbin3` to decode H.264.

## macOS

Either of these works:

- Homebrew: `brew install gstreamer pkgconf`. The formula includes the base,
  good, bad and ugly plugins and libav.
- The official framework installers (runtime **and** development `.pkg`) from
  gstreamer.freedesktop.org, then
  `export PKG_CONFIG_PATH=/Library/Frameworks/GStreamer.framework/Versions/1.0/lib/pkgconfig`.
  The macOS installer bundles this copy.

Homebrew's GStreamer prints warnings about duplicate Objective-C classes.
They are harmless. The first run builds GStreamer's plugin registry, which
takes a minute or two.

## Linux (Debian and Ubuntu)

```bash
apt-get install -y pkg-config libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev \
  gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-plugins-bad \
  gstreamer1.0-libav
```

## Windows

Install the official MSVC x86_64 **runtime** and **development** installers,
make `pkg-config` available (for example `choco install pkgconfiglite`), and
set:

```powershell
$env:PKG_CONFIG_PATH = "C:\gstreamer\1.0\msvc_x86_64\lib\pkgconfig"
$env:PATH = "C:\gstreamer\1.0\msvc_x86_64\bin;$env:PATH"
```

## Checking

```bash
cargo clippy -p opal-output --features video --all-targets -- -D warnings
```

## Tests without a GPU

`opal-render`'s GPU tests need a GPU adapter. Without one they print
`SKIPPED: GPU tests need a GPU adapter and none was found` and pass. On
Linux, Mesa's software Vulkan driver (`mesa-vulkan-drivers`) and fonts
(`fonts-dejavu-core`) let them run. The screenshot parts of `opal-output`'s
and `opal-mcp`'s tests check for `output_unavailable` instead. The MCP test
listens on 127.0.0.1, so it needs loopback networking.
