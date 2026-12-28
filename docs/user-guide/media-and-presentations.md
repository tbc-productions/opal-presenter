# Media and presentations

Besides songs and slides, Opal shows pictures, videos, sound, cameras and
streams, presentation files, web pages, countdowns and clocks. Each is a
library item, used like a song.

## Pictures, videos and sound

In the **Media** tab, choose **New › Add files…** and pick the files. Each
becomes an item of its own, and the file is copied into the library. The **Images**, **Videos** and **Sound** switches at the
top of the tab choose which kinds the list shows.

While a video or sound is live, the Live panel shows how far it has got and
how long is left, with a bar to move through it and a volume control. See
[Preview and Live](preview-and-live.md#videos-and-sound).

### A picture’s, video’s or sound’s properties

Double-click a picture, video or sound (or right-click it and choose
**Properties…**) to open its properties in a small window, with its picture, its
**Title**, its file name and **Show in Finder** (**Show in File Explorer** on Windows).

At the bottom is what the file is like. Only the lines that apply show:

- **Type**, such as JPEG or MP4. A video in an MP4, QuickTime, Matroska or WebM file also says how its pictures are packed, such as HEVC.
- **Resolution** and **Length**.
- **Slides** and **Slide size** (its shape, such as 16:9) for a presentation, and **Slides** for a PDF.
- **File size**.
- **Modified**, for a presentation or PDF: when the file itself says it was last changed.
- **Added**: when it came into the library. A copy made in another library keeps both dates.

A video or sound also has:

- **Start** and **End** play only part of a video or sound, with times such
  as `0:12` or `1:05.5`. Leave them empty to play it all.
- **Start again at the end** plays it round and round.
- **Volume** sets how loud it plays, from silent to as recorded.
- **Fill the screen**: **Cover** fills the screen and crops what doesn’t
  fit; **Fit inside** shows all of it, with a colour around it; **Stretch**
  fills the screen exactly, changing its shape.
- **Anchor**, when covering: which part stays on screen when it’s
  cropped, one of nine positions from top left to bottom right (click one,
  or use the arrow keys). The picture beside it dims the parts cropped on a
  16:9 screen.
- **Colour behind it** shows around a picture or video that fits inside the
  screen, and through a picture’s see-through parts. Choose black, charcoal
  or white, or type a colour such as `#102030`.
- **Tags** group it with others (see
  [Folders, tags and saved filters](library.md#folders-tags-and-saved-filters)).

**Save** keeps the changes and **Cancel** (or <kbd>Esc</kbd>) discards
them. Preview and Live show it as it is saved.

Presentations, web pages and live feeds open in the same window: a
presentation’s title, slides, file and tags, a web page’s address, or a
live feed’s camera or stream.

In a service, a video or sound entry can play only part of its file:
**Plays from** a time **to** another, in the entry’s properties (see
[Services](services.md#an-entrys-properties)).

Pictures and videos can also be a theme’s background, behind the words
(see [Themes](themes.md)).

## Live feeds: cameras, streams and NDI

Choose **Media › New › Add a live feed…**. Give it a **Title**, then
choose where it comes **From**: a **Camera** or capture device on this
computer, a **Network stream** by its address (`srt://`, `rtmp://`,
`rtsp://` or `https://`), or an **NDI source** while
[NDI](integrations.md#ndi) is on. Choose an NDI source from those found on
the network, or type its name. The window shows the feed as soon as you
choose it. Show it live like any other item.

In **Preview**, a live feed shows its moving picture before it goes live.
Its slide is a screen with the camera’s name.
If the camera isn’t connected, the stream can’t be reached or the NDI
source can’t be found, Preview says so and what to check. An NDI feed
shows only while NDI is on.

A live feed can also be the background behind the words: choose it as a
theme’s background, as a song’s or custom slides’ own background, or drop
it on a service entry (see
[Changing an entry’s background](services.md#changing-an-entrys-background)).

Keep pictures, videos and sound in folders, give them tags and save
searches: see
[Folders, tags and saved filters](library.md#folders-tags-and-saved-filters).

## Presentations

In the **Presentations** tab, choose **New › Add presentation files…** to
add PDFs and PowerPoint, Keynote and Impress files. The Type column shows
which is which.

Adding a file makes a picture of each of its slides first, so Preview shows
its slides straight away. A card over the bottom of the tab shows each file
as it goes (“Slide 4 of 20”); its **×** stops that file, and **Stop all**
stops them all. Several files wait their turn. A file is added only once
its slides are made: a file that is empty, damaged or has no slides isn’t
added, and the card says why and what to do. A file that is still in
iCloud Drive, OneDrive or Dropbox and not yet on the computer is downloaded
first.

The first time PowerPoint makes the pictures on a Mac, it asks for access to
a folder called “PowerPoint export”. Choose **Grant Access**: Opal brings
PowerPoint to the front if it is waiting for you.

- **PDFs** show as pictures, one page per slide, with Opal’s own transitions
  on every screen.
- **PowerPoint** files (`.pptx` and `.ppsx`) are drawn by Opal itself, on
  every screen, with no other app. See
  [What works in PowerPoint files](powerpoint-files.md) for what Opal draws
  and how it handles fonts.
- **Keynote and Impress** files, and older `.ppt` files, open in their own
  app, and Opal’s next and previous move through them, animations included.
  The app must be installed on this computer. A PowerPoint file can be shown
  this way too: set **Show in** in its **Item properties**.

The first time Opal controls PowerPoint or Keynote on a Mac, the Mac asks
whether to allow it. Choose **OK**. If you chose otherwise, see
[Troubleshooting](troubleshooting.md#opal-isnt-allowed-to-control-powerpoint-or-keynote).

PowerPoint and Impress files can also be shown as pictures, like PDFs: on
Windows and Mac through PowerPoint or Keynote, and Impress files (or
PowerPoint files when neither app may be used) through LibreOffice, which
must be installed.

## Web pages

Choose **Presentations › New › Add a web page…** and give it a **Title**
and the page’s **Address**. In the service, Preview and Live, its row shows
the address. When it goes live, the page shows over the audience screen.
Web pages work on Mac and Windows; they aren’t available on Linux yet.

## Countdowns and clocks

Choose **Presentations › New › New countdown**. A small window asks what
it **Shows**: a **Timer** for a length of time from when it goes live (such
as 5:00), the time left **Until a time** of day (24-hour, such as 10:00), or
the time of day as a **Clock**. Add a **Heading** above the time, such as
“We begin in”, and an **End heading**, such as “Welcome”, shown in place
of the time once the countdown ends. A countdown never has a footer. Clicking one in the library puts it in
Preview. How long a new countdown runs is set in **Opal Presenter ›
Settings… › Service**.

## Custom slides

Choose **Presentations › New › New slides** for slides you type. They are
written and arranged like songs; see [The song editor](song-editor.md).

Custom slides can move on by themselves every so many seconds. Set how
often for new custom slides in **Opal Presenter › Settings… › Service**, or
for one service entry in its properties. To go round several pictures, slides and presentations together,
use a loop (see [Loops](#loops)).

## Loops

A loop shows several items one after another, with a time and a transition
for each, and can go round again. It is one item in the service. The
library’s **Loops** tab keeps the loops you made there or saved from a
service (see [Looping several items](services.md#looping-several-items)).

Each row shows the loop’s picture, how many items it has and how long one
round takes. The **+** button makes a new loop and opens it in the loop
editor. Like the other tabs, the buttons underneath are **Add to service**,
**Go live** and **Edit…**. Folders, tags and saved filters are for Media and
Presentations only; the Loops tab has none.

In **Media** and **Presentations**, choose several items (<kbd>Ctrl</kbd>-click
or <kbd>Shift</kbd>-click), right-click and choose:

- **New loop from N items**, to make a loop of them in the library.
- **Add to loop ›**, then a loop, to add them to its end.

Songs and Bible passages can’t be in a loop, so those choices don’t appear
when the chosen items include one.
