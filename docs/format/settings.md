# This computer's settings (`settings.json`)

**Status:** the file has existed since M1; this page covers the fields added
for alerts and chords. The full list of fields, with their meaning, is the `Settings`
type in `crates/opal-api/src/types.rs`, which `settings.get` returns and the
JSON Schema in `crates/opal-api/schema/opal-api.json` describes.

`settings.json` lives in Opal's settings folder on this computer (see
[the architecture](../architecture.md#on-this-computer); `OPAL_CONFIG_DIR`
replaces it). It holds what belongs to the computer rather than a library:
the logo, the CCLI licence number, the screens, shortcuts and so on. Only `opal-core` writes it, through `settings.*`
commands, writing a temporary file and renaming it over the old one. Fields
left at their defaults are left out. A field this version doesn't know is
ignored when read and dropped on the next save: unlike library files, the
settings file doesn't yet keep unknown fields.

## Songs

Four of the item defaults (`defaults`, set with `settings.set_defaults`)
are about songs:

```json
{
  "defaults": {
    "song_capitals": true,
    "update_service_on_edit": false,
    "song_cover": true,
    "song_footer": "{title} · {authors}\n{copyright}\nCCLI {ccli} · {licence}"
  }
}
```

| Field | Type | Meaning |
|---|---|---|
| `song_capitals` | boolean, default `false` | Songs' words are shown in capitals on every screen (Preview, Live, outputs). Only what is drawn changes: each run of words that doesn't choose its own capitals gets all capitals when the song is shown. Files, search and exports keep the words as written. Custom slides and Bible passages are not changed. |
| `song_cover` | boolean, default `false` | Songs are shown with a [cover slide](theme.md#cover-slides) before their words: the title, authors, copyright and songbooks. A song's own `content.cover` wins ([songs](library-item.md#songs)). The slide is made when it is shown; nothing is stored in the song. |
| `song_footer` | string, default empty | The [copyright footer](theme.md#the-copyright-footer) as a template, for `copyright` placeholders without a template of their own: fields in braces (`{title}`, `{authors}`, `{words}`, `{music}`, `{translation}`, `{copyright}`, `{ccli}`, `{songbook}`, `{licence}`), lines separated by `\n`, a line whose field has nothing to show left out. Empty for Opal's standard footer. Line ends are saved as `\n`, and blank lines at the ends dropped. |
| `bible_reference` | string, default empty | Bible passages' reference line, for a theme's `reference` area (or first in the footer when it has none), as a template like `song_footer` with the fields `{passage}` (the reference), `{bible}` (the Bible's name), `{abbreviation}` (its abbreviation, else its name) and `{attribution}`. Empty for Opal's standard one, `{passage} ({abbreviation})`. |
| `bible_footer` | string, default empty | Bible passages' footer, as a template with the same fields as `bible_reference`. Empty for Opal's standard one, `{attribution}`: the Bible's attribution line. |
| `update_service_on_edit` | boolean, default `true` | Saving a song or custom slides (or undoing a save) shows the new words in Preview and Live where they show the item, on the same slide (or the last, when there are fewer). When `false`, the open service's entries for the item keep a copy of it as it was (`snapshot` and `useSnapshot` in [services](library-item.md#services)) and Preview and Live stay as they are. |

`song_capitals` is applied as a run mark when a song is shown: a run that
sets its own capitals is left alone, and the setting wins over a theme's
small capitals. A theme can also set capitals itself (`format.caps` on its
lyrics placeholder, in [themes](theme.md)).

Service entries name their library item, so a service shows a song's words
as they are now. An entry keeps a copy of the item only when
`update_service_on_edit` is false.

## Alerts

```json
{
  "alerts": [
    {"id": "1", "text": "Parents of <> to the nursery"},
    {"id": "2", "text": "Car with its lights on: <>"}
  ],
  "alert_style": {
    "position": "bottom",
    "text_colour": "#FFFFFF",
    "background": "#101418",
    "background_opacity": 90.0,
    "font": null,
    "size": 6.0,
    "scroll": false,
    "repeat": 1,
    "seconds": 0
  }
}
```

### `alerts`

The alert messages saved to show again (`alerts.save`, `alerts.delete`,
`alerts.list`), in the order they were added. Left out when there are none.

| Field | Type | Meaning |
|---|---|---|
| `id` | string | Unique among this computer's saved alerts. Opal makes them as counting numbers (`"1"`, `"2"`); treat them as opaque. |
| `text` | string | The words, on one line, at most 300 characters. Each `<>` is filled with a name or number when the alert is shown (`live.show_alert` with `value`). |

Saved alerts belong to this computer and are never stored in a library.

### `alert_style`

How alerts look on audience outputs and how long they stay
(`settings.set_alert_style`). Left out while it is the default. Every field
is optional when read; a missing field takes the default shown above.

| Field | Type | Meaning |
|---|---|---|
| `position` | `"top"`, `"middle"` or `"bottom"` | Where the band sits, inside the output's safe area. |
| `text_colour` | `#RRGGBB` | The words' colour. |
| `background` | `#RRGGBB` | The band's colour. |
| `background_opacity` | number, 0 to 100 | How opaque the band is, as a percentage; below 100 the slide shows through. |
| `font` | string or null | The font family; null for the default. |
| `size` | number, 2 to 20 | The words' height as a percentage of the output's height. The band is 2.2 times as tall. |
| `scroll` | boolean | The words cross the band from right to left instead of standing still. |
| `repeat` | integer, 1 to 10 | How many times scrolling words cross before the alert hides. |
| `seconds` | integer, 0 to 3600 | How long words that stand still stay; 0 keeps the alert until `live.hide_alert`. Ignored while scrolling. |

An alert takes a copy of the style when it is shown, so changing the style
doesn't change an alert already live (`live.state` reports the copy in
`alert_shown`).

## General settings and locked panels

```json
{
  "general": {
    "recent_services": 10,
    "search_as_you_type": true,
    "confirm_quit": true,
    "check_for_updates": true,
    "window_backdrop": true
  },
  "panels_locked": false
}
```

### `general`

How Opal's windows behave (`settings.set_general`, Settings › General ›
While you work, and Startup for `check_for_updates`). Left out while every
field is the default shown above; any field may be missing when read and
takes its default.

| Field | Type | Meaning |
|---|---|---|
| `recent_services` | integer, 0 to 20 | How many service files Opal Presenter › Recent services lists, most recently opened or saved first. 0 leaves the menu empty. |
| `search_as_you_type` | boolean | The library searches as each letter is typed. When false, it searches when Return is pressed (clearing the box still shows everything at once). |
| `confirm_quit` | boolean | Quitting asks first while something is live and the outputs aren't stepped aside for the desktop. |
| `check_for_updates` | boolean | A few seconds after start, Opal asks GitHub for its newest release (`app.check_for_updates`) and, if it is newer, says so in the status bar with a link to its download page. Nothing is downloaded or installed, and nothing is said when Opal is up to date or offline. |
| `window_backdrop` | boolean | Windows 11 (2022 Update and later) draws its Mica backdrop behind the windows' title bar, menu bar, rail, status bar and the gaps between panels (the check box in Settings › Interface, shown only there). Turn it off if those areas show black. Audience outputs never have it, and other systems ignore it. |

### `spelling`

Spell checking in text fields (`settings.set_spelling`, Settings › General).
Left out while it is on in the computer's own language:

```json
"spelling": {"on": false, "language": "en-GB"}
```

| Field | Type | Meaning |
|---|---|---|
| `on` | boolean | Misspelt words are underlined in the song and slides editor's words, notes, copyright and alert messages. |
| `language` | string or null | The language words are checked in, as a tag from `spelling.languages` (such as `en-AU`); null for the computer's own. A language the computer no longer has a dictionary for is checked in the computer's own. |

Opal uses the computer's own spell checker and dictionaries; words added
with Add to dictionary go into the computer's own dictionary, not this
file.

### `bible_choice`

The Bibles chosen in the Bible panel (`settings.set_bible_choice`), chosen
again when Opal starts: `{"bible": "bsb", "second_bible": "kjv"}`, each the
Bible's id in the library (`bible.list`) or null. A Bible no longer in the
library is ignored and the first one is chosen. Left out while neither is
chosen. It belongs to this computer, so settings export leaves it out and
import keeps it.

### `panels_locked`

The operator window's panels stay where they are (`layout.set_locked`,
View › Lock panels): no dragging, docking elsewhere, resizing, closing or
reopening; tabs still switch and the layouts still apply. Left out while
false. `layout.state` reports it as `locked`.

