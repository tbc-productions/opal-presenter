# The main window

Opal’s window is made of **panels**, each with a tab at its top. A narrow
strip down the left side (the **rail**) switches between layouts, and a
status bar runs along the bottom.

## The panels

| Panel | What it’s for |
|---|---|
| **Service** | The running order for this service. See [Services](services.md). |
| **Songs** | The library’s songs. See [The library](library.md). |
| **Presentations** | Custom slides, countdowns, web pages and presentation files. |
| **Media** | Pictures, videos, sound and live feeds. |
| **Bible** | Choose a translation and a passage, and show it. See [Bibles](bibles.md). |
| **Themes** | Themes and text styles. See [Themes](themes.md). |
| **Preview** | What will go live next. Check it here before the audience sees it. |
| **Live** | Exactly what the audience sees right now. See [Preview and Live](preview-and-live.md). |

Songs, Presentations, Media, Bible and Themes usually share one group of
tabs, called the library. Only the tab in front shows its name; hover over
the others to see theirs.

## Layouts: Workspace, Prepare and Live

The rail has three layouts, each a click away:

- **Workspace** (the board) has every panel: the service above the
  library on the left, then Preview, then Live. Opal starts here.
- **Prepare** (the pencil) is for getting a service ready: the library
  wide on the left, then the service, then Preview. Live is closed.
- **Live** (the screen) is for the service itself: the service and the
  library share a narrow column, then Preview, then Live, the widest.

