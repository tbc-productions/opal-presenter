# The classic layout: menus, settings, editor window, tables and keys

The operator window uses a classic layout. This page records it and how it
maps onto Opal's commands.

## Main menu

Seven menus, in this order. The File menu holds the service, import and
print entries, and the first menu, named after the app, holds About,
Settings…, Shortcuts…, Remote access… and Quit. On macOS that is the
application menu: About, Settings… and Quit take their standard roles, and
Shortcuts… and Remote access… are added to it under Settings… as native
items (`operator/app_menu.rs`); Slint only moves entries with a role
there. A build run from the target folder carries its own `Info.plist`
(`apps/opal-presenter/macos`), so the menu is called Opal Presenter there
too. On Windows and Linux it is the first menu, titled Opal Presenter.
There is no Settings menu: exporting and importing settings are buttons
at the foot of the Settings dialog. Commands that belong to a panel (next
slide, blank, alert) stay in that panel, its toolbar, the command palette
and the keyboard; they are not repeated in the menus. Windows don't offer
tabs, so macOS adds no Show Tab Bar or Show All Tabs to View.

| Menu | Entries |
|---|---|
| Opal Presenter | About Opal Presenter — Settings… (Mod+,), Shortcuts…, Remote access… — Quit Opal Presenter (Mod+Q) |
| File | New service (Mod+N), Open service… (Mod+O), Recent services ▸, Save service (Mod+S), Save service as… (Mod+Shift+S), Save without media… — Import ▸ (Songs and slides from files…, Opal package…, Bible…, Get a Bible…) — Print service… (Mod+P) |
| Edit | Undo (Mod+Z), Redo (Mod+Shift+Z) — Find in Library (Mod+F), Commands… (Mod+K) |
| View | Layout ▸ (Workspace, Prepare, Live, ticked when in use — the operator's own presets — Save current layout as…, Rename preset…, Delete preset, Reset layout) — Display output (Ctrl+Space; `live.set_display_output`) — Lock panels (`layout.set_locked`). No panel items: the operator found them useless (Package P); panels come back with a preset, Reset layout or Panels on the rail |
| Tools | Alerts… — CCLI report…, Song list… — Rescan library, Clean up library… — Run first-time setup… |
| Window | Minimise (Mod+M), Zoom (Maximise away from macOS), Full screen (⌃⌘F on macOS) — Bring all to front — Workspace, Prepare, Live, Reset layout — Opal’s open windows, the one in front ticked: the main window (Opal Presenter), the editor while it is open, and each output window (Audience screen, Screen N); choosing one brings it to the front (`operator/windows.rs`) |
| Help | User guide (F1, `app.open_user_guide`) — Check for updates… (About Opal Presenter, checking: `app.check_for_updates`, `app.open_download_page`) |

- **Display output** is ticked while the audience screens show; unticking
  steps them aside for the desktop, as D does, and ticking brings them
  back. Its keys follow Opal Presenter › Shortcuts… (⌃Space on macOS, Ctrl+Space
  elsewhere; on Windows and Linux a shortcut written with Ctrl is pressed
  with the main modifier).
- **Lock panels** (kept on this computer) hides the tabs’ close buttons,
  stops tab dragging, Dock to and the dividers, and greys out the panel
  items in View; tabs still switch, and the layouts and Reset layout still
  work.
- The **Window** menu’s window items act on Opal’s windows directly, as
  their title bars do; they are not commands. Slint has no role for a
  macOS Window menu, so macOS doesn’t add its own list of windows.
- **Quitting** asks “Quit Opal Presenter?” only while something is live and
  not stepped aside for the desktop (Settings › General, on by default).
  Services save as you work and are recovered after a crash, so unsaved
  service changes don't ask. Unsaved changes in the editor ask first.

## Settings dialog

**Settings…** opens a dialog over the window: a list of
sections on the left, each with its coloured icon; the section's settings
on the right as cards with a heading; **Reset to defaults** at the bottom
left and **Cancel** / **OK** at the bottom right. Changes apply on OK.

| Section | Settings |
|---|---|
| General | Start with the last library and service, appearance; General: recent services listed (0 to 20), search the library as you type, ask before quitting while something is live (`settings.set_general`); logo; CCLI licence number |
| Screens | Where the audience screen goes, Identify, safe area; stage display and fill and key for each output |
| Service | New services: usual day and time, name pattern, Default folder for service files; how long new countdowns run; seconds per slide for announcement loops |
| Songs | Default theme for songs; section colours (a colour for each section type, typed as `#rrggbb` or picked from a set, with Restore defaults) |
| Bibles | Layout style (Verse per slide, Verse per line, Continuous, Continuous (whole verses)); verse numbers; references; default theme for passages |
| Media | Live audio device and Preview audio device (where media in Preview is heard), each with System default |
| Integrations | OBS (address, password, scenes, text source); remote access (opens its dialog) |
| Advanced | Library folder, rescan, the data folder |

Every setting shown works; there are no placeholders.

## Editor window

Editing a song, slides, a style or a theme opens its own window
(about 1440 × 900, titled "<item title> – Opal Presenter"), not a docked
panel; there is no Editor panel any more, and saved layouts that name it
still load without it. `editor.open` opens the window or brings it to the
front; closing it runs `editor.close`. It follows the operator window's
light or dark scheme. The window has:

- a header row: Title and Other titles (songs; separated by semicolons),
  the save state, a ⋯ menu (Discard changes), and Cancel / Save. Save
  saves and closes;
- a compact icon strip on the left for the pages: Words, Details,
  Arrangements, Translations, File (styles: Formatting, Details, File;
  themes: Theme, Details, File), each with a tooltip;
- on Words: the lyric sheet on the left, with each section's heading line
  in a band of its type's colour and its lines in a lighter tint (a shade
  deeper for each number: verse 2 is deeper than verse 1); the slide
  picture and the slides, which scroll on their own, on the right; the
  insert row under the sheet; and a **Verse order** field that takes typed
  tags (`V1 C1 V2 C1`) and sets the default arrangement's order, with
  warnings for tags that name no section and sections left out. Tags are
  the sections' jump keys (`V1`, `C`); `C1` also finds a chorus whose key
  is `C`, a lone letter finds the first section of that type, and
  sections sharing a key use their ids. Nothing typed means every section
  once, in order;