### `editor_splits`

Where the editor window's dividers have been dragged to
(`layout.set_editor_split`): an object from divider to the width, in logical
pixels (100 to 4000), of the column it sets. The column keeps that width as
the window changes size; the main column takes the rest. Dividers not
listed, and the whole field while none has moved, are left out and sit where
they start. Double-clicking a divider removes it. The editor still keeps
each column at least as wide as it needs, whatever is stored.

| Divider | The column it sets |
|---|---|
| `theme_inspector` | The inspector beside a theme's canvas. |
| `words` | The words on the words page of a song or custom slides. |
| `library_folders` | The library's folders column (Media and Presentations), in the operator window. |
| `loop_preview` | The preview beside a loop's list of items, in the loop editor. |

A divider Opal doesn't know is dropped when the file is read.

```json
"editor_splits": {"theme_inspector": 420, "words": 480, "library_folders": 380}
```

## Preview and Live (`live`)

How Preview and Live behave as the operator works
(`settings.set_live_behaviour`, Settings › Service › Preview and Live and
Clicking). Always written in full, so a value chosen once stays; a field
missing when read takes its default.

| Field | Type | Meaning | Default |
|---|---|---|---|
| `at_end` | `"stay"`, `"wrap"` or `"next_item"` | What moving on from an item's last slide (or back from its first) does. | `"stay"` |
| `unblank_on_go_live` | boolean | Sending something live clears a blank (except blanking to the desktop). | false: a blank stays until the operator clears it |
| `unblank_on_click` | boolean | Clicking a Live slide clears a blank. | true |
| `preview_next` | boolean | When a service item goes live, the next one waits in Preview. | false |
| `double_click_live` | boolean | Double-clicking a Preview slide sends it live; otherwise it adds the item in Preview to the service. | true |
| `click_previews` | boolean | Clicking a service item or a library song puts it in Preview. | true |
| `follow` | `"off"`, `"current"`, `"next"`, `"top"` or `"middle"` | How the Preview and Live slide lists scroll as the current slide changes: not at all, keeping the current slide in view, keeping it and the next one in view, or putting it at the top or in the middle. | `"next"` |

