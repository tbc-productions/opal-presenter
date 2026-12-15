# Bibles

The **Bible** panel finds a passage by its reference or its words, and shows
it live or adds it to the service. Bibles are kept in the library, and work
offline once they are there.

## Getting a Bible

A new library has no Bibles. The Bible panel offers three ways to add one:

- **Install Bibles** adds the World English Bible, King James Version
  and Berean Standard Bible, which come with Opal.
- **Download a Bible…** (also **File › Import › Download a Bible…**)
  lists hundreds of freely licensed translations in many languages from
  fetch.bible, each with its licence and credit. Search by name or language, then choose
  **Download**. A translation you already have says **In your library**.
- **Import a Bible…** (also **File › Import › Bible…**) adds a Bible file
  you are licensed to use. Opal reads OSIS, Zefania, OpenSong, USX, USFM,
  JSON (as FreeShow uses), CSV, SWORD and WordProject files, a zip of them
  (such as eBible.org’s downloads), and Bibles from OpenLP.

When you import a file, **Add a Bible** asks for its **Name** and **Short
name** (such as NLT, shown with each passage), and fills them in for
well-known translations. Only add Bibles your church is licensed to use.

Bibles from online services such as BibleGateway or YouVersion can’t be
used: their terms don’t allow keeping the text.

## Managing Bibles

**Manage Bibles…** lists the library’s Bibles with their name, short name, language and whether they keep paragraphs; the default has a tick. Open it from the button beside the Bible list in the Bible panel, from **Settings › Bibles**, or by searching for “Bibles”. The toolbar above the list acts on the Bible chosen:

- **Add** downloads a Bible, imports a file, or installs Bibles;
- **Set as default** makes a Bible the one the Bible panel starts with;
- **Edit details…** changes its name, short name, language, copyright and permissions;
- **Show in Finder** (**Show in File Explorer** on Windows) shows its file;
- **Delete…** asks first, naming the services with passages from it. Those passages keep their words, but their verses can’t change until the Bible is added again. Its file goes to the library’s trash for 30 days.

The default and removals take effect when you choose **OK**; **Cancel**
leaves the Bibles as they were.

## Finding a passage

1. Choose the translation in **Bible**. Opal remembers it, and the second
   translation if you chose one, and chooses them again the next time it
   starts. If a remembered Bible is no longer in the library, the first
   one is chosen.
2. Type a reference in the box that says **Reference or keyword**, such
   as `John 3:16-18`, `Genesis 2:5-3:6` or `Ps 23`. While you type a book,
   the books it could be are listed under the box, in the Bible’s own names and the
   interface’s language: <kbd>Up</kbd> and <kbd>Down</kbd> choose one,
   and <kbd>Tab</kbd> or <kbd>Return</kbd> fills it in, ready for the
   chapter and verses. The verses appear in the table as you type.
3. Press <kbd>Return</kbd> or choose **Show live**, or **Add to service**.
   If the passage can’t be shown, Opal says why under the box when you
   press <kbd>Return</kbd>.

To use only some of the verses, choose them in the table: click one,
<kbd>Ctrl</kbd>-click (<kbd>Cmd</kbd>-click on a Mac) to add or remove one,
<kbd>Shift</kbd>-click for a range, or **Select all verses** (beside the
box) or <kbd>Ctrl</kbd>+<kbd>A</kbd> for all; <kbd>Esc</kbd> clears the
choice. **Show live**, **Add to service** and dragging then use only those
verses, and the reference says so, such
as “Mark 12:28, 30–31”. With none chosen, they use them all.

Preview shows the passage as you type, once the reference names at least
a book and a chapter.

Put several passages in one reading by separating them with semicolons:
`John 3:16; 1 John 4:9-10`. After the first, a passage without a book uses
the same book: `Romans 5:8; 8:1`.

### Finding words

Type words instead of a reference, such as `love your neighbour`, to find
the verses that have them. Each shows its reference above its words.
Choose verses just as in a passage: Preview shows those chosen, and
**Show live**, **Add to service** and dragging use them, or every verse
found when none are chosen. If nothing is found, check the spelling, or
type fewer words.

## How verses go on slides

**Layout style** chooses how a passage’s verses go on its slides:

- **Verse per slide**: each verse on a slide of its own.
- **Verse per line**: each verse on a line of its own, as many whole
  verses on a slide as fit.
- **Continuous**: the verses run on as one paragraph, filling each slide;
  a verse may carry on onto the next slide.
- **Continuous (whole verses)**: the verses run on, as many whole verses
  on a slide as fit. This is the default.

With a second translation, **Continuous** keeps verses whole.

## How passages look

In the Bible panel:

- **Layout style** chooses how this passage’s verses go on its slides.
- **Second Bible** shows a second translation under the first (or **No
  second translation**).

In **Opal Presenter › Settings… › Bibles**, set the defaults for
new passages:

- **Layout style** and **Show verse numbers**
- **Display style** of verse numbers: `16`, `(16)`, `[16]` or `{16}`
- **Reference**: the reference line passages show, as a template:
  `{passage}`, `{bible}`, `{abbreviation}` and `{attribution}`. As it
  starts it is `{passage} ({abbreviation})`, such as “Mark 12:28–31 (BSB)”.
- **Bible theme**: the theme for passages (see
  [Themes](themes.md)). A service can choose its own Bible theme under
  **Themes for this service**.

In Bibles that mark them, the words of Jesus, section headings and
footnotes show in the table and on slides. A heading always goes with the
verse after it, and never ends a slide. The Bible theme decides how each
looks, or hides it (see [Themes](themes.md#bible-and-song-tabs)).

You can also drag the passage from the Bible panel onto the service,
Preview or Live (see [Drag and drop](services.md#drag-and-drop)).

A passage in the service keeps its own copy of the verses’ words, with the
translation’s name and copyright line. Renaming, correcting or removing a
Bible doesn’t change a service already made; see
[When a Bible’s text changes](services.md#when-a-bibles-text-changes).
