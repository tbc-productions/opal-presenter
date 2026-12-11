# Importers

**Status:** M2 phase 2. `crates/opal-import` turns songs and slides from other
programs and file formats into [library items](library-item.md). Until the
library commands arrive (phase 3), `opal-cli import` writes the results to a
plain folder.

Where a format has no public documentation, this page records what sample
files show.

## How an import works

```rust
let mut importer = Importer::new(Ids::random());
let out = importer.import_path(Path::new("Songs"))?;
// out.items, out.assets, out.warnings, out.skipped
```

- `Format::detect` recognises a file by its extension and first few
  kilobytes, or a data folder by its databases. `import_path` imports a
  file, a data folder, or every recognised file in a folder (recursively, in
  name order). `import_as` forces a format; `import_bytes` imports a file
  already in memory.
- Each item comes with its source (`file.cho`, or `songs.sqlite#12` for a
  database record). Items are validated with `opal_model::validate`; an item
  with an error is skipped rather than written, and validation warnings (such
  as a chord Opal cannot transpose) are passed on.
- **Warnings** name the source, the item and, where it applies, the field as a
  JSON Pointer into the item (`/core/key`). **Skipped** entries say why an item
  could not be imported at all. Both have Fluent messages in
  `i18n/en-AU/import.ftl` (item validation warnings use `library.ftl`).
