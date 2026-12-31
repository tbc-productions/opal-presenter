# Architecture

How Opal Presenter is put together.

## Goals

- **Fast and dependable.** Outputs never stutter or go blank when the
  interface is busy, and keep the last frame if it crashes.
- **Intuitive.** A service can be run without training. Every action is also
  in the search (Cmd/Ctrl+K).
- **Portable data.** A library is a folder of readable files. Anything can be
  shared as one file and looks the same elsewhere.
- **Automatable.** Every feature works through MCP as well as the interface.
- **Cross-platform.** macOS (Apple Silicon, 13+), Windows 10 22H2+ x64, and
  Linux (Wayland and X11).

## The command bus

Every user-visible action is a typed `Command` (changes something) or `Query`
(reads something) defined in `opal-api`. State changes are announced as
`Event`s.

```
 Slint UI ─┐
 Shortcuts ┤                ┌──────────────┐  Events  ┌─ UI updates
 Menus ────┼─ Command/Query ─▶│  opal-core   │─────────▶├─ Outputs
 Palette ──┤                │ (one writer) │          ├─ MCP /events
 MCP ──────┘                └──────────────┘          └─ Autosave
```

- `opal-core` runs a single-writer actor (one tokio task). Nothing else
  mutates application state, so the UI and MCP never race. Handling a
  command is synchronous and never waits on IO.
- Each command or query is declared once, in `crates/opal-api/src/commands.rs`,
  with metadata: a stable id (`live.next_slide`), a Fluent message for its
  title (with a `.description` attribute), its scope (`read`, `control` or
  `edit`), whether it can be undone, and default shortcuts. Its payload derives
  a JSON Schema.
- That definition produces the `Command` and `Query` enums and a registry
  of everything with its schemas. Menus, shortcuts, the command palette, MCP
  tools and documentation are generated from the registry. A checked-in
  schema snapshot shows every change to the contract.
- Tests fail the build if any command lacks its Fluent text, an MCP mapping or
  a UI binding (the last two through `Registry::uncovered`, in
  `crates/opal-mcp/tests/coverage.rs` and `crates/opal-ui/tests/coverage.rs`).
  A command has an MCP mapping when exactly one generated tool offers it,
  with the registry's argument schema. It has a UI binding
  when the command palette can run it: its title and description resolve,
  the palette knows how to ask for every required argument (a choice list, a
  number, text or JSON, each with a `palette-arg-*` label), and its default
  shortcuts can be typed and shown.
- Keyboard shortcuts come from the registry's defaults: the operator and
  output windows turn each key press into the registry's notation
  (`Mod+Shift+Z`) and run the command it names. Only Cmd/Ctrl+K, which opens
  the palette, is not a command.
- List keys (`opal_api::LIST_KEYS`: `list.next`, `list.remove` …) are the
  Service panel list's keys while it has the keyboard. They are not
  commands: the list moves its own selection, and any change runs a command
  for the chosen entries (`service.move`, `service.remove`,
  `service.set_entry`, `service.expand`). They have ids and defaults, so
  Settings › Shortcuts lists them and `settings.set_shortcuts` changes them.
  A list key wins only while its list has the keyboard; other keys go on to
  the window's shortcuts.
- Every successful command returns a receipt: the new state revision and the
  events it caused. Revisions go up by one per change, and every broadcast
  event carries the revision it produced, so a subscriber that falls behind
  can re-read the state and carry on. A command's result schema describes
  each receipt event only as an object with a `type`; the full event union
  is written once, as the schema document's `event` entry, not once per
  tool.
- Undo covers edits only. Moving between slides and blanking are not
  recorded.
- The core reaches what it does not own (output screenshots, connected
  monitors, and later media and presentations) through port traits that
  other crates implement. Port calls run outside the actor, so a slow
  capture never holds up the next slide. A command that needs a fact only a
  port knows (`output.set_monitor` needs the monitor to exist) is checked by
  the handle before it reaches the actor.
- The core owns the operator window's panel layout too (`layout.*` commands,
  `layout_changed` events), so assistants can rearrange panels. The core
  does no IO: the interface saves layouts per screen arrangement on
  `layout_changed`, and restores one with `layout.restore` when the screens
  change.

- **The library lane.** The library's commands (`library.*`) read and write
  files, so the actor does not handle them. A second thread in `opal-core`
  owns the open library (`opal_library::Library`) and handles them one at a
  time, as the library folder's only writer. It hands its events and undo
  records to the actor, which stamps them with a revision, records them in
  the one history and broadcasts them. Undo and redo go
  through the lane too, to stay in order with library changes: the actor
  undoes a live change at once and hands a library change to the lane, which
  writes the files back. A library undo is refused, changing nothing, if a
  file was changed outside Opal since. Opening another library drops the undo
  steps of the one before. The lane also watches the open library's folder
  (`notify`, debounced) and announces changes made outside Opal as events
  with `external: true`.

### The contract

- **One declaration per command.** Commands and queries are declared in one
  macro invocation in `opal-api`. It generates the payload type, its JSON
  Schema, the `Command` or `Query` variant, the metadata and the registry
  entry. The core handles commands in a `match` with no wildcard, so a new
  command does not compile until it is handled.
- **Stable ids.** Ids are `area.action` in `snake_case`, such as
  `live.next_slide`. They are never renamed once released. The area groups
  MCP tools. The Fluent message for a command is derived from its id
  (`command-live-next-slide`), with the title as its value and the help text
  as its `.description` attribute.
- **Scopes are ordered.** `edit` grants `control`, which grants `read`.
  Queries need only `read`. Scope checks happen where a caller enters (MCP
  and the CLI, through `Registry::parse`); the interface is trusted.
- **Wire format.** Arguments are a JSON object (`null` is accepted as `{}`),
  and unknown fields are rejected. Results travel in an envelope:
  `{"status": "ok", "result": ...}` or
  `{"status": "error", "error": {"code", "details", "message"}}`. The code is
  a stable `snake_case` name, the details are typed fields, and the message is
  English for logs and assistants. The interface shows the Fluent message
  `error-<code>`, whose variables are the detail fields.
- **Receipts and revisions.** A successful command returns the new state
  revision and the events it caused. Commands that change nothing (moving
  forward on the last slide, blanking when already blank) succeed with no
  events, so a stray key press never shows an error. Events are broadcast with
  their revision.
- **Undo covers edits only.** Only commands marked `undoable` are recorded,
  each with the state before and after the change. Live navigation and
  blanking are not undoable.
- **Indexes are zero-based** everywhere in the contract.
- **Ports.** The core defines traits for what it needs from other crates (the
  output port for screenshots first). Calls through them run outside the
  actor, with a timeout.

## Workspace layout