At the top of the rail, the magnifying glass (**Search**, also **View ›
Search…**) opens the search (see
[Finding any command](#finding-any-command)). At the bottom, **Panels**
lists every panel; choose one to show or hide it.

## Arranging the panels

- **Move a panel:** drag its tab to another group, or to the edge of a
  group to put it beside that group. Press <kbd>Esc</kbd> while dragging to
  leave it where it was.
- **Resize:** drag the gap between two panels.
- **Close a panel:** click the × on its tab. Bring it back from **Panels**
  on the rail, with another layout, or with **View › Layout › Reset
  Layout**.
- **Dock a panel to an edge of the window:** right-click its tab and choose
  **Dock to**, then **Left**, **Right**, **Top** or **Bottom of the
  window**.

With the keyboard, move between tabs with <kbd>Tab</kbd> and the arrow keys.
<kbd>Shift</kbd>+<kbd>F10</kbd> (or the menu key) opens a tab’s menu, and
<kbd>Delete</kbd> closes the tab.

### Layout presets

**View › Layout** arranges every panel at once: **Workspace**, **Prepare**
and **Live**, as on the rail. The one in use is ticked.

Each layout remembers how you leave it. **Reset layout** puts all three
back as they first were, and shows **Workspace**.

**Save current layout as…** keeps the panels as they are as a preset of
your own, listed under Opal’s. Your own presets can be renamed (**Rename
layout…**) and deleted (**Delete layout…**) while they are in use; Opal’s
can’t. Presets are kept with this computer’s settings. Opal’s presets are
also in the **Window** menu and the command search (**Arrange the
panels**).

### Locking the panels

**View › Lock panels** keeps every panel where it is: the tabs lose their
×, panels can’t be dragged, and they can’t be shown or hidden from
**Panels** on the rail. Panels can still be resized, tabs still switch, and
the ready-made layouts still work. Choose **Lock panels** again to unlock
them. Opal remembers the choice on this computer.

Panels stay inside Opal’s window; they can’t yet be moved into windows of
their own.

### Keeping the pointer off the audience screens

While an output fills a screen, **View › Keep pointer off audience screens**
keeps the mouse pointer off it. It’s on until you turn it off. To move the
pointer onto an audience screen anyway, hold <kbd>Ctrl</kbd> (<kbd>⌘</kbd> on a Mac). On Linux with
Wayland, apps can’t move the pointer, so the menu item isn’t there.

## Finding any command

Press <kbd>Ctrl</kbd>+<kbd>K</kbd>, or click the magnifying glass at the
top of the rail, and start typing. What you type is looked for in the
library first: matching **Songs**, the **Bible** passage if you typed a
reference such as `John 3:16`, **Media** and **Presentations**, each under
its heading. <kbd>Return</kbd> adds the one chosen to the service;
<kbd>Shift</kbd>+<kbd>Return</kbd> previews it,
<kbd>Ctrl</kbd>+<kbd>Return</kbd> shows it live and
<kbd>Alt</kbd>+<kbd>Return</kbd> opens it to edit, as shown beside it.

Everything Opal can do is a command, and the matching **Commands** come
last, such as “blank” or “theme level”. Each shows its keys, if it has
any. Press <kbd>Return</kbd> to run the one chosen, or <kbd>Esc</kbd> to
close.

When a command needs more, such as which slide or which screen, the palette
asks for it next. Some less common settings, such as OBS scenes, are only in
the palette for now; this guide says where.

## The menus

| Menu | What’s in it |
|---|---|
| **Opal Presenter** | **About Opal Presenter**; **Settings…** (<kbd>Ctrl</kbd>+<kbd>,</kbd>) and **Shortcuts…**; quit. |
| **File** | New, open, save and print the service; recent services; **Import** (songs and slides from files, an Opal file, Bibles); **Export** (the service as a PowerPoint presentation). |
| **Edit** | Undo and redo (while you type in a box, they undo and redo the typing there). |
| **View** | **Search…** (<kbd>Ctrl</kbd>+<kbd>K</kbd>: library items, Bible passages and commands in one search); **Layout** (Workspace, Prepare and Live, your own layouts, and **Reset layout**); **Display output**; **Lock panels**; **Keep pointer off audience screens**. |
| **Tools** | **Alerts…** and **Song usage report…**; **Manage Bibles…**; **Library** (**Clean up…**, **Authors, topics and songbooks…**, **Compare libraries…** and **Check for changes**); **Setup assistant…**. |
| **Window** | **Minimise** (<kbd>Ctrl</kbd>+<kbd>M</kbd>), **Zoom** (**Maximise** on Windows and Linux), **Full screen**; **Bring all to front**; the ready-made layouts; and Opal’s open windows: the main window, the editor while it’s open, and each audience and stage screen. The one in front is ticked; choose one to bring it to the front. |
| **Help** | **User guide** (<kbd>F1</kbd>); **Check for updates…**, which shows your version and whether a newer one is available, with a link to its download page. |

**View › Display output** is ticked while the audience screens show the
slides. Untick it (or press <kbd>Ctrl</kbd>+<kbd>Space</kbd>;
<kbd>⌃</kbd><kbd>Space</kbd> on a Mac) to step them aside and show the
computer’s desktop, as <kbd>D</kbd> does; tick it again to bring the slides
back.

When you quit while something is live, Opal asks first. Turn this off in
**Settings › General**.

On a Mac the **Opal Presenter** menu is the bold menu next to the Apple
menu, and **Settings…** is <kbd>⌘</kbd>+<kbd>,</kbd> as in other Mac apps.
Exporting and importing settings are buttons at the foot of the Settings
window.

## The status bar

From left to right. Click a part to open its menu:

- the **library**, and how many conflicts it has (see
  [Troubleshooting](troubleshooting.md#an-item-has-more-than-one-file)).
  Click it to see every library this computer knows, with a tick by the
  open one; choose one to switch to it. Below the list are **Open another
  library…**, **New library…** (the new library opens straight away) and
  **Library settings…**. A library whose folder can’t be found (moved, or on
  a disk that isn’t connected) is greyed, and hovering over it says so;
  connect the disk, or remove it in **Library settings…**. Hover over a name
  to see its folder;
- the **theme**: the theme of what’s live, or the library’s default theme.
  Click it to choose another default theme (those used for everything, or
  for songs and presentations), or **Show all themes** to open the Themes
  tab;
- the **main screen**: which screen the audience output is on, **Window**,
  or **Disconnected**. Click it to choose another screen, or **Identify
  screens** to show each screen’s number on it;
- the **sound output**: where video and sound play. Click it to choose the
  system default or another device. Opal remembers the choice on this
  computer; if the device isn’t connected, sound plays through the system
  default until it’s back;
- **remote access**: the address assistants and remotes connect to. It’s
  hidden while remote control is off. Click it to open **Settings… ›
  Integrations › Remote access**.

Hover over any part to see what it is.

## Light and dark

Opal follows the computer’s light or dark appearance. To choose one, go to
**Opal Presenter › Settings… › General › Appearance**.
