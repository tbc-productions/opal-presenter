# NDI in and out

Status: agreed 2026-12-15. Phases 1–3 are merged; phase 4 is built on branch `ndi-phase-4`.

NDI® is a built-in integration, like OBS and Remote access. It is off by default and appears in **Settings › Integrations** with its own page. When it is on, Opal can:

- **receive** an NDI source as a live feed, both as an item and as a theme background;
- **send** the audience picture and the stage display, each as an NDI stream of its own, with sound.

It isn't an added plugin. Plugin code is sandboxed WebAssembly: it has no native libraries, a 64 MiB memory limit and a 5-second limit per call, so it can't load the NDI runtime or move frames. Everything goes through `opal-api` commands as usual, so the interface, shortcuts, MCP and plugins can all turn NDI on, choose sources and configure the stream.

## Runtime and licence

- Opal never bundles the NDI runtime; people install it themselves, as `docs/architecture.md` already says. Opal loads it at run time: to read its version when `ndi.status` is asked, and through GStreamer's plugin to send and receive. Without the runtime, nothing NDI-related loads.
- We use GStreamer's `ndi` plugin from gst-plugins-rs (MPL-2.0), not a crate of our own. It provides `ndisrc`, `ndisrcdemux`, `ndisinkcombiner`, `ndisink` and a device provider for discovery. It loads libndi itself through `NDI_RUNTIME_DIR_V6`, then `NDI_RUNTIME_DIR_V5`, then the system path. The plugin is in the official GStreamer installers we bundle (macOS and Windows) and in Homebrew's GStreamer. Debian has no package for it, so on Linux NDI depends on the person having it.
- NDI is behind the existing `video` feature. Builds without GStreamer don't offer NDI at all, and CI is unchanged.
- **Status** (`ndi.status`): whether Opal found the runtime and its version, or what's missing (the runtime, or GStreamer's NDI plugin). The page links to the runtime downloads (`ndi.link/NDIRedistV6`, `ndi.link/NDIRedistV6Apple`) and, on Linux, to the SDK.
- **Branding**:
  - Write "NDI®" with the ® on its first use on a page.
  - The About box adds "NDI® is a registered trademark of Vizrt NDI AB."
  - A link to ndi.video goes on the NDI page and in the user guide.
  - "NDI" is never part of Opal's own name.

## NDI in: a live feed source

- **Model**: a live feed (`kind: camera`) gets a third kind of source, `ndi`: the source's name as NDI lists it, such as `STUDIO-PC (Camera 1)`. `check_camera` then requires exactly one of `device`, `url` or `ndi`. A theme's feed background gets an `ndi` layer prop alongside `device` and `url`. The library item format doc is updated, and unknown fields are still kept.
- **Discovery**: a GStreamer `DeviceMonitor` for `Source/Network:application/x-ndi`, on the same thread and timeout as cameras. `output.list` gains `ndi_sources` beside `cameras`. Sources come and go, so the list refreshes the same way cameras' does.
- **Playback**: `VideoSource::play_ndi` / `preview_ndi` run `ndisrc ndi-name=… ! ndisrcdemux`. Video goes to the existing `video_sink()` / `interface_sink()`, and sound goes to `sound_sink()` when the feed's `audio` is on. Everything downstream (Preview, Live, backgrounds, editors showing the feed) works unchanged. A source that disappears shows the same "can't be reached" state as a stream.
- **Interface**: the Add a live feed dialog's **From** gets **NDI source**: a list of what's on the network, with a typed name allowed for a source that isn't running yet. When NDI is turned off, an NDI feed shows "Turn on NDI in Settings › Integrations" instead of its picture, and the source option isn't offered.

## NDI out: a stream without a window

- **What it is**: two outputs with no window, `ndi-audience` and `ndi-stage`. The interface calls them the **Audience stream** and the **Stage display stream**. Each follows its kind of output: the audience stream gets the slide, blanking, alerts, video and transitions, and the stage stream gets what a stage display shows. Each is turned on separately, and both are off at first. Neither depends on screens being connected. They work without any screen used for the audience or a stage display.
- **Rendering**: a new render-thread mode with no surface. Each frame it composites into an offscreen target, as screenshots already do (`readable_target` / `Readback`), double-buffered so reading back never stalls. It is paced by its own timer at the chosen frame rate, not by a monitor's refresh. Frames go as BGRA into an `appsrc ! ndisinkcombiner ! ndisink`. Sound from the live player is split (a `tee` beside the audio device) into the combiner's audio pad, as F32 interleaved.
- **Settings**: each stream has its own, kept in `settings.json` under `ndi`. They travel with exported settings. Whether NDI and each stream are on stays with each computer.

  | Setting | Values | Default |
  |---|---|---|
  | Name | text: what other apps list, after the computer's name | `Opal Presenter – Audience` / `Opal Presenter – Stage display` |
  | Resolution | Same as its screen, 1280 × 720, 1920 × 1080, 3840 × 2160 | 1920 × 1080 |
  | Frame rate | 25, 29.97, 30, 50, 59.94, 60 | 30 |
  | Transparent background | On or off. Sends alpha (straight) so a vision mixer can key the words over cameras: themes' backgrounds aren't drawn, as with the existing `keying` | Off |
  | Sound | On or off: the live media's sound | On for audience, off for stage |

