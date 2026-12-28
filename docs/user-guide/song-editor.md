# The song editor

Songs, custom slides, text styles, themes and countdowns open in an editor
window of their own. Open one by double-clicking it in the library,
selecting it and choosing **Edit**, or choosing **Edit** under Preview’s
slides. Making a **New song** or **New slides** opens the editor
straight away.

## The window

- Along the top: the **Title**, a star that marks the song a
  **Favourite**, whether your changes are saved, a **⋯** menu, and
  **Cancel** and **Save**. **Save** saves and closes the window.
- Down the left side, a strip of icons for the editor’s pages. Hover over
  one to see its name. A song or custom slides have **Words**, **Details**,
  **Arrangements** and **Translations**. A dot on **Details** means the song
  still needs its copyright information or an author. **History**, at the
  foot of the strip, lists the earlier versions the library keeps (see
  [History](library.md#history)).

The **⋯** menu has **Discard changes** and, for a song, **Export as
OpenLyrics…**, **Export as Opal file…** and **Import from file…**, which
replaces the song in the editor with one from an OpenLyrics, ChordPro or
Opal file (and others Opal can import). Nothing is kept until you **Save**.
A theme’s menu has **Export theme…** and **Import theme from file…**.

If you close the window, or quit Opal, with changes that aren’t saved, Opal
asks whether to **Save** them, **Discard** them, or keep editing.

If something stops the item being saved (an empty title, a key Opal doesn’t
understand), the status bar along the bottom of the window shows
**Issues** with how many there are. Click it to list them, and click one
to go to it in the words. Fix them, then save.

## Words

The words are one sheet of text, typed as you would on paper:

- A line such as **Verse 1**, **Chorus**, **Pre-chorus**, **Bridge**,
  **Intro**, **Ending**, **Tag** or **Instrumental** starts a section.
- An empty line starts a new slide within the section.
- Everything else is the words.

```
Verse 1
Amazing grace! How sweet the sound
That saved a wretch like me!

I once was lost, but now am found;
Was blind, but now I see.

Chorus
…
```

### Spelling

Misspelt words are underlined in red as you type, using your computer’s
own spell checker and dictionaries. Section headings and chords are never
marked, and a word isn’t marked while you’re still typing it. Right-click
an underlined word (or put the cursor in it and press the
<kbd>Menu</kbd> key, or <kbd>Shift</kbd>+<kbd>F10</kbd> on Windows) for up
to five suggestions; choosing one replaces the word, and **Undo** puts it
back. **Ignore spelling** stops marking the word until Opal quits, and
**Add to dictionary** adds it to your computer’s dictionary for good.

The same happens in the arrangement words, copyright and notes, in a
service entry’s notes and in alert messages. Translations aren’t checked.
**Settings › General** turns spell checking off or chooses its language.

### Sections and colours

Each section’s heading line sits in a band of its kind’s colour, a shade
deeper for each number, so verse 2 is deeper than verse 1. The words under
it are left plain. Preview, Live and the service use the same colours.
Choose the colours in **Opal Presenter › Settings… › Songs › Section
colours**.

### The ribbon

Above the words, the ribbon holds the page’s tools in tabs. Hover over a button to see its name. A button with a small arrow
opens a menu or a flyout under it; click beside the flyout, or press
<kbd>Esc</kbd>, to close it. In a narrow window, the ribbon scrolls
sideways: use the trackpad or the arrows at its ends.

The editor always opens on **Home**.

- **Home**: **Undo** and **Redo**; **Paste**, **Cut** and **Copy** (turned
  off when nothing is selected, or the clipboard holds no text); the
  **Font** group, with the font, its size, **Larger** and **Smaller**,
  **Change case**, **Clear formatting**, **Bold**, **Italic**,
  **Underline**, **Strikethrough**, **Superscript**, **Subscript**, the
  text colour and highlight (the eyedropper in the text colour's picker
  takes a colour from the slide: click it, then click the colour on the
  slide, or press <kbd>Esc</kbd> to give up); the **Styles** gallery (see
  [Themes](themes.md#text-styles)): hover over a style to see it on the
  selected words; and **Find & Replace**
  (<kbd>Ctrl</kbd>+<kbd>F</kbd> or <kbd>Ctrl</kbd>+<kbd>H</kbd>).
- **Insert**: a **Section** of any kind, a **New slide**, an **Optional
  break**, a **Symbol** or the service’s **Date** (see [Showing the
  service’s date](#showing-the-services-date)) at the cursor; and the
  words’ look on the slide: **Typography** (font, weight, size, colour and capitals),
  **Paragraph** (alignment and spacing), **Outline** and **Shadow**.
  A new section starts at the cursor’s line, or at the end when the
  cursor isn’t in the words. With **Automatic numbering** on (at the
  foot of the **Section** menu), it gets the number that keeps its kind
  in order, and the sections after it are renumbered, along with the
  verse order and arrangements.
- **Design**: the **Themes** gallery, the slide’s **Background** and
  **Effects**, and whether it shows the **Footer**. A video or live feed
  background is always for the whole song or set of slides, and plays
  behind the slide as you edit.
- **Transitions**: the transition into the slide, its **Direction** and
  **Duration**, and **Preview** to play it.
- **Layout**: where the words’ box sits, its line spacing and size, its
  **Margins**, **Rotate** and **Opacity**, and the theme’s **Layout** the
  slide uses.
- **Chords** (songs only): **Insert** a chord at the cursor, **Show
  chords** and **Transpose** (see
  [Chords](#chords)).
- **Review**: **Spelling** goes to the next misspelt word.

The galleries show one row of choices; the arrows beside a row page
through it, and the last arrow opens every choice, with a search box.

The **Design**, **Transitions** and **Layout** tabs start with **Apply
to**: choose whether a change is for **This slide**, the slide’s section
(shown by its heading, such as **Verse 1**) or the **Whole song** (**All
slides** for custom slides). The choice follows the cursor. Its menu also
has **Reset to Theme**, which removes every change made for that choice.
A control whose
value differs from the Theme has a dot beside it.

**Undo** takes back the last change, whether it was typing, formatting or
how slides look: there is one history for the whole editor.

### The slide

Beside the words is the slide the cursor is in, drawn as it will look
with the song’s Theme, and under it which section and slide it is and the
theme’s name. Drag the divider between the words and the slide to make
the words wider or narrower, or move it with the arrow keys once you have
tabbed to it (<kbd>Shift</kbd> moves further). Double-click it to put it
back. Opal remembers the width on this computer.

When a slide’s words don’t fit on the screen, they carry on onto more
slides: at its optional breaks if that’s enough, otherwise between lines
(never in the middle of one).

### Formatting

Select words (or put the cursor in a line) and use the **Home** tab’s
buttons, or the small bar that appears over selected words, with their
font, size, bold, italic, underline and colour. A button is lit when the
words at the cursor have its formatting, and the buttons are dimmed on a
heading line.

The words show their formatting as you type: bold, italic, underline,
strikethrough, superscript, subscript, capitals, colours and highlights,
from the buttons and from styles. Colours are made lighter or darker where
they would be hard to read against the box, keeping their hue. Font and size changes show on the slide beside
the words, not in the box, so its lines stay even.

### Chords

Put chords in square brackets just before the syllable they go with:

```
A[G]mazing [C]grace! How [G]sweet the sound
```

Chords stay with the words. They aren’t shown on the audience screen; a
stage display shows them above the words. When an arrangement is in
a different key, its chords move to that key.

The **Chords** tab works with chords:

- **Show chords** shows or hides the chords in the sheet. Hidden chords
  stay with their words while you type, and come back where they were,
  even where you delete the words.
- **Transpose** **Down** and **Up** move every chord in the song a
  semitone: its words, the words of its arrangements, and its
  translations. Each chord is spelled
  for the new key, with sharps in sharp keys and flats in flat keys, and
  slash chords and endings such as `m7`, `sus4` or `add9` are kept:
  `D/F#` in G becomes `Eb/G` in A♭. The song’s key moves with them. A song
  with no key is transposed from the key its first chord suggests.

The keyboard shortcuts are **⌘⌥↑** and **⌘⌥↓** (**Ctrl+Alt+↑** and
**Ctrl+Alt+↓** on Windows and Linux). Change them, or give **Show or hide
chords** a shortcut, in **Opal Presenter › Shortcuts…**. On the Arrangements
page, the shortcuts move the chosen arrangement’s key instead.

Chords are written with English names (B and B♭) unless you choose German
(H and B) or neo-Latin names (Do, Re, Mi…) in **Opal Presenter ›
Settings… › Songs › Chords**. The sheet and stage displays then use those
names, and chords you type are read the same way. The song itself always
keeps English names.

To transpose without changing the song, give an arrangement its own key
(see [Arrangements](#arrangements)).

### Verse order

Under the words, **Verse order** sets the order the sections are sung in.
Type the sections’ short names with spaces between them:

```
V1 C1 V2 C1 B1 C1
```

Letters are put in capitals as you type. Press <kbd>Space</kbd> or
<kbd>Return</kbd>, or leave the field, and each name becomes a pill in
its section’s colour; a name that matches no section becomes a red pill,
and its tooltip says why. <kbd>Backspace</kbd> just after a pill removes
it, the arrow keys move between pills, and a pill can be dragged to a new
place. A letter on its own, such as `C`, means the first section of that
kind.

Leave it empty to show every section once, in the order they are written.
When you leave the field (or press <kbd>Return</kbd>), a yellow warning
under it says when you haven’t entered a verse order and when not all of
the verses are in use. A name that matches no section is a red error,
listing the names you can use, and the song can’t be saved until it’s put
right.

The verse order is the song’s default arrangement. To have more than one
order, use arrangements.

### Copyright

A song without copyright information or an author has a dot on the
**Details** page’s icon. The copyright line on the slides and the
[song usage report](integrations.md#ccli) need both.

## Arrangements

An **arrangement** (sometimes called a variation) is another way of singing
the same song: another order, key or language. The words are written once;
each arrangement chooses from them.

The list on the left shows each arrangement with its order and key; the
first is the default, the one services use. The buttons above it add a
**New arrangement** or duplicate the chosen one, and **⋯** has **Make
default**, **Move up**, **Move down** and **Delete arrangement**.

For the arrangement chosen:

- **Name**.
- **Key** puts the arrangement in another key, and its chords move with
  it. The arrows either side move it down or up a semitone at a time. The
  song’s own key is set on the **Details** page; an arrangement’s key is
  counted from it, so the song needs one first.
- **Language** and **Shown with** choose the words shown, and a second
  language under them, from the song’s translations.
- Its sections, in order, each with all its words, in a list that
  scrolls. Move a section with its arrows and take it out with its **×**.
  Point between two sections (or use the one after the last) for **Add
  song section**, which adds one just there: one of the song’s sections,
  each shown with its first words, or a **New section** of its own.
- Under the list, the arrangement’s **Verse order** as pills, which can
  be typed, dragged and removed as on the Words page (see
  [Verse order](#verse-order)). Choose a section to see it on the slide
  beside the list. Right-click a section and choose **Change the words for
  this arrangement** to give it new words here only; sections you don’t
  change keep the song’s words, and **Use the song’s words** puts them
  back.

The default arrangement’s order is the **Verse order** typed on the Words
page. Without any arrangement, every section shows once, in order.

A service uses the song’s default arrangement. Choosing a different
arrangement for one service isn’t in the service panel yet.

## Translations

The song’s translations are along the top, each with how many of its
slides are translated. **Add language** finds a language by name, in its
own name or in English; **Custom language…** adds one that isn’t listed,
with a name of your choice and the language to check its spelling as.

Under the chosen translation, every slide of the song is listed with the
original words on the left and the translation on the right. Type the
translation beside each slide; a pill says whether each slide is
**Translated** or **Not translated**, and each section’s heading says how
much of it is done. The slide on the right shows the slide you’re on,
**With the original** or as the **Translation alone**. **⋯** has **Change
language…** and **Delete** the translation.

An arrangement can show a translation, or show it under the original (see
[Arrangements](#arrangements)).

## Details

The details are on cards:

- **Authors**: type a name in the box at the top, choose its role
  (**Words**, **Music**, **Words and music** or **Translation**) and press
  **+** or Return. Names already in your library are suggested as you
  type: choose one with the mouse, or with ↓ and Return. Type several
  separated by commas or semicolons, and Opal lists them and asks before
  adding them all. Each author’s role can be changed in the list, and
  **×** removes them.
- **Titles and topics**: **Alternative titles** and **Topics** work the
  same way.
- **Keys and tempos**: the keys the song is played in, each with a tempo
  in BPM and a note such as “Youth band”. The first key added is the
  **Song’s key**, the one its chords are written in.
- **Copyright**, over as many lines as it needs, and **CCLI song number**.
  The **©** button beside the copyright puts © at its start, ready to type
  the year and owner. Under them, the footer the slides will show.
- **Title slide**: **Default** follows **Settings › Songs**;
  **Show** or **Don’t show** decides for this song. A title slide shows
  the song’s title, authors and copyright before its first verse.
- **Notes**, such as a key change. Notes are never shown on the audience
  screen.

## Custom slides

Custom slides work the same way as songs: sections, slides, arrangements and translations.
Their **Details** page has **Organise**, to choose the folder they’re in,
and **Notes**.

### Showing the service’s date

Choose **Insert › Date** in the ribbon and a format to put the service’s
date in a slide, such as “Welcome, Sunday 7 December”. The menu shows
each format with the date it would give:

- **Sunday 7 December**
- **7 December 2026**
- **Sunday 7 December 2026**
- **7/12/2026**, in the order your language uses
- **Sunday**
- **10:00 am** (the start time)

It is the date of the service, never the computer’s date, so it follows the
service when you change its date or start time (see [Service
properties](services.md#service-properties)), even while the slide is live.
Editing in the library, with no service open, it shows the next service day
from **Settings › Service › New services**. The names and the order of the
parts follow the language Opal is in.

In the editor the date is lightly shaded. It counts as one character: the cursor moves over it and
<kbd>Delete</kbd> removes it whole. Printing, exports and search use the
date as it shows on the slide.

## Countdowns

Countdowns open in a small window of their own: see [Countdowns and
clocks](media-and-presentations.md#countdowns-and-clocks).