- an unsaved-changes question on Cancel or closing the window (Save,
  Discard, Cancel). Quitting Opal with unsaved changes in the editor asks
  the same question first.

Developer note: Slint gives each window its own copy of the globals, so
the editor's Rust code reaches `EditorModel` through
`Operator::editor_model`, and section colours are set in both windows.

## Service panel details

The service toolbar adds a heading, loops the entries chosen or stops the
selected entry's loop (the repeat icon), sets the service's themes (a
toggle showing Theme and Bible passages pickers) and prints. The running order takes the panel's whole height. Its time column
(each entry's start and planned length) shows only once some entry has a
planned length; until then the titles have the room. An entry's second
line shows only what the title and icon don't: its item's own title when
renamed, Own words, the first line of its notes (the whole note is the
row's tooltip). Rows without one are one line high. Entries that loop
together are bracketed down their left edge, with the loop icon after the
first one's title; the entry menu offers Loop selected items (with several
chosen) and Stop looping.

The chosen entry's properties are in a **Service item properties** dialog
on the shared dialog shell, opened from the entry menu's last item
(Properties…), the properties button (sliders) under the list, or
Alt+Return (Option+Return). Changes apply as they are made, each a step to
undo; OK, Escape or a click beside the card closes it, applying anything
still typed. Its sections are cards, as in Configure:

- General: Title (empty goes back to the item's), Planned length, Notes;
- for a Bible passage, Bible passage: Reference, its problem or the
  "text has changed" status with Refresh from the Bible, Bible, Second
  Bible, Layout style;
- for a video or sound, Playing: Plays from … to …;
- for anything that shows (not a heading), Showing: Theme (Usual theme,
  then the library's themes) with the line saying which it shows with,
  Transition (Theme's own, Cut, Fade, Through black, Push, Slide over,
  Wipe, Zoom) with its seconds, Next slide every … seconds and Loop.

Print service… opens a small dialog (include each item's words), writes
the PDF to the app's cache folder and opens it with the system's viewer,
which prints. The printout: title, date, start time and planned total; one
row per entry with its time of day (or time from the start), title, kind
and variation, length on the right and the notes; headings as ruled
divisions; page numbers at the foot.

## Preview and Live tables

Slides show as a table: a narrow row-header column with the slide's
section tag (V1, C1, B1…) and the slide's text beside it. The item's
title sits above the table; Live shows a red **Live** badge beside it
(amber while blanked). Red means on air everywhere: the badge, the Live
list's current slide and the service's live entry.
The toolbar (previous, next, blank modes and so on) is under the table and
the picture under that.

## Keyboard

Every command's keys can be changed in **Opal Presenter › Shortcuts…**, a
dialog of its own: a searchable table (category, action, primary and
alternate keys), the chosen action's keys with "Press shortcut…" and Clear,
Restore defaults, Restore all defaults and Save changes. The changes are
kept on this computer (`settings.set_shortcuts`). Moving between service items
(`live.next_item`, `live.previous_item`) has no keys by default.

| Key | Does |
|---|---|
| Up, Left, Page Up / Down, Right, Page Down | Previous / next slide, in whichever of Preview and Live was clicked last (its list has an accent border) |
| Space | Show the slide again (unblank) |
| . (full stop) | Blank to black |
| T | Blank to the theme's background |
| D | Blank to the desktop |
| V, C, B, P, I, E, O, then a number | Go to that section (verse, chorus, bridge…) |
| Return | Send the chosen service entry live |
| Delete | Remove the chosen service entry |
| F7 | Alerts dialog |
| Mod+N, Mod+O, Mod+S, Mod+Shift+S | New, open, save, save as (service) |
| Mod+F | Find in the library |
| Mod+, | Settings |