- **Existing output settings**: each stream is an `OutputId`, so `output.set_theme`, `output.set_safe_area` and the rest already apply to it. A lower-thirds theme just for the stream needs nothing new.
- **Interface**: the NDI page has a toggle row for each stream (the default row: icon, title, the name other apps see, On/Off), with its settings below it, disabled while it is off. The Live panel's status shows when the audience stream is sending.

## API

| Id | Kind | Does |
|---|---|---|
| `settings.set_ndi` | command, edit | Turns NDI on or off. |
| `ndi.status` | query, read | Whether the runtime was found, its version, and whether NDI can be used (GStreamer's NDI plugin loaded). Phase 3 adds each stream's state. |
| `ndi.open_website` | command, control | Opens ndi.video, or the runtime's download for this computer. |
| `output.set_ndi` | command, control | A stream's settings above (`output`: `ndi-audience` or `ndi-stage`); `on: false` stops sending. |
| `output.list` | query (changed) | Gains `ndi_sources`. |
| `library.add_live_feed` | command (changed) | Takes `ndi` beside `camera` and `url`. |
| `ndi_settings_changed` | event | NDI was turned on or off (phase 3: a stream's settings changed). |

## Phases

1. **Integration shell**: the NDI row and page in Integrations, `settings.set_ndi`, `ndi.status` with runtime detection, the About line, user guide section, and design boards.
2. **NDI in**: model and validation, discovery, playback and Preview, the feed dialog, feed backgrounds, and tests with a fake source (`videotestsrc ! ndisink` when the runtime is present; otherwise skipped, as Aqua-only tests are).
3. **NDI out**: the windowless render-thread mode, readback and pacing, `ndisink`, `output.set_ndi`, and both streams' settings.
4. **Sound and transparency**: the live player's audio on the stream, alpha, and checking the frame budget with both streams at 4K60.

Each phase is one branch and one pull request. Mockups for phases 1–3 start on their own canvas, and go to `opal-design` once agreed.

## Done in phase 2

- GStreamer remembers a plugin that failed to load, so Opal loads the NDI plugin again once the runtime is there.
- A runtime in the SDK's folder on macOS is passed to the plugin through `NDI_RUNTIME_DIR_V6` when Opal starts.

## Done in phase 3

- Each stream is an output with no window (`Placement::Stream`): its render thread draws at the stream's rate into a readable texture, reads up to three frames back at once, and drops a frame rather than queue more.
- The sender (`opal_media::NdiSender`) is `appsrc ! ndisink`, with frames timestamped from the rate. A frame the network can't take is dropped.
- A stream set to "Same as its screen" follows the main output's (or the stage display's) monitor, and opens again when that moves; with no screen it is 1920 × 1080.
- The stage stream gets the stage display look, as a screen given the stage role does.
- The Live picture's label reads "Live · NDI" while the audience stream is sent.

## Done in phase 4

- **Transparent background** gives the stream the fill look (`keying: fill`), so no backgrounds are drawn, and the compositor writes straight alpha (a fade to black fades to transparent). Turning it off takes the fill look away again.
- **Sound**: what plays live (its video, sound, live feed or song track) hands a copy of its sound, after its volume, through a `tee` to each stream sending sound, as 48 kHz stereo F32. Pictures and sound are stamped as they reach the stream, on the same clock, and go through `ndisinkcombiner`. A stream holds at most half a second of sound and drops the rest.
- Media that started playing while NDI was off isn't heard on the streams until it plays again.
- Not done: checking the frame budget with both streams at 4K60 needs the runtime.

## Open

- NDI playback and sending haven't been tried with the runtime yet: the tests that need it are skipped on the machines used so far.

## Decided (2026-12-15)

- NDI is a built-in integration, not an added plugin.
- Version 1 sends two streams: audience and stage display.
- Each stream is turned on on its own; both start off.
- Default names: `Opal Presenter – Audience` and `Opal Presenter – Stage display`.
- Transparent background is a setting, off by default.
- The interface says "NDI stream" ("Audience stream", "Stage display stream").
