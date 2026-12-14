# Opal Presenter

Presentation software for churches: songs, Bible passages, slides, images, video, presentations and countdowns, on an audience screen and a stage display.

Opal Presenter is written in Rust and runs on macOS (Apple Silicon),
Windows and Linux. It is free software under the
[Mozilla Public Licence, version 2.0](LICENSE).

## Highlights

- **A library you own.** A library is a folder of readable files. Keep it in
  Dropbox, OneDrive, iCloud, Syncthing or on a network drive. Send any song,
  slide set or service as a single file.
- **Song arrangements.** Keep several arrangements of a song together, such as a short version or a bilingual one.
- **Looks right on every screen.** Themes fit any aspect ratio and size, from
  4:3 projectors to ultrawide LED walls, without stretched or cut-off text.
- **Multiple outputs.** An audience screen, a stage display for the band, and fill and key outputs for a vision mixer.
- **Bring your library with you.** Import songs, Bibles, themes, media and services from OpenLP, songs from EasyWorship, and songs in OpenLyrics, ChordPro and other formats.
- **Bibles offline.** Download openly licensed translations or import Bible
  files. Passages fit themselves onto slides.
- **Every kind of media.** Pictures, video, sound, live camera feeds, web
  pages, countdowns and clocks.
- **Presentations.** Show PowerPoint, Keynote, LibreOffice Impress and PDF files from the service.
- **Loops.** Play a set of items one after another, such as notices before
  the service.
- **CCLI and SongSelect.** Keep a song usage report for your licence, and
  import songs from SongSelect.
- **OBS.** Switch scenes when something goes live, and show the live words
  in your stream.
- **Plugins.** Add commands, menus and integrations.
- **MCP server.** Everything you can do in Opal can also be done through MCP,
  from this computer or others on your network.

## Download and install

Download the installer for your computer from the
[latest release](https://github.com/tbc-productions/opal-presenter/releases/latest):

| Computer | File |
|---|---|
| Mac with Apple silicon (M1 or later) | `…-macos-arm64.dmg` |
| Windows 10 or 11 | `…-windows-x64-setup.exe`, or `…-windows-x64.zip` to run without installing |
| Linux | `…-linux-x86_64.flatpak` |

The installers aren’t signed yet, so your computer warns you before it opens
them:

- **Mac:** Open the `.dmg` and drag Opal Presenter into Applications. Open
  it, and when macOS says it can’t check the app, choose Done. Then go to
  System Settings › Privacy & Security, scroll down, and choose Open Anyway
  next to Opal Presenter.
- **Windows:** If SmartScreen says it protected your PC, choose More info,
  then Run anyway. The installer needs no administrator rights.
- **Linux:** Run `flatpak install --user Opal-Presenter-*.flatpak`. Flatpak
  downloads the runtime it needs from Flathub.

## Building

You need [Rust](https://rustup.rs). The toolchain version is pinned in
`rust-toolchain.toml` and installs automatically.

```sh
cargo run -p opal-presenter     # run the app
cargo xtask ci --changed        # check the crates your branch changes, as CI does
```

## AI disclosure

Opal Presenter was developed with the help of Claude, an AI coding tool.

Opal can optionally use a local language model to format lyrics when
importing songs. It’s off by default.

## Documentation

- [Architecture](docs/architecture.md)
- [Library item format](docs/format/library-item.md)
- [Building with GStreamer](docs/gstreamer.md)
- [Packaging](packaging/README.md)
- [Making plugins](docs/plugins/README.md)
- [Contributing](CONTRIBUTING.md)
- [Code of conduct](CODE_OF_CONDUCT.md)
- [Reporting a security problem](SECURITY.md)
- [Contributor guidance](AGENTS.md)
