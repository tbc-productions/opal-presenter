# Bible files (`.opal-bible`)

**Status:** M4. `crates/opal-bible` reads and writes these files, imports
OSIS, Zefania, OpenSong, USX, USFM, JSON Bible, CSV, SWORD and WordProject
Bibles (and zips of them), and reads references. Bibles in a library, the
passage picker and going live follow.

A Bible file is a zip archive (deflate) holding

- `bible.json`: the translation's details and its books, in order;
- `books/<OSIS id>.json`: one file for each book's chapters and verses.

Bibles live in a library's `bibles/` folder, one file per translation.

## `bible.json`

```json
{
  "format": "opal-bible",
  "version": 1,
  "name": "World English Bible",
  "abbreviation": "WEB",
  "language": "en",
  "attribution": "Public domain",
  "copyright": "…",
  "paragraphs": true,
  "wordsOfJesus": true,
  "headings": true,
  "notes": true,
  "books": [
    {"id": "Gen", "name": "Genesis"},
    {"id": "Exod", "name": "Exodus"}
  ]
}
```

| Field | Meaning |
|---|---|
| `format`, `version` | `"opal-bible"`, and the format version (1). Newer versions are refused. |
| `name` | The translation's name. |
| `abbreviation` | Its abbreviation, shown in references ("John 3:16 WEB"). |
| `language` | A BCP 47 tag. Optional. |
| `attribution` | The words slides show with its passages, as some translations require: the footer's `{attribution}` field. Optional. |
| `copyright` | Its copyright and the terms it may be used under, as supplied. Never shown on slides. Optional. |
| `paragraphs` | `true` when its verses mark where paragraphs and lines of poetry start (below). Opal works it out each time it writes the file. Optional; absent means `false`. |
| `wordsOfJesus`, `headings`, `notes` | `true` when its verses mark the words of Jesus, have section headings, or have footnotes (below). Worked out like `paragraphs`. Optional; absent means `false`. |
| `books` | Each book's OSIS id and its name in this translation, in order. |

Unknown fields are kept.

## Books

Books are named by their OSIS ids (`Gen`, `Exod`, `1Cor`, `Rev`). The 66
books of the Protestant canon are listed in `crates/opal-bible/src/books.rs`
with their USFM codes and English names; other books (the deuterocanon) keep
the id their source gives them and come after the 66.

`books/John.json`:

```json
{"chapters": [{"number": 1, "verses": [[1, "In the beginning was the Word…"], [2, "…"]]}]}
```

Each verse is `[number, text]`, the words as plain text, or
`[number, text, marks]` when it has marks. Numbers may skip where a
translation leaves a verse out. Cross references, Strong's numbers and other
formatting are not kept. Unknown fields in the marks are kept.

### Paragraphs and poetry

A Bible that marks where its paragraphs and lines of poetry start keeps
them in `marks.breaks`: a list of `[at, kind]`, in order, where `at` is
where the paragraph or line starts, counted in characters (Unicode code
points) from the start of the verse's text, always at the start of a word,
and `kind` is what starts there:

| `kind` | Meaning |
|---|---|
| `p` | A paragraph. |
| `q1`, `q2`, `q3` | A line of poetry, indented one to three levels. |

A break at 0 is a mark on the verse itself (the verse starts a paragraph
or a line); any other is a break inside the verse. A paragraph that starts
between verses belongs to the verse after it. Other kinds are kept as
written and shown as paragraphs. Psalm 23 in the World English Bible:

```json
{"chapters": [{"number": 23, "verses": [
  [1, "The LORD is my shepherd; I shall lack nothing.",
   {"breaks": [[0, "q1"], [25, "q2"]]}],
  [2, "He makes me lie down in green pastures. He leads me beside still waters.",
   {"breaks": [[0, "q1"], [40, "q2"]]}]
]}]}
```

Bibles that mark nothing write `[number, text]` only, and `paragraphs` is
left out.

### Words of Jesus, headings and footnotes

Mark 12 in the Berean Standard Bible:

```jsonc
[28, "Now one of the scribes…",
 {"breaks": [[0, "p"]], "headings": [["s1", "The Greatest Commandment"]]}]
[30, "Love the Lord your God with all your heart and with all your soul and with all your mind and with all your strength.’",
 {"wj": [[0, 117]], "notes": [[117, "Deuteronomy 6:4–5"]]}]
```

| Mark | Meaning |
|---|---|
| `wj` | The words of Jesus: `[start, end]` in characters (code points), end exclusive, in order, not overlapping. |
| `headings` | Section headings, `[kind, text]` in order, shown at the start of the verse before its words. `kind` is `s1` to `s3`; other kinds are kept and shown as `s1`. A heading a file puts inside a verse is moved to the next verse. |
| `notes` | Footnotes, `[at, text]`: the caller goes after character `at` (the end of the word it follows); the text is plain words. |