| Crate | Responsibility |
|---|---|
| `opal-model` | Pure data types: items, variations, the layered theme model, services; the canonical file form, migrations, validation, chords, variation and style resolution, and theme layout. No IO. |
| `opal-api` | `Command`, `Query` and `Event`, scopes, errors and schema export. |
| `opal-library` | Item files, migrations, atomic writes, the file watcher, sync-conflict detection, library files (pictures, video, fonts, kept under their own names) and their index by hash, the SQLite (FTS5) search index, and `.opal-pack` export and import. |
| `opal-core` | The core actor: dispatch, undo and redo, the preview and live state machines, timers and clocks, autosave. |
| `opal-render` | The GPU renderer: library content and themes to scenes, rich text layout, the per-slide layer cache, filters, transitions, render targets and readback. |
| `opal-output` | Output windows (one per screen), a render thread per output, the stage display, and fill and key outputs. |
| `opal-media` | GStreamer playback, live and preview audio devices, cameras, network streams, and NDI in and out. |
| `opal-docking` | Dockable panels: the split and tab tree, layout solver and saved layouts. |
| `opal-fluent` | Fluent (WinUI 3) controls for Slint, with no Opal words, icons or colours, so other apps can use them: theme tokens, the icons they draw, fields, pickers, info bars, dialogs, tables and the ribbon, a Slint library imported as `@opal-fluent/…`, and `install!`, which fills their shared words and helpers in a window. It has its own repository ([tbc-productions/opal-fluent](https://github.com/tbc-productions/opal-fluent)), with a gallery of every control, and Opal pins it by tag. |
| `opal-ui` | The Slint operator interface: its logic in Rust. |
| `opal-ui-slint` | The operator interface’s Slint files (`ui/`) and their icons, compiled to Rust and re-exported by `opal-ui`. Kept apart so changing `opal-ui`’s Rust doesn’t recompile the generated code. |
| `opal-present` | PDF rendering, conversion of presentations to images, and live control of PowerPoint, Keynote and Impress. |
| `opal-pptx` | Reads PowerPoint (`.pptx`) files without PowerPoint: their slides in show order, which are hidden, which wait for a click, each slide's speaker notes, and each slide's shapes, text, pictures and tables ready to draw, with the fonts the file carries. It draws nothing and knows nothing of the library. |
| `opal-pptx-draw` | Draws the slides `opal-pptx` reads: each one as a vello scene at any size, laid out with the renderer's fonts and text. `opal-render` knows it only as a slide that draws itself (`Drawn`). |
| `opal-web` | Web page items and the SongSelect sign-in window. |
| `opal-bible` | Bible files (OSIS, Zefania, OpenSong, USX, USFM, JSON, CSV, SWORD and WordProject), reference parsing, search, and downloads of freely licensed translations from fetch.bible. |
| `opal-import` | Importers for other programs and formats, one module per format (OpenLyrics, ChordPro, SongSelect, OpenSong, SongShow Plus, EasyWorship and OpenLP). Each turns source files into `opal-model` items plus a report of warnings, skipped items and assets; source fields with no core field go to `opal.import:` metadata. It also writes songs as OpenLyrics. See [the importers](format/importers.md). |
| `opal-integrations` | OBS control and CCLI usage reporting. |
| `opal-lm` | The optional language model that tidies songs read from copied text (`library.prepare_song`). Off unless turned on; then it downloads llama.cpp's server and, unless a model file of the user's own is chosen, Phi-4-mini into `<data>/language-model`, each pinned by size and SHA-256. The server runs on this computer only (127.0.0.1, a random port and key, below normal priority, on the CPU while anything is live) and stops after five idle minutes. Every answer is checked against the source: details are copied from the lines the model names, and a line's words may change only in punctuation, capitals and spelling. |
| `opal-mcp` | The MCP server, the `/events` stream, and token authentication. |
| `opal-dirs` | Where Opal keeps its settings, data and caches on this computer. |
| `opal-crash` | Crash reports: a panic hook that writes each panic (problem, place, stack, version) to `<data>/crash-reports`, `guard` and `guard_future` to catch panics where the windowing system calls in, and the unread and seen reports (`app.crash_reports`, `app.show_crash_report`, `app.dismiss_crash_reports`). |
| `opal-i18n` | Fluent translations, Australian English by default. |
| `opal-spell` | Spell checking with the computer's own checker: NSSpellChecker on macOS, the Windows spell checking API, and Enchant 2 on Linux (loaded at run time, so a computer without it has no spell check). Checks on its own thread; Opal decides which words are checked, the same everywhere. The core reaches it through a port (`spelling.languages`, `spelling.ignore`, `spelling.learn`); the text fields share the same checker. |
| `opal-guide` | The user guide: the Markdown pages in `docs/user-guide`, built into the app and written out as HTML to open in the browser (`app.open_user_guide`, `cargo xtask user-guide`). |

Binaries live in `apps/`:

- `opal-presenter` is the desktop app.
- `opal-cli` runs headless tasks (validate, import, reindex, export, render to
  PNG) and doubles as the test harness.
- `opal-mcp-stdio` bridges local MCP clients that speak stdio to a running app.

`xtask/` holds project automation (`cargo xtask ci`, `cargo xtask dist`), and
[packaging/](../packaging/README.md) holds installer definitions.

## Rendering

Slides are drawn natively on the GPU, with no browser engine, HTML or CSS.

1. **Theme to scene.** The item's theme is laid out for the output
   (`opal_model::theme::lay_out`, below): master, and the item's, section's
   and slide's changes, then styles on each run.
2. **Text layout.** parley shapes and wraps text, handles font fallback and
   right-to-left scripts, and fits text to its box.
3. **Drawing.** vello draws each layer into a GPU texture. Textures are cached
   per slide.
4. **Transitions.** A wgpu compositor blends cached textures for fades, pushes,
   zooms and video backgrounds.
5. **Targets.** The same frames feed every output window, the stage display,
   NDI, the previews in the interface, and screenshots for MCP and tests.

Each output presents from its own render thread, so screens with different
refresh rates never hold each other up. Animation is timed from presentation
timestamps, not frame counts. wgpu does not report them yet, so for now it is
timed from when each frame is expected to reach the screen ([output rule 10](#output-rules)).

The interface and the renderer share one wgpu device. The live and preview
monitors in the interface show the renderer's textures directly, without
copying. The only webview is the web page item, which is laid over the
output window and never draws slides.

### Web pages

A web page item (`opal-web`) is shown in the system web view (WebKit on
macOS, WebView2 on Windows, through wry) as a child of each audience
output's window, covering its slides until something else goes live. Stage displays show the item's empty slide instead. Blanking hides the
page and keeps it loaded.

The page never passes through the renderer, so to show it in Live each
output with a page pictures it about 20 times a second, 960 pixels across. The pictures are uploaded off the window thread
into frames like a video's, and the render thread draws them as the shown
slide's background (`Command::Page`), so Live and screenshots show the
page, video included. The slot is set and cleared with the page, ahead of
the slide that comes with it. On macOS `WebKit` takes the pictures
(`takeSnapshot`, some 7 ms each at that size); a picture not back within a
second is asked for again, since it sometimes never answers. Windows doesn't picture pages yet, so Live there shows
the empty slide. A page may only go to `https` or `http` addresses
and cannot open new windows. Web views belong to the window thread, so the
output system keeps them there, not in its registry. Linux needs WebKitGTK
on the build machines; until then a web page there says it can't be
shown.

The SongSelect window (Songs › New › From SongSelect…) is CCLI's site in a
web view, a native child view over a Slint window under Opal's info bar. On
a song's page the bar says how to download it; after a download it reports
the import (a success hides after a while, an error stays until
dismissed). The site changes pages without loading new ones, so Opal
checks the address a few times a second. On macOS
the web view's user agent includes the installed Safari's version, which
`WebKit` leaves out and the site requires. The user signs in and downloads
songs as in a browser. Each download is saved in the app's cache folder,
imported with `library.import`, then deleted. Opal reads nothing else from
the site and never stores the sign-in; the web view's own store keeps it.

### Drawing themes

A theme slide (`opal_render::theme`) is drawn in two parts, so a
transition within one theme leaves the background still:

- the **backdrop**: the theme's background colour and every layer below
  the first one that holds text. Slides whose backdrops match share one
  backdrop slide, so each output caches it once and the compositor sees the
  same picture on both sides of a transition. The backdrop layers' filters
  apply to the whole backdrop when it is cached;
- the **foreground**: the text layer and everything above it.

Both are `Slide`s carrying a `SlideTheme` (the theme, the item and slide it
is drawn for, and which part). They are laid out with
`opal_model::theme::lay_out` at each output's size, so anchors, safe areas
and relative units suit every screen shape. Text placeholders map to the slide's text (`lyrics`,
`secondary`), the item's title, the copyright footer (Fluent lines from
`theme.ftl`), the slide number or the layer's own words, each fitted in its
layer's box with the placeholder's formatting as the base for run marks.
Shapes (solid, linear and radial paint), images (PNG and JPEG from the
library's assets, placed with the layer's fit and focal point), groups,
opacity and blend modes are drawn with vello.

`build_deck` turns an item's resolved slides into theme slides: the
theme's style overrides apply to runs, words that don't fit flow onto more
slides before text shrinks (at optional breaks, then between lines, measured
in the lyrics placeholder's box; `deck_flow` says where), one size is shared
across the item when the placeholder asks, and slides are numbered. The core
asks its text port (`TextFit::flow`) where to cut when an item is shown, so
every list, output and Next/Previous sees the same parts.

A text layer's shadow is drawn with its own colour, offset and blur (the blur
as soft copies spread around the offset), and letter spacing and justified
lines go to the text layout.

Not drawn yet: filters on foreground layers and video layers (M5).

**Live.** When an item is loaded live, the core asks the open library for its
styles and its theme, chosen by the theme rule (`Library::theme_in`: the
service entry's own theme, the item's own, the service's, the library's
Bible theme for scripture, the library's default, then Opal's built-in
theme, with the computer's theme level leaving some out; see
[Which theme applies](format/theme.md#which-theme-applies)). The item
keeps what chose its theme (`ThemeInputs`); when the theme level changes
(`settings.set_theme_level`) the core chooses again for Preview and Live
and swaps the themes in place on the same slides (`Message::Retheme`). The
theme travels with the item to the outputs, which build the item's theme slides once per item
(`build_deck` without splitting, since the core does not measure text) and
set each output's transition from the theme before showing a slide. The
library's default and Bible themes are saved in its manifest
(`library.set_default_theme`, `library.set_bible_theme`); the
CCLI licence number for the footer is a setting on this computer
(`settings.set_ccli_licence`, kept in `settings.json` in the settings
folder), never in a library.

**Preview.** Before an item goes live it can wait in Preview
(`preview.load_entry` for a service entry, `preview.load_item` for a library
file): the core resolves it exactly as for live, without opening a
presentation's app, and keeps its deck apart from the live one, with the
slide chosen there (`preview.go_to_slide`). `preview.go_live` replays the
live commands for it (`live.go_to_entry` or `live.load_item`, then
`live.go_to_slide`), so it also marks the service entry live and logs CCLI
use. The interface draws the chosen slide as the main output would, through
a deck builder the app hands it (the outputs crate builds decks and depends
on the interface). Preview keeps its own count of the chosen slide's
animation clicks (`preview.next_slide`, `preview.previous_slide`), and the
interface plays them, and the transition a slide comes in by, with the
outputs' own code, handed over the same way. In the interface, clicking a service entry or choosing a
song or slides item previews it; double-clicking a service entry previews
it whatever that setting says, and Return sends it straight live.

The same file remembers the library folder open last, the last service file
opened or saved with it, and the service files opened or saved lately
(Recent services), and the app reopens both when it starts, unless
`settings.set_reopen` says to start empty. `--no-save` leaves the settings
file and the autosaved service alone.

### Slides and rich text

A slide (`opal_render::Slide`) is the main text and an optional second
language over a placeholder style (`SlideStyle`: font, size relative to the
canvas height, line height, box, alignment, colour, outline and shadow).
Without a theme, that style is the whole look; with one, it is built from
the theme's placeholder.

- **Content.** `opal_render::content` builds slides from an item's resolved
  variation (`Item::resolve`). Each text run's formatting comes from
  `opal_model::style::resolve_marks`, highest first: the run's own marks, the
  theme's override for its style, the library's style (or the item's
  fallback copy), then the placeholder. Theme overrides are passed in as a
  map, empty until M3. Optional breaks inside a slide are taken out of its
  lines by `Item::resolve` and reported as split points
  (`ResolvedText::breaks`), for text fitting to use. A mark that cannot be honoured (a colour that does not
  parse, a font that is not installed) is dropped, so text always renders.
- **Layout.** Each block is one parley layout in which every span carries its
  marks: weight, slant, size, font family (tried before the placeholder's,
  which catch missing fonts and glyphs), underline, strikethrough, colour and
  highlight; superscript and subscript are parley baseline shifts at a
  smaller size. Fonts without a bold or italic face are emboldened or slanted.
  The second language is a smaller, italic block under the first, and both
  are fitted together.
- **One canvas.** Text is laid out on a canvas 1000 units high,
  with unrounded metrics, and placed on the output with a transform, so a
  slide breaks its lines in the same places and keeps its proportions at
  every resolution of one aspect ratio.
- **Fitting** (`opal_render::fit`). A `FitSpec` (fixed, shrink to fit or
  fill box, between a minimum and maximum size) fits text to a `TextFrame`
  (a box in canvas fractions, with vertical alignment). Blocks are shaped
  once at the style's size and cached; the size search only re-breaks
  lines at a proportionally scaled width, so a new output size costs about
  40 µs for a 12-line lyric. Text that would need to be smaller than its
  minimum is drawn at the minimum and reported (`FitOutcome::below_min`).
  **Balanced lines** (on by default) give each wrapping paragraph the
  narrowest width that keeps its line count, which removes orphans; typed
  line breaks are kept and balancing never overflows the box. A `SizeGroup`
  gives an item's slides one shared size per aspect ratio.
- **Chords** are hidden on audience outputs. Stage displays show them above
  the lyrics: each is placed over the character it precedes, found with a
  parley cursor so wrapped lines carry their chords, and moved right when
  it would overlap the chord before it. `SlideLook::notation` names them in
  the computer's chord notation (`opal_model::Notation`: English, German
  `H`/`B`, or neo-Latin `Do Re Mi`); files always hold English names. The
  output link reads the notation from the settings and builds its decks
  again on `chords_changed`.
- **Optional breaks** (`opal_render::split`). `Slide::from_resolved` takes
  a slide's optional breaks from `ResolvedText::breaks` into
  `optional_breaks` (line indices); breaks the author forced are separate
  slides already. Splitting comes before shrinking:
  `split_to_fit` splits a slide that does not fit at its style's size at
  as few breaks as make every part fit at that size, on every output size
  given, so all outputs show the same parts. Only when no split manages
  that does text shrink, splitting no more than it takes to stay within
  95 % of the largest size any split allows. Among equally few splits it
  takes the largest smallest text, then the most even parts. `split_item`
  does a whole item; with one size across the item, the parts count as
  slides of the item and share one size. The second language splits at the
  same lines (proportionally if it has a different number).
- **All caps and small caps** (`opal_render::caps`, a run's `caps`, from
  the model's `caps` mark). All
  caps changes the text, with the block's `language` deciding the
  exceptions (Turkish and Azerbaijani dotted İ, Greek capitals without
  accents). Small caps use the font's OpenType `smcp` (and `c2sc` for all
  small caps) when its GSUB table has them; otherwise the block is shaped
  again with capitals at 72 % of the size. Chords stay over their letters
  when casing changes the text's length.
- **Fonts** (`opal_render::fonts`). System fonts come through fontique.
  Inter, Noto Sans and Source Serif 4 are bundled (OFL-1.1; licences in
  `crates/opal-render/fonts/`) and tried after a slide's own families.
  Carlito, Caladea and the Liberation fonts are bundled too, and stand in
  for Calibri, Cambria, Arial, Times New Roman and Courier New in a
  presentation where those aren't installed: same letter widths, so lines
  break where they did. `embed_font` loads a theme's
  font into a `FontScope` under a private family name, so two themes with
  different fonts of the same name never clash; a slide's `font_scope`
  picks its theme's fonts. `font_report` lists the font that drew each run
  and where it came from (embedded, bundled, registered or system) and which
  requested families were missing, for the theme editor's "is this font
  embedded?" check. `register_font` adds a file under its own name (the
  tests' public-domain Tuffy, `opal-cli render --font`).
- **Caching.** A slide's cache key hashes everything that affects its
  pixels (text, spans, chords, chord display, style); `SlideCache` keys by
  that and the output size, and compares the slides themselves on a hit.
- **Seams for M3.** `TextLayout::lay_out` keeps the one placeholder
  arrangement (blocks stacked and centred in the style's box).
  `lay_out_in` lays the same content out in any `TextFrame`, which is how
  each of a theme's placeholders will be drawn with its own fitting rules;
  styles get their theme overrides through `ItemStyles::theme_overrides`,
  and `draw_text` draws laid-out text into whichever layer the theme puts
  it in.

**Showing an item live** (temporary until services, M4):
`live.load_item` takes an item file path, a variation and languages. The
core's handle reads the file through its `ItemPort` (outside the actor), the
actor resolves it and replaces the deck, and `live.state` reports the item.
Events carry each slide's plain text; outputs get the formatted slides
from `CoreHandle::live_item`, which changes before the events announcing a
new deck, and fall back to plain text if the two disagree.

`opal-cli render ITEM.opal --out DIR` draws an item's slides to PNGs (with
`--variation`, `--languages`, `--slide`, `--styles`, `--chords`, `--size`,
`--same-size`, `--no-balance`, `--min-size` and `--font-report`; text below
its minimum size is reported). With `--transition NAME` it draws frames of
the transition into each slide from the one before (`--frames`, and
`--test-pattern` for a shared moving background). Golden images of the
example songs at 16:9, 4:3 and 32:9 are in
`crates/opal-render/tests/golden/`, and every transition sampled half-way
and every filter in `tests/golden/effects/`; they use only the bundled test
font, so they match on any machine with a GPU; without one they are skipped.

### Transitions and filters

- **Transitions.** `opal_render::Transition` is a kind (cut, fade, dip
  through a colour, push, slide over, wipe in four directions, zoom in and
  zoom out), a duration, an easing curve and a dip colour. `ScreenState`
  times it from the moment each frame is expected to reach the screen, so it
  looks the same at any refresh rate. Outputs take it with
  `OutputSystem::set_transition`.
- **One pass per frame.** The compositor's shader is a common prelude, one
  `transition(uv, p)` function per kind (the registry in
  `compositor::shader_for`) and a common ending. Each side of a frame is a
  slide layer over a background (`Background`: a colour, video or still
  image). When both sides share a background, only the slides transition over
  it, so a looping video carries on untouched; otherwise each background
  travels with its side. Pipelines for every transition are built when an
  output starts.
- **Filters** (`opal_render::filter`). A `FilterChain` of blur, brightness,
  contrast, saturation, tint, greyscale and vignette is applied once, when a
  layer is drawn and cached (`SlideCache::get_filtered`, `Filters::apply`).
  Colour steps fold into one matrix pass on non-linear values. Blur works in
  linear light with premultiplied alpha, with its radius relative to the
  output height, at a reduced size for large radii. Video backgrounds take
  the cheap steps in the compositor every frame (no blur).
- **Cost** on an M5 Pro: 0.06–0.12 ms of GPU time per composited frame at
  1080p and 0.2–0.7 ms at 4K for every transition; a 4K blur with colour
  steps takes 1–2 ms, once per cached layer.

### Outputs

`opal-output` owns the output windows. `OutputSystem` is a cheap, cloneable
handle that any thread (the core's actor, MCP, tests) uses to open an output
on a monitor, show a slide, blank to black, set the fade duration, show a
video and take a screenshot as PNG. Its methods never wait for the event
loop, so they cannot deadlock the interface.

- **Windows on Slint's event loop.** Output windows are created through the
  bridge in `opal-ui` (`wgpu_bridge`), and their events (keys, resizes, close
  requests) come back through it. On macOS an output covering a monitor is a
  plain borderless window sized to the screen at a level above the menu bar
  and Dock, never a native fullscreen Space; elsewhere it is the platform's
  borderless fullscreen.
- **One render thread per output.** Each owns its surface and compositor,
  takes commands from a channel, and presents every refresh with FIFO
  pacing. Render threads never call winit (on macOS that would make outputs
  wait for the interface), so outputs keep presenting, fades and video
  included, while the interface thread is busy.
- **The submission gate.** wgpu 30 cannot reconfigure a surface while another
  thread submits, so every submission and present goes through one gate, and
  every reconfiguration (an output resizing, or Slint changing one of its own
  windows) closes it first. The bridge hooks bracket Slint's own GPU work.
  At shutdown the gate is forced open before the threads are joined.
- **Slides are drawn once per size.** `opal-render`'s `SlideCache` keeps each
  drawn slide per output size, shared by all render threads; the compositor
  then only blends textures each frame.
- **Monitors come and go.** An output covering a monitor remembers it by
  name and size. When that monitor is disconnected the window is hidden and
  the app is told; when it returns, the output covers it again. Rearranging displays moves outputs
  with their monitors.
- **Screenshots** composite the next frame into an extra offscreen target and
  read it back without blocking the render thread.

`opal-render`'s `HeadlessRenderer` does the same compositing without a
window, for `opal-cli render` and tests.

**Connecting to the core.** Outputs are subscribers on the command bus.
`opal_output::OutputLink` follows the core's events (the live slide,
blanking, which monitor each output covers) and drives the output windows,
and it is the core's output port: screenshots, monitors and output states.
`HeadlessOutputs` does the same without a window, for tests and
`opal-presenter --headless`. The operator window's Live panel shows the main
output through a preview texture its render thread draws into every frame,
on the shared device: exactly what the audience sees, fades included,
without a copy.

**Blanking.** `live.blank` hides the slide from audience outputs in one of
three modes: black (a fade to black over the slide), the theme's background
(the live slide's cached backdrop, so the change is a cross-fade with the
slide's own transition) or the church logo (Opal's built-in logo theme: the
picture, contained in the middle of the safe area, on black). Stage displays
ignore blanking. The logo is a setting on each computer
(`settings.set_logo`): the handle checks the picture and keeps a copy beside
`settings.json`, so it still shows if the original moves; outputs follow
it through `CoreHandle::live_logo`, which changes before `logo_changed` is
sent. With no logo set, the logo mode shows black. The Live panel's status
shows what the audience sees: on air, black, background only or the logo.

**Bible passages.** Bibles are `.opal-bible` files in a library's `bibles/`
folder ([format](format/bible.md)), imported with `bible.import` and listed
with `bible.list`; `bible.passage` finds a reference's verses. The library
lane loads a Bible on first use and keeps the last two. `live.show_passage`
makes the passage into a slides item on the spot (one section per part of the
reference, verses grouped onto slides with their numbers raised, the
reference and the Bible's short name as the title, its copyright line in the
footer) marked `opal:passage`, so the theme rule chooses the Bible theme.
With `second_bible`, the second translation's verses become the item's
translation, shown under the first as a song shows two languages (two Bibles in one language are distinguished by the second's short
name: `en` and `en-web`); both copyright lines go in the footer.

References are read and written as this computer's defaults say
(`opal_core::scripture::VerseStyle`, from `settings.set_defaults`): the
separators between their numbers (`opal_bible::Separators`, each a list of
alternatives whose first is written), and whether books go by the Bible's
own names, the interface language's (`i18n/en-AU/bible-books.ftl`) or
English ones. The handle hands the style to the lane with each Bible query
(`Job::Bible`) and passage (`Job::Passage`); a passage in a service may
choose its own layout style (`opal_api::VerseLayout`).

Unless the style is a verse a slide, the lane makes the item with a verse
on each slide (for Continuous with one Bible, a word on each, so a verse
can run onto the next slide) and marks it; once `with_context` knows its
theme, the handle puts verses together (`scripture::fit_verses`, off the
core's threads) by asking the `TextFit` port whether trial slides fit the
theme's lyrics box at its size. `opal-output` implements the port with
`opal_render::deck_fits`, which prepares slides exactly as `build_deck`
does and measures them with the renderer's text layout at 1920 × 1080. A
verse is never split; one too long for its own slide shrinks as usual.
Without the port (tests, the CLI), verses go two to a slide.

Each passage slide goes by the chapter and verse it starts at (`3:16`):
the passage's marker keeps them by section (`"starts"`, updated when verses
are fitted), and `live.state` and `service.entry_slides` give them as each
section's `tags`, which Preview, Live and the service's slide list show as
the row header in place of the section's key.

**Alerts.** `live.show_alert` puts a short message over audience outputs
(not stage displays), even while blanked: a band across the safe
area at the top, middle or bottom, in this computer's alert style
(`settings.set_alert_style`: colours, opacity, font, size, scrolling,
repeats and time). Frequent messages are saved on this computer (`alerts.save`, kept
in `settings.json`; see [format/settings.md](format/settings.md)) with `<>`
where a name or number goes, filled from `value` when shown. The core's
alert desk (`opal-core/src/alerts.rs`) holds the showing alert and those
waiting: one that hides by itself makes the next wait, one that stays is
replaced, and `live.hide_alert` clears both. Hiding by itself uses the
core's timer, as moving on by itself does; for scrolling words the time is
each crossing (estimated from the words' length and size, for an even
speed) times the repeats. The band is drawn as its
own layer, which the compositor puts over everything after blanking, with
its own 300 ms fade, so the slide underneath neither redraws nor
transitions. Scrolling words are drawn once, on one line, into a texture
just as wide as they need (`SlideCache::ticker`); each frame the compositor
slides it across the band, clipped to it, timed from when the output first
showed that alert, so scrolling never redraws or holds up a slide change.

**Countdowns and clocks.** A countdown item goes live as one slide (the
heading over the time). The core keeps when it went live; the outputs work
out the time (to a time of day, for a length, or the clock) and rebuild the
slide without a transition when the shown time changes. Stage display
clocks work the same way.

**Moving on by itself.** `live.set_advance` shows each live slide for a set
time and then the next, stopping on the last or going round to the first.
The core actor keeps the timer, waiting for the next message or the
moment the live slide is due to move on, whichever comes first. The
count restarts whenever the slide changes or the output is unblanked, and it
waits while blanked. Loading other slides stops it; a service entry with an
`advance` setting starts it again when the entry goes live.

**Loops.** A loop is one item of its own kind (`loop`): a list of library item ids with a
default time and transition, optional ones of their own, and rounds. It is
kept in the library, or lives in one service as an entry of type `loop`. When
a loop goes live (or to Preview), the core expands it into slides: a custom
slide's slides, a picture, a presentation's chosen pages as pictures through
`opal-present`, a video, a countdown or a web page, each carrying how long it
shows and its transition. An item the library no longer has is reported and
skipped. The loop player in `opal-core` runs on the core's clock. It moves on by
itself (a video moves on when it ends), counts
rounds, applies what the loop does after its last round, and handles pause,
play, start again, stop and the Repeat toggle (for that showing only). A loop
changed while it plays takes the change at the start of the next round; going
live on it again starts it with the change. The core sends the playing loop's
state (slide, item, round, time on the slide and in the round, paused) as an
event for the loop bar and the stage display. Songs and Bible passages can't
be in a loop. A single entry's `advance` (moving on by itself and going round)
is separate. A service entry's own transition
(`ItemSlides::transition`) replaces the theme's on every output.

**Printing.** `service.export_order` and `service.print_order` gather the
open service's order with what `PrintOptions` choose (each entry's words and
sections, thumbnails) and hand it to the core's `PrintPort`;
`opal_output::OrderPrinter` lays it out with parley (`opal_render::print`)
and writes an A4 or US Letter PDF with `pdf-writer`, embedding the fonts it
used, drawing icons as shapes and thumbnails as pictures. Print writes it to
the cache and hands it to the files port's `print`, which shows the system
print dialog (`PDFKit` on macOS; the Win32 dialog and pdfium-drawn pages on
Windows; the PDF viewer on Linux). The options used last are kept in
`settings.print`.

**Sections live.** `live.state` lists each appearance of a section among the
loaded slides (a repeated chorus appears twice) with its jump key: a letter
for its type (V verse, C chorus, P pre-chorus, R bridge, I intro, E ending,
T tag, N instrumental, O other; B stays Blank) and the number in its id, such
as `V1`. `live.go_to_section` goes to the next matching appearance from the
live slide, going round; a letter alone matches any section of that type and
a number alone is a verse. The slide lists show each section's name in its
colour, with its key. In the operator window, typing a key jumps once only
one section can match or typing pauses for 600 ms. While no item with
sections is loaded, the letters stay ordinary shortcuts.

### Screens of any shape

Themes contain no pixel positions. Layers are placed with anchors and margins
relative to the canvas or its safe area; font sizes are relative to the canvas
height, and outlines and shadows are relative to the font size. Background
media has a focal point that cropping keeps in view. A theme may add
a tuned layout for an aspect class, and the theme editor previews several
aspect ratios side by side. Each output has its own resolution, safe-area
insets and, optionally, its own theme.

### Themes

A theme (`kind: theme`, [format](format/theme.md)) is one layered system for
themes and slide layouts: shared layers and masters, each with text
placeholders, shapes, images, video and groups. It lives in
`opal_model::theme`, which is pure: no IO, no GPU.

- **Layout.** `lay_out(theme, target, canvas)` takes a theme, what is shown
  with it (`Target`: the item's kind, its `theme.overrides`, and the section
  and slide) and the output (`Canvas`: size in pixels and `SafeArea` insets),
  and returns a `ResolvedTheme`: the master, the background, the transition into the slide, and every layer (bottom first,
  groups as trees) with its box in output pixels and its content resolved
  (text formatting with the font size in pixels and outlines in ems, fitting
  limits in pixels, shapes and gradients in pixels, media with fit and focal
  point, filters with radii in pixels). The same theme on two canvases of one shape gives proportional boxes; tests check this at 4:3, 16:9,
  16:10, 32:9 and 9:16, at 720p and 4K.
- **Merging.** Every level (Opal's defaults, the theme, the master, the layer,
  the master's change to a shared layer, the item, the section and the
  slide) is the same set of optional properties, merged in
  that order (`theme::patch`). `ResolvedLayer::sources` records every level
  that set each property, by its path of JSON keys.
- **Choosing the theme.** `ThemeRule::choose` applies the one rule (the
  entry's theme, the item's, the service's, the library's default, then
  Opal's own, with Bible themes first for scripture, and the `ThemeLevel`
  leaving the item's or the service's out) and returns the theme and which
  rule picked it; `Theme::picked_by` carries that into the laid-out theme.
- **The footer.** `Target::item(&item).with_ccli_licence(..)` gives
  `copyright` placeholders their `FooterText`: Fluent-keyed standard lines or
  a theme's filled-in template. Custom slides show only their own footer
  text (`Footer.own`, from `core.footer`), set in the editor's Properties.
- **Helpers.** `theme::media` crops cover-fit media around the focal point, and
  `SafeArea::rect` turns insets into a rectangle. `ThemeContent::basic()` is
  the built-in theme for items without one.
- **Who uses it.** The renderer draws a `ResolvedTheme` (it owns text
  shaping and fitting, filters, transitions and font loading). The theme
  editor shows several aspect ratios from the same calls. Outputs and the
  stage display lay out the same theme (or their own) on their own canvas
  and safe area.

### Output rules

Rules the output and rendering code keeps to. Code refers to them by number.

1. **Surface reconfiguration races other threads' submissions.** In wgpu 30,
   `Surface::configure` waits for the device to go idle and fails if any other
   thread submits meanwhile; Slint then panics inside a winit callback. A
   submission gate prevents it: render threads submit and present inside it,
   and any configure first closes it. Slint's own GPU work is bracketed
   through the bridge: winit `Resized`, `ScaleFactorChanged` and `resumed`
   close the gate; `RedrawRequested` enters it; `about_to_wait` releases it.
   Re-check this on every Slint upgrade.
2. **On macOS every winit window call from another thread blocks on the main
   thread.** Render threads never call winit.
3. **winit's `Fullscreen::Borderless` on macOS uses a native fullscreen
   Space**: it animates for about a second, hides other windows on that
   display, and can take over every display. Use a plain borderless window
   sized to the monitor at a raised window level.
4. **wgpu 30's API** differs from older examples: `queue.present(frame)`,
   `get_current_texture()` returns an enum, `get_mapped_range()` returns a
   `Result`, and `SurfaceConfiguration` has `color_space`.
5. **Device limits.** Slint's automatic set-up asks for WebGL 2 limits;
   vello's compute shaders need more. Create the device with the adapter's
   limits.
6. **parley version.** Use the parley Slint uses, so the interface and slides
   share one font stack.
7. **Slint texture import** needs `Rgba8Unorm` or `Rgba8UnormSrgb` with both
   `TEXTURE_BINDING` and `RENDER_ATTACHMENT` usage.
8. **Colour spaces.** vello and decoded video are non-linear sRGB, so layers
   blend in non-linear space on a non-sRGB surface format (`Bgra8Unorm`). An
   sRGB surface would brighten everything.
9. **GStreamer.** `appsink.try_pull_preroll()` returns nothing until the
   pipeline has reached PAUSED; wait for the state change first.
10. **No presentation timestamps.** wgpu 30 doesn't report when a frame
    reached the screen, so animation is timed from the acquire time plus one
    refresh period.

## Media

GStreamer handles video and audio files, cameras and capture cards, network
streams (SRT, RTMP, HLS) and NDI. Decoded frames are uploaded as textures and
converted to RGB in a shader. Live and preview have separate pipelines, each
with its own audio device. The NDI runtime is installed by the user and loaded
at run time, never bundled.

How a media item goes live today:

- A **picture** is drawn by the renderer like a theme: Opal's built-in
  picture theme is one image layer covering the screen, with the item's
  `fit` and `focus`.
- A **video** or **sound** is one empty slide drawn with a theme that has
  no background. The output link (`opal-output`) starts a player
  (`opal_media::VideoSource::play_file`) when such an item goes live, and
  stops it when another item does. The player sends video frames to
  `VideoFrames`, which audience outputs draw behind the slide (stage
  displays don't), and sound to the computer's default output. Looping,
  `start`, `end` and `volume` come from the item.
- `live.control_media` pauses, plays, restarts, seeks and sets the volume
  of the live item's player (or its song's track). The core checks the
  command and announces it; the output link carries it out. `live.state`
  asks the output port (`OutputPort::live_media`) for the player's
  position, so its `media` is always current.
- **Preview** has its own player in the output link. When Preview holds a
  video or sound item, the link starts it through the preview sound output
  (`settings.set_sound_output` with `role: preview`), with its pictures
  going not to `VideoFrames` but to a `LatestPicture`: small RGBA frames
  (640 pixels wide) in CPU memory, which the Preview panel reads a few
  times a second. Nothing from it reaches an
  audience output. `preview.control_media` controls it and `preview.state`
  reports it (`OutputPort::preview_media`). When the same item goes live,
  the preview player stops until played again.
- Playback needs GStreamer, behind the `video` feature (`cargo run -p
  opal-presenter --features video`). CI builds without it; then video
  and sound items go live without playing, and Preview shows their slide.

## Presentations

A presentation is shown one of three ways (`show` in the item):

- **Drawn** (the default for `.pptx` and `.ppsx`): Opal reads the file and
  draws each slide itself.
- **As pictures** (the default for PDFs): each slide is a picture Opal
  draws, so transitions, every output and NDI work as usual.
- **Live control** (the default for the rest): PowerPoint (Windows and
  macOS), Keynote (macOS) or LibreOffice Impress shows it, for animations
  and embedded video.

**Drawn** (`opal-pptx`, `opal-pptx-draw`,
`opal-output/src/drawn.rs`):

- `opal-pptx` reads the file into a `Deck`: each slide's shapes, text,
  pictures and tables with the theme, master and layout already applied,
  the fonts the file carries, and a list of what it met and doesn't draw.
  `opal-pptx-draw` lays the text out with parley and paints each slide with
  vello, as a `Drawn` slide that `opal-render` shows like any other.
- The core asks its `DrawPort` for the slides. `opal-output`'s
  `SlideDrawer` reads the file and draws nothing: it keeps the
  presentation in memory, and in the cache folder, under the file's hash
  and the item's font choices, a name for each slide with what each is
  missing and the fonts it uses. From there a drawn presentation travels
  as pictures do (`ItemSlides.pictures`), each page naming a slide, so
  every stage display and transition works unchanged.
- The outputs, Preview and Live draw each slide from its shapes at the
  output's own size (sharp on a 4K screen, and ready for video and
  animation): `SlideDrawer` keeps the last few presentations it read, and
  reads one again from its file if it has been put aside. On an output
  with a safe area the slide is drawn whole inside it
  (`DrawnSlide::inside`), and its video is placed inside the same.
- A thumbnail is one slide drawn small, when it is asked for, so a slide
  list fills in a picture at a time and a library row draws only the
  first slide. A slide's full-size picture is made, and then kept in the
  cache, only for what needs a picture file: a stage display's notes
  layout. A slide an app's picture stands in for shows that picture.
- Each slide's transition and the time after which it moves on by itself
  are read with the notes (`opal-pptx`'s `Timing`), turned into Opal's own
  transitions, and kept beside the slides (`ItemSlides::slide_transition`,
  `advance_after`). An output uses the entry's transition, then the
  slide's own, then the theme's; a slide Opal draws with none cuts. With
  no `advance` set, the core moves on from a timed slide (`advance_due`),
  unless its timings are off: for what is live (`live.set_timings`), else
  for the presentation (its `timings`), else for the computer (the
  `timings_off` setting).
- A video or sound kept in the file is read with its picture (`opal-pptx`'s
  `Media`) and copied out beside the slides' pictures when the file is
  read. While its slide is live the output link plays it as it plays a
  media item's file. A video is the output's video, placed in its box on
  the page (`VideoPlacement::within`), behind a copy of the slide with a
  hole where its picture was (`SlideMedia::playing`).
- A slide with something Opal doesn't draw shows the picture an app made of
  it when the item keeps one (made when the file is added, where an app is
  installed), and is marked in the slide lists either way.
- Fonts come from the file, then the item's own (`fonts`, added with
  Locate and kept in the library by family and hash), then the computer,
  with `fontReplacements` naming another family for one that is missing.
  They are scoped to the presentation, so they never leak into themes.
  `library.presentation_fonts` says where each font comes from, and
  `library.set_presentation_font` changes the item's choice.
  `library.missing_fonts` answers for a whole list at once, from what
  was found the last time each presentation was drawn (it draws nothing),
  for the warning mark in the library and the service.

**Pictures** (`opal-present/src/pictures.rs`):

- When a presentation shown as pictures goes into Preview or live, the core
  uses the item's own `images` if the library has every one and they were
  made from the file as it is now (its BLAKE3 hash matches `imagesFrom`).
  Otherwise it asks its `ShowPort` for pictures, and the item's slides are
  its pages (`ItemSlides.pictures`); the output draws each page whole, on
  black, inside the safe area. If nothing can convert the file, kept pictures
  still show.
- Pictures an app made are then kept with the item: the core hands them to
  the library lane (`Job::KeepPictures`, not an undoable edit), which puts
  them in the item's `.files` folder (`Slide 1.png`…) and saves `images`
  and `imagesFrom`, so another computer can show the presentation without
  the app. PDF pages are not kept; pdfium draws them anywhere.
- PDFs are drawn with pdfium, 1920 pixels wide. Keynote and PowerPoint
  export slide images themselves: on macOS through AppleScript (which needs
  the Automation permission, as live control does), on Windows through a
  one-off PowerShell script and PowerPoint's COM automation (`Slide.Export`
  for each slide that isn't hidden). Impress files, and PowerPoint files
  when neither app may be used, go through LibreOffice (`soffice --headless
  --convert-to pdf`, with its own profile folder so it never touches an open
  LibreOffice) and then pdfium. Opal finds LibreOffice
  (`OPAL_SOFFICE`, the usual install folders, the `PATH`) but never installs
  it.
- **Adding** (`library.add_presentation`) is the core handle's, not the
  library lane's: each file gets a job number and waits its turn (one at a
  time). A file still in cloud storage (macOS dataless files and iCloud
  Drive `.icloud` stubs, Windows cloud files) is read first so the system
  downloads it. Then the port converts it to pictures, reporting
  each slide to a `Progress` that also carries a stop switch
  (`library.cancel_import`); only then does the library lane copy the file
  and (except for PDFs) its pictures into the library, with the item
  (`Job::AddPresentationFile`). A file that is empty, isn't what its name
  says, has no slides, or changed or went missing meanwhile fails with
  `presentation_not_imported` and leaves nothing behind. Each step is
  announced as `presentation_import_changed`, broadcast at the current
  revision without changing the state (`Message::Announce`).