Before 1.0, `unblank_on_go_live` defaulted to true; files written then
store it and keep it.

## Exported settings (`.opal-settings`)

Settings › Export settings… (`settings.export`) writes this computer's
settings to a UTF-8 JSON file; Settings › Import settings…
(`settings.import`) reads one back, after `settings.check_import` has listed
what would change.

```json
{
  "format": "opal-settings",
  "version": 1,
  "settings": {
    "ccli_licence": "1234567",
    "shortcuts": {"live.blank": ["B"]},
    "general": {"recent_services": 6, "search_as_you_type": false, "confirm_quit": true}
  }
}
```

| Field | Type | Meaning |
|---|---|---|
| `format` | `"opal-settings"` | What the file is. Files without it are refused. |
| `version` | integer | The file's version, 1 for now. Files from a newer version are refused. |
| `settings` | object | The fields of `settings.json`, as above and as `settings.get` returns them, left out at their defaults in the same way. |

**What isn't in the file.** Settings that belong to this computer alone are
left out when exporting and kept as they are when importing:
`last_library`, `libraries` (every library folder opened or made here, for
`library.list`) and `last_service` (paths on this computer), `recent_services`
(the service files opened or saved lately, newest first), `bible_choice`,
`logo` (the picture's path; Opal's copy of it stays beside
`settings.json`), `setup_done`, `contributor_name` (Your name, recorded
with each change this computer makes) and `language_model.custom_file` (a
model file on this computer). When this computer last looked at each shared
library is kept in `shared-libraries.json` in the app's data folder, by
library id. `obs.password_set` is left out too: the OBS password, like MCP
tokens, is stored apart from the settings, so no secret is written to the
file. So is `ndi.on`: whether NDI is on stays with each computer, as each
plugin's `off` does.

**Importing replaces.** Everything else in the file replaces this
computer's settings, and a field the file leaves out goes back to its
default. The same events as each setting's own command announce the change
(for example `shortcuts_changed` for each command whose keys changed, and
`output_settings_changed` for each output), and the outputs, OBS and the
interface follow without a restart. Importing the same file again
changes nothing.

## Presentations

```json
{
  "presentations": {
    "apps_off": ["keynote"],
    "slide_timings": true,
    "presenter_view": false,
    "click_plays_builds": true,
    "app_chooses_screen": false
  }
}
```

`presentations` (`settings.set_presentations`, Settings › Media ›
Presentations) says how presentations are shown on this computer. Left out
when every field is at its default.

