# Troubleshooting

## Nothing shows on the projector or TV

- Check that the screen is connected and switched on, then look at the
  screen button at the right of Live’s toolbar (see
  [The audience screen](preview-and-live.md#the-audience-screen)). Choose
  the right screen; **Identify** shows each screen’s number on it.
- If Live says **The output’s screen was disconnected**, the audience output
  comes back by itself when the screen does.
- If the screen is blanked, the Live panel’s badge is amber. Press
  <kbd>Space</kbd> to show the slide.
- If a message says **No outputs are running**, choose a screen from the
  screen button in Live.

## The words are cut off at the edges

Some projectors and TVs cut off the edges of the picture. Set a **Safe
area** in **Opal Presenter › Settings… › Screens** to keep words
away from them.

## The keys move the wrong panel

The slide keys move whichever of Preview and Live you clicked last; that
one has an accent-coloured border. Click a slide in Live to move Live.

## An item has more than one file

When two computers change the same item at once, a sync service such as
Dropbox may keep both versions. The library then says **One item has more
than one file**, and the status bar counts the conflicts.

Choose **Review**. For each item, Opal shows the files side by side, says
what probably happened, and suggests what to do: **Keep this one**, **Keep
as a separate item**, or **Add to the other as an arrangement**. Choose
**Do this** to follow the suggestion, or pick another choice.

## Some files can’t be read

**One file can’t be read** in the library means a file in the library folder
isn’t one Opal can open, or is damaged. **Show** lists them. An item marked
**Made with a newer version of Opal** can be shown but not changed until
this computer’s Opal is updated.

If the library says files **haven’t been downloaded to this computer yet**,
your sync service is keeping them online only. Let it finish downloading,
or set the library folder to stay on this computer.

## A song has a red or yellow mark after its title

Hover over the mark to read what’s wrong. For errors and warnings in the
song itself, open it in the editor. **Issues**, in the status bar, says
what’s wrong and where, such as a chord Opal doesn’t recognise or a verse order naming a section
that doesn’t exist. Errors must be fixed before the song can be saved.

## Something changed in the library folder and Opal didn’t notice

Choose **Tools › Library › Check for changes**.

## Opal stopped unexpectedly

Start it again. Your service is waiting, marked **Recovered after Opal
closed unexpectedly**, with any changes you hadn’t saved. Save it to keep
it.

## The panels are out of place

Choose **View › Layout › Reset layout**, or one of the layout presets in
**View › Layout**. If every panel is closed, choose one from **Panels** on
the rail.

## Opal isn’t allowed to control PowerPoint or Keynote

On a Mac, open **System Settings › Privacy & Security › Automation**, find
Opal Presenter, and turn on PowerPoint or Keynote. Then try again.

If a presentation won’t show at all, check that its app is installed. PDFs
need nothing else.

## Opal can’t reach OBS

Check that OBS is open, that its WebSocket server is on (**Tools ›
WebSocket Server Settings** in OBS), and that the address and password in
**Opal Presenter › Settings… › Integrations › OBS** match.

## An assistant can’t connect

- Check that Opal is running; the status bar shows the address to connect
  to. If it says **Off**, remote access isn’t running.
- A device on the network needs **Let other computers on this network
  connect** turned on in **Settings… › Integrations › Remote access**.
- A token that was revoked stops working. Make a new one.
- If the assistant says it needs more access, make a token that allows more
  (see [Assistants and remotes](integrations.md#assistants-and-remotes)).

## A Bible download didn’t finish

Check the internet connection and try again. Bibles already in the library
work without one.

## An item went missing from a shared library

Each computer writes a line to a plain text file in the library’s `logs`
folder, named after the computer, whenever it deletes an item or empties it
from the trash: when, who, the type, the title and the item’s id. Look
there to find out who removed it, then bring it back from another library
with **Copy to library**, or from the trash if it is still there.

Earlier versions of each item are kept in the library’s hidden `.history`
folder. Use **History…** to put one back rather than changing that folder.

## A shared library can’t be reached

If the shared folder is on a drive or network that isn’t connected, What’s
new lists nothing for it and the count stays as it was. Connect the drive
or network; Opal looks again every few minutes.

## Where Opal keeps things

Your songs, services and everything else are in the library folder you
chose. Opal also keeps some things for this computer only:

| | Mac | Windows | Linux |
|---|---|---|---|
| Settings | `~/Library/Application Support/net.tbcproductions.OpalPresenter` | `%APPDATA%\tbcproductions\OpalPresenter\config` | `~/.config/opalpresenter` |
| Caches (safe to delete) | `~/Library/Caches/net.tbcproductions.OpalPresenter` | `%LOCALAPPDATA%\tbcproductions\OpalPresenter\cache` | `~/.cache/opalpresenter` |

The caches, including the library’s search index and this guide’s pages,
are made again when needed.

## Still stuck?

Messages in Opal say what to try next. If that doesn’t help, note what you
were doing and what Opal said, and pass it on to whoever looks after
Opal.
