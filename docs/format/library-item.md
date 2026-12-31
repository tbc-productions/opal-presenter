# Library item format

**Status:** version 1. The
machine-readable schemas are [`schemas/opal-item.v1.schema.json`](../../schemas/opal-item.v1.schema.json)
and [`schemas/opal-library.v1.schema.json`](../../schemas/opal-library.v1.schema.json),
and [`schemas/examples/`](../../schemas/examples/) holds sample files that pass
them. Every example is in [canonical form](#canonical-form). The Rust model is
`crates/opal-model`.

## Principles

1. **Readable.** Items are UTF-8 JSON with canonical formatting, so a person can
   read them and a diff shows what changed.
2. **Self-contained.** An item never depends on something that only exists on
   one computer. Styles and fonts travel with the item.
3. **Portable.** A library is a folder. It works on a synced or shared drive, and
   anything can be sent to someone else as one file.
4. **Extensible and forward-compatible.** Custom metadata is first-class, and
   fields a reader does not understand are kept when it saves.
5. **Resolution-independent.** Nothing is stored in pixels.

## Library folder

```
My Church Library/
  library.opal-library           manifest (see below)
  songs/amazing-grace.opal
  songs/amazing-grace.opal.files/Backing track.mp3
  slides/welcome.opal
  media/2026/12/sunrise-loop.opal
  media/2026/12/Sunrise loop.mp4
  media/Easter/sunrise-loop.opal
  media/Easter/Sunrise loop.mp4      same name, another folder
  media/Easter/sunrise-loop-2.opal
  media/Easter/Sunrise loop (2).mp4  same name, same folder
  presentations/sermon.opal
  presentations/Sermon.pptx
  presentations/sermon.opal.files/Slide 1.png
  loops/sunday-notices.opal
  themes/opal-dark.opal
  themes/opal-dark.opal.files/Stage wash.jpg
  styles/emphasis.opal
  fonts/SourceSans3-Semibold.ttf
  bibles/kjv.opal-bible
  .trash/
  .history/<item id>/2026-12-08T09-14-03Z--3f9a1c2e.opal
  logs/Removed items (CHURCH-PC).log
  logs/Library settings (CHURCH-PC).log
```

- File names are readable slugs chosen by Opal. **Identity is the `id` inside
  the file**, never the file name, so renaming or moving a file is harmless.
- The folders are a convention for people browsing the library. Opal finds items
  by scanning for `*.opal` files anywhere in the library.
- **Folders in the Media and Presentations tabs** are real folders inside
  `media/` and `presentations/` (see [Folders](#folders)).
- **Files** (pictures, video, sound, presentations and fonts) keep their own
  names and sit where a person would look for them: beside the item they
  belong to, in the item's `.files` folder, or in `fonts/`. Each is stored
  once, however many items use it. See [Library files](#library-files).
- Opal ignores hidden files and folders (names starting with `.`): the trash,
  its own temporary files, version control and sync clients' own folders.
- Services are not kept in a library: each is a [service file](#service-files-opal-service)
  of its own, saved wherever the operator chooses. A `services/` folder at
  the top of a library is not read.
- `.trash/` keeps deleted items and unused files for 30 days, in a folder per
  day with their path in the library kept (`.trash/2026-11-29/songs/old.opal`),
  so they can be found and restored by hand. Opal empties day folders older
  than 30 days when it opens the library, and leaves anything else there alone.
  The [Trash window](#trash) shows what's there and restores it.
- A file that no item has used for a day moves to the trash when the library
  is opened (only when every item file could be read). Saving an item that uses a trashed file brings it
  back.
- **Searching** uses an index in the app's cache (SQLite FTS5) of titles, alternate
  titles, lyrics in every language (without chords), authors, CCLI numbers,
  songbooks, topics and custom metadata. Words match by their start, ignoring
  case and accents. The index follows every change and can be rebuilt from the
  files at any time (`library.reindex`, `opal-cli reindex`).
- **Nothing else goes in the library folder.** The search index, thumbnails and
  other caches live in the app's local cache directory, keyed by library id
  (`<cache>/libraries/<library id>/`). Thumbnails of media and presentations (`library.thumbnail`) are
  PNGs in `<cache>/thumbnails/`, named by a hash of the file's path, size,
  change time and the page or moment shown, so a changed file gets a new
  one; the least recently used go once the folder passes its cap.

### Manifest (`library.opal-library`)

```jsonc
{
  "format": "opal-library",
  "version": 1,
  "id": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a10",
  "name": "My Church Library",
  "fields": [
    {"key": "org.mychurch:campus", "label": "Campus", "type": "choice",
     "choices": ["North", "South"], "kinds": ["song", "slides"]},
    {"key": "org.mychurch:season", "label": "Season", "type": "tags"}
  ]
}
```

`savedFilters` (optional) holds searches saved under a name for the Media
and Presentations tabs, in the order they were saved, so everyone using the
library sees them:

```jsonc
"savedFilters": [
  {"name": "Christmas loops", "tab": "media", "query": "snow",
   "folder": "Backgrounds", "tags": ["Christmas"], "types": ["video"]}
]
```

| Field | Type | Meaning |
|---|---|---|
| `name` | string | Its name, unique (ignoring case) within its tab. |
| `tab` | string | `media` or `presentations`. Filters for a tab Opal does not know are kept and not shown. |
| `query` | string | The words searched for. Optional. |
| `folder` | string | Only items in this folder of the tab and the folders in it, such as `Backgrounds/Christmas` (see [Folders](#folders)). Optional: every folder. |
| `tags` | strings | Only items with all of these tags, ignoring case. Optional. |
| `types` | strings | Only these types (`image`, `video`, `audio`, `live_feed`, or `slides`, `pdf` and so on). Optional: every type. |
| `favourites` | boolean | Only favourites. Optional. |

`languages` (optional) names languages of the library's own, which have no
standard tag, such as a local creole, so songs can be translated into them.
Each is a [private-use tag](https://www.rfc-editor.org/rfc/rfc5646#section-2.2.7)
and the name people know it by, in the order they were added:

```jsonc
"languages": [
  {"tag": "en-x-kriol", "name": "Kriol"}
]
```

| Field | Type | Meaning |
|---|---|---|
| `tag` | string | The language's tag: the language spelling checks it as (or `und` for none), `-x-`, then up to eight letters or digits from its name. Translations into it use this tag. |
| `name` | string | Its name as shown, up to 60 characters. |

`themes` (optional) names the library's default theme and its theme for
Bible passages, by item id: `{"default": "0193…", "bible": "0193…"}`. See
[which theme applies](theme.md#which-theme-applies).

`shared` (optional, `false` unless set) marks a library several people use
from a shared folder. Opal tells people who have it in their list when
someone else adds or changes something (see [Versions](#versions)).

`versionsToKeep` (optional, 10 unless set, 0 to 50) is how many earlier
versions of each item the library keeps in `.history/`. 0 keeps none, though
each item still records who wrote it and when.

`requireContributorName` (optional, `false` unless set): when `true`,
adding, changing or removing items needs the person's name, and Opal asks
for it first.

`fields` declares custom metadata. Types are `text` (a string), `number`,
`date` (`YYYY-MM-DD`), `choice` (one of `choices`, which must not be empty) and
`tags` (a list of strings). `kinds` limits a field to some kinds of item; with
no `kinds` it applies to all. Opal shows declared fields in editors and lets
people search, sort and filter by them. Metadata keys that no field declares are
allowed and kept.

## Item file (`.opal`)

Every item shares one envelope:

| Field | Type | Meaning |
|---|---|---|
| `format` | `"opal-item"` | Identifies the file. |
| `version` | integer | Format version of this file. |
| `id` | UUIDv7 string | Stable identity across renames, moves and copies. |
| `kind` | string | `song`, `slides`, `media`, `presentation`, `theme`, `style`, `service`, `countdown`, `web`, `camera` or `loop`. |
| `title` | string | Display title. |
| `created`, `modified` | RFC 3339 timestamps | With a UTC offset, kept as written. Optional. |
| `favourite` | boolean | Marked as a favourite, to find it quickly. Written only when `true`. |
| `notes` | string | Notes for the people running the service or playing it, such as "Key change before the last chorus". Never shown to the audience. Optional. |
| `tags` | strings | Words to group and find the item by, such as `Christmas`. The Media and Presentations tabs filter by them, and searching finds them. Each is kept once (ignoring case), without spaces at the ends. Written only when there are some. Songs keep their subjects in `core.topics`. |
| `core` | object | Well-known, typed fields for this kind (authors, copyright, CCLI number, key and so on). |
| `metadata` | object | Custom metadata. Keys are namespaced (`opal:…` for Opal's own, reverse-DNS prefixes such as `org.mychurch:…` for everyone else). |
| `content` | object | The kind-specific body. |
| `theme` | object | `{"ref": <theme id>, "overrides": {…}}`: the theme the item uses and its changes to it, for the item, a section or one slide ([themes](theme.md#items-changes)). Optional. |
| `styleFallbacks` | object | Snapshots of the styles this item uses (see below). |
| `assets` | array | Every file the item uses, each once, as `{"path", "blake3"}` (see [Library files](#library-files)). |
| `history` | object | Who wrote this version and when, and where it was copied from (see [Versions](#versions)). Optional: items saved before Opal recorded it have none. |

Unknown top-level fields are allowed and kept. Opal always writes `core`,
`metadata`, `content`, `styleFallbacks` and `assets`, even when they are empty,
and fills them in when reading a file without them.

### Songs

```jsonc
{
  "format": "opal-item", "version": 1,
  "id": "0193b6c2-…", "kind": "song", "title": "Amazing Grace",
  "created": "2026-11-29T10:00:00+11:00", "modified": "2026-11-29T10:00:00+11:00",
  "core": {
    "alternateTitles": ["Amazing Grace (My Chains Are Gone)"],
    "authors": [{"name": "John Newton", "role": "words"}],
    "copyright": "Public domain",
    "ccli": "22025",
    "key": "G",
    "tempo": 72,
    "songbooks": [{"name": "Hymns", "entry": "103"}],
    "topics": ["Grace"]
  },
  "metadata": {"org.mychurch:campus": "North"},
  "content": {
    "language": "en",
    "sections": [
      {"id": "v1", "type": "verse", "label": "Verse 1",
       "slides": [
         ["Amazing [G]grace, how sweet the sound", "That saved a wretch like me"],
         ["I once was lost, but now am found", "Was blind, but now I see"]
       ]},
      {"id": "c", "type": "chorus", "label": "Chorus", "slides": [["…"]]}
    ],
    "variations": [
      {"id": "default", "name": "Default", "order": ["v1", "c", "v2", "c", "c"]},
      {"id": "short", "name": "Short", "order": ["v1", "v2", "v3", "v5"],
       "overrides": {"v3": {"slides": [["…modern wording…"]]}}},
      {"id": "youth", "name": "Youth band", "order": ["v1", "c", "v2", "c"],
       "key": "A", "languages": ["en", "es"]}
    ],
    "translations": {
      "es": {"v1": {"slides": [["Sublime gracia del Señor", "…"]]}}
    }
  },
  "theme": {"ref": "0193…"},
  "styleFallbacks": {},
  "assets": []
}
```

- **Core fields** (all optional): `alternateTitles`, `authors` (each with a
  `name` and an optional `role`: `words`, `music`, `words-and-music` or
  `translation`), `copyright`, `ccli` (digits), `key`, `tempo` (beats per
  minute, above 0), `otherKeys`, `songbooks` (each with a `name` and an
  optional `entry`), `topics` and `tracks`.
- **Other keys** are keys and tempos the song is also played in, besides
  `key` and `tempo`, each `{"key": "Eb", "tempo": 66, "note": "Evening
  service"}` with every field optional. They describe how a band plays it;
  the chords stay in `key`.
- **Tracks** are sound files that go with the song (a backing, guide or
  rehearsal track), each `{"asset": "blake3:…", "name": "Backing track",
  "volume": 0.8}` with the asset also in the item's `assets`; `name` and
  `volume` (0 to 1) are optional. They play only when the operator asks
  (`live.play_track`), not when the song goes live.
- **Keys** are a note and an optional `m` for minor: `G`, `F#m`, `Bb`, `Ebm`.
- **`language`** (optional) is the BCP 47 tag of the language the sections are
  written in.
- **`cover`** (optional, songs): `true` shows a [cover
  slide](theme.md#cover-slides) with the title, authors and copyright
  before the words, `false` never does; left out, the computer's setting
  decides.
- **Section types:** `verse`, `chorus`, `pre-chorus`, `bridge`, `intro`,
  `ending`, `tag`, `instrumental`, `other`. Ids are unique within the song and
  use letters, digits, `-` and `_`. `label` is optional.
- **Slides** are lists of lines. A section with two slides shows as two
  slides. A slide may also hold [optional breaks](#optional-breaks).
- **Chords** are written inline in ChordPro style: `Amazing [G]grace`. In a plain
  string line, `\[` is a literal `[` and `\\` a literal `\`; any other `\` is
  itself, and a `[` with no closing `]` (or `[]`) is literal text. A chord is
  a root (`A` to `G`, then `#` or `b`), any suffix (`m7`, `sus4`, `6/9`) and an
  optional bass note after `/` (`D/F#`). Text in brackets that is not a chord
  (`[N.C.]`) is shown as written and never transposed. Chord names are
  always English (`B`, `Bb`); German (`H`) and neo-Latin (`Si`) names are
  only how a computer shows and reads them (see
  [settings](settings.md#chords)).
- **Variations** (also allowed on `slides` items). The first is the default;
  an item with no variations shows every section once, in order. A variation
  has an `id` (unique, same characters as section ids) and a `name`, and may
  set:
  - `order`: section ids in display order. Repeats and omissions are allowed.
    Without `order`, every section shows once, in order.
  - `overrides`: replacement slides for a section, for this variation only.
    They replace the original language's text; translations are unchanged.
  - `key`: chords are transposed from `core.key` to this key, including chords
    in translations. A key with no `core.key` to transpose from is ignored.
  - `languages`: one language, or two shown together (the theme's secondary
    lyrics placeholder shows the second).
- **Translations** are keyed by BCP 47 language tag, then section id. Tags
  match without regard to case. A missing section falls back to the original
  language. When two languages are shown and the second would only repeat the
  original text, the second placeholder is left empty. Where the two languages
  have different numbers of slides for a section, the section shows as many
  slides as the longer one.

#### Transposing

Transposing moves every chord by the interval between the two keys' tonics and
spells the result for the target key: sharps in sharp keys (G, D, A, E, B, F#,
C# and their relative minors), flats in flat keys (F, Bb, Eb, Ab, Db, Gb, Cb
and theirs), and in C major and A minor the usual mix of C#, Eb, F#, Ab and Bb.
A chord on the target key's tonic is always spelled as the key is. Suffixes are
kept as written.

### Optional breaks

A slide can hold breaks that are used only when its text does not fit:

```json
[
  "Holy, holy, holy! Lord God Almighty!",
  "Early in the morning our song shall rise to thee;",
  {"break": "optional"},
  "Holy, holy, holy, merciful and mighty!"
]
```

If the slide fits, it shows whole. If it does not, Opal splits it at as few
optional breaks as it needs, before shrinking the text; if the breaks are not
enough (or there are none), it also splits between lines, never inside one.
The split is
worked out when the slide is shown and is never written to the file. Separate slides are
forced breaks and are always kept. A break has no text: search, previews and
`plain_text` leave it out. Lyric sheets in editors and importers write it as a
line `[---]` (OpenLP's marker). A break at the start or end of a slide, or next
to another, does nothing and is reported as a warning; breaks of a kind Opal
does not know are kept and ignored.

### Rich text

A line is either a plain string or a list of **runs**:

```jsonc
[ {"text": "That "},
  {"text": "saved", "style": "0193…emphasis"},
  {"text": " a wretch like "},
  {"chord": "D"},
  {"text": "me", "i": true} ]
```

| Run field | Meaning |
|---|---|
| `text` | The text of the run. |
| `chord` | A chord at this position (a run has one of `text`, `chord` or `field`). |
| `field` | A value Opal fills in when the slide is shown (see [Fields](#fields)). |
| `format` | How a field is written. Optional. |
| `b`, `i`, `u`, `s` | Bold, italic, underline, strikethrough. |
| `sup`, `sub` | Superscript, subscript. |
| `caps` | `all` (all capitals), `small` (small capitals) or `none` (as written, turning off caps from below). Drawing only: the words are unchanged. |
| `weight` | Weight, 1 to 1000 (400 regular, 700 bold), one of the font's own weights. A run marked `b` is still drawn at least bold. |
| `letterSpacing` | Extra space between letters, in ems (negative draws them closer). |
| `lineHeight` | Distance between baselines of the lines the run is on, as a multiple of the font size. |
| `color`, `highlight` | `#RRGGBB` or `#RRGGBBAA`. |
| `size` | Relative size: `1.0` is the placeholder's size. |
| `font` | A font family. |
| `style` | The id of a reusable style. |
| `role` | In a Bible passage: `wj` (the words of Jesus), `heading` (a section heading, a line of its own before its verse), `note` (a footnote's caller, its raised letter, with the footnote's words in `note`) or `footnote` (a footnote's words, on a line after the slide's text). The theme's [`bible`](theme.md#bible-passages-and-song-labels) decides how they look. |

These marks are part of this specification and need no local
configuration. An unset mark comes from the level below
(see [resolution](#reusable-styles)); `false` turns a mark off. A list of runs
is never empty, and editors write a line with no formatting as a plain string.
Runs keep unknown fields like every other object.

#### Fields

A field run shows a value that changes, drawn with the run's marks like any
text. The only field is `date`, the date of the service:

```jsonc
{"field": "date", "format": "weekday_day_month"}
```

- `format` is one of:
  - `weekday_day_month` (Sunday 7 December), the default;
  - `day_month_year` (7 December 2026);
  - `weekday_day_month_year` (Sunday 7 December 2026);
  - `short` (7/12/2026);
  - `weekday` (Sunday);
  - `time` (10:00 am), the service's start time.

  The names and the order of the parts come from the interface language. A
  format Opal doesn't know is shown as the default.
- **Which date.** In a service, that service's `core.date` and `core.time`.
  With no service (an item open in the library), the open service's, or
  else the next service day from the computer's
  [defaults](settings.md#new-services) (`service_day` and `service_time`).
  The computer's own date is never used. A service with no time shows
  nothing for `time`.
- Exports and printing write the date as it shows. Search indexes the
  field's name, not a date, because the date depends on the service.
- A field Opal doesn't know shows nothing, and is kept.

### Reusable styles

A style is a library item (`kind: style`) with a name and a set of marks:

```jsonc
{"format": "opal-item", "version": 1, "id": "0193…emphasis", "kind": "style",
 "title": "Emphasis", "content": {"marks": {"i": true, "color": "#F5C542"}}}
```

The style's name is its item title.

Runs refer to styles by id, so changing a style changes every item that uses
it. An item also keeps a snapshot of each style it uses in `styleFallbacks`, refreshed every time it is saved:

```jsonc
"styleFallbacks": {"0193…emphasis": {"name": "Emphasis", "i": true, "color": "#F5C542"}}
```

Saving refreshes the snapshots: every style the item uses gets a fresh copy
from the library, a style the library does not have keeps its old snapshot, and
snapshots of styles no longer used are dropped. Snapshots carry unknown marks
too. Items of kinds Opal does not model yet keep their snapshots unchanged.

At render time each property of a run resolves in this order, highest first:

1. A mark set on the run itself.
2. The current theme's override for the run's style.
3. The style in the library, or, only if the library does not have it, the
   item's fallback snapshot. The two are never mixed, so a mark removed from
   the library's style does not come back from an old snapshot.
4. The placeholder's own formatting, which itself comes from the theme, the
   master, the layer and the item's changes (see
   [themes](theme.md#resolution-order)).

Opal records which level supplied each property.

### Fonts

Themes that use a font outside the bundled set keep the font file in the
library's `fonts/` folder and refer to it by family and hash. Export warns if a font's licence does not allow embedding. See
[themes](theme.md#fonts).

### Themes

A theme (`kind: theme`) is how slides look: layers, masters, fonts and
style overrides, placed by constraints and relative units. It is specified in [its own document](theme.md).

### Other kinds

The other kinds Opal reads and writes:

- `slides`: like songs, without musical fields. Its `content` is the same as a
  song's; `core` may have `copyright`, a line for the copyright footer, and
  `footer`, the slides' own footer text (lines separated by `\n`). Custom
  slides show only their own footer: no footer template is filled in for
  them, and without `footer` they have none.

  **Boxes placed by hand.** A custom slide's text boxes (its words, its
  footer and any other text the theme puts on it) can be dragged and
  resized on one slide in the editor. The place is a change to that
  layer's `frame` on that slide only (`theme.overrides.sections.<section>
  .slides.<index>.layers.<layer id>.frame`, see [items'
  changes](theme.md#items-changes)), written as fractions of the slide,
  never pixels: the area is the whole slide, and each axis starts at the
  box's edge (`start`, from 0 at the left or top) and is as long as the
  box (`size`). Every member of each axis is written, so the theme's own
  margins and limits on the layer don't move it:

  ```jsonc
  "slides": {"1": {"layers": {"lyrics": {"frame": {
    "area": "canvas",
    "x": {"anchor": "start", "start": 0.17, "end": 0, "size": 0.66, "min": 0, "max": 1},
    "y": {"anchor": "start", "start": 0.19, "end": 0, "size": 0.3, "min": 0, "max": 1}
  }}}}}
  ```

  The box is the same fraction of the slide at every aspect ratio.
  Taking the slide's `frame` away (`null`) puts the theme's box back. The
  theme itself, its footer included, is never changed, and members Opal
  doesn't know are kept. Songs aren't placed by hand: they keep the
  theme's place for their words.
- `media`: see [Media files](#media-files) below.
- `camera`: see [Live feeds](#live-feeds) below.
- `presentation`: see [Presentations](#presentations) below.
- `service`: see [Services](#services) below.
- `countdown`: see [Countdowns and clocks](#countdowns-and-clocks) below.
- `web`: see [Web pages](#web-pages) below.
- `loop`: see [Loops](#loops) below.

### Media files

A media item (`kind: media`) is one picture, video or sound file from the
library, with how to play it
([example](../../schemas/examples/sunrise-loop.opal)). Adding a file
(`library.add_media`) copies it into the library beside its new item, in the
folder it was added to, or in the folder for the month it was added
(`media/2026/12/`), and makes the item. Its
`core` has no fields yet; its `content`:

| Field | Type | Meaning |
|---|---|---|
| `type` | string | `image`, `video` or `audio`. Unknown types are kept and warned about. |
| `asset` | asset reference | The file. It must also be in the item's `assets`. |
| `fileName` | string | The file's name when it was added, before any clash added a number. Optional. |
| `width`, `height` | integers | A picture's or video's size in pixels, as read from the file. Information only: never used for layout. Optional. |
| `duration` | number | A video's or sound's length in seconds, as read from the file. Optional. |
| `start`, `end` | numbers | Play only this part, in seconds (`end` after `start`). Optional. |
| `loop` | boolean | Start again at the end. Optional. |
| `volume` | number | From 0 (silent) to 1 (as recorded). Optional. |
| `fit` | string | How a picture or video fills the screen: `cover`, `contain` or `stretch`, as for a theme's image layers. Optional. |
| `focus` | `{"x", "y"}` | The point to keep in view when cropping, as for a theme's image layers. Optional. |
| `background` | `#RRGGBB` | The colour behind the picture or video: around one that is contained, and through a picture's transparent parts. Optional: black. |

A picture or video with no `fit` covers the screen. A video is placed the
same way as a picture: covering crops it around `focus`, containing leaves
the `background` colour around it, and stretching fills the screen exactly.

### Live feeds

A live feed (`kind: camera`) is a camera or capture device, a network
stream or an NDI source. Its `core` has no fields yet; its `content` has
exactly one of:

| Field | Type | Meaning |
|---|---|---|
| `device` | string | The device's name as the computer lists it, such as "Studio Camera". Each computer finds its own device by this name. |
| `url` | string | A stream's address: `srt://`, `rtmp://`, `rtmps://`, `rtsp://`, or an `https://` (or `http://`) HLS playlist. |
| `ndi` | string | An NDI source's name as NDI lists it, such as "STUDIO-PC (Camera 1)". It shows only while NDI is on. |

and optionally `audio` (play the feed's sound too) and `fit`.

### Presentations

A presentation (`kind: presentation`) is a PDF, PowerPoint, Keynote or
Impress file kept beside its item (`library.add_presentation`). Its
`core` has no fields yet; its `content`:

| Field | Type | Meaning |
|---|---|---|
| `type` | string | `pdf`, `powerpoint`, `keynote` or `impress`. Unknown types are kept and warned about. |
| `asset` | asset reference | The file. It must also be in the item's `assets`. |
| `fileName` | string | The file's name when it was added. Optional. |
| `show` | string | `drawn`: Opal reads the file and draws its slides itself, on every output, with no other application (PowerPoint `.pptx` and `.ppsx` files only; for any other file it is taken as `live`); `images`: converted to pictures that Opal shows itself, with its transitions, on every output; or `live`: opened in its own application, which Opal moves through (keeping its animations and video). Optional: PowerPoint `.pptx` and `.ppsx` files default to `drawn`, PDFs to `images`, the rest to `live`. |
| `timings` | boolean | For a presentation Opal draws: `true` or `false` says whether its slides move on by themselves after the times the file sets, whatever the computer's setting. Without it, the setting decides. |
| `notes` | boolean | `true` or `false` says whether its speaker notes show beside its slides in Preview and Live, whatever the computer's setting. Without it, the setting decides. |
| `images` | asset references | The slides as pictures, once converted, in order; each also in the item's `assets`. Optional. |
| `imagesFrom` | asset reference | The file the pictures were made from: the BLAKE3 hash of its contents when they were made. Optional. |
| `fonts` | font families | Font files added for fonts the file names, as [a theme's `fonts`](theme.md#fonts): each family with its faces, each face's file also in the item's `assets`. Used only when Opal draws the file. Optional. |
| `fontReplacements` | object | The font to use in place of one the file names: that font's name to the other's. Used only when Opal draws the file. Optional. |
| `linked` | array | The videos and sounds the file links to instead of keeping, copied in when the file was added: each an object with `link` (the link as the file writes it) and `asset` (the file it named, also in the item's `assets`). Used only when Opal draws the file. Optional. |

**Pictures kept with the item.** A PowerPoint, Keynote or Impress file is
converted to pictures when it is added (by the app, or LibreOffice), and is
added only if that made at least one picture. Opal keeps the pictures with
the item: each goes into the item's `.files` folder as a PNG
(`Slide 1.png`, `Slide 2.png`…), `images` lists them in order and
`imagesFrom` names the file they came from. A library copied to another computer then shows the presentation as pictures
there, even without the app. Before using kept pictures Opal hashes the file:
if it no longer matches `imagesFrom` (it was changed in place, for example
saved again in PowerPoint), the pictures are made again where an app can, and
the old ones, no longer used, go to the trash with other unused files. Where
no app can make them, the out-of-date pictures still show. The item itself follows a file changed in place: `asset` and the file's entry in `assets` are set to the hash the file has now, as soon as Opal notices the change (or when the library next opens), so the file stays the item's. Without
`imagesFrom`, `images` are used as they are. A PDF's pages are not kept:
Opal draws PDFs itself on every computer.

### Web pages

A web page (`kind: web`) is shown over an output. Its `core` has no fields
yet; its `content` has `url` (`https://`, or `http://` on a local network) and
optionally `zoom` (1 shows it as the page asks).

### Countdowns and clocks

A countdown (`kind: countdown`) counts down to a time of day or for a length
of time, or, with neither, is a clock
([example](../../schemas/examples/service-countdown.opal)). Its `core` has no
fields yet; its `content`:

| Field | Type | Meaning |
|---|---|---|
| `until` | `HH:MM` | Count down to this time of day (24-hour, the computer's local time). Once it has passed, the count shows zero. |
| `seconds` | number | Or count down for this long, from when it is shown live (more than 0, at most a day). |
| `heading` | string | A line above the time, such as "We begin in". Optional. |
| `finished` | string | Words shown instead of the time once it reaches zero, such as "Welcome". Optional; without them it stays at 0:00. |

`until` and `seconds` cannot both be given. The time shows as `m:ss`, or
`h:mm:ss` from an hour; a clock shows the time of day as `10:42 am`. A
countdown is one slide, drawn with its theme's lyrics placeholder: the
heading over the time.

### Loops

A loop (`kind: loop`) shows library items one after another, each for its
own time, and goes round again.
Library loops are kept in `loops/`, a flat folder, under
[readable file names](#file-names). A loop can also belong to one service
only (see [Services](#services)). Its `core` has no fields yet; its
`content`:

```jsonc
"content": {
  "defaults": {"seconds": 8, "transition": {"type": "fade", "duration": 0.6}},
  "repeat": {"times": 3, "then": "next"},
  "items": [
    {"id": "i1", "item": "0193…welcome", "title": "Welcome"},
    {"id": "i2", "item": "0193…camp", "title": "Youth camp promo.mp4"},
    {"id": "i3", "item": "0193…notices", "title": "December notices.pdf",
     "seconds": 12, "pages": "1-3", "transition": {"type": "slide"}},
    {"id": "i4", "item": "0193…starts", "title": "Service starts", "endsLoop": true}
  ]
}
```

- `defaults` (optional): the loop's Default, used by every item without its
  own.
  - `seconds`: how long an item shows, more than 0. Optional: 8.
  - `transition`: the transition into each item, as in
    [themes](theme.md#transitions). Optional: each slide's usual
    transition.
- `repeat` (optional): how many rounds.
  - `times`: the number of rounds, 1 or more. Without it the loop goes
    round for ever, and `then` is ignored.
  - `then`: what shows after the last round: `last` (stay on the last
    item), `black`, `theme` (the theme's background, with no words) or
    `next` (the next service item, or the last item when there isn't one).
    Optional: `last`. Another value is kept and shown as `last`.
- `items`, in the order they show. Each has an `id` unique within the loop
  (letters, digits, `-` and `_`), `item`, the library item's id, and
  `title`, the item's title when it was added (shown when the item has gone
  missing). Every other field is optional; an item without it uses the
  Default.
  - `seconds`: how long it shows, more than 0. For a presentation or PDF,
    the time for each page. For a video or countdown, a time replaces
    Until it ends: without one, a video plays to its end and a countdown
    runs until it reaches zero.
  - `transition`: the transition into it, replacing the Default's.
  - `pages` (presentations and PDFs): which pages show, as page numbers
    from 1 and ranges, separated by commas (`1-3,5`). Without it, every
    page. Pages past the end are ignored.
  - `sound` (videos): `false` to play without sound. Optional: on.
  - `endsLoop` (countdowns): `true` to end the loop when the countdown
    reaches zero, as if its rounds were done, so `repeat.then` follows.
  - `snapshot` and `ownCopy`: custom slides changed for one service only.
    Only in a service's copy of a loop (see [Services](#services)).
- A loop can hold custom slides, pictures, videos, presentations and PDFs,
  countdowns and web pages. Songs, Bible passages, sound files, live feeds
  and other loops can't be in a loop; one that is there anyway is reported
  and skipped.
- **Missing items.** An item the library no longer has doesn't stop the
  loop saving. It is reported, and skipped when the loop plays.
- **What shows.** Custom slides show each slide; a picture, video, web page
  or countdown is one slide; a presentation shows its chosen pages, as
  pictures. A web page with no time of its own uses the Default.
- Unknown fields are kept, in `content` and in each item.

### Services

A service (`kind: service`) is the running order for one gathering
([example](../../schemas/examples/morning-service.opal)). It is never a
library item: it travels in a [service file](#service-files-opal-service),
and the library refuses to save one.

```jsonc
"core": {"date": "2026-12-06", "time": "10:00", "titleAuto": true},
"content": {
  "themes": {"default": "0193…opal-light", "bible": "0193…scripture"},
  "entries": [
    {"id": "e6", "type": "loop", "title": "Before the service",
     "loop": {"defaults": {"seconds": 10}, "items": [
       {"id": "i1", "item": "0193…welcome", "title": "Welcome"},
       {"id": "i2", "item": "0193…sunrise", "title": "Sunrise loop"}
     ]}},
    {"id": "e7", "item": "0193…sunday-notices", "title": "Sunday notices"},
    {"id": "e2", "type": "heading", "title": "Worship"},
    {"id": "e3", "item": "0193…amazing-grace", "title": "Amazing Grace",
     "variation": "short", "notes": "Band drops out for verse 3.", "length": 240}
  ]
}
```

- `core`: `date` (`YYYY-MM-DD`) and starting `time` (`HH:MM`, 24-hour).
  `titleAuto` is `true` while the title is still made from the computer's
  `service_name` pattern ([settings](settings.md#new-services)): while it
  is, changing the date or time makes the title again. Giving the service
  a title of its own takes it away. Left out when false.
- `content.themes`: the service's themes, used ahead of the library's in
  the theme rule (items that choose their own theme still win, unless the
  computer's theme level says otherwise; see
  [the theme level](theme.md#the-theme-level)).
- `content.entries`, in running order. Each has an `id` unique within the
  service (letters, digits, `-` and `_`), because one item may appear more
  than once. An entry is either:
  - an **item** (the default): `item` is the library item's id, with
    `title` as it was when added, and optionally `variation`, `languages`
    (one, or two shown together), `notes` for the operator, a planned
    `length` in seconds, a `theme` with changes for this service (a
    `background` there alone, as `service.set_entry_background` writes
    when a picture, video or live feed is dropped on the entry, goes over
    the item's own changes rather than replacing them), a
    `transition`, `advance` (`seconds` on each slide, and `loop` to start
    again after the last), and for media `start` and `end` in
    seconds. The item may be a library [loop](#loops) (see Loops, below);
  - a **heading** (`"type": "heading"`) with a `title`, dividing the order.
    It shows nothing and may have a planned `length` (a sermon);
  - a **loop** only in this service (`"type": "loop"`; see Loops, below);
  - a **Bible passage** (`"type": "passage"`) with `passage`: `{"bible":
    "web", "reference": "John 3:16-18", "verseLayout": "verse_per_line"}`,
    the library's Bible (its file name in `bibles/`), the reference as typed
    and, if not the computer's default, how its verses go on the slides:
    `verse_per_slide` (a verse a slide), `verse_per_line` (a verse a line,
    as many whole verses as fit the theme's text box), `continuous` (run on
    as one paragraph, filling each slide; a verse may carry on onto the
    next) or `continuous_whole_verses` (run on, as many whole verses as fit;
    the default). With a second Bible, `continuous` keeps verses whole.
    Another value is kept and the default used. `secondBible` names another Bible
    whose words for the same verses are shown under the first's. Its
    `title` is the reference as the Bible names its books. It takes `notes`, `length`, `theme`,
    `transition` and `advance` like an item.

    `carried` holds the words of the verses the passage shows, so the
    service shows the same words, even on a computer without its Bibles.
    It is a list with one entry for `bible` and one for
    `secondBible`:

    ```json
    "carried": [{
      "bible": "web",
      "info": {"name": "World English Bible", "abbreviation": "WEB",
               "language": "en", "copyright": "Public domain"},
      "books": [{"id": "John", "name": "John", "chapters": [
        {"number": 3, "verses": [{"number": 16, "text": "For God so loved…",
                                  "breaks": [[0, "p"]]}]}
      ]}]
    }]
    ```

    `bible` is the Bible's id in the library the words came from, `info`
    its details as its file gives them (name, short name, language,
    copyright, licence and any others, kept), and `books` only the books,
    chapters and verses the passage shows, by OSIS id. A verse's `breaks`
    are where paragraphs and lines of poetry start, as the Bible's file
    writes them ([Bible files](bible.md#paragraphs-and-poetry)); left out
    when it has none. Unknown fields at every level are kept.

    - **When it is written.** Adding a passage (`service.add_passage`)
      takes the words from its Bibles, as this computer reads the
      reference. So does changing the range or a translation
      (`service.set_entry` with `passage_reference`, `passage_bible` or
      `second_bible`), and `service.refresh_passage`. A passage saved
      without `carried` (imported from another program) takes it the first
      time its service is opened (`service.open`) with the Bible present:
      a change to the open service, saved like any other. Saving a service
      file fills in any still missing.
    - **What shows.** A passage with `carried` always shows those words, in
      Preview and Live, the service's list of slides, the printed order,
      the stage display and through MCP; the layout settings (layout style,
      numbers, separators, book names, theme) still apply. The
      reference and Bible ids stay, so the range and translations can be
      changed. A passage without `carried` shows from its Bible.
    - **When the Bible changes.** `service.passage_status` compares the
      carried words (and the Bible's name, short name, copyright and
      licence) with what the library's Bible has for those verses now;
      `changed` asks the operator whether to take them again
      (`service.refresh_passage`, one step to undo). A Bible the library no
      longer has changes nothing (`bible_missing`).
- **Loops.** A loop is one entry, of one of two sorts:
  - **Only in this service** (`"type": "loop"`): `loop` holds the loop's
    `content`, as for a [library loop](#loops), and `title` is its title.
    Save to library makes a library loop from it, and the entry becomes an
    item entry for that loop. `ownTitle` isn't used.
  - **From the library**: an item entry whose `item` is the loop. Edit for
    this service only changes the entry's `snapshot` of the loop, as for
    songs (`useSnapshot` and `ownCopy`, below).

  A loop entry takes `notes`, `length` and `theme` like an item. Its
  `transition` and `advance` don't apply: timing and transitions belong to
  the loop's items.

  Custom slides in the service's copy of a loop (a loop only in this
  service, or the `snapshot` of a library loop with `ownCopy`) can be
  changed for this service only: the loop's item then keeps the slide's own
  copy in `snapshot`, with `ownCopy: true`, and shows it instead of the
  library's slides. Using the library's slide again takes both away. A loop
  in the library never has these.

  A `loop` name on an item entry is not read; it is kept like any unknown
  field.
- An entry's own choices win over its item's: its `theme` counts as the
  item's own theme (choosing only a theme keeps the item's `overrides`),
  its `transition` replaces the theme's for every slide of the entry
  (above the slide, section and item levels in [themes](theme.md#transitions)),
  and `start` and `end` replace a video's or sound's own.
- `snapshot`: an entry may carry a copy of its item, kept exactly as written,
  so the service opens on a computer without that library. A service file
  also includes the items themselves.
- `useSnapshot`: `true` when the entry shows its `snapshot` rather than the
  library's item. Opal sets it, with the item as it was, when a song,
  custom slides or a loop in the open service is saved while the computer's
  `update_service_on_edit` setting is off, so the service keeps what it
  had; a later save with the setting on clears both. Left out when false.
- `ownCopy`: `true` when the `snapshot` was changed for this service only
  (Edit for this service only…), with `useSnapshot` set too. The interface
  calls this Own words for songs and custom slides, and Own changes for
  loops. Saving the library's item never clears these;
  Revert to library version takes all three away. Left out when false.
- `ownTitle`: a title for this service only, shown instead of `title`
  (Rename in the Service panel, `service.set_entry`). `title` keeps the
  title the entry was added with, so taking `ownTitle` away shows it again.
  Headings and loops only in this service don't use it: their `title` is
  their own.
- Which entries show their slides in the Service panel is not saved; every
  service opens with them hidden.
- The running total and time left come from the planned lengths.

Items of kinds Opal does not know load and save without loss: their `core` and `content` are kept as written, in
canonical form.

## Folders

Items of the Media tab (`media` and `camera`) and the Presentations tab
(`slides`, `countdown`, `web` and `presentation`) can be put in folders. A
folder is a real folder inside the library's `media/` or `presentations/`
folder, so the computer's file manager shows the same folders as Opal:

```
media/Backgrounds/Christmas/snow.opal      in Backgrounds/Christmas (Media)
media/sunrise-loop.opal                    at the top of Media
presentations/Sermons/week-1.opal          in Sermons (Presentations)
slides/welcome.opal                        at the top of Presentations
```

- An item's folder comes from where its file is, below its tab's folder.
  Files anywhere else are at the top of their tab, whatever their path.
- Media added without choosing a folder go in a folder for the year and
  month they were added (`media/2026/12/`), made when needed. These are
  ordinary folders: they show in the Media tab, and items can be moved out
  of them.
- An item's `.files` folder is part of the item, never a folder of the tab.
- Folder names are at most 80 bytes, don't start or end with `.`, aren't
  names Windows keeps for devices (`con`, `com1`…), and don't use
  `/ \ : * ? " < > |`. Names in one folder differ by more than case.
- Moving an item renames its file into the folder (`name-2.opal` if the
  name is taken there). A media or presentation item's own file, and its
  `.files` folder, move with it (`Name (2).ext` if the name is taken).
  Moving it back to the top puts it in the usual folder for its kind. Its `id` stays the same, so services and loops that use
  it are unaffected, and the move can be undone.
- Renaming a folder renames it on disk. Deleting a folder never deletes
  items: everything in it, folders included, moves up into the folder
  above (a clash gets `-2`), and that can be undone.
- Folders made, renamed or moved outside Opal (in a file manager, or by a
  sync client) are picked up like any other change.

## Library files

Pictures, video, sound, presentations and fonts are kept as ordinary files,
under the names they came with. An item lists every file it uses in `assets`, each once:

```json
"assets": [
  {"path": "media/2026/12/Sunrise loop.mp4", "blake3": "3fa9c1d2…e7f8"}
]
```

- `path` is relative to the library folder, with `/` between folders, in
  Unicode NFC.
- `blake3` is the BLAKE3 hash of the file's contents, as 64 lowercase hex
  digits. It is the file's identity: everywhere else in the item, a file is
  named `"blake3:<hash>"`, and found through this list.
- **Where a new file goes:**
  - a media or presentation item's own file: beside the item's `.opal` file;
  - files an item adds for itself (a theme's pictures and videos, pictures
    on custom slides, a song's tracks, a presentation's converted
    pictures): in a folder beside the item named after its file,
    `<item file name>.files/` (`themes/opal-dark.opal.files/`);
  - fonts: in `fonts/`, shared by every theme.
- **A file the library already has** (the same hash, wherever it is) is
  used where it is, not copied again. A file used by several items lives
  with whichever added it first; deleting that item leaves it in place while
  others still use it.
- **Names.** A file keeps the name it came with, except that control
  characters and `/ \ : * ? " < > |` become `-`, full stops at the start
  (which would hide the file) and spaces and full stops at the end are
  removed, names Windows reserves (`con`, `nul`, `com1`…) get
  ` file` added, and the name is cut to 120 bytes, keeping its extension.
  A name taken in that folder (ignoring case) gets a number before the
  extension, as file managers do: `Sunrise loop (2).mp4`, `(3)` and so on.
- **Finding files.** Opal opens the file at `path`. If it's missing, or
  its size or change time differs from what Opal last hashed, Opal looks the
  hash up in its index of the library's files and uses the file it finds;
  the item's `path` is corrected the next time the item is saved. Files
  renamed or moved by hand are found again this way. A file found nowhere is
  reported on the items that use it.
- **The index** lives in the app's cache with the search index
  (`<cache>/libraries/<library id>/`), never in the library. It records each
  file's path, size, change time and hash. The first time a library is
  opened on a computer, its files are hashed in the background; after that,
  only files whose size or change time changed are hashed again. The
  library is usable while this happens. Until the index is ready, a new file
  is compared only with the library's files of the same size.
- A file no item uses moves to the trash as described in
  [Library folder](#library-folder).

## Trash

Everything Opal removes from a library goes to `.trash/` first: deleted
items, the files no item uses any more, and the files set aside when a
conflict is resolved. The folder is hidden on macOS and Linux, so Opal shows
it in a window of its own.

- **Opening it.** Library › Trash… (`library.trash`), from the command
  palette, or from Show trash on the message that follows a delete.
- **What it lists.** A table of the trash: each item's or file's name, its
  kind, the folder it was in, the day it was deleted and the days left
  before it is removed for good. Items come first, then a group of files no
  longer used. A search box filters by name.
- **Nothing extra is recorded.** The day folder gives the date, and the path
  inside it gives where the item or file was, so a trash filled by hand, or
  by another computer through a sync client, lists the same way.
- **Restore** (`library.restore`) puts the selected items and files back
  where they were. A name taken there gets a number, as for any new file
  (`name-2.opal`, `Name (2).mp4`), and a folder that no longer exists is
  made again. Restoring an item also restores the files it uses that are in
  the trash. Restoring can be undone.
- **Delete now** (`library.delete_forever`) removes the selected entries for
  good, and **Empty trash** (`library.empty_trash`) removes everything. Both
  ask first, with Cancel and OK, and can't be undone.
- **Show in Finder** (Show in File Explorer on Windows, Show in Files on
  Linux) opens the trash's folder.
- **After deleting**, the message offers Undo and Show trash, and the
  question before a delete says how long it stays ("It stays in the
  library's trash for 30 days.").

## Canonical form

Opal writes every file the same way, so the same content always gives the same
bytes, a diff shows only what changed, and loading then saving a file Opal
wrote changes nothing. Opal reads files in any layout; the next save makes them
canonical.

- UTF-8 without a byte-order mark, `\n` line endings, and a newline after the
  closing brace.
- Two-space indentation. Objects and arrays have one member per line, with
  `": "` between a key and its value, except:
  - empty objects and arrays are `{}` and `[]`;
  - an object inside an array whose values are all strings, numbers, booleans
    or `null` is written on one line, such as a run or an author:
    `{"text": "now", "i": true}`;
  - an array inside an array whose members are all such one-line objects (a
    line of runs) is written on one line too.

  So each lyric line is on its own line of the file:

  ```json
  "slides": [
    [
      "Amazing [G]grace, how [C]sweet the [G]sound",
      [{"text": "Was blind, but "}, {"chord": "D"}, {"text": "now", "i": true}]
    ]
  ]
  ```
- Known keys are written in the order this document lists them (the envelope
  in the order of its table; a run as `text` or `chord`, `style`, then marks in
  the order of the marks table). Keys a version of Opal does not know come
  after the known ones, in code point order, at every depth. Maps keyed by data
  (`metadata`, `translations`, `overrides`, `styleFallbacks`) are in code point
  order too.
- Optional fields are left out when empty, except the envelope fields that
  are always written (see above).
- Strings escape only `"`, `\` and control characters; everything else is
  written as UTF-8.
- Numbers are written in the shortest form that reads back as the same value,
  and whole numbers have no decimal point (`1`, not `1.0`). Very large or small
  numbers use an exponent (`1e+300`).
- UUIDs are lowercase with hyphens.

## Validation

Reading a file only needs the right shape, so a file with a mistake still
opens. Opal then checks it and shows each problem with where it is (a JSON
Pointer such as `/content/sections/1/id`). **Errors** break a rule of this
format (duplicate section ids, a variation order naming a section that does
not exist, a malformed key, colour or language tag) and Opal does not write
them. **Warnings** are harmless (a chord Opal cannot read, a
style used without a snapshot, a section with no slides). Custom metadata is
checked against the library's field definitions.

## File names

Opal names files with a readable slug of the title: lowercase, accents removed
from Latin letters, letters of other scripts kept, and anything else turned
into single hyphens (`Sublime Gracia del Señor` becomes
`sublime-gracia-del-senor.opal`). Slugs are at most 80 bytes, cut at a word
where possible; an empty one is `untitled`, and names Windows reserves (`con`,
`nul`, `com1`…) get `-item` added. A clash adds `-2`, `-3` and so on. The name
never matters to Opal: identity is the `id`.

## Saving and syncing

- Files are written to a temporary file in the same folder
  (`.<name>.<random>.opal-tmp`), flushed to disk, then renamed over the
  original, so sync clients never see a half-written file. A temporary file
  more than a day old is left over from a crash and is removed.
- A new item's file name is chosen when it is first saved. It stays the same
  when the title changes, so renaming a song does not look like a delete and an
  add to sync clients.
- Before writing, Opal refreshes the item's style snapshots and sets `modified`
  (and `created` for a new item) to the current time in UTC
  (`2026-11-29T10:00:00Z`). Saving an item with no changes writes nothing.
- A file Opal cannot read (a mistake in it, or a sync client still writing it)
  is reported and does not stop the library opening. An item that could be read
  before keeps its last good version until the file can be read again.
- On start-up, files whose size and modification time are unchanged are not
  re-read, so cloud-only placeholder files are not downloaded needlessly. File
  times are coarse, so a file changed in the last few seconds is read again
  anyway.
- **Changes from outside Opal.** Opal watches the library folder. Changes
  (from a sync client, another computer or a text editor) are picked up when
  the folder has been quiet for a moment; a file is looked at again only if its
  size, modification time or contents changed, so Opal's own writes never come
  back as changes. Renaming or moving a file, or a whole folder, keeps the item.
- **Conflicts.** Two or more files with the same `id` are a conflict. Opal keeps
  showing one of them (a file whose name is not a copy's, then one that can be
  read, then the shortest name) and shows the files side by side. Each conflict
  is one of:
  - a **sync conflict**: a file has a sync client's conflicted-copy name
    (Dropbox and Nextcloud `name (… conflicted copy …)`, OneDrive
    `name-COMPUTERNAME`, iCloud `name 2`, Syncthing
    `name.sync-conflict-…`);
  - a **copy**: a file has a file manager's copy name (`name copy`,
    `name - Copy`, `name (copy)`, `name (2)`) or a different title;
  - a **duplicate id**: nothing else to go on, such as the same file in two
    folders.

  The user can keep one (the others go to the trash), keep a file as a separate
  item (it gets a new `id`; its file name stays), or add one file's song or
  slides to another as a new variation. Opal suggests keeping the main file for
  sync conflicts and identical duplicates, and a separate item for copies; it
  never resolves a conflict by itself.
- **Adding as a variation.** Sections the two share unchanged are shared;
  sections with other words become overrides in the new variation; sections
  only the copy has are added, with their translations. Existing variations
  that showed every section get an explicit order so they do not change, and
  if the item had no variations, its arrangement is kept as the first.

## Versions

Every item records who wrote it and when, and a library keeps earlier
versions of each item so they can be looked at, compared, made current
again or copied to another library.

- **`history`** in the item file:

  ```jsonc
  "history": {
    "by": "Sarah Nguyen", "at": "2026-12-08T09:14:03Z",
    "copied": {"from": "My library", "by": "Grace Lee", "at": "2026-12-08T10:02:00Z"}
  }
  ```

  `by` is the name of the person who wrote this version (absent if they gave
  none) and `at` when. `copied` is set only on a version that arrived by Copy
  to library; a copy keeps the original `by` and `at`, so the author shows in
  every library. Unknown fields inside `history` are kept.
- **The version hash** names a version's content: the BLAKE3 hash of the
  item's canonical JSON without `history`, `modified`, and each asset's
  `path` (the file's `blake3` stays). Two libraries holding the same words,
  theme and files get the same hash, whoever saved them and wherever the
  files sit. It is worked out, never stored. An arrangement (a `variations`
  entry) has a hash of its own, of its canonical JSON without `notes`.
- **Version files.** `.history/<item id>/` holds a full copy of each version,
  named by when it arrived in this library and the first eight digits of its
  hash: `2026-12-08T09-14-03Z--3f9a1c2e.opal`. Each computer only adds files
  with new names, so a sync service never sees two computers write the same
  file. The folder is hidden, so the library scan, the search index and the
  library's lists never see it.
- **Saving** writes the item and a version file. If the newest version file
  is the same person's and wasn't copied, it is removed first, so a run of
  saves by one person leaves one version. Then the oldest are removed down to
  `versionsToKeep`, never the one matching the current item. Bibles keep no
  version files, only who and when.
- **Deleting** an item leaves its `.history/` folder while the item is in the
  trash; it goes when the item is removed from the trash for good.
- **Files that only old versions use** (pictures, fonts) stay in the library
  while a version file uses them.
- **The removal log.** Each computer appends a line to
  `logs/Removed items (<computer name>).log` for every item it deletes or
  removes for good: the time, the person's name (or `Unknown`), the kind,
  the title and the id. It is plain text; Opal never reads it.
- **The settings log.** Each computer appends a line to
  `logs/Library settings (<computer name>).log` whenever it changes the
  library's sharing or history settings: the time, the person's name (or
  `Unknown`), the setting (`shared`, `require_name` or `versions_to_keep`)
  and its new value (`on`, `off` or a number). Turning `shared` or
  `require_name` off needs a name. Opal never reads this log either.

## Packaged files (`.opal-pack`)

An `.opal-pack` is a zip file for sending items to someone else:

```
manifest.json          {"format": "opal-pack", "version": 1, "items": [...]}
items/<id>.opal        each item, in canonical form
assets/<hash>.<ext>    only the assets the items use
```

- `items` in the manifest lists every item as `{"id", "kind", "title"}`: the
  items asked for first, then what they use. Fields and entries a reader does
  not know are ignored.
- One pack can hold one item or a selection, with everything they use.
  Exporting follows references: the styles an item's runs use and those it
  keeps snapshots of, its theme, and their assets. Something the library
  does not have is left out (the item's style snapshots still carry its
  look).
- A service in a pack is left out when it is imported: services are
  [files of their own](#service-files-opal-service).
- Importing checks each file against the hash in its name, uses any the
  library already has, and places the rest by the rules in
  [Library files](#library-files); a media item's file goes in the folder
  for the month it was imported. It is one change that can be undone.
- An item whose `id` the library already has is skipped if it is the same
  apart from `modified`; otherwise it is imported as a separate copy with a new
  `id` by default, or can replace the library's (**update**) or be left out
  (**skip**). References to a copied item in the same pack follow the copy.
- A style with the same name (ignoring case) as a library style with a
  different `id` can be **mapped to mine** (imported items use the library's
  style; the default when the two look the same), **kept** as a separate style
  with the same name (the default when they differ), or **used** (the library's
  style takes the pack's look, and imported items use it).
- Readers reject absolute, parent-relative and backslashed paths, drive
  letters, duplicate entries (ignoring case), more than 20,000 entries, items
  over 16 MiB and items that together expand beyond 4 GiB, counting the
  bytes actually read rather than the sizes the archive claims. Assets may
  be any size: importing is refused, before anything is added, when the
  library's disk hasn't room for what the library lacks. An asset that
  expands beyond the size the archive claims is refused. Items from a newer
  format version are refused.

## Service files (`.opal-service`)

A service is saved as one file, wherever the operator chooses (Save
Service As…, starting in the folder chosen in Settings › Service, the
Documents folder unless another is chosen). It is a zip file laid out as a
pack:

```
manifest.json          {"format": "opal-service", "version": 1, "media": true, "library": "<id>", "items": [...]}
items/<id>.opal        the service first, then each item it uses
assets/<hash>.<ext>    the assets those items use
```

- It holds what the service needs to show on another computer: the
  service, its entries' items (songs and custom slides with their words,
  pictures, videos, presentations, web pages, countdowns, loops and the
  items in every loop, the service's own loops included), the themes the
  service and its entries choose, the library's default and Bible themes
  where they show, the styles their words use, and the assets of all of
  them. No Bible goes in: each Bible passage carries the
  words of the verses it shows (`carried`, above), filled in as the file is
  written.
- `"media": false` when it was saved without media (Save without media…):
  the assets of pictures, videos and presentations, and video backgrounds
  (a theme's, an item's or an entry's), stay out, while their items, and
  the other assets of themes and items, go in. The other computer needs
  those files already.
- `"library"` is the id of the library it was saved from.
  `"defaultThemes"` (`{"default": "<id>", "bible": "<id>"}`, each only
  when it applies) names the themes that show though neither the service,
  its entries nor its items choose them: `default` for songs, slides and
  countdowns, `bible` for passages. Opened with another library that would
  show other themes, they become the service's own theme and Bible theme.
  The library it was saved from keeps following its own defaults.
- The service's `title` is the file's name, without `.opal-service`.
- **Opening** (`service.open`): the items the open library doesn't have
  (by `id`) are added to it, with their assets; those it has stay as they
  are. Styles are matched by name as importing a pack does. A passage
  whose carried words name a Bible the library has (by name, ignoring
  case) shows from the library's own; nothing is added to the library's
  Bibles. Adding the items is announced like any other library change but
  is not a step to undo.
- Saving writes the whole file again, atomically. Autosave and crash
  recovery keep the open service in the app's data folder (`service.opal`,
  with `service-file.json` naming its file), never beside the file.
- Services that come in with an import from another program (OpenLP,
  EasyWorship) are saved as service files in the folder chosen in
  Settings › Service, under their titles, never over a file already there.
- Readers apply the same limits as for packs.

## Bibles (`.opal-bible`)

A zip of per-book JSON files with the translation's metadata and licence text
([specification](bible.md)). The translation's licence and attribution travel with it and
are shown with its passages.

## Versioning this format

- Every file states its `version`, a whole number from 1.
- Opal migrates older files in memory, one version at a time, and writes the
  current version when the file is next saved.
- A file with a newer version than Opal understands opens read-only, with a
  message suggesting an update. Opal reads the parts it knows and keeps the
  rest; if even those parts have changed shape, it says the file needs a newer
  Opal.
- Every object keeps fields it does not recognise and writes them back
  unchanged.