| Field | Type | Meaning |
|---|---|---|
| `apps_off` | list of `"powerpoint"`, `"keynote"`, `"libreoffice"` | Apps Opal doesn't use, even when installed: not to show presentations live, nor to convert them to pictures or PDFs. Default: none (every installed app is used). |
| `slide_timings` | boolean | PowerPoint moves on by itself as each slide's own timings say. Default false: it waits for the operator. |
| `timings_off` | boolean | The slides of presentations Opal draws wait for the operator, rather than moving on after the times their files set. Default false. A presentation can say otherwise for itself. |
| `notes_off` | boolean | Speaker notes stay hidden beside the slides in Preview and Live. Default false. A presentation can say otherwise for itself. |
| `presenter_view` | boolean | PowerPoint shows its Presenter View on the operator's screen while its slide show runs. Default false. On macOS with more than one display, PowerPoint always runs with Presenter View so that its slides go on the other display; when this is false, Opal comes back in front of the Presenter View once the show has started. |
| `click_plays_builds` | boolean | Choosing the slide already showing plays its next animation, if one is left (PowerPoint on Windows). Default false. |
| `app_chooses_screen` | boolean | PowerPoint keeps its own choice of screen for its slide show. Default false: Opal puts it on the main audience output's screen (PowerPoint on Windows). |

`settings.presentation_apps` lists the apps, whether each is installed and
whether it is used.

## Language model

```json
{
  "language_model": {
    "on": true,
    "custom_file": "/Users/me/Models/Phi-4-mini-instruct-Q4_K_M.gguf",
    "instructions": null,
    "copyright_separator": "bar"
  }
}
```

`language_model` (`settings.set_language_model`, Settings › Language model)
sets up the optional language model that polishes songs read by
`library.prepare_song`. Left out when every field is at its default.

| Field | Type | Meaning |
|---|---|---|
| `on` | boolean | Use the language model. Default false: songs are read by Opal's rules alone, and nothing is downloaded. |
| `custom_file` | string or null | A GGUF model file on this computer to use instead of the built-in Phi-4-mini. Default null. |
| `instructions` | string or null | What the model is told, with `{language}` where Opal's language goes. Null for the default instructions, which follow the interface's language. |
| `copyright_separator` | `"as_written"` or `"bar"` | Between copyright holders: as the source has it, or ` \| `. Default `"as_written"`. |

`language_model.status` says whether the model and llama.cpp's server are
downloaded, how much is left to download, and what is wrong with a custom
file; `language_model.download`, `.cancel` and `.remove` fetch, stop and
delete the download. They are kept in `<data>/language-model`, outside any
library.

## New services

`defaults` (the `ItemDefaults` type) says what new services are called and
when they are:

```json
"defaults": {
  "service_name": "{weekday} {date} {time}",
  "service_day": "sunday",
  "service_time": "09:00",
  "service_folder": "/Users/pat/Documents/Services"
}
```

- `service_day` is `monday` to `sunday`, or `today`. A new service is dated
  the next such day at `service_time` (`HH:MM`, 24-hour), and stays dated
  today until three hours after that time on the day itself. With `today`
  it is dated now.
- `service_name` is the pattern its title is made from. Placeholders in
  braces, ignoring case and extra spaces: `{weekday}` (Sunday), `{date}`
  (6 December), `{day}` (6), `{month}` (December), `{year}` (2026),
  `{time}` (10:00 am) and `{time of day}` (morning before noon, afternoon
  before 5 pm, evening after). The words come from the interface language
  (`service-name-*` in `i18n/en-AU/service.ftl`); the placeholders are
  English in every language. Other braces stay as written and `{{` and `}}`
  are literal braces. An empty pattern, or one that comes out empty, is the
  standard one above. The title is made again when the service's date or
  time changes, until the service is given a title of its own
  ([`core.titleAuto`](library-item.md#services)).
- `service_folder` is where Save service as… and Open service… start (an
  absolute path); empty, or left out, for the Documents folder. Services
  that come in with an import from another program are saved there.
- `service.new` without a title or date uses these; one given wins (a date
  given leaves the time empty). `settings.set_defaults` changes them and
  refuses a time that isn't `HH:MM`.

## Chords

```json
{
  "chords": {"notation": "german", "hidden_in_editor": true}
}
```

How chords are shown on this computer (`settings.set_chords`,
`editor.toggle_chords`). Left out when both are at their defaults.

- `notation`: `english` (the default: `B`, `Bb`), `german` (`H` for B, `B`
  for B flat) or `neo_latin` (`Do Re Mi Fa Sol La Si`). Used in the song
  editor (its sheets and key lists) and on stage displays, and to read
  chords typed in the editor. Library files always hold English chord
  names.
- `hidden_in_editor`: the song editor leaves chords out of its sheets.
  They are kept in the song. Left out when false.
