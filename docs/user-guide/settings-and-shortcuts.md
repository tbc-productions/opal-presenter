# Settings and shortcuts

## Settings

**Opal Presenter › Settings…** (<kbd>Ctrl</kbd>+<kbd>,</kbd>)
gathers every setting in one place. Choose a section on the left. Changes
take effect when you choose **OK**; **Cancel** leaves everything as it was,
and **Reset to defaults** puts back Opal’s own settings. Every
**Reset to default** and **Restore defaults** in Settings asks first,
naming what it will put back; nothing changes until **OK**.

Settings belong to this computer; the library is shared.

### General

- **Startup**: **Open the last library and service** when Opal starts.
  **Check for updates** looks for a newer version of Opal a few seconds
  after it opens; if there is one, the status bar says so, with a
  **Download** button that opens its download page. Opal never downloads or
  installs anything itself.
- **Appearance**: **System**, **Light** or **Dark**.
- **General**:
  - **Recent services to show**: how many service files **Opal Presenter ›
    Recent services** shows, from 0 to 20.
  - **Search the library as you type**. When this is off, type what you’re
    looking for and press <kbd>Return</kbd> to search; press
    <kbd>Return</kbd> again to open the first song found.
  - **Ask before quitting while something is live**. It isn’t asked while
    the screens show the desktop.
  - **Check spelling** underlines misspelt words in song and slide words,
    notes, copyright and alert messages (see
    [Spelling](song-editor.md#spelling)), and **Spelling language** chooses
    the dictionary: **System** follows your computer. Opal uses your
    computer’s own spell checker; on Linux, install Enchant and a dictionary
    for your language if these are greyed out.
- **Logo**: the picture shown when you blank to the logo. **Choose…** picks
  it from the library’s pictures, or **Add media…** there brings one in
  (see [Choosing a picture or video](themes.md#choosing-a-picture-or-video));
  **Fill the screen**, or show it whole on its **Background colour**.
  Until you choose one, it’s the **Opal logo**.
- **CCLI details**: your church’s **Licence number**, shown under songs’
  copyright lines and on the song usage report.

### Screens

- The connected screens are drawn as the system’s display settings arrange
  them. Click a
  screen (or use the arrow keys) and choose what it’s **Used for**: the
  **Audience**, a **Stage display**, or **Nothing**. A screen used for
  nothing shows nothing; with no screen for the audience, the slides show
  in a window. **Identify** shows each screen’s number on it. These take
  effect at once.
- **Safe area**: keeps words away from edges a projector or TV cuts off, as
  a percentage of the screen at the **Top**, **Right**, **Bottom** and
  **Left**.

### Service

- **New services**: the day services are **Usually on** and the time they
  start (or **The day it’s made**), and the **Name** new services get.
  Words in braces fill in the date and time: `{weekday}` (Sunday),
  `{date}` (6 December), `{day}` (6), `{month}` (December), `{year}`
  (2026), `{time}` (10:00 am) and `{time of day}` (morning, afternoon or
  evening). Under the name, Opal shows what a service made now would be
  called. The standard name, `{weekday} {date} {time}`, gives
  **Sunday 6 December 9:00 am**. A service made on the usual day is dated
  that day until three hours after it starts, then the next week.
  **Default folder** is where Save service as… and Open service… start
  (your Documents folder unless you choose another); services imported
  from other programs are saved there too.
- **New items**: how often new custom slides move on (**Timed slide
  interval**, in seconds, or empty for never), and the **Countdown length**
  of new countdowns.
- **Transitions**: the **Item transition**, how one item replaces another
  live, and how many seconds it takes. Blanking (to black, the theme or
  the logo) comes on and goes off with it too. **Use theme** uses the
  new item’s theme’s transition. A service entry can choose its own in its
  properties.
- **Preview and Live**:
  - **At the last slide**: **Stay on the last slide**, **Go round to
    the first slide**, or **Move on to the next service item**.
  - **Unblank when something goes live** (off at first)
  - **Unblank when a Live slide is clicked** (off at first)
  - **Put the next service item in Preview when one goes live**
  - **When the slide changes**: how the Preview and Live slide lists
    scroll. **Keep the current and next slides in view** (as it starts),
    **Keep the current slide in view**, **Scroll the current slide to the
    top** or **to the middle**, or **Don’t scroll the list**.
- **Clicking**:
  - **Preview an item when it’s chosen in the service or library**
  - **Send a Preview slide live when it’s double-clicked**. When this is
    off, double-clicking adds the item in Preview to the service.

### Songs

- **Theme**: the **Song and slide theme**, and the **Theme level**
  (see [Themes](themes.md#the-theme-level)).
- **Words**:
  - **Show song words in capitals** shows every song’s words in capitals on
    the screens. The songs themselves keep their words as written.
  - **Update the service when a song is saved**: saving a song in the
    editor changes it in the open service too, and in Preview and Live if
    they show it, on the same slide. When this is off, the open service
    keeps the words its songs had, and Preview and Live stay as they are;
    turn it back on and save the song again to bring the service up to
    date.
  - **Show a title slide before each song** adds a first slide with the
    song’s title, authors and copyright. A song can choose for itself in
    its details. In Preview and Live it is the slide marked **T**.
- **Footer**: what the copyright line under the words says. The box holds
  the template in use, starting with Opal’s own (the title and authors,
  the copyright, and your CCLI licence number). To change it, edit it and
  add the fields under it: **Title**, **Authors**, **Words by**, **Music
  by**, **Translated by**, **Copyright**, **CCLI song number**, **Songbook
  and number** and **CCLI licence number**. Click a field to put it in at
  the cursor (or at the end, when you aren’t typing in the footer), or drag
  it to any place in the text; **Undo** takes it out again. Each field is
  written in braces, such as `{title}`, and each line is a line of the
  footer. A field the song doesn’t have is left out with its part of the
  line, up to the ` – ` or ` · ` before it, so `{title} – {authors}` shows
  just the title for a song without authors, and
  `CCLI song {ccli} · CCLI licence {licence}` shows just the song number
  when no licence number is set, and just the licence number for a song
  without a CCLI number; a line whose fields are all missing is left out.
  The licence number shows on every song when it is set, and never on
  custom slides, Bible passages or media. **Example** shows the footer for
  a sample song as you type. **Reset to default** puts Opal’s template
  back (**Undo** takes that back too); it is only available once the
  template has been changed. An unchanged template gets Opal’s later
  improvements. A theme can have a footer of its own, which wins.
- **Chords**: the **Chord names** Opal shows and reads, **English** (B and
  B♭), **German** (H and B) or **Neo-Latin** (Do, Re, Mi…), in the song
  editor and on stage displays; and whether to **Show chords in the song
  editor**. Songs always keep English names. See [Chords](song-editor.md#chords).
- **Section colours**: the colour of each kind of section in the editor,
  Preview, Live and the service. Choose a colour, or type one such as
  `#3f7fc8`. **Restore defaults** puts back Opal’s colours.

### Bibles

How new Bible passages look: the **Layout style** (see
[Bibles](bibles.md#how-verses-go-on-slides)), verse numbers and how they
look, and the **Bible theme**. See
[Bibles](bibles.md#how-passages-look).

**Reference** is the line passages show in a theme’s reference area (or
first in its footer), as a template like the songs’ footer: `{passage}`,
`{bible}`, `{abbreviation}` and `{attribution}`, added with the buttons
under it. As it starts it is `{passage} ({abbreviation})`, such as
“Mark 12:28–31 (BSB)”. **Footer** is what passages show in a theme’s
footer, with the same fields; as it starts it is the Bible’s attribution.

### Media

- **Live audio device**: where the audience hears videos and audio.
- **Preview audio device**: where media in Preview is heard.

### Alerts

How alerts look: their **Position** (**Top**, **Middle** or **Bottom**),
**Text colour**, **Band colour**, **Font** and **Text size**; whether to
**Scroll the words across the screen** and how many **Times across**; and
**Hide after (seconds)** (0 keeps an alert up until you hide it). **How
alerts look** shows an example.

### Integrations

**Integrations** lists every integration, sorted by name, with its version
and whether it’s on. Choose one and turn it on or off below the list, or
double-click it (or choose **Configure**) to open its page. Each also has
its own page, indented under **Integrations**:

- **NDI**: see [Integrations](integrations.md#ndi).
- **OBS**: see [Integrations](integrations.md#obs).
- **Remote access**: tokens for assistants and remotes; see
  [Integrations](integrations.md#assistants-and-remotes).

### Language model

Opal can use a small language model, on this computer, to polish songs you
import with **File › Import › Song…**: it adds punctuation a line is
missing and corrects spelling. It is off unless you turn it on, nothing is
downloaded until you choose **Download**, and nothing you import leaves
this computer.

- **Use language model** turns it on. While it is off, the other settings
  can be read but not changed.
- **Model**: Phi-4-mini, which Opal downloads (about 2.5 GB, plus about
  20 MB for llama.cpp, which runs it), or **Custom model…**, a GGUF model
  file you already have. **Remove** deletes the download.
- **Instructions** are what the model is told. **Reset to default** puts Opal’s own back. `{language}` stands for Opal’s
  language, which spelling follows.
- **Copyright holder separator**: as written, or a vertical bar ( | ).

Commands that use the model show a sparkle while it is on.

### Advanced

**Libraries** lists every library used on this computer, with its name and
folder (hover over a long folder to see all of it). The open one has a
tick. Double-click a library, or choose it and press Return, to open it.
The buttons above the table:

- **Add a library…** opens a library folder, or makes a new library in an
  empty folder.
- **Open** opens the chosen library.
- **Rename library** gives it a new name; its folder keeps its name.
- **Move to another folder…** moves its folder, with a progress bar. The
  old folder is removed only once the copy is complete.
- **Remove from the list** takes it off this list only: its folder and
  files stay where they are. There is always one library, so the last one
  can’t be removed; removing the open one opens another first.
- **Export as an Opal file…** saves the whole open library as one file;
  **Import an Opal file…** brings one in.
- **Check for changes**, after a separator, looks through the open library
  again for changes.

**Your name** is recorded with every change you make, and shows in an
item’s history. It belongs to this computer.

Under the table, for the chosen library:

- **Shared** marks a library several people use from a shared folder. Opal
  then tells everyone who has it in their list when someone else adds or
  changes something (see [Shared libraries](library.md#shared-libraries)).
- **Versions to keep** is how many earlier versions of each item the
  library keeps, from 0 to 50 (10 unless you change it).
- **Require a name** asks for Your name before anyone changes the
  library.

### Moving settings to another computer

**Settings… › Export…** saves this computer’s settings, shortcuts
included, to a file ending in `.opal-settings`: keep it as a backup, or
take it to another computer. There, **Settings… › Import…** opens the
file and lists the settings it would replace before you choose
**Import settings**. They take effect straight away.

A few things stay with each computer and aren’t in the file: the library
and service it opens, the logo picture (choose it again on the other
computer) and the OBS password.

## Shortcuts

**Opal Presenter › Shortcuts…** lists every action, with its category and its
keys. To change one:

1. Find the action: type in **Search actions or shortcuts**, or scroll the
   list.
2. Choose it, then **Press shortcut…** beside the primary or alternate
   shortcut, and press the keys you want.
3. Choose **OK**.

If the keys already belonged to another action, Opal says so and moves them
to this one. **Clear** removes a shortcut, **Restore defaults** puts back
the chosen action’s keys, and **Restore all defaults** puts back every
one, after asking first. Shortcuts are kept on this computer.

### The usual keys

| Keys | Does |
|---|---|
| <kbd>↓</kbd> <kbd>Page Down</kbd> <kbd>→</kbd> | Next slide |
| <kbd>↑</kbd> <kbd>Page Up</kbd> <kbd>←</kbd> | Previous slide |
| <kbd>.</kbd> | Blank to black |
| <kbd>T</kbd> | Blank to the background |
| <kbd>L</kbd> | Blank to the logo |
| <kbd>D</kbd> | Show the desktop |
| <kbd>Space</kbd> | Show the slide again |
| <kbd>Ctrl</kbd>+<kbd>Space</kbd> (<kbd>⌃</kbd><kbd>Space</kbd> on a Mac) | Hide or show the audience screens (**View › Display output**) |
| <kbd>V</kbd>, <kbd>C</kbd>, <kbd>B</kbd>… then a number | Go to that section (see [Jumping to a section](preview-and-live.md#jumping-to-a-section)) |
| <kbd>Return</kbd> | Send the chosen service entry live |
| <kbd>+</kbd>, <kbd>−</kbd> | Show or hide every service entry’s slides |
| <kbd>F1</kbd> | This user guide |
| <kbd>F4</kbd> | Turn the CCLI song log on or off |
| <kbd>F7</kbd> | Alerts |
| <kbd>Ctrl</kbd>+<kbd>N</kbd>, <kbd>Ctrl</kbd>+<kbd>O</kbd>, <kbd>Ctrl</kbd>+<kbd>S</kbd> | New, open and save the service |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>S</kbd> | Save the service as a copy with a new name |
| <kbd>Ctrl</kbd>+<kbd>P</kbd> | Print the service |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd>, <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Z</kbd> | Undo, redo |
| <kbd>Ctrl</kbd>+<kbd>F</kbd> | Find in the library |
| <kbd>Ctrl</kbd>+<kbd>K</kbd> | Search |
| <kbd>Ctrl</kbd>+<kbd>,</kbd> | Settings |
| <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>↑</kbd>, <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>↓</kbd> | In the song editor, transpose up or down a semitone |

On a Mac, <kbd>Ctrl</kbd> is <kbd>⌘</kbd>. Moving to the next or previous
service item has no keys at first; add them in Shortcuts.

The running order has keys of its own while it has the keyboard (after you
click an entry), listed under **Service list** in Shortcuts: arrows to move
through it, <kbd>Space</kbd> to preview, <kbd>Delete</kbd> to remove,
<kbd>F2</kbd> to rename and more. They can share keys with other actions,
since they only work there. See
[Using the keyboard](services.md#using-the-keyboard).

The panel that has the keyboard has a blue bar under its tab; the other panels’ bars are grey. While you type in a box, no bar is blue.

<kbd>Ctrl</kbd>+<kbd>A</kbd> (<kbd>⌘</kbd><kbd>A</kbd> on a Mac) selects
everything in the list that has the keyboard: the running order, the
library’s Songs, Presentations, Media, Themes and Loops lists, and the Bible
panel’s verses. In the library it chooses only the items shown, after any
search or filters. It can’t be changed, so it isn’t in Shortcuts. In a text box it still chooses the box’s text.
