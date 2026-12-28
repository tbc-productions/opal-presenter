# PowerPoint files without PowerPoint

Status: agreed 2026-12-26. Phase 1 (speaker notes) is built. Phase 2 (still slides and fonts) is built except for surface graphs, diagrams whose file keeps no drawn shapes, blur inside a picture and compressed fonts in the file. Phase 3 (media, transitions and timings) has slide transitions, slides that advance by themselves, and video and sound kept in the file, which start with their slide; linked video and sound (copied in when the file is added), sound across slides (carrying on beneath a slide's video), video and sound that start on a click, trims at both ends, clicks that pause a video or sound, carry on with it or stop it, a sound beside a slide's video, the cube, flip and doors transitions, Morph between slides, a slide's video or sound in Preview, every sound on a slide, and a second video that takes over on its click; a stage output plays the video of a presentation with no notes; still to come is video beside the notes on a stage output, and two videos playing at once. Phase 4 (animations) has builds a click at a time, with most effects' movement and delays, effects that play with the slide, lasting grow, spin, transparency and colour changes, and motion paths; a stage output showing notes shows the slide as it is after each click, and effects started by clicking a shape play on further clicks after the slide's own. An output with a safe area draws the slide, its builds and its video inside it. Presentations are drawn from their shapes at each output's size, by a crate of their own (`opal-pptx-draw`).

Opal draws PowerPoint (`.pptx`) presentations itself, the way it draws songs and Bible passages: with wgpu, vello and parley, on every output, with no other app running. PowerPoint doesn't need to be installed.

Why: live control of PowerPoint can't be made dependable, on macOS above all. Jumping to a slide runs through every slide on the way, Presenter View and the app's title bar get in front of the audience, and a show in another app can't go to the stage display, NDI or a second audience screen.

This is the largest single feature so far, and it will never match PowerPoint slide for slide. So it is built in phases, each one useful on its own, and a slide Opal can't draw properly yet falls back to a picture of it.

## What changes for people using Opal

- A PowerPoint file added to the library shows straight away, on a computer with no PowerPoint, Keynote or LibreOffice.
- Its slides behave like any other item's: they go to every output, use Preview, cut instantly to any slide, and never show another app's window.
- Animations play a click at a time with **Next**, as they do in PowerPoint. Videos and sound in the file play through Opal's own player.
- Speaker notes show beside each slide in Preview, Live and the service.
- If the presentation uses a font this computer doesn't have, Opal says so when the file is added, and offers to find the font or replace it.

## Three ways to show a presentation

`show` in the item gains a third value. The first two stay as they are.

| `show` | What happens | Default for |
|---|---|---|
| `drawn` (new) | Opal reads the file and draws each slide itself. | PowerPoint files (`.pptx`, `.ppsx`) |
| `images` | Each slide is a picture made by PDF drawing or by an app. | PDFs |
| `live` | The file's own app shows it and Opal moves through it. | Keynote and Impress files |

- The item's properties offer the choice as **Show in**: **Opal**, **PowerPoint** (or the file's own app) and **Pictures**. So a presentation that needs something Opal doesn't draw can still be shown in PowerPoint.
- Old PowerPoint files (`.ppt`, `.pps`) are not read. Where PowerPoint, Keynote or LibreOffice is installed, Opal has it save a `.pptx` copy when the file is added, keeps that copy with the item and draws it. With none of them, the file is refused with a message that says to save it as `.pptx`.
- Keynote and Impress files are unchanged by this plan.

## What Opal draws

Aim for what most presentations in a church use, done properly, before anything rare.

