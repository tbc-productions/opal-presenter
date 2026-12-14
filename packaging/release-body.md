# Opal Presenter 0.1.1

## What’s new

- Assistants connected over MCP now see 11 to 14 tools instead of about
  287, so more MCP clients can use Opal.
- Language, Bible, theme and folder boxes let you type the start of a
  name to choose it, and the list stays whole.
- Manage Bibles shows each Bible’s language, books, and whether it marks
  paragraphs, the words of Jesus, headings and footnotes.
- Adding a Bible asks for its language, starting with the one its files
  give, and shows its books and marks.
- Install Bibles is off once all of Opal’s own Bibles are installed.
- Settings is tidier: every on/off setting is a switch, and each page’s
  settings sit in headed sections.
- Settings › Libraries lists libraries by name, with how many items each
  has and how much room it takes.
- Alerts have a background opacity setting, and the example scrolls when
  Scroll text is on.
- A presentation app that isn’t installed is off in Settings › Media.
- The default service name has buttons for the weekday, date, time and
  more, like the song and Bible footers.
- Print’s buttons stay in view on a short window.

## Download

| Computer | File |
|---|---|
| Mac with Apple silicon (M1 or later) | `…-macos-arm64.dmg` |
| Windows 10 or 11 | `…-windows-x64-setup.exe`, or `…-windows-x64.zip` to run without installing |
| Linux | `…-linux-x86_64.flatpak` |

## Opening Opal the first time

These builds aren’t signed yet, so your computer warns you before it opens
them.

- **Mac:** Open the `.dmg` and drag Opal Presenter into Applications. Open it,
  and when macOS says it can’t check the app, choose Done. Then go to System
  Settings › Privacy & Security, scroll down, and choose Open Anyway next to
  Opal Presenter.
- **Windows:** If SmartScreen says it protected your PC, choose More info,
  then Run anyway. The installer needs no administrator rights: it installs
  Opal for you alone. The zip runs from any folder.
- **Linux:** Install the bundle with
  `flatpak install --user Opal-Presenter-*.flatpak`. Flatpak downloads the
  runtime it needs from Flathub.