- PowerPoint on macOS is sandboxed: the file is opened through Launch
  Services (`open -g -b`), which lets it read the file, saved as a PDF
  into `<data>/PowerPoint export` (PowerPoint asks for access once), then
  drawn with pdfium. An app that says it
  finished but saved nothing is a failure, never a presentation with no
  slides.
- Preview shows a presentation's pictures even when it is shown live in its
  app (which Preview doesn't open).
- `library.convert_to_pdf` makes a PDF the same ways (Keynote's and
  PowerPoint's PDF export, else LibreOffice) into its own folder, checks it
  starts as a PDF does, and adds it with `library.add_presentation`.
- `settings.set_presentations` turns apps off and sets how PowerPoint runs
  a slide show; the core passes the settings, and the main audience output's
  screen, to the port with every request (`ShowOptions`).
- Pictures are cached outside the library, under
  `<cache>/presentations/<BLAKE3 of the file>/`, one PNG per slide with a `pages.txt` listing them in order, written last. A
  file is converted once; deleting the cache only costs a reconversion.
- pdfium is a separate library, not linked at build time. Opal looks for it
  in `OPAL_PDFIUM`, next to the executable (and in `../Frameworks` and
  `../lib`), in `<data>/pdfium/`, then on the system. Installers bundle it.

**Speaker notes** (`opal-pptx`):

- When a PowerPoint file is got ready to show (`open_show`), the core reads it with `opal-pptx` on a blocking thread: the slides that wait for a click (`LiveItem.animated`) and each slide's speaker notes. Both count only the slides a show shows, as the pictures do. Nothing is kept in the item: the file travels with it, so the notes are read wherever it is shown, with no app installed.
- Notes are plain text, a line for each paragraph of the notes page's body, a bulleted paragraph after "• " and a numbered one after its number, indented two spaces a level. Their bold, italic, underlined and struck-through words travel beside them as `notes_marks`: character ranges into each slide's notes, so anything that wants plain text ignores them. The Preview and Live rows draw them as styled text; a stage display draws them through the `notes` placeholder of its built-in notes theme. `preview.state`, `live.state` and `service.entry_slides` carry them as `notes`, one for each slide, empty when no slide has any. When the file's shown slides and the slides Opal shows don't match one for one (the pictures are out of date, or an app counted differently), there are no notes rather than notes beside the wrong slides.
- In a loop, each item's notes stay beside its own slides.
- The Preview and Live lists show a presentation with notes as rows (a larger picture with its notes beside it, three lines at most, the rest in a tooltip) instead of the grid; the service's slide rows show them on one line.
- On a stage display, a presentation with notes is drawn with a built-in layout (`ThemeContent::stage_notes`, built in `opal-output`'s `picture_deck`): the live slide's picture, the next slide's smaller under it with the slide's number, the notes beside them shrunk to fit, and the stage theme's title and clock in their usual places. A presentation without notes fills the stage display with the slide, as it does every other output.

**Live control** (`opal-present`):

- When a presentation shown live goes live, the core asks its `ShowPort` to
  open the file and start the slide show before the item reaches the actor,
  so the deck has one numbered slide for each of the presentation's. `live.state` names the app in
  `item.shown_in`.
- `live.next_slide`, `live.previous_slide` and `live.go_to_slide` move the
  app's show instead of Opal's deck, and the live slide follows wherever the
  app says it got to. "Next" in the app plays the next animation build, so
  the slide may not change.
- The core asks the app where its show is once a second, so a clicker or
  keyboard aimed at the app moves Opal's live slide too. It stops the show
  once something else goes live.
- Audience outputs hide while the app's show is live; stage displays carry
  on. When the item has its pictures (one kept for each
  slide), the live deck carries them, so Live and the stage display show the
  slide's picture rather than its number.
- PowerPoint on macOS can't go to a slide by number: it steps there from
  the nearest of the current, first and last slides, visibly. So the port
  says it steps (`ShowPort::steps_to_slides`), and for
  `live.go_to_slide` the core asks the outputs to cover the app first
  (`OutputPort::cover_show`). Each audience output that has stepped aside
  takes a still of its screen with `screencapture`, draws it, and comes
  forward; only then does the app step. Once it has arrived and drawn, the
  stills come off. This needs the Screen Recording permission; without it
  macOS is asked to offer it, and the move goes uncovered.
- On macOS, Keynote and PowerPoint are driven with AppleScript through
  `osascript`. macOS asks once whether Opal may control each app (Privacy &
  Security › Automation);
  until then, Opal reports that it isn't allowed.
  Keynote also shows PowerPoint files when PowerPoint is not installed.
- On macOS with more than one display, PowerPoint always runs its show with
  Presenter View, which puts the slides on the other display rather than
  over Opal. Unless the Presenter View setting is on, Opal then comes back
  in front as an accessory app (no menu bar or Dock icon) until the show
  stops. PowerPoint then keeps the menu bar, so macOS hides it on every
  display rather than drawing it over the slides.
- On Windows, one PowerShell helper process drives PowerPoint through COM
  automation while a show is open. Before opening it gets the settings
  (`options`): the slides' own timings, Presenter View, playing
  the next animation when the slide showing is chosen again, and the screen
  to use, which it sets in PowerPoint's `DisplayMonitor` option while the
  show starts and then puts back.
- `library.set_up_slide_show` opens a PowerPoint file in PowerPoint with its
  Set Up Show window: on macOS by choosing Slide Show › Set Up Show through
  System Events (which needs the Accessibility permission), on Windows with
  `CommandBars.ExecuteMso("SlideShowSetUpDialog")`.
- LibreOffice Impress comes later, through its remote.

## CCLI usage

Each time a song with a CCLI number goes live, the core adds a line to this
computer's usage log (`ccli-usage.jsonl` in the app's data folder; JSON, one
use per line), at most once per song per day. Like the licence number, it
never goes in a library. `ccli.usage_report`
adds it up for a range of days, one row per CCLI number, and
`ccli.export_usage` writes that as a CSV file. The library menu's **CCLI
report…** shows both. `--no-save` runs keep no log.

## OBS

`opal-integrations` talks to OBS through obs-websocket 5 (OBS 28 and later),
using obws. It is the core's `ObsPort` (`obs.switch_scene`, `obs.state`),
and its `follow` task keeps OBS in step with the live output:

- When something goes live, OBS switches to the scene chosen for that kind
  of thing (`settings.set_obs_scene`: song, scripture, slides, media,
  presentation).
- While the output is blanked, OBS shows the blank scene, and goes back on
  unblanking.
- A text source shows the live slide's words, and nothing while blanked
  (`settings.set_obs_text_source`).

The address is a setting on this computer (`settings.set_obs`). The
password is kept in `obs-password` beside the settings file (readable only
by the user), and never appears in `settings.get`, events or
logs; `CoreHandle::obs_connection` hands it to `opal-integrations`. The
connection is made when first needed and again after it drops, and never
holds up the live output; problems show in `obs.state`.

## MCP

`opal-mcp` exposes Opal over the Model Context Protocol.

- **Transport.** Streamable HTTP at `http://127.0.0.1:7311/mcp` (rmcp
  through axum; `OPAL_MCP_PORT` changes the port, and a busy port falls back
  to a free one). `GET /events` streams the core's events as server-sent
  events. Clients that only speak stdio run `opal-mcp-stdio`, which forwards
  to the running app.
- **Tools** are generated from `opal-api`, one per area, because many
  clients cope with only a few dozen tools. `opal_mcp::tools::GROUPS` maps
  areas (the part of an id before the first dot) to tools: `live` (with
  `alerts`), `preview`, `output` (with `obs`), `service`, `library` (with
  `item`), `loop` (with `loops`), `editor` (with `spelling`), `theme`,
  `bible`, `layout` (with `palette`), `settings` (with `ccli`,
  `language_model` and `mcp`), `plugin`, and `app` (with `commands` and
  `edit`). A new area must join one; a test fails until it does.
  - A call names the command in full and gives its arguments:
    `{"command": "live.go_to_slide", "params": {"index": 2}}`. A short name
    (`go_to_slide` on `live`) and arguments beside `command` work too, and
    any tool runs any command named in full.
  - Each tool's input schema has `command` (an enum of its ids) and
    `params` (`anyOf` every command's argument schema, titled with its id,
    with shared `$defs` moved to the top). There is no `anyOf`, `oneOf` or
    `allOf` at the top of a schema: some clients refuse it.
  - The description is the area's purpose and one line per command: its
    doc text, whether it can be undone, and its scope. The title is
    Fluent's `mcp-tool-<name>`.
  - A tool lists only the commands the token's scope grants, and is left
    out if there are none; developer commands are listed only in developer
    mode. `readOnlyHint` is set only when every listed command is a query.
  - Plugin commands of plugins that are on are one more tool,
    `plugin_command`, which runs them through `plugin.run`. Clients hear
    `tools/list_changed` when plugins or developer mode change.
  - Results are envelopes. Screenshots come back as image content.
- **Resources** expose library items, services and live state, and a screenshot
  tool returns any output as a PNG.
- **Service assembly:** an assistant builds a service from lyrics or an
  order of service with ordinary commands:
  1. find songs the library already has with `library.match_songs`: give it
     the words as written (a line, a verse or the whole song), the title or
     the CCLI number, and it returns the most alike songs with a score (1 is
     certain, under 0.5 a guess to check), what agreed and each song's
     variations. Words are compared in pairs, ignoring case, accents,
     punctuation and chords, so a renamed song is still found.
     `library.search` is for browsing;
  2. add the ones it lacks with `library.add_song_from_text` (plain lyrics,
     ChordPro, SongSelect text or OpenLyrics) or `library.import` (files and
     folders);
  3. build the order with `service.new`, `service.add` (with a variation),
     `service.add_heading`, `service.new_loop` and the `loop.*` commands (several items going round) and
     `service.set_entry` (notes, planned length, theme, transition), check it
     with `service.state`, and save it as a file with `service.save_as`.

  Bible passages are added with `service.add_passage`.
- **Access:** localhost is always allowed. Clients authenticate with
  bearer tokens that carry a scope: `read`, `control` (run the live output)
  or `edit` (change the library and services). A token only sees the tools
  its scope allows, and the core checks the scope again on every call.
  Tokens are stored hashed (`mcp-tokens.json` in the settings folder).
  - This computer's own token has every scope. Its plain text is in
    `mcp-local.json` (readable only by the user), so local clients and the
    stdio bridge need no setup. It works only on 127.0.0.1.
  - Settings › Remote access… makes a token per device or assistant
    (`mcp.create_token`) and revokes it (`mcp.revoke_token`). A new
    token's secret never goes through the API (events, queries or MCP):
    the interface reads it from the core handle (`CoreHandle::mcp_pairing`,
    for ten minutes) and shows it once as text and a QR code of
    `{"url": …, "token": …}`. `mcp.access` lists labels and scopes only.
  - `mcp.set_network` also listens on this computer's network address (the
    same port). It is off by default. Tokens cross the network unencrypted,
    as the dialog says.
  - The token store (`opal_mcp::AccessStore`) is shared by the server and
    the core (`CoreBuilder::access_port`); changes take effect at once.

## The operator interface

The interface is built with Slint, with dockable panels. It never changes
state itself: buttons, shortcuts, the palette and panel drags all become
commands, and it shows what the core's queries and events report. `opal-docking` owns
the layout tree in Rust and flattens it into rectangles, splitters and tab
strips that Slint draws. Panels can be docked, tabbed or floated in their own
windows, and layouts are saved per monitor arrangement. On Wayland, which doesn't let
apps position windows, panels move with "Dock to…" menus.

Opal has three layout presets (`layout.apply_preset`), on a rail beside the
panels and in View › Layout: Workspace (every panel; the first-run layout), Prepare (the library wide, the service and Preview;
Live is closed, so a preset can leave a panel out by closing it) and Live
(a narrow service and library column, Preview, and a wide Live). The core
keeps each as last left, with the settings; "Reset layout" (`layout.reset`)
forgets those changes and shows Workspace. Operators can save their own
presets too.

The library is four panels, tabbed together with the Bible panel: Songs,
Presentations (custom slides, countdowns, web pages and presentation files),
Media (images, videos, audio and live feeds) and Themes (themes and text
styles). Each searches as you type (`library.search` with its kinds, again
on every library event), shows a table with this computer's columns
(`library.set_columns`, kept in its settings; the search index holds every
column's value, so a page of results reads no files), and runs the library
commands. Services are opened from the Service panel. The core also owns
which item the editor window shows (`editor.open`, `editor.close`,
`editor_changed`), so an assistant can open a song; words being typed stay
in the interface until saved with `library.save_item`.

The library menu's **Tidy the library…** dialog has two jobs:

- **Duplicate songs** (`library.find_duplicates`): groups of likely
  duplicates, found from the search index without reading files:
  - the same CCLI number;
  - most of the same neighbouring word pairs, measured against the shorter
    song, so a copy with an extra verse still counts;
  - the same title with half the words alike.

  Each song can be opened or deleted (undoably).
- **Authors, topics and songbooks** (`library.list_shared_values`,
  `library.rename_shared_value`): every name the songs use, with likely
  variant spellings flagged. Renaming one to a name already in use merges
  them in every song, as one undo step.

The editor shows a song's words as one lyric sheet: a heading line ("Verse
1", "Chorus") starts a section and an empty line starts a slide, with chords
inline as in the file format. `opal_ui::editing` turns the sheet back into
sections and slides, keeping what it cannot show: a section whose
text did not change is kept exactly, ids follow their headings, and each
line keeps its formatting where its characters are unchanged (lines with no
formatting stay plain strings). Arrangements and translations are sheets
too. Beside the words, the slides are shown as the audience sees them, each
section in its type's colour, as everywhere sections appear. Validation runs on every change with the library's own rules
(`validate_item_in`), and an item with errors cannot be saved.

Sheets show chords through a `ChordView` (`opal_ui::editing::lines`): in
the chosen notation, with typed chords read back into English, or hidden.
With chords hidden, a changed stretch of lines is matched against the old
one character by character (their longest common subsequence), so each
chord stays with the character it was before, and the chords of deleted
characters stay where those characters were, even when lines are joined
or split. Transposing (`opal_model::transpose_song`,
`transpose_variation`) works on the editor's draft: the whole song rewrites
every chord (sections, arrangements' own words, translations) and moves
`core.key`; an arrangement only moves its `key`, which stays an absolute
key ("played in A") when the song is transposed. The draft lives in the
interface, so `editor.transpose_up`, `editor.transpose_down` and
`editor.insert_copyright` are commands the core checks (something must be
open in the editor) and passes back as `Event::EditorRequested`; the editor
then changes its draft. Showing chords and the notation are settings
(`settings.set_chords`, `editor.toggle_chords`, `Event::ChordsChanged`).
The editor window sends keys its fields don't use to the keymap, running
only `editor.*` commands.

Items with more than one file are resolved in a dialog showing the files
side by side, with lines that differ from the main file highlighted and
Opal's suggestion as the main action (`library.list_conflicts`,
`library.resolve_conflict`). Packs are imported from a dialog that lists
what `library.inspect_pack` found and sends only the choices that differ
from the defaults to `library.import_pack`. Both can be undone.

The search (Cmd/Ctrl+K) finds library items and Bible passages, then the
commands that match. It can run every command and query from the registry,
asking for any missing detail. Its list offers only what an operator would
look for (`palette::COMMANDS`), leaving out commands with details nobody can
type (ids, paths or JSON), settings the Settings dialog groups and state
read as data for automation. A new command stays out until added there.
Some are offered through the dialog or file picker that leads to them
(`palette::OPENS`). Typed words match the starts of words in a command's
title, id or description; title matches come first, each group in
alphabetical order. The list changes once per search, when the library has
answered. Return runs the highlighted entry; a command's details are asked for one
at a time, with a list where the app knows the options (panels, slides,
screens). It works entirely from the keyboard.

All text shown to users comes from Fluent files in `i18n/`.

### The words box

The words box of the song and slides editor (and of an arrangement's own
words and a translation, which share it) shows the words with their
formatting as they are typed: bold, italic, underline, strikethrough,
superscript, subscript, all and small capitals, colour and highlight,
from the words' own marks and from the styles on them (`resolve_marks`,
without the theme). The theme's base look, fonts and sizes don't show, so
lines stay even; the slide beside the words shows them.

Slint 1.19.1's elements can't: a `TextInput` draws its text in one look,
`StyledText` can't be edited and hides its layout, and only a `TextInput`
receives typing and input-method text. So the box lays the words out itself
and keeps a hidden `TextInput`:

- **Layout** (`opal_ui::words::layout`). The sheet is split into
  paragraphs at line breaks, as a `TextInput` splits its text, and each is
  a parley layout (the parley Slint itself uses) built as Slint builds its
  own: the interface's families (`system-ui`, then `sans-serif`), its
  size, each line the font's natural height, at the window's scale. Every
  stretch of words has its own weight, slant and size; superscript and
  subscript are smaller and drawn raised or lowered without changing the
  line's height; all capitals change the shown text, and small capitals
  are capitals at 72 % of the size, with byte maps between the shown text
  and the words. A paragraph is laid out again only when its words, their
  formatting or its composed text change, so a key press costs one line.
- **Drawing.** The layout gives pieces of text (one per run of glyphs with
  one look), highlights, underlines and lines through, all in logical
  pixels. Each piece is drawn by a Slint `Text` placed so that its own
  layout puts its glyphs where the box's layout has them (its baseline is
  worked out by laying the piece out as Slint will). Unlike drawing with
  vello through the wgpu bridge, this keeps the interface's font rendering,
  stays crisp at every scale factor without a box-sized texture, and
  scrolls without redrawing. Model rows change only where the layout changed, so other lines'
  `Text`s are kept.