| Part | Drawn | Left out or later |
|---|---|---|
| Layout | Slide size, the theme → master → layout → slide chain, placeholders, groups, rotation and flips, hidden slides skipped | |
| Text | Runs, fonts, sizes, colours (theme colours and their tints), bold, italic, underline, strike, super and subscript, spacing, alignment, indents, bullets and numbering, tabs, columns, insets, vertical anchoring, shrink-to-fit, fields (slide number, date, footer), right-to-left text, outlined, hollow and gradient-filled letters, WordArt bent into most shapes (fade, slant, cascade, triangle, chevron, inflate, deflate, wave, can, curve, stop, arch, circle) | WordArt's button and ring shapes, 3D text |
| Shapes | The preset shapes with their adjustments, custom paths, lines and connectors with arrowheads and dashes; solid, gradient, picture and pattern fills | 3D bevels and rotation |
| Pictures | Cropping, transparency, recolouring, rounded and shaped frames; SVG, EMF where it converts cleanly | Artistic filters |
| Tables | Cell fills, borders, merged cells, margins, table styles | |
| Graphs | Bar, column, line, area, pie, doughnut, scatter, bubble, radar and stock, with titles, axes, legends and data labels, from the data kept in the file | Surface graphs fall back to a picture; a pie's second plot is left out |
| Diagrams, equations, embedded objects | The ready-drawn version the file carries for each | Editing them |
| Effects | Shadow behind and inside a shape, glow, soft edges, reflection | Blur, 3D |
| Transitions | Every flat one, with its directions and durations: cut, fade, push, wipe, split, reveal, cover, uncover, shape, clock, wedge, wheel, blinds, checkerboard, random bars, strips, comb, newsflash, dissolve, flash, ripple, honeycomb, glitter, shred, window, zoom; and cube (also for rotate, box and orbit), flip (also for switch) and doors | The others that turn the slide through space play as the nearest flat one or a fade. Morph moves, turns and resizes the shapes two slides share by name, and fades the rest. |
| Animations | Builds on click, with and after the previous one; delays, durations and repeats; by paragraph, and coming in by letter or by word. Entrance and exit: appear, fade, fly, wipe, zoom, float, split. Emphasis: pulse, grow or shrink, spin, colour change. | Other effects play as appear or disappear, so nothing goes missing. Motion paths are later. |
| Video and sound | Embedded and linked files through Opal's player: start on click or automatically, trim, loop, volume, poster frame; sound that plays across slides | |
| Timings | Slides that advance by themselves after a set time | Recorded narration |
| Not planned | | Links and action buttons, macros, comments, ink, editing the presentation in Opal |

### When Opal can't draw something

- While reading the file, Opal lists what it meets and doesn't draw, slide by slide.
- For such a slide, if an app on the computer can make a picture of it (as `images` does today), Opal keeps that picture with the item and shows it instead. The slide list marks it, and a help tip says what the slide loses (its animations, for instance).
- With no app to make a picture, Opal draws what it can and marks the slide with what is missing, so it is known before the service and not found during it.
- Keyboard actions and slide changes never wait on any of this.

## Fonts

A presentation only looks right in its own fonts, so the fonts travel with the item, as a theme's fonts do.

- **Fonts in the file.** PowerPoint can embed fonts when the presentation is saved. Opal reads them and uses them for that item, without installing anything on the computer. They are only there when the author chose to embed them, and only for fonts whose licence allows it. Phase 2 starts by checking, against sample files, that the embedded format decodes reliably.
- **Fonts on the computer.** Otherwise Opal looks for each font among the bundled fonts, the library's `fonts/` folder and the system's fonts.
- **Missing fonts.** When a presentation is added and a font can't be found, a dialog lists each missing font with the number of slides that use it, and for each offers:
  - **Locate**: choose the font file. Opal copies it into the library's `fonts/` folder and the item refers to it by family and hash, so it goes wherever the item goes.
  - **Replace**: choose another font. Opal suggests the closest first.
