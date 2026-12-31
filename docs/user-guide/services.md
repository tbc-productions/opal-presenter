# Services

A **service** is the running order for one gathering: the songs, readings,
slides, videos and headings, from top to bottom. It lives in the
**Service** panel, and is saved as a file of its own (ending in
`.opal-service`) wherever you choose, like a document.

There is always a service open. When Opal starts it opens the last one (unless
Settings › General says to start empty), or else starts a new one, named for
the next service day. A new service with no changes is never asked to be
saved.

## Starting, opening and saving

The buttons at the top of the Service panel, and the **Opal Presenter**
menu:

| Button | Menu | Does |
|---|---|---|
| **New service** | **File › New service** (<kbd>Ctrl</kbd>+<kbd>N</kbd>) | Starts an empty running order. If the open service has changes that aren’t saved, Opal asks first. |
| **Open** | **File › Open service…** (<kbd>Ctrl</kbd>+<kbd>O</kbd>) | Chooses a service file and opens it. **File › Recent services** lists the ones you opened or saved lately. |
| **Save** | **File › Save service** (<kbd>Ctrl</kbd>+<kbd>S</kbd>) | Saves the service to its file. The first time, it asks where, as Save As does. |
| | **File › Save service as…** (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>S</kbd>) | Saves the service as a new file and carries on in that one. The file it came from stays as it was last saved. Untick **Include media** in the window to leave out its pictures, videos, presentation files and video backgrounds, for a computer that has them already. |

The open and save dialogs start in the folder chosen in **Settings ›
Service › Default folder** (your Documents folder unless you choose
another). The service takes the file’s name, which shows in the window’s
title.

You don’t need to start a service first: adding a song when none is open
starts one.