- **Undo and Redo** in the song and slides editor are one history of the
  whole draft (`EditorView.history`): typing, formatting, details and
  slide properties alike, each step the item as it was and where the
  selection was. Typing in one field or dragging one slider undoes a burst
  at a time. The toolbar's buttons, the Edit menu and the keys in the
  words all step through it; other text fields keep their own typing undo
  while they have the keyboard. The history lasts until another item
  opens, and saving keeps it.
- **The hidden `TextInput`** takes typing, deleting, moving by a character
  or a word, the clipboard and input methods. Its
  words are transparent and it never wraps. It is placed so that its own
  caret falls on the layout's caret: on macOS that caret is the one shown,
  so it blinks (or not) as the system says, and the input method's
  candidate window opens there too. On Windows and Linux the box draws the
  caret itself, blinking at the system's usual rate.
- **Moves that depend on what is on screen** are worked out on the box's
  layout (`opal_ui::words::navigate`): a line up or down (keeping the
  column), a page, the start and end of a line on screen, Delete to the
  start of the line, and every click and drag (one click a character, two
  a word, three a line, with Shift extending). The result is given to the
  `TextInput` with `set-selection-offsets`; these are the keys a
  `TextInput` moves by what is on screen, on the same platforms.
- **The selection, spelling marks and section bands** are rectangles from
  the same layout, so they never drift from the words. Text being
  composed with an input method is put into its line, plain and
  underlined.