- **Replacements are kept in the item** (`fontReplacements`: a font's name to the name of the one used instead), never on one computer. They can be changed later from the item's properties.
- **Fonts that match by width.** Some open fonts have the same letter widths as common Office fonts, so text doesn't reflow: Carlito for Calibri, Caladea for Cambria, Liberation Sans, Serif and Mono for Arial, Times New Roman and Courier New. Opal bundles them and uses them without asking, so those fonts never raise the dialog. Each must pass `cargo deny`'s licence rules and be listed in the About box's licences.
- **Aptos**, PowerPoint's default font since 2023, comes only with Microsoft 365 and has no open font of matching widths. Presentations made in a recent PowerPoint will often raise the dialog on a computer without Office, and a replacement shifts line breaks a little.
- **Skipped.** If the dialog is cancelled, the presentation is still added, Opal uses its closest font, and the item carries a warning in the library and the service until the fonts are dealt with: the lists' warning mark after its title, naming the fonts, with **Fonts…** in the item's menu to deal with them (built). The mark comes from what was found the last time the presentation was drawn on this computer, so one never drawn here has none until its thumbnail or first slide is drawn.
- **Exporting** an Opal file or a service warns when a font's licence doesn't allow embedding, as themes already do.

## Speaker notes

- Notes are plain text kept with each slide in the file, so Opal reads them when the file is added, whichever way the presentation is shown.
- They show under each slide in the Preview, Live and service slide lists, in the smaller secondary text, up to a few lines, with the rest in a help tip. A slide with no notes shows nothing extra.
- `preview.state`, `live.state` and the service's slides carry each slide's `notes`, so the web remote, MCP and plugins get them too.
- A stage display shows the live slide's notes whenever the presentation has any: the slide's picture with the next slide's smaller under it, and the notes beside them, shrunk to fit. A presentation without notes fills the stage display with the slide.
- Keynote presentations' notes can be read the same way when Keynote is installed. That is not part of this plan.

## How it fits the architecture

- **`opal-pptx`** (new crate): reads the file (a zip of XML parts) and resolves it into a plain description of each slide: shapes with their final geometry, text with its final properties, fills, pictures, media, the slide's transition, and its animation timeline. It knows nothing about drawing or the library. Whatever it doesn't understand it reports; it never fails the whole file for one unknown part.
- **`opal-render`**: draws that description with vello and parley, beside the existing slide path. No HTML or CSS. Fonts go through the existing font loading, with the item's own fonts and replacements added for that item only.
- **`opal-core`**: a drawn presentation's deck has one slide per slide in the file, and each slide has its builds as steps. `live.next_slide` plays the next build, then moves to the next slide; `live.go_to_slide` cuts straight there. Only the core changes state.
- **`opal-api`**: every action is a command or query, so the interface, shortcuts, the web remote and MCP all work. Names are settled in each phase; the expected ones are a command to set how a presentation is shown (extended with `drawn`), a query listing a presentation's fonts and which are missing, commands to locate or replace a font, and `notes` on slide lists.
- **`opal-present`**: unchanged, apart from making the `.pptx` copy of an old `.ppt` and the fallback pictures.
- **Files**: the item keeps the original file untouched. Nothing about layout is stored in pixels, nothing refers to one computer, and unknown fields are kept. Parsed slides are cached outside the library, keyed by the file's hash, as pictures are.
- **Editors**: a drawn presentation isn't editable in Opal. To change it, people open the file in its own app, as now.

## Checking it is right

- A set of test presentations made for Opal, one per feature (text, each shape family, tables, each chart type, each transition and animation), kept in the repository with a reference picture of each slide.
- Tests draw each slide headless and compare it with its reference within a tolerance, using bundled fonts only so every platform agrees.
- For the owner's checking: a debug view that shows Opal's drawing beside the app's picture of the same slide, where an app is installed.
- `break-ui` rounds for the worst cases: very long notes, hundreds of slides, huge pictures, missing media, a damaged file.

## Phases

1. **Speaker notes.** Reading the file's slides and notes in `opal-pptx`; notes in the three slide lists, on the stage display and in the API. Useful straight away with today's ways of showing.
2. **Still slides and fonts.** Layout, text, shapes, pictures and tables; `show: drawn` and the choice in properties; fonts in the file, the missing-fonts dialog, Locate and Replace; the fallback picture and the slide marks; the test presentations.
3. **Media, transitions and timings.** Video and sound, slide transitions, slides that advance by themselves.
4. **Animations.** The timeline, builds as steps, the entrance, exit and emphasis effects above.
5. **Graphs and effects.** Charts, shadow, glow, soft edges and reflection, diagrams' and equations' ready-drawn versions.
6. **Later, if wanted.** Motion paths (built), Morph (built for whole shapes), more chart types, Impress (`.odp`) files drawn the same way.

Each phase also updates the user guide's [What works in PowerPoint files](../user-guide/powerpoint-files.md), which lists for people using Opal what each way of showing a file keeps. When `drawn` arrives in phase 2 it gains a column for Opal's own drawing, kept current from then on.

Each phase is one branch and one pull request. `drawn` becomes the default for PowerPoint files at the end of phase 2. Mockups (the missing-fonts dialog, notes in the slide lists, the choice in properties, the slide marks) start on their own canvas, and go to `opal-design` once agreed.

## Decided

Agreed with the owner on 2026-12-26:

- Opal bundles Carlito, Caladea and the Liberation fonts.
- A stage display can show the live slide's notes, as part of this plan: notes beside the slide (the first of the two layouts mocked up), and notes shrink to fit.
- The choice in properties is **Show in**, with **Opal**, **PowerPoint** and **Pictures**.