- One bad song never stops the rest, and nothing panics on bad input.
- **Files** the items use are listed each once, with their BLAKE3 hash, an
  extension and their original name. Items name them `blake3:<hash>`; where
  each is written, and its `assets` entry, follow
  [Library files](library-item.md#library-files).
- Output is the same for the same input, apart from item ids. `Ids::sequential()`
  gives predictable ids for tests.
- Text files may be UTF-8 or UTF-16, with or without a byte-order mark. Anything
  else is read as Windows-1252, with a warning.

### Shared mapping

| Source | Item |
|---|---|
| Title | `title`; further titles become `core.alternateTitles` |
| Authors | `core.authors` with `words`, `music`, `words-and-music` or `translation`; one person named for words and music becomes `words-and-music` |
| Copyright, CCLI number, key, tempo, songbooks, topics | The `core` fields. A CCLI number with other characters, a key Opal cannot read and a tempo that is not beats per minute are kept in metadata with a warning. Keys are normalised (`E♭ major` → `Eb`, `Dmin` → `Dm`). |
| Verse order | The first variation, `default`, named “Default”. Names match without regard to case, and `c` finds `c1` (and the reverse). Names the song does not have are left out with a warning. With no verse order there is no variation, so every section shows once. |
| Sections | Ids from the source's names (`v1`, `c`, `p2`), made unique (`v1-2`, with a warning). Types from the name's letter or word. Labels such as “Verse 1”, “Chorus” and “Chorus 2” (a type's number is left out when it has only one section numbered 1), or the label the source gives. Sections with no text are dropped. |
| Lines and slides | Chords inline (`[G]`), formatting as runs, empty lines at the edges of a slide trimmed. A line with no formatting is a plain string. |
| Languages | `content.language` and `content.translations`, keyed by section id. A translated section the original does not have becomes a section of its own, with a warning. |
| Comments and notes | The item's `notes`, separated by blank lines. |
| Favourite mark | The item's `favourite`. |
| Everything else | `opal.import:` metadata (below). |

### Metadata keys

| Key | Value |
|---|---|
| `opal.import:source` | The format: `openlyrics`, `chordpro`, `songselect-text`, `songselect-usr`, `opensong`, `plain-text`, `songshowplus`, `easyworship`, `easyworship-service`, `openlp`, `openlp-service` or `openlp-theme`. |
| `opal.import:source-id` | The record's id in a database, or the song's position in a ChordPro file with several. |
| `opal.import:key`, `:ccli`, `:tempo` | A key, CCLI number or tempo that did not fit the core field, as written. |
| `opal.import:time` | Time signature, such as `3/4`. |
| `opal.import:capo` | Capo fret. |
| `opal.import:released` | Year or date of release, as written. |
| `opal.import:publisher` | Publisher, or SongSelect's administrator. |
| `opal.import:arrangers` | List of arrangers. |
| `opal.import:artist` | List of performing artists (ChordPro). |
| `opal.import:album` | Album (ChordPro). |
| `opal.import:keywords` | Search keywords (OpenLyrics). |
| `opal.import:theme` | The name of the theme the source used. OpenLP themes are imported as Opal themes, but songs are not set to use them: whether OpenLP used a song's own theme depended on its settings. |
| `opal.import:created`, `:modified` | The source's dates, as written. OpenLP and OpenLyrics dates have no time zone, so they cannot fill the item's own `created` and `modified`. |
| `opal.import:credits` | Credits under custom slides (OpenLP). |
| `opal.import:media` | List of `{"asset": "blake3:…", "name": …, "type": …}` for the files a song plays (OpenLP). |
| `opal.import:folder` | The folder an OpenLP picture, media file or presentation was listed in (`Easter/Banners`). |
| `opal.import:other` | Anything else, as an object of the source's names to strings (a name given twice becomes a list). |

## OpenLyrics

XML from [openlyrics.org](https://docs.openlyrics.org), versions 0.8 and later.
Detected by its namespace (`http://openlyrics.info/namespace/2009/song`).

- **Properties.** `titles` (the one marked `original="true"` first),
  `authors` by `type` (`arrangement` goes to `opal.import:arrangers`),
  `copyright`, `ccliNo`, `key`, `tempo` (`type="text"` goes to metadata),
  `songbooks`, `themes` (as topics), `comments`, `verseOrder`, `released`,
  `timeSignature`, `publisher`, `keywords`. Others (`variant`, `version`,
  `transposition`) go to `opal.import:other`. `modifiedDate` is kept as
  `opal.import:modified`.
- **Lyrics.** Each `<lines>` is a slide. Lines are split by `<br/>` (0.9 and
  later) or are `<line>` elements (0.8). OpenLP writes
  `<p style="page-break-after: always;"/>` inside lines for a forced split;
  that starts a new slide too. A `<lines break="optional">` and the
  `<lines>` after it share a slide with an [optional
  break](library-item.md#optional-breaks) between them (OpenLP writes its
  `[---]` so). `<instrument>` sections become instrumental
  sections of chords, a `<beat>` at a time. Section names `v`, `c`, `p`, `b`,
  `i`, `e`, `o`, `s` and `m` (bridge) with numbers and letters (`v1a`) give the
  type; other names are imported as Other with a warning.
- **Chords.** Both styles: `<chord name="G7"/>` before a syllable, and
  `<chord root="C" structure="min7" bass="Eb">text</chord>`. Structures become
  the usual suffixes (`min7` → `m7`, `halfdim7` → `m7b5`, `maj7` → `maj7`);
  unknown structures (chord formulas) are written as they are, with a warning.
  Note names in the `german`, `dutch`, `hungarian`, `english-b` and
  `neolatin` notations (`chordNotation`) are converted to English (`H` → `B`,
  `B` → `Bb`, `Fis` → `F#`, `Sol` → `G`).
- **Formatting.** `<tag name="…">` becomes runs, nested as written. A tag's
  `<format>` definition is read for bold, italic, underline, strikethrough,
  superscript, subscript, text colour (including OpenLP's
  `-webkit-text-fill-color`), background colour, capitals
  (`text-transform: uppercase`, `font-variant: small-caps`), relative sizes
  (`font-size` in `em` or `%`) and `font-family`. Without a usable
  definition, OpenLP's default tag names are used (`st` bold, `it` italic,
  `u` underline, `su` and `sb`, colours `r`, `b` (black), `bl`, `y`, `g`, `pk`,
  `o`, `pp`, `w`). Other tags keep their text without formatting, with a
  warning.
- **Languages.** The original language is the original title's, or the first
  verse's; when some verses name no language, theirs is the original and
  every verse that names one is a translation. Verses in other languages
  become translations. Transliterations
  (`translit`) are left out with a warning.
- **Comments** inside lines go to the item's `notes`, prefixed with the
  section name.
- **Not imported:** OpenLP's `<olp:design>` slide designs (a warning; they are
  laid out in pixels), `<lines part>` (voice parts) and `repeat`.

### Exporting OpenLyrics

`library.export_openlyrics` (the item menu's **Export › OpenLyrics…**) writes
songs and custom slides as OpenLyrics 0.9. Importing the file gives back
the same song as far as the format allows
(`crates/opal-import/tests/openlyrics_export.rs` checks the round trip).
The writer is `opal_import::openlyrics_export`:

- **Properties.** The title (`original="true"`, with the words' language
  when known), alternate titles, authors (`words-and-music` as two
  authors, `words` and `music`), `opal.import:arrangers` as `arrangement`
  authors, copyright, CCLI number (digits only), key, tempo (`bpm` when it
  is a whole number from 30 to 250, otherwise `text`), songbooks, topics
  as themes, and the notes as comments, one a paragraph. `released`,
  `timeSignature`, `publisher` and `keywords` come back from their
  `opal.import` metadata. The default variation's order is `verseOrder`.
  `modifiedDate` is the item's `modified`.
- **Sections** are `<verse>` elements named for their type: the section's id
  when it is an allowed name starting with its type's letter, else the
  letter and a number (`v1`, `c`, `p1`, `b`, `i`, `e`, `o2`; tags and other
  sections are `o`, which reads back as Other). An instrumental section of
  chords only, a line to a slide, is an `<instrument name="s1">` with a
  `<beat>` for each chord. Translations are verses with their `lang`.
- **Slides** are `<lines>`; an optional break splits a slide into a
  `<lines break="optional">` and the `<lines>` after it.
- **Chords** are `<chord root="…" structure="…" bass="…"/>` when the suffix
  is one the structures table names (`m7` → `min7`); any other is written
  `<chord name="…"/>`, the 0.8 form Opal and OpenLP read but the 0.9
  schema doesn't list.
- **Formatting** is a `<tag>` per mark around the text, defined in `<format>`
  under `application="Opal Presenter"` as HTML: `st` (`<strong>`), `it`,
  `u`, `strike`, `su`, `sb` (OpenLP's names where it has them),
  `colour-RRGGBB`, `highlight-RRGGBB`, `caps`, `small-caps`, `size-150`
  (`font-size:150%`) and `font-…`. A run's style is written as the
  formatting it gives (from the library, else the item's own copy).
- **Not written:** other variations and their replacement words and keys,
  section labels, themes, a mark turned off (`false`), tracks, favourites
  and custom metadata.

Exporting to a folder names each file after the title and authors
(`Amazing Grace (John Newton).xml`), adding `-2`, `-3`… rather than writing
over a file that is there. An empty `items` exports every song.

## ChordPro

Files with the extensions `.cho`, `.crd`, `.chopro`, `.chord`, `.pro` and
`.chordpro`, or any file with `{title`, `{t:`, `{start_of_…}` or `{new_song`.
Follows [chordpro.org](https://www.chordpro.org/chordpro/chordpro-directives/).

- **Meta-data:** `title`/`t`, `subtitle`/`st` (alternate titles), `lyricist`
  (words), `composer` (music), `arranger`, `artist`, `copyright`, `album`,
  `year` (released), `key` (the first; later ones are key changes and go to
  `opal.import:other`), `tempo`, `time`, `capo`, `tag` (topics), and
  `{meta: name value}` for any of these. `sorttitle`, `sortartist` and
  `duration` go to `opal.import:other`. `{ccli}` is read as the CCLI number.
- **Sections.** `start_of_verse`/`sov`, `start_of_chorus`/`soc`,
  `start_of_bridge`/`sob` and custom `start_of_…` environments (`intro`,
  `ending`, `coda` and so on map to types; others are Other, labelled with
  their name). A label comes from the argument or `label="…"`. Inside an
  environment a blank line starts a new slide; outside one, lyrics are verses
  split at blank lines.
- `{chorus}` repeats the last chorus. If a song uses it, the song gets a
  default variation with the order as written.
- `{new_page}`, `{new_physical_page}` and `{column_break}` start a new slide.
  `{new_song}` starts another song in the same file.
- **Lyrics.** `[G]` chords, `[*Rit.]` annotations (kept like chords, so shown
  as written), markup (`<b>`, `<i>`, `<u>`, `<s>`, `<sup>`, `<sub>`, `<big>`,
  `<small>`, `<tt>`, and `<span>` with `foreground`, `background`, `weight`,
  `style`, `underline`, `strikethrough`, `font_family` and percentage
  `size`), and the entities `&lt;`, `&gt;`, `&amp;`, `&quot;` and `&apos;`.
- **Comments.** `{comment}`, `{comment_italic}`, `{comment_box}` and
  `{highlight}` go to the item's `notes`, except as below.
- **Dialects.** Directive names in any case; selectors (`{title-guitar}`) are
  ignored; `{c: Chorus}` and lines such as `Verse 1:`, `[Chorus]` or
  `(Bridge)` used as headings start sections; chord-only lines above lyrics
  are merged into the lyrics by column. `#` lines are comments.
- **Not imported:** `tab`, `grid`, `abc`, `ly`, `svg` and `textblock` blocks
  (a warning each); fonts, sizes, colours, chord diagrams (`define`,
  `chord`), `transpose`, `image` and page layout, silently; `x_` directives,
  silently as the specification asks. Other unknown directives give a
  warning. A song with no title is named after the file (or its first line,
  when a file holds several songs).

## CCLI SongSelect

### Plain-text export (`.txt`)

Detected by `CCLI Song #`, `CCLI Song No`, `www.ccli.com` or `SongSelect` in a
`.txt` file.

- The first line is the title.
- Each section starts with a heading after a blank line (`Verse 1`,
  `Chorus`, `Pre-Chorus 2`, `Bridge (x2)`; the heading is kept as the
  label). Blank lines inside a section start new slides. Lyrics before any
  heading are a verse. Chord sheets, with chords on the line above the
  lyrics, are merged by column.
- The footer starts at `CCLI Song # <number>`. The next line lists the
  authors separated by `|` (SongSelect does not say who wrote what, so they
  have no role), unless it is already a copyright line (starting with `©` or
  `Copyright`, or saying `Public Domain`). The lines after it are the
  copyright, joined with `; `. `CCLI License #` (the church's licence) goes to
  `opal.import:other` as `ccli-licence`; the terms of use and reproduction
  notes are dropped.
- Current exports put the authors before the footer instead, comma-separated
  in a one-line paragraph of their own after the last section. When the
  footer names no authors, that paragraph is read as the authors (split at
  commas and `|`) rather than as a slide, unless it is a heading or a chord
  line.

### `.usr` file

An INI-style file: a `[File]` section with `Type=SongSelect Import File`, then
a section named `[S A<number>]` (or `[S <number>]`), whose number is the CCLI
song number, with:

| Field | Mapping |
|---|---|
| `Title` | Title. |
| `Author` | Authors separated by `|`, written `Last, First` (turned round). |
| `Copyright` | Copyright. |
| `Admin` | `opal.import:publisher`. |
| `Themes` | Topics, separated by `/t`. |
| `Keys` | The first is the key; others go to `opal.import:other`. |
| `Fields` | Section names, separated by `/t` (`Verse 1`, `Chorus`); an unknown name is Other, with a warning. |
| `Words` | Section texts, separated by `/t`; lines separated by `/n`, and an empty line starts a new slide. |

Other fields go to `opal.import:other`.

## Copied text and documents

`copied` reads a song from text copied off a web page or out of a document,
for `library.prepare_song` (File › Import › Song…). `document` gets the
text out of a file first: `.txt` (as any text file), `.rtf`, `.docx` (the
paragraphs of `word/document.xml`) and `.pdf` (through the PDF renderer).

The result is a `SongDraft`: the details, the sections, the changes made,
and the source's lines, each marked used or not. `library.add_song` turns a
draft into a song.

- **Details** come from label lines (`Title`, `Authors`, `CCLI Song #`,
  `Key`, `Copyright`, `Publisher`, `Themes`, and similar), with the value on
  the same line after a colon or on the next line. A line starting `©`
  is the copyright. A short first line before a blank line is the title.
  Authors and topics are split at commas, bars, `&` and `and`, and at names
  run together (`Matt RedmanJonas Myrin`).
- **Words** start after a `Lyrics` marker (when one is followed by words,
  not another label) or at the first section heading, and end at the next
  label or copyright line. Each heading (`Verse 1`, `Chorus`, `Bridge`…)
  starts a section, wherever it falls; a blank line starts a new slide.
- **No headings**: each block between blank lines is a section. A block
  that comes again is the chorus, the rest are verses in order, and the
  verse order follows the blocks. Each guessed label is recorded as a
  `label` change, so the window can say so.

With the language model on, `opal-lm` asks it twice. First, with the
whole page, for the details: the title, authors and topics (each kept only
when the page has it), and the line numbers of the other details and of
the words (the line is copied from the source, never retyped). Then, with
the song's lyric lines alone as a list, for the same lines tidied as the
instructions say. Each answer line goes with its lyric line, or, when the answer is out of
step, with the next line that says the same. An edit is kept only when it
changes punctuation, capitals or spelling, and anything else is dropped. A
word spelt another way is recorded whole; a word that only changes its
capitals changes letter by letter. Each kept edit is recorded in the draft
as a `punctuation`, `capitals`, `spelling` or `title` change, with the old
and new text as segments, for tools that want to show it; the Import song
window shows only the result.

## OpenSong

From the format's documentation
(<https://opensong.org/development/file-formats/>, and the lyrics rules in
<https://opensong.org/documentation/getting-started/>). An XML file with a
`<song>` root, usually with no extension. It is detected by a `<song>` root
with `<lyrics>` and at least one field only OpenSong uses (`<presentation>`,
`<hymn_number>`, `<key_line>`, `<alttheme>`, `<user1>` or `<aka>`).
OpenLyrics files, which also have a `<song>` root, are detected first.

| Field | Mapping |
|---|---|
| `title` | Title. |
| `author` | Authors, split at commas, semicolons, `&` and "and"; no roles. |
| `copyright`, `ccli`, `key`, `tempo` | The core fields (a bad CCLI number or key is kept in `opal.import:other`, with a warning). |
| `aka` | An alternative title. |
| `theme`, `alttheme` | Topics, split at semicolons. |
| `presentation` | The default variation's order, matched to section names without regard to case. |
| others (`hymn_number`, `capo`, `timesig`, `key_line`, `user1`–`user3`, `style`) | `opal.import:other`, with any attributes. |

In `<lyrics>`:

- `[name]` starts a section: `V` verse, `1`–`9` numbered verses, `C`
  chorus, `B` bridge, `P` pre-chorus, `T` tag, with any number after the
  letter (`V2`). Other names become Other sections labelled with the name,
  with a warning.
- Lines starting with a space are lyrics; lines starting with `.` are chords,
  merged by column into the lyric line below (a chord line with no lyrics
  under it is a line of chords on its own).
- `||` in a lyric line starts a new slide there. Each section starts on its
  own slide anyway.
- Lines starting with anything else are not described by the documentation:
  their text is kept as lyrics, with a warning naming the character.

## SongShow Plus

SongShow Plus song files (`.sbsong`) are undocumented; this is what sample
files show.

A file is a run of **blocks**, ended by four zero bytes. Each block is a
little-endian 32-bit number saying what it holds, a 32-bit length, then that
many bytes holding a list of **values**. Each value starts with a marker
byte:

| Marker | Value |
|---|---|
| `0x02` to `0x05` | An integer of 1 to 4 bytes (the marker less one), little-endian. |
| `0x06` | Text, after a one-byte length. |
| `0x0C`, `0x12`, `0x14` | Text, after a four-byte length. |
| `0x09` | Nothing (an empty field). |

Text is UTF-8 in every sample; anything else is read as Windows-1252, with a
warning. Lines end with CR LF.

| Block | Values | Mapping |
|---|---|---|
| 1 | text | Title. |
| 2 | text | Authors, separated by ` / ` and written `Surname, Given`; turned round to `Given Surname`. |
| 3 | text | Copyright. |
| 5 | text | CCLI number, alone or after words such as `CCLI No:`. Anything else is kept in `opal.import:other` with a warning. |
| 12, 20, 24 | number, text | A verse, chorus or bridge with that number, and its words. |
| 37 | text, text | A section with its own name (`Verse 1`, `Ending`, `Spoken words`), and its words. Names Opal knows set the section type; others make an Other section labelled with the name. |
| 29 | text | A topic (one block each). |
| 30 | text | Comments. |
| 31 | text | One entry of the verse order, by section name (one block each). Becomes the default variation's order. |
| 35 | text | Songbook name. |
| 36 | number | The song's number in the songbook (0 for none). Without a songbook it is kept as `song-number` in `opal.import:other`. |
| others | | Kept in `opal.import:other` as `block-<n>` when they hold anything (samples have block 11, three keys in columns such as `F  G  Ab`, and block 38, a code such as `0718`). |

In a section's words an empty line starts a new slide. A block that runs
past the end of the file, or a marker Opal doesn't know, stops the reading
there: what came before is imported, with a warning.

## EasyWorship 6 and 7

EasyWorship's files are undocumented; this is what sample files show.

**Song database.** EasyWorship keeps songs in two SQLite files,
`Songs.db` and `SongWords.db`, in `Databases/Data` under its data folder.
Detected (when the format isn't named) from that folder, its `Databases` or
data folder, or either file. Named as `easyworship` (File › Import ›
Library › EasyWorship), Opal also looks up to two folders down from what was
chosen, so the `Easyworship` folder, a library such as `Default` and a
version folder such as `v6.1` all work, as does any `.db` file in the data
folder. Both files must be SQLite (EasyWorship 2009's `Songs.DB` has the
same name on computers that ignore case). When more than one database is
found at the same depth (a backup beside the library), the one whose
`Songs.db` changed last is used. A folder holding only EasyWorship 2009's
songs is refused with a message of its own.

| Column | Mapping |
|---|---|
| `song.title` | Title. |
| `song.author` | Authors, split at `/`, else `;`, else `,`. |
| `song.copyright` | Copyright. |
| `song.administrator` | `opal.import:publisher`. |
| `song.description` | The song's notes. |
| `song.tags` | Topics, split at `;` and `,`. |
| `song.reference_number` | The CCLI number when it is only digits, otherwise `reference-number` in `opal.import:other`. |
| `word.words` (by `song_id`) | The words, as RTF; read without the formatting. |

A song with no words is skipped, with a message saying so.

Songs in one database that share a CCLI number are imported as one song:
the first (by `rowid`) is the song, and each later copy is added to it as a
variation. A copy's section with the same words as one of the song's is
shared; one with the same name and other words is an override in the
copy's variation; any other section is added to the song and shown only in
that variation. The song's own order is written out, so it doesn't show
the added sections. The variation is named after the copy's title when it
differs (which also becomes an alternate title), otherwise it is numbered.
A copy with the same words in the same order adds nothing. Duplicates by
any other measure (a reference number that isn't digits, a title) are kept
apart.

**Service file (`.ewsx`).** A zip holding `main.db`, SQLite again. Its
stored checksum is wrong in every sample, so it is not checked: the whole
file is read and its length compared instead. Songs are `presentation` rows
with `presentation_type` 6 (with the same columns as above); their slides
are `slide` rows in `order_index` order, and each slide's words are the RTF
of its song-text element (`element_type` 6, `element_style_type` 4) in
`resource_text`. Other kinds of presentation in a service (scripture,
media) are not imported.

**Words.** In the words, an empty line starts a new slide. A slide whose
first line names a section, as a word ("Verse 1", "Chorus", "Pre-Chorus",
"Bridge", "Tag", "Intro", "Ending", or "Slide" for an Other section),
starts that section, and a note in brackets after it ("Chorus (soft)") goes
to the song's notes. Other slides continue the section before them, or
start a verse. A section written out again with the same name and words
(a chorus after every verse), or a service slide shown again, is one
section shown again: the order becomes the default variation.

EasyWorship 2007 and 2009 (Paradox `Songs.DB` and `Songs.MB`) and their
service files (`.ews`) are not read.

## OpenLP data folder

Detected as a folder (or its `Data` folder) holding `songs/songs.sqlite`,
`custom/custom.sqlite`, `images/images.sqlite`, `media/media.sqlite` or
`presentations/presentations.sqlite`. The databases are opened read-only.
The schema below is from sample databases (OpenLP's database `metadata`
version 9), and the theme and service formats from sample files.

A data folder is imported in this order, so later parts can use earlier
ones: themes, songs, custom slides, Bibles, pictures, media,
presentations, then services. The report counts what was imported of each
kind (`ImportOutput::counts`) and lists what didn't, with why; the
`library.import` command returns the same as its `library_imported` event,
and the first-run setup shows it.

### Songs (`songs/songs.sqlite`)

| Table | Columns used |
|---|---|
| `songs` | `id`, `title`, `alternate_title`, `lyrics`, `verse_order`, `copyright`, `comments`, `ccli_number`, `theme_name`, `create_date`, `last_modified`, `temporary`, `is_favourite`; `search_title` and `search_lyrics` are derived and ignored. Older databases' `song_book_id` and `song_number` are read too. |
| `authors` | `display_name` (or `first_name` and `last_name` when it is empty). |
| `authors_songs` | `author_id`, `song_id`, `author_type`: empty, `words`, `music`, `words+music` or `translation`. |
| `song_books`, `songs_songbooks` | Book `name`; `entry` per song. |
| `topics`, `songs_topics` | Topic `name`. |
| `media_files` | `file_path` (a plain path, or JSON `{"__Path__": [parts]}`), `type`, `weight` (order). Paths are tried as written, inside the data folder, and in `songs/audio/<song id>/`. Missing files give a warning. |

Columns not listed go to `opal.import:other`. **Temporary** songs (kept only
for a service) are not imported; the report counts them.

The `lyrics` column holds XML:

```xml
<?xml version='1.0' encoding='UTF-8'?>
<song version="1.0"><lyrics language="en">
  <verse type="v" label="1" lang="en"><![CDATA[First line
Second line
[---]
{st}Bold{/st} and a [G]chord]]></verse>
</lyrics></song>
```

- `type` is a letter (`v`, `c`, `b`, `p`, `i`, `e`, `o`) or, in some
  databases, a word (`Verse`, `Chorus`, `Ending`). `label` is the number. The
  verse order refers to `type` + `label` (`v1 c1 v2`).
- Lines are separated by newlines. A line `[---]` is an optional split,
  which OpenLP uses only when the text does not fit: it becomes an [optional
  break](library-item.md#optional-breaks) inside the slide. Any other
  `[-…-]` line, such as `[--}{--]`, is a forced split and starts a new slide.
- `{tag}…{/tag}` are formatting tags with the names above; `{br}` is a line
  break and `{p}` is ignored. Tags a user defined for themselves (`{tt}`,
  `{cg}` in the samples) keep their text without formatting, with a warning.
- A bracketed chord (`[G]`, `[D/F#]`) is a chord; other bracketed text stays
  as text.
- A verse whose `lang` differs from the lyrics' `language` is a translation.
- Lyrics that are not XML (very old databases) are split into verses at blank
  lines.

### Custom slides (`custom/custom.sqlite`)

Table `custom_slide`: `id`, `title`, `text` (the same XML, with
`type="custom"`), `credits` (to `opal.import:credits`) and `theme_name`. Each
becomes a `slides` item with one unlabelled section, `slides`, holding every
slide in order.

### Themes (`themes/<name>/<name>.json` or `.xml`)

Each theme folder becomes an Opal [theme](theme.md) of the same name. A
folder with neither file is listed as skipped; `thumbnails/` and the
pictures beside the folders are OpenLP's previews and are ignored.

OpenLP 3 writes JSON, grouped (`{"font": {"main": {"size": 40}}}`) or flat
(`font_main_size`); OpenLP 2 wrote XML, with settings in elements and
attributes (`<font type="main"><size>40</size><location x="10" …/>`,
`<shadow shadowColor="#000000" shadowSize="5">True</shadow>`). All are read
into the same flat names first: `background_*`, `font_main_*`,
`font_footer_*` and `display_*`.

**The screen.** Sizes in a theme are points and pixels on the screen it was
made on, which OpenLP does not record (except some themes'
`display_size_width` and `display_size_height`). Otherwise the screen is
worked out from a text area left in OpenLP's default place: the footer is
96% of the width and starts 90% down (8% high); the main area is 86% high.
With both areas moved by hand it is taken as 1920 × 1080, with a warning.
The Opal theme's `aspect` is the class nearest that screen's shape.

| OpenLP theme | Opal theme |
|---|---|
| `background_type` `solid`, `background_color` | `background`. |
| `gradient`: `start_color`, `end_color`, `direction` | A full-screen `shape` layer with a gradient: `vertical` 180°, `horizontal` 90°, `leftTop` 135°, `leftBottom` 45°, `circular` radial. `background` is the start colour. |
| `image`: `filename`, `border_color` | An `image` layer (`contain`, as OpenLP fits pictures, or `background_fit` when given), the picture an asset; `background` is the border colour. The file is found as written, in the theme's folder, or by its name there; some themes hold it as a `data:` URL. A missing picture gives a warning. |
| `video` | A `video` layer, the same way. |
| `transparent` | `background` `#00000000`. |
| `stream` | Not imported (a warning); `background` is the border colour. |
| Main area (`font_main_*`) | A text layer, `lyrics` placeholder, in a master `lyrics` for songs and slides. |
| Footer area (`font_footer_*`) | A text layer, `copyright` placeholder, in the same master. OpenLP's own footer lines become Opal's standard footer. |
| `x`, `y`, `width`, `height` with `override` | The layer's frame, as fractions of the screen. Without `override`, OpenLP's default place: main 2% in from the left, right and top, 86% high; footer 2% in, from 90% down, 8% high. |
| `name` | `format.font`. A font other than Opal's bundled ones gives a warning; a computer without it uses Opal's default font. |
| `size` (points) | `format.size`: the points as pixels (4/3 each) over the screen's height. |
| `bold`, `weight`, `italics` | `weight` (the theme's, else 700 bold or 400), `italic`. |
| `color` | `format.color`. |
| `line_adjustment` | `lineHeight`: 1 plus the adjustment as a percentage. |
| `letter_adjustment` (pixels) | `letterSpacing`, in ems. |
| `outline`, `outline_size`, `outline_color` | `format.outline`. OpenLP's size is how far the outline reaches past the letters, so the width is twice the size, as a fraction of the font size. |
| `shadow`, `shadow_size`, `shadow_blur`, `shadow_color` | `format.shadow`: the size is both offsets, as fractions of the font size. |
| `display_horizontal_align` (0 left, 1 right, 2 centre, 3 justify), `display_vertical_align` (0 top, 1 middle, 2 bottom), and their `_footer` forms | `align` and `verticalAlign` of each layer. |
| `display_slide_transition`, `_type`, `_speed`, `_direction`, `_reverse` | `transition`: fade, slide (left, or right reversed; up, or down reversed) and zoom as they are; convex and concave become a push, with a warning. Normal is 0.8 seconds, fast 0.4, slow 1.2. With transitions off, a cut. |

Songs keep their theme's name in `opal.import:theme` but are not set to use
the theme: whether OpenLP used a song's theme depended on its theme level.

### Theme files (`.otz`)

A theme exported on its own is a zip named `.otz` holding the theme's
folder (`<name>/<name>.json` or `.xml`, and its background picture). It is
unpacked into a folder of its own in the computer's temporary folder
(names that would leave it are skipped, and at most 512 MB is unpacked),
read exactly as a data folder's theme, and the folder removed. The Themes
tab's **New › Import theme files…** imports them.

### Bibles (`bibles/*.sqlite`)

Each Bible database is read by `opal-bible`'s OpenLP reader
(`ImportOutput::bibles`), named from its `name` metadata ("New International
Version (NIV)" is the name and the abbreviation), or from the file's name
when that is empty. A Bible downloaded a chapter at a time is named "(partial
download)". `alternative_book_names.sqlite` is OpenLP's list of other names
for books, not a Bible, and is left out. `library.import` adds each to the
library's Bibles, or uses the library's own when it already has one with
the same name and abbreviation.

### Pictures, media and presentations

`images/images.sqlite`, `media/media.sqlite` and
`presentations/presentations.sqlite` each list files in a table `item`
(`id`, `name`, `file_path`, `file_hash`, `folder_id`), with folders in
`folder` (`name`, `parent_id`). OpenLP 2's pictures are in
`image_filenames` (`filename`, `group_id`). Each file that is still there
becomes a media item (a picture, video or sound file) or a presentation item
(PDF, PowerPoint, Keynote or Impress), with the file as an asset and the
folder in `opal.import:folder`. OpenLP 3 keeps its own copy of a file under
a hash (`library/ddb775….mp4`), so the item is titled from `name` (the last
part, when it is a path) without its extension, and the asset keeps that
name; when `name` does not name a file of the same type, the title comes
from the file's own name.

A path is tried as written, inside the data folder, then (for a data folder
copied from another computer) under the same plugin folder of this one, and
by its name in the plugin folder. Files not found, discs and streams
(`optical:…`, `devicestream:…`, `networkstream:…`) and files of other types
are listed as skipped.

### Services (`.osz`, `.oszl`)

Service files in the data folder (`servicemanager/` and the folder itself)
are imported with it; one can also be imported on its own, detected by the
extension, or by a zip whose first file is `.osj`. A service file is a zip:
the service as JSON (`service_data.osj` since OpenLP 3, `<name>.osj`
before) and, except in "lite" `.oszl` files, the files it uses, named by
their SHA-256 hash and extension (OpenLP 3, the header's `stored_filename`
or a slide's `file_hash`) or by their original path (OpenLP 2).

The JSON is a list. `{"openlp_core": {"service-theme": …}}` names the
service's theme; each `{"serviceitem": {"header": {…}, "data": […]}}` is an
entry. The header has `plugin` (or `name`), `title`, `notes`, `theme`,
`timed_slide_interval`, `auto_play_slides_loop`, `start_time` and
`end_time`; songs also have `audit` (title, authors, copyright, CCLI number),
`data` (`authors`, `ccli_number`) and `xml_version` (the song as
OpenLyrics). `data` holds the slides: `raw_slide` and `verseTag` for text,
`title`, `path` and `file_hash` for files.

The service becomes a `service` item titled from the file's name, with a
date and time from it when it has them ("Morning 2026-11-29 09-30"). Each
entry becomes:

| Plugin | Entry |
|---|---|
| `songs` | The song with the same title and an author in common (or the same CCLI number), else the same CCLI number, else the same title: first among those imported alongside, then in the library. Otherwise the song is added from `xml_version` (read as OpenLyrics), or from the slides (sections from `verseTag`, repeats as the order). |
| `custom` | The slides with the same title, else slides made from `raw_slide`. |
| `bibles` | A passage entry when the title ends with a known Bible's abbreviation or name ("John 3:16-18 NIV", "(NIV)") and the rest is a reference. Otherwise slides from the passage's words, with a warning. |
| `images` | One entry per picture (with a warning when there are several), each a media item: one with the same file already, or a new one. |
| `media` | A media item the same way, with `start` and `end` (seconds; milliseconds when the length is implausibly long). |
| `presentations` | A presentation item the same way. |
| others (`alerts`…) | Listed as skipped. |

A file is found in the zip by those names, else where it was on disk (the
slide's `path`, or `path` and `title`), else in the data folder as for
plugin files; missing files are listed as skipped. On each entry, `notes`
become the entry's notes, `timed_slide_interval` its `advance` (with
`loop`), and an item `theme` the entry's Opal theme. The service theme becomes
`content.themes.default`. A theme with no matching Opal theme gives a warning.
`library.import` gives an imported service file the library's songs,
slides, themes, files and Bibles to match against, and when a Bible gets a
different id in the library, passage entries follow it.

Pictures from one OpenLP entry become separate entries and don't loop
together.

### Not imported

Alerts (`alerts/alerts.sqlite`) and song usage (`songusage/songusage.sqlite`).
The report counts each.

## `opal-cli import`

```
opal-cli import SOURCE --out FOLDER [--services FOLDER] [--format NAME]
```

Writes `songs/<slug>.opal`, `slides/<slug>.opal`, `themes/`, `media/` and
`presentations/` likewise, `bibles/<id>.opal-bible`, and each file the items
use, placed and named as in [Library files](library-item.md#library-files),
into `FOLDER`, never replacing a file already there (a clashing item name
gets `-2`, `-3`; a clashing file name gets `(2)`, `(3)`). Services are written as
`<slug>.opal-service` files, with everything they use, into the `--services`
folder (by default the folder `FOLDER` is in), as Opal saves services. It
refuses to write into a library folder: to import into a library, use
File › Import in Opal. Warnings and skipped items are printed with their Fluent
messages, then a summary.

## Tests

`crates/opal-import/tests/fixtures/` holds small synthetic files for each
format (public-domain hymns and invented text), including awkward cases:
Windows-1252 and UTF-16 files, CRLF line endings, missing fields, odd verse
orders, unknown sections and tags, nested formatting, malformed XML and empty
items. The OpenLP databases are built from SQL scripts at test time, with
two themes (JSON and XML), a Bible, listed files and a service file zipped
from `service.osj`. The SongShow Plus and EasyWorship fixtures are
public-domain sample songs. `tests/expected/` holds each fixture's imported
items as canonical `.opal` files and a report; run the tests with `OPAL_BLESS=1` to rewrite them
after a deliberate change, then review the diff.
