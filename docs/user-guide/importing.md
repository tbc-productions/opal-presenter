# Importing from other apps

Opal brings in songs, slides, themes, Bibles, media and services from
other worship apps. Nothing in the other app is changed.

## Songs and slides from files

Choose **File › Import › Songs and slides from files…** and pick one or
more files. Opal reads:

| From | Files |
|---|---|
| OpenLyrics | `.xml` song files |
| ChordPro | `.cho`, `.crd`, `.chopro`, `.chord`, `.pro` and `.txt` |
| CCLI SongSelect | lyrics as text (`.txt`), and `.usr` files |
| OpenSong | song files (they usually have no extension) |
| SongShow Plus | `.sbsong` files |
| EasyWorship 6 and 7 | a service file (`.ewsx`); for the whole song library, see below |
| OpenLP | a service file (`.osz` or `.oszl`) |

While Opal imports, a card over the **Songs** panel shows how far it has
got, such as “Importing 120 of 1,450…”. Choose **Stop importing** on the
card to stop: anything already imported stays.

When it’s done, Opal says how many of each kind it imported, how many songs
it left out because the library already had them (the same title and
words), and lists anything it couldn’t import and why, such as a file that
has moved. **Show songs** goes to them. A message that lists songs Opal
couldn’t bring stays until you dismiss it.

Imported songs keep their words, sections, verse order, chords, authors,
copyright, CCLI number, key, songbooks and topics. Check a song if Opal
warns about it; for example, accented letters in a file that isn’t in
Unicode.

Opal doesn’t read EasyWorship 2007 or 2009.

## Your EasyWorship song library

Choose **File › Import › Library › EasyWorship…**, then choose the
EasyWorship library folder. On Windows it’s usually in **Public Documents
› Softouch › EasyWorship**, and the picker starts there. Any of these
works:

- the `Easyworship` folder, or the library inside it (usually `Default`);
- the folder of the version inside that, such as `v6.1` or `v7.1`;
- its `Databases` or `Data` folder, or a `.db` file in it;
- a copy, such as a backup on a USB stick or in OneDrive.

Opal brings the **Songs** panel to the front, finds the songs, then
imports them, showing its progress there. If the folder you chose isn’t
an EasyWorship library, Opal says so and what to choose instead. A library
from EasyWorship 2009 can’t be read: open it in EasyWorship 6 or 7 first.

Songs in the library that share a CCLI number become one song in Opal,
named after the first. Each other copy becomes an arrangement of it, named
after that copy’s title when the title differs, such as a medley or a
version with other words. Verses with the same words are shared, so a
copy that only changes one verse keeps the rest in step. A copy with the
same words in the same order adds nothing.

Importing the same library again brings in only the songs that are new or
changed since; the rest are counted as already in the library.

## A song copied from a web page or document

Choose **File › Import › Song…**, then paste the song (the whole page,
menus and all, is fine). Or choose a text, RTF, Word or PDF file. Opal
finds the title, authors, CCLI number, key, copyright, publisher, topics
and words, and shows them beside the text as it came, with the lines it
didn’t use dimmed. Check them, change anything that needs it, then choose
**Add song**.

Section labels come from the text. Where there are none, Opal labels
repeated blocks as the chorus and the rest as verses, and marks those
labels **Auto-generated**. The words can be changed just as in the song
editor: a label on its own line starts a section, and an empty line starts
a new slide.

With the [language model](settings-and-shortcuts.md#language-model) on,
Opal also polishes the words before you check them: it adds missing
punctuation and capitals, and corrects spelling. The model never adds,
removes or replaces a word.

In the song editor, **⋯ › Import song…** does the same for the song being
edited, replacing it; nothing is saved until you save.

With the language model on, **Tidy words** on the song editor’s **Home** tab polishes the words of the song being edited the same way. It shows the words as they are beside the tidied ones; **Use these words** puts the tidied words in the editor, keeping the song’s title and details. **Undo** puts the old words back, and nothing is saved until you save.

## Everything from OpenLP

Opal can import everything from OpenLP at once:

1. Choose **Tools › Run Setup Again…** (or use the first-run setup).
2. On the **Library** step, make or open the library to import it into.
3. Choose **Import from OpenLP…** and pick OpenLP’s data folder.

You can also choose **File › Import › Library › OpenLP…** in an open
library; the import shows its progress on the **Songs** panel in the same
way.

To find OpenLP’s data folder, open OpenLP and choose **Tools › Open Data
Folder…**, or look in:

- on a Mac: `~/Library/Application Support/openlp/Data`
- on Windows: `%APPDATA%\openlp\data`
- on Linux: `~/.local/share/openlp`

Opal imports:

- songs and custom slides;
- themes, with their background pictures, colours and text
  positions;
- Bibles;
- the pictures, videos and presentations you had listed;
- saved services, with each song and file in its place in the running order,
  each saved as a service file in the folder chosen in **Settings › Service**.

OpenLP’s alerts and song usage history aren’t imported. Fonts named in
themes don’t come with them, so a computer without the font shows Opal’s
own instead.

## Bibles

Choose **File › Import › Bible…**. See [Bibles](bibles.md#getting-a-bible)
for the formats.

Songs Opal exports as OpenLyrics (see
[Sending songs to other apps](library.md#sending-songs-to-other-apps))
come back in the same way.

## Opal files from other Opal libraries

Choose **File › Import › Opal file…** to bring in songs, slides,
themes and styles from another Opal library. See
[The library](library.md#sending-items). An Opal file can
also hold a whole service; importing it opens the service (see
[Sharing a service](services.md#sharing-a-service)).