**On slides.** A passage keeps the breaks: when verses run on, a verse that
starts a paragraph or line starts a new line; a break inside a verse starts
a new line in every layout; and a line of poetry is indented two em spaces
for each level past the first.

## Importing

| Format | Read from |
|---|---|
| OSIS | `<osis>`: the title, `osisIDWork` (the abbreviation), `xml:lang` and rights from the header (the Copyright, and the Attribution too when it is one short line); verses by their `osisID` (`Gen.1.1`), whether a `<verse>` holds its words or marks their start (`sID`) and end (`eID`). Paragraphs (`<p>` or `<p sID>`), lines of poetry (`<l>` or `<l sID>`, at their `level`), line breaks (`<lb>`) and the KJV's `<milestone type="x-p">` are kept as breaks. `<q who="Jesus">` (or its `sID`/`eID` milestones) marks the words of Jesus, `<title type="section">` a heading, and a `<note>` that isn't a cross reference a footnote. |
| Zefania | `<XMLBIBLE>`: the title, identifier, language and rights from `<INFORMATION>`; `<BIBLEBOOK bnumber>` (1 Genesis to 66 Revelation) and its `bname`, `<CHAPTER cnumber>`, `<VERS vnumber>`. Strong's markup keeps its words. `<BR art="x-p">` and `<BR art="x-nl">` start paragraphs. `<CAPTION>` is a heading for the verse after it, `<NOTE>` a footnote, and red `<STYLE css="color:red">` the words of Jesus. |
| USX | `<usx>`, one book per file: `<book code>` (USFM codes), the `\h` heading as the book's name, `<chapter number>` and `<verse number>` milestones; a verse ends at its `eid`, or at the next verse or chapter in older files. A `<para>`'s style marks breaks as USFM's markers do. `<char style="wj">` marks the words of Jesus, `<para style="s1">` (`s`, `s1`–`s3`) a heading, and `<note style="f">` a footnote (without its `fr`); other headings (`mt`, `r`, `d`) and cross references are left out. |
| USFM | Text starting `\id`, one book per file ([USFM 3](https://ubsicap.github.io/usfm/)): `\id CODE` (the USFM code; any description after it, such as `World English Bible (WEB)`, names the translation when nothing else does), `\h` as the book's name, `\c` and `\v` (`\v 3-4` starts verse 3). Paragraph and poetry markers are breaks: `\q`, `\q1`–`\q3` (`\q4` as `\q3`), `\qm1`… lines of poetry at their level, `\qr`, `\qc` at the first; `\p`, `\m`, `\pi`, `\b`, `\li` and the other paragraph markers paragraphs (a later marker before the next words replaces an earlier one, so `\b \q1` is a line of poetry); `\nb` carries the paragraph on. Printed paragraph signs (¶) start paragraphs and are not kept as words. Character markers keep their words, without attributes after `\|` (such as Strong's numbers). `\wj … \wj*` (and `\+wj`) marks the words of Jesus; `\s`, `\s1`–`\s3` are headings; `\f … \f*` is a footnote, keeping the words of `\ft`, `\fq`, `\fqa`, `\xt` and the like, without its caller and `\fr`. Endnotes, cross references (`\x`), alternate numbers, other headings (`\ms`, `\mr`, `\r`, `\d`) and introductions are left out. |
| JSON Bible | One JSON object with `books`, as FreeShow uses ([types](https://github.com/ChurchApps/json-bible), MIT): `name`, `abbreviation`, `metadata` (`title`, `identifier`, `language`, `copyright`, `publisher`); each book's `number` (1 Genesis to 66 Revelation; else its USFM `id` or name), `name` and `chapters`; each chapter's `number` and `verses`; each verse's `number` and `text` (`endNumber`, for verses printed together, starts at `number`). Notes (`*{…}*`) are footnotes, headings (`# … #`) section headings and `!{…}!` the words of Jesus; bold, italic, underlined and struck-through words keep their words without the marks; `¶` and line breaks between words start paragraphs. |
| CSV | Two files chosen together: a books file (`1,1,Genesis,Gen`: number, testament, name, short name) and a verses file (`1,1,1,"In the beginning…"`: book number or name, chapter, verse, words). A first row of headings is skipped; fields are quoted with `"` (doubled inside) and may run over lines. A book is placed by its name, else by its number (1 Genesis to 66 Revelation). A verses file alone works when it names its books. |
| OpenSong | `<bible>` with `<b n="Genesis">`, `<c n="1">` (or `Psalm 23`) and `<v n="1">` (`n="2-3"` starts verse 2; a missing number follows the one before). A book is placed by its name, else by its place in the file when the file has 66, 39 (Old Testament) or 27 (New Testament) books. `<INFORMATION><title>` names the translation. A line break between a verse's words starts a paragraph. |
| SWORD | A module's `mods.d/<name>.conf` (choose it in an installed SWORD folder), or the module's zip. `Description` is the name, the section name the short name, `Lang`, `Copyright` (the Attribution) and `DistributionLicense` (the Copyright) fill the rest. The text is read from `DataPath`: `ModDrv` RawText or RawText4 (`ot.vss` and `ot`) and zText or zText4 (`ot.bzv`, `.bzs`, `.bzz`, or `.czv` and `.vzv` for chapter and verse blocks) with `CompressType=ZIP` (zlib). The index is laid out as the KJV versification, so other versifications are refused. LZSS (the default when `CompressType` is absent), bzip2, xz and locked (`CipherKey`) modules are refused with a message saying why. OSIS, GBF and ThML markup is reduced to words, keeping breaks: OSIS's as above; GBF's `<CM>` (the paragraph ends, so the next words start one), `<CL>`, `<PP>` (poetry) and `<PI>` (an indented line); ThML's `<p>` and `<br>`. OSIS `<q who="Jesus">` and GBF `<FR>…<Fr>` are the words of Jesus, OSIS `<title type="section">` and GBF `<TS>…<Ts>` headings, OSIS `<note>` (not cross references) and GBF `<RF>…<Rf>` footnotes. |
| WordProject | The zip downloaded from wordproject.org: `index.htm` (a link to `NN/1.htm` for each book, `NN` being 1 Genesis to 66 Revelation, with the book's name as its words; the `faded` line is the translation's name and the end of the title, after ` - `, its short name) and the chapter pages `NN/C.htm`, whose `textBody` has a `<span class="verse">` before each verse. |

Books outside the 66 (CSV, OpenSong, SWORD and WordProject files may have the
deuterocanon) are kept under the names the file gives them. `bible.inspect`
lists them as `unrecognised_books`, and the naming dialog shows them. A file that gives no translation name
is named after the file.

An **OpenLP Bible** (`.sqlite`, from its data folder's `bibles/`) is read
from its `metadata` (`name`, as "Name (ABBR)"; `copyright`, the Attribution; `permissions`, the Copyright),
`book` (`book_reference_id` 1 Genesis to 66 Revelation) and `verse`
(`book_id`, `chapter`, `verse`, `text`) tables; a line break between a
verse's words starts a paragraph. A Bible OpenLP downloaded from a website
as it was read (`metadata` `download_source`, such as
BibleGateway) holds only the chapters that were viewed, so it is imported
with "(partial download)" after its name.

A **zip** of Bible files (such as eBible.org's USFM downloads) is read as
the files inside it ending `.usfm`, `.sfm`, `.usx`, `.xml`, `.osis` or `.json`, in
name order; other files in it (copyright pages, fonts, signatures) are left
out.

## Downloading

**Download a Bible…** (`bible.catalogue`, `bible.download`) lists and
downloads the openly licensed translations in
[fetch.bible](https://fetch.bible)'s collection. It needs no key
or account, and its terms allow translations to be kept offline.

- The catalogue is `https://v1.fetch.bible/manifest.json`, kept for an hour.
  Each translation in its `bibles` gives its names (English and its own),
  abbreviation, year, licence (a named licence, or what it forbids:
  commercial use, changes, use without credit) with a link, credit
  (`attribution`), and the books it has (`books_ot`, `books_nt`: all, or a
  list). Translations are listed English first, then by language, with
  fetch.bible's recommended ones first.
- A translation's books are USFM files,
  `https://v1.fetch.bible/bibles/<id>/usfm/<book>.usfm`, fetched six at a
  time and read as USFM (above), then saved like any imported Bible. Its
  name, abbreviation and language come from the catalogue; its Attribution
  is the credit (or the licence, for a public-domain translation), and its
  Copyright names the licence, its link and fetch.bible.
- fetch.bible has the 66-book canon only, numbered as in the King James
  Version. Copyrighted translations such as the NIV are not in it.
- Downloads use HTTPS, checked against the operating system's own
  certificates.

## Bundled Bibles

Three public-domain translations ship with Opal in
`crates/opal-bible/bundled/` (see its `NOTICE`): the World English Bible
(British spelling), the King James Version and the Berean Standard Bible.
They were downloaded from fetch.bible with Opal's downloader, and keep their paragraph and poetry marks, the
words of Jesus, section headings (the BSB, and the KJV's Psalm 119 letters)
and footnotes. `bible.add_bundled` copies them into the open
library, skipping any it already has by name; the interface does this when
it makes a new library, and an empty Bible panel offers it. The King James
Version remains under Crown rights in the United Kingdom.

## References

`crates/opal-bible/src/reference.rs` reads what people type: `John 3:16`,
`Jn 3.16-18, 20`, `1 Cor 13`, `Gen 1:1–2:3`, `Ps 23:1–3; Rom 8:28`. Books
match by name, OSIS id, USFM code, common abbreviation, or the start of a
name when only one book begins that way. `;` separates parts, each naming
its book or continuing the last; `,` adds verses of the same chapter (after
a verse) or more chapters (after a chapter). A book alone means its first
chapter.