- **Colours** (`opal_ui::words::colour`) keep their hue (OKLCH) and move
  their lightness as little as possible until they reach WCAG AA (4.5:1)
  against everything that can be behind them: the box, a highlight and the
  selection over either, in the light or dark appearance. A highlight
  moves until it shows against the box (1.3:1); words on it are then made
  legible against it.

Only the character positions a screen reader reports are approximate:
Slint takes them from the hidden `TextInput`'s layout. The box itself is a text input to assistive technology, with its
label, value and selection.

### First-run setup

A computer not yet set up (no `setup_done` in its settings, and no
remembered library) is offered setup when Opal starts without
`--library`. Each step runs ordinary commands: a library
(`library.create` or `library.open`, then `library.import` from an OpenLP
data folder), the main output's screen
(`output.set_monitor`) and the CCLI licence number
(`settings.set_ccli_licence`). Finishing or skipping runs
`settings.finish_setup`. Tools › Run Setup Again… reopens it.

## Data

### On this computer

Settings (saved layouts, MCP tokens), data and caches go in the platform's
folders for the identifier `net.tbcproductions.OpalPresenter`, which
`opal-dirs` works out for every crate: on macOS
`~/Library/Application Support/net.tbcproductions.OpalPresenter` and
`~/Library/Caches/net.tbcproductions.OpalPresenter`, on Windows
`%APPDATA%\tbcproductions\OpalPresenter` (and `%LOCALAPPDATA%` for caches),
and on Linux `~/.config/opalpresenter`, `~/.local/share/opalpresenter` and
`~/.cache/opalpresenter`. `OPAL_CONFIG_DIR`, `OPAL_DATA_DIR` and
`OPAL_CACHE_DIR` replace them. At start-up Opal moves its own
`layouts.json`, `mcp-local.json` and `mcp-tokens.json` out of folders named
"Opal Presenter" (used by early builds) once, only when they are
recognisably Opal's, and touches nothing else there. Library caches go in `<cache>/libraries/<library id>/`.

### When something panics

A panic can't unwind out of a call from the windowing system (a click, a
key, a timer or an event loop task), so one there would stop Opal. Every
Slint callback, timer and event loop task in `opal-ui` and the app runs inside
`opal_crash::guard` (or `guard_future`, which `spawn` uses): a panic there
ends that one action, shows the crash dialog over the operator window, and
Opal keeps running. The core's command lanes also catch panics and answer
with an internal error.

The panic hook writes each report once per run (a panic that repeats every
frame writes one file) to `<data>/crash-reports`. A caught panic's report
moves to `seen/` straight away. One left unseen is from an uncaught panic (it stopped Opal or a
background thread); the next start shows it in the same dialog until it is
closed. The latest 20 reports are kept.
`--no-save` writes none.

### Libraries

The library format is specified in [format/library-item.md](format/library-item.md).
In short: one readable JSON file per item, media and other files under their
own names beside the items that use them (each item records their BLAKE3
hashes), and the search and file indexes in the app's local cache, not the
library folder.