A new service is named and dated for the next day your services are
usually on, such as **Sunday 6 December, morning**. Change the day, the
time and the name in **Settings › Service › New services** (see
[Settings](settings-and-shortcuts.md#service)).

Opal keeps your changes as you work, even before you save; until you do, the right of the status bar says **Unsaved changes**. Click it to save. If Opal or the computer stops unexpectedly, the
service reopens marked **Automatically recovered**. Save it to keep it.

Quitting with unsaved changes asks first: **Save**, **Don’t save** (the
changes are gone, and the service is not recovered next time) or
**Cancel**.

## What a service file holds

A service file holds everything the service needs to show on another
computer: the words of its songs and custom slides, the verses of its
Bible readings (never the whole Bible), its themes and text styles, and
its pictures, videos and presentation files (unless it was saved without
media). Send it by email or a USB stick, or keep it in a shared folder.

Your library’s default themes go in too, when the service shows with them.
On a computer with other defaults, they become the service’s own themes.

When you open a service file, the songs, slides, themes and files in it
that your library doesn’t have yet are added to the library; those it has
already stay as they are.

Double-clicking a service file opens it in Opal too, in the Opal that’s
already running if there is one. If the open service has changes that
haven’t been saved, Opal asks whether to save them first. Double-clicking a
pack (`.opal-pack`) opens it to choose what to import, and an item file
(`.opal`) is added to the library.

## Adding to the service

- In the library, select an item and choose **Add to service**, or
  right-click it and choose **Add to service**.
- In the Bible panel, choose a passage and **Add to service** (see
  [Bibles](bibles.md)). The service keeps the words of the verses, so the
  reading still shows if the Bible changes or isn’t on the computer.
- With something in Preview, choose **Add to service** under its slides.
- Drag items in (see below).

New entries go at the end of the running order; drag them to move them.

The **+** in the service toolbar opens a menu: the kinds of thing in the
library (**Songs**, **Slides**, **Pictures**, **Videos** and so on),
then **Heading** and **New loop…**. Choosing a kind opens the search
limited to that kind; <kbd>Return</kbd> adds the result. A kind with nothing in the library is
dimmed, and its tooltip says why. **Heading** adds a heading, such as
“Sermon” or “Response”, to divide the service. **New loop…** makes a loop
(see [Looping several items](#looping-several-items)).

To add something quickly, press <kbd>Ctrl</kbd>+<kbd>K</kbd> (or choose the
magnifying glass at the top of the rail) and type part of a title, or a
Bible reference such as `John 3:16-18`. Songs, the Bible passage, media
and presentations are listed first, then commands. A kind chosen from the
**+** menu shows as a chip in the search; <kbd>Backspace</kbd> removes it to
search everything. <kbd>Return</kbd> adds the one chosen to the service; <kbd>Shift</kbd>+<kbd>Return</kbd> previews
it, <kbd>Ctrl</kbd>+<kbd>Return</kbd> shows it live and
<kbd>Alt</kbd>+<kbd>Return</kbd> opens it to edit, as shown beside it.

### Drag and drop

Drag a song or other item from the library, or the passage from the Bible
panel, and drop it where it belongs in the running order. A line shows
where it will go. Drag an entry up or down to move it.

To make a loop, drag a picture, video, presentation or custom slides onto
the middle of another such entry in the running order (“Drop to make a
loop with …”); onto a loop’s row, it joins the loop (“Drop to add to …”).
Dropped between two rows, it goes there. Library items can’t be
dropped on each other; to make a loop in the library, choose several and
right-click (see [Looping several items](#looping-several-items)).

Drop anything on the slides in **Preview** (“Drop to preview”) to check
it, or on the slides in **Live** (“Drop to go live”) to show it straight
away. Service entries can be dropped there too. The Preview and Live
pictures stay clear while you drag, and nothing happens if you drop on
them.

Files from outside Opal can’t be dropped in; add them with **New** in the
library instead.

### Changing an entry’s background

Drag a picture, video or live feed from the **Media** tab onto the middle
of a song, custom slides, countdown or Bible passage in the running order.
The row says “Drop to use as background”; drop it there, and that
entry shows it behind its words.

Over the slides in **Preview** or **Live**, while they show a song,
custom slides, countdown or Bible passage, the list splits in two. Drop on
the top half to show the picture, video or feed itself (“Drop to preview”
or “Drop to go live”), or on the bottom half (“Drop to use as
background”) to put it behind the words; the screens change straight
away. When what they show can’t take a background, the whole list shows
the picture, video or feed.

On an entry, this changes the background for this service only: the song
or slides in the library stay as they are. **Undo** takes it back. To put
an entry in the running order instead, drop it near the top or bottom edge
of a row.

When Preview or Live shows something straight from the library rather
than from the service, the background lasts only until something else is
shown there. Going live from Preview keeps it. The library’s item never
changes.

## The running order

Each entry shows its kind’s icon and its title. A second line shows only
when it adds something: the item’s own title under an entry renamed for
this service, **Own words**, or the first line of its notes. Hover over
the entry to read the whole note.

Once any entry has a planned length (see [An entry’s
properties](#an-entrys-properties)), each entry shows its start time
(from the beginning of the service) on the left and its planned length on
the right, and the service’s heading shows the total. Once the service is
under way, the heading shows the planned time left. A video or sound has
its length already, so adding one shows the times.

The arrow beside an entry (**Show slides**) shows its slides under it, a
line each. A song’s slides each start with their section’s short label,
such as **V1** or **C1**, beside a bar in the section’s colour, as in
Preview and Live; a Bible passage’s start with the verse they begin at,
and other slides with their number.
**Expand all** in the service toolbar (or <kbd>+</kbd>) shows every entry’s
slides; **Collapse all** (or <kbd>−</kbd>) hides them again.

Right-click an entry, or choose the **⋯** beside it, for everything you can
do with it: **Preview**, **Go live**, **Edit in library…**,
**Edit for this service only…**, **Rename**, **Properties…** and, last,
**Remove from service**. A presentation also has **Edit in PowerPoint** (see
[Editing a presentation](powerpoint-files.md#editing-a-presentation)). A loop’s menu also has **Save to library** and the choices
in [Looping several items](#looping-several-items).

Pictures, videos and presentations show a small picture of themselves in
place of their icon, and a presentation’s slides (once shown with the arrow
beside it) each show theirs.

An entry with something wrong has a mark after its title. Hover over it to
read what’s wrong and what to do. A red mark means the entry
can’t be shown: its item was taken out of the library, its file can’t be
read, or the picture, video or presentation file it shows is missing. A
yellow mark means it shows, but not as planned: a Bible passage whose
Bible isn’t in the library shows the words it keeps, and an entry whose
theme was taken out shows with the usual theme. Screen readers hear the
message with the entry.

### Choosing several entries

Hold <kbd>Shift</kbd> and click to choose every entry between the one you
chose and the one you click; hold <kbd>Ctrl</kbd> (<kbd>⌘</kbd> on a Mac)
and click to add or take away one entry. The move buttons, dragging and
**Remove** then act on all of them together.

### Moving and removing

The buttons under the running order act on the chosen entries: **Move to
the top**, **Move up**, **Move down**, **Move to the bottom** and **Remove
from service**. Removing several entries is one change, so **Edit › Undo**
(<kbd>Ctrl</kbd>+<kbd>Z</kbd>) puts them all back. Removing a loop always
asks first, whether alone or with other entries (see [Looping several
items](#looping-several-items)).

### Renaming an entry

Choose **Rename** from an entry’s menu (or press <kbd>F2</kbd>), type a new
title, and press <kbd>Return</kbd>; <kbd>Esc</kbd> keeps the old one. The
new title is for this service only, such as “Opening song”: the song in
the library keeps its name, which shows under the new title. Rename it to
nothing to show the song’s own title again. Renaming a heading changes its
words.

### Words for this service only

To change a song for one service only, choose **Edit for this service
only…** from the entry’s menu. The editor opens on the entry’s own copy, saying **Changes
are for this service only**; save as usual. The song in the library, and
any other service using it, stays as it is.

An entry with words of its own shows a pencil after its title and **Own
words** under it. Choose **Revert to library version** from its menu to
go back to the song as the library has it. Saving the song in the library
doesn’t change an entry’s own words.

### Using the keyboard

Click an entry and the running order takes the keyboard: its border turns
blue and a ring shows the entry the keys are on. Then:

| Key | Does |
|---|---|
| <kbd>↑</kbd> <kbd>↓</kbd> | Move through the entries and the slides shown under them |
| <kbd>Shift</kbd>+<kbd>↑</kbd> <kbd>↓</kbd> | Choose the entries above or below too |
| <kbd>Home</kbd> <kbd>End</kbd> | Go to the first or last entry |
| <kbd>→</kbd> <kbd>←</kbd> | Show or hide an entry’s slides (<kbd>→</kbd> again goes into them) |
| <kbd>Space</kbd> | Put the entry, or the slide, in Preview |
| <kbd>Return</kbd> | Show it live, and give the keyboard back to Live |
| <kbd>F2</kbd> | Rename the entry |
| <kbd>Alt</kbd>+<kbd>Return</kbd> (<kbd>Option</kbd>+<kbd>Return</kbd> on a Mac) | Open the entry’s properties |
| <kbd>Delete</kbd> | Remove the chosen entries |
| <kbd>Ctrl</kbd>+<kbd>↑</kbd> <kbd>↓</kbd> | Move the chosen entries up or down (<kbd>Ctrl</kbd>+<kbd>Home</kbd> and <kbd>End</kbd>: to the top or bottom) |
| <kbd>Ctrl</kbd>+<kbd>A</kbd> | Choose every entry |
| <kbd>Esc</kbd> | Give the keyboard back to Live |
| A letter | Go to the next entry whose title starts with it; type more letters quickly to narrow it down |

Use <kbd>⌘</kbd> for <kbd>Ctrl</kbd> on a Mac. Keys the running order
doesn’t use, such as <kbd>Page Down</kbd> from a presentation remote and
<kbd>.</kbd> to blank, still control Live. Letters that are shortcuts (such
as <kbd>D</kbd>, <kbd>L</kbd> and <kbd>T</kbd>) or that jump to a verse or
chorus of the song on screen keep doing that. Typing letters finds titles
in the library’s tables too. Change any of these keys in **Settings ›
Shortcuts…**, under **Service list**, apart from <kbd>Ctrl</kbd>+<kbd>A</kbd>,
which is always Select all.

### Showing entries

- **Click** an entry to put it in Preview. (This can be turned off in
  [settings](settings-and-shortcuts.md#service).)
- **Double-click** it, press <kbd>Return</kbd>, or choose **Go live**
  (at the right end of the toolbar under the running order) to send it
  straight live. A **Preview** button shows beside **Go live** only when
  clicking an entry doesn’t preview it.

## An entry’s properties

**Service item properties** holds everything about one entry. Open it with
**Properties…** at the bottom of the entry’s menu, the properties button
(the sliders) under the running order, or <kbd>Alt</kbd>+<kbd>Return</kbd>
(<kbd>Option</kbd>+<kbd>Return</kbd> on a Mac).

Each change shows as you make it: a choice at once, a typed field when you
press <kbd>Return</kbd> or move to another field, notes a moment after you
stop typing. **OK** (or a click beside the properties) keeps the changes,
and anything still typed; **Cancel** or <kbd>Esc</kbd> takes them all
back.

**General**

- **Title**: the entry’s title in this service (see [Renaming an
  entry](#renaming-an-entry)). Empty goes back to the item’s own title. A
  Bible passage’s title is its reference, so it has a **Title** here only
  once it has been renamed.
- **Duration**, such as `4:30`. The service adds them up into its
  start times and total.
- **Notes**, such as “Band leads in”. An entry with notes says **Notes**
  under its title. Notes are never shown on the audience screen.

**Bible passage** (for a reading): its **Reference**, **Bible**, **Second
Bible** and **Layout style** (see [Bibles](bibles.md#how-verses-go-on-slides)).
See [Changing a Bible reading](#changing-a-bible-reading).

**Playing** (for a video or sound): **Plays from … to …** plays only that
part of the file, such as `0:10` to `2:30`.

**Showing**

- **Theme** gives this entry a theme of its own. **Default** keeps the
  one it would have anyway; the line under it says which theme it shows
  with, and why. See [Themes](themes.md). Only songs, custom slides,
  countdowns and Bible passages have one: presentations made in another
  app, pictures, videos, sound, web pages and live feeds show as they are.
- **Slide transition** chooses how its slides change from one to the next:
  **Use theme** or any of [the transitions a theme can
  have](themes.md#transition), each way it can go, and how many seconds
  it takes.
- **Item transition** chooses how the entry comes in when it replaces the
  item before it live, from the same list. **Default** uses the one in
  **Opal Presenter › Settings… › Service › Transitions**. Blanking and
  unblanking while the entry is live use it too.
- **Next slide every … seconds**, with **Loop**, makes the entry move on by
  itself and go round again. Leave it empty to move on by hand. To show
  several items in turn, use a [loop](#looping-several-items) instead.

## Themes for the whole service

**Themes for this service** (the paintbrush in the service toolbar) chooses
a **Theme** for this service’s songs and slides, and one for its **Bible
passages**, ahead of the library’s defaults. Whether the service’s theme
wins over an item’s own theme depends on the theme level; see
[Themes](themes.md#which-theme-wins).

## Looping several items

A **loop** shows several items in turn, and can go round again. A loop is
**one item**, like a song. It has one row
in the running order, its own editor, its own time and transition for each
of its items, and a number of rounds.

A loop can hold custom slides, pictures, videos, presentations and PDFs
(every page, or the pages you choose), countdowns and web pages. They
come from the library, never from files outside Opal. Songs and Bible
passages can’t be in a loop, and a loop can’t hold another loop.

### Making a loop

- Choose **+ › New loop…** to open the loop editor on an empty loop, then
  add its items there.
- Choose several entries (<kbd>Ctrl</kbd>-click, or <kbd>⌘</kbd>-click on a
  Mac, or <kbd>Shift</kbd>-click), right-click one and choose **New loop
  from N items**. They come together as one loop where the first one was.
  The choice is there only when every chosen entry can be in a loop.
- To add to a loop already in the service, choose the entries,
  right-click and choose **Add to loop ›**, then the loop. They go to its
  end.

The same choices are in the right-click menu of pictures, videos and
presentations in the library (see [Media and
presentations](media-and-presentations.md#loops)).

A loop’s row shows the loop icon. The arrow beside it shows its items with
their times, and the one on screen while it is live is marked in the live
colour.

### The loop editor

Right-click the loop and choose **Edit…**, or double-click it, to open the
loop editor. It is the same editor window as for songs, with a ribbon.

The title bar sums up the loop (“Loop · 6 items · 3 min 10 sec”) and,
when you choose more than one item, how many (“3 of 6 items chosen”).

Choose items in the list: click one, <kbd>Ctrl</kbd>-click (or
<kbd>⌘</kbd>-click on a Mac) to add or take one away, <kbd>Shift</kbd>-click
or <kbd>Shift</kbd>+arrow keys for a run of them, and <kbd>Ctrl</kbd>+<kbd>A</kbd>
(<kbd>⌘</kbd>+<kbd>A</kbd>) for all. The ribbon acts on the chosen items, and
one change to several items is one step to undo.

- **Items**: **Add…** opens the library search for things a loop can hold.
  **Remove**, **Move up** and **Move down** act on the chosen items. You can
  also drag items to a new place.
- **Timing**: the time on screen, in **sec**; **Until it ends** for videos
  and countdowns; and **Default**, the loop’s own time. The time shows “–”
  when the chosen items differ.
- **Transition**: the transitions to choose from, how long it takes and
  **Default**. Hover over a transition to see it play in the preview.
- **Loop**: **Repeat** is **Forever**, or a number of times and then what
  happens: **Stay on the last**, **Black**, **Theme** or **Next service
  item**. **Defaults** sets the time and transition every item uses unless
  it has its own.

The list shows each item’s number, picture, title, kind and length, its
time and its transition. A dot marks a value that isn’t the loop’s
default. Beside it, the preview shows the chosen item. **Play transition**
plays the transition into it, and **Play loop** plays the loop round, with
a line for the round and where it is (“2 of 6 · 0:21”). Drag the divider
between the list and the preview to resize them; the width is remembered.

Right-click an item for **Edit…**, **Replace…**, **Duplicate**, **Reset
timing/transition** and **Remove**.

### Time and transition for one item or all

Each item uses the loop’s **Default** time and transition, or its own.

- **Defaults** (in the ribbon’s **Loop** group) sets the loop’s default
  time and transition.
- The ribbon’s **Timing** and **Transition** change the chosen items only;
  their **Default** puts them back to the loop’s.
- Click an item’s time or transition in the list to change it in a small
  window under it: **Default**, or a number of seconds. **Reset
  timing/transition** (right-click) puts the item back to the loop’s.

Videos and countdowns say **Until it ends** by default: the loop moves on
when they end, and you can give one a number of seconds instead. A video’s
window also has **Sound**, and a countdown’s has **End the loop with it**,
which stops the loop when the countdown ends. For a presentation, the time
is for each page, shown as “8 sec”, and its window has **Pages**: all of
them, or a range such as `1-3`.

An item that has gone missing from the library shows a red mark and is
skipped when the loop plays; the loop still saves.

### Rounds

**Repeat** in the editor says how many rounds, and what happens after the
last: **Stay on the last**, **Black**, **Theme** (the theme’s own look) or
**Next service item**. **Forever** goes round until you stop it.

While a loop is live, the loop bar in Live can turn repeating off or on
for that showing only (see [Loops](preview-and-live.md#loops)).

### Keeping a loop in the library

A loop made in a service belongs to that service. Right-click it and choose
**Save to library** (also in the editor’s title bar) to keep it in the
library’s **Loops** tab. The service’s row then uses the library’s loop.

A loop from the library works as a song does:

- **Edit in library…** changes the library’s loop, for every service that
  uses it.
- **Edit for this service only…** opens it with the message **Changes are
  for this service only. The library’s copy stays as it is.** The library’s
  loop doesn’t change.
- A loop with changes of its own shows an **Own changes** badge. Choose
  **Revert to library version** to go back to the library’s loop as it
  is. Saving the loop in the library doesn’t change a service’s own
  changes.

### Removing a loop

Removing a loop always asks first, however you remove it. For a loop that
is only in this service it says that its items and timings will be lost;
for a loop in the library it says the library’s copy stays as it is.
Choose **Remove** or **Cancel**.

## Service properties

**Service properties** (the button at the right of the service toolbar,
**File › Service properties…**, or a double-click on the service’s title)
changes the service’s **Title**, **Date** and **Start time**. Choose **OK**
to keep them, or **Cancel**.

While the title is still the one Opal made from the date and the name in
**Settings › Service › New services**, it follows the date and time when
you change them. Type a title of your own and it stays. Slides with a date
field show the service’s date (see [Showing the service’s
date](song-editor.md#showing-the-services-date)), and change as soon as
you change it, even while live.

## Printing the running order

**File › Print service…** (<kbd>Ctrl</kbd>+<kbd>P</kbd>), or the printer in
the service toolbar, shows the running order as it will print, beside what
to include:

- **Show**: start times and lengths (when the service has planned times),
  notes, each song’s and slide’s words (with **Section names** such as
  “Verse 1” above them), each entry’s icon, and thumbnails of pictures,
  videos and presentations. With thumbnails, a presentation shows every
  slide, and a loop shows its pictures, videos and presentations.
- **Page**: the header (the service’s title, date and start), page numbers,
  and dividers between entries.
- **Colour**: full colour, or black and white. Colours are darkened where
  needed so they read well on white paper.
- **Paper**: A4 or US Letter.

Type a page number under the preview to go to it, or use the arrows. When the page is zoomed in, drag it to see the rest.

Choose **Print…** to choose a printer in your computer’s print window (on
Linux, the printout opens in your PDF viewer instead), or **Save PDF…** to
choose where to save it. Opal remembers your choices for next time.

## Saving the service as a presentation

**File › Export › Service as PowerPoint presentation…** saves the service
as a PowerPoint file (`.pptx`) or an OpenDocument one (`.odp`, for LibreOffice
and Keynote): choose the kind when you name the file. Each slide looks as
it does on the audience screen: its theme’s background, pictures and
shapes as one picture, and its words as text you can still change, in the
theme’s font, size, colour, alignment and shadow, with the footer. Each
service item is a section named after it (in PowerPoint; in OpenDocument
each slide is named after its item), and the file is titled with the
service’s name. An item that can’t be drawn on this computer, such as a
presentation without the app it needs, is left out. A computer without the
theme’s font shows another in its place.

## Sharing a service

A service file has everything the service needs, so send the file itself.
On the other computer, choose **File › Open service…** and pick it. Songs, slides, themes and files that computer’s library doesn’t have
are added to it, and the service opens, ready to run. Bible passages show
the words that came with them.

If the other computer has the pictures, videos and presentations already,
**Save service as…** with **Include media** unticked makes a much
smaller file.

## Changing a Bible reading

Open the passage’s properties (see [An entry’s
properties](#an-entrys-properties)). Type another **Reference**, such as
`John 3:16-21`, and press <kbd>Return</kbd> (or move to another field); if Opal can’t read it, it says why under the field
and keeps the old one. Choose another **Bible**, or a **Second Bible** to
show under it (**None** for just one). Each change takes the verses’ words
from the Bible.

## When a Bible’s text changes

A Bible passage in the service keeps the words it was added with. If the
Bible is later corrected or replaced, a warning in the passage’s
properties says **The Bible’s text for these verses has changed.** Choose
**Refresh from the Bible** in it to take the new words (**Edit › Undo**
puts the old ones back), or leave it as it is.
