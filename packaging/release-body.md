# Opal Presenter 0.1.1

## What’s new

- Assistants connected over MCP now see 11 to 14 tools instead of about
  287, so more MCP clients can use Opal.
- Adding a Bible asks for its language, starting with the one its files
  give, and shows whether they mark paragraphs, the words of Jesus,
  headings and footnotes.
- Install Bibles is off once all of Opal’s own Bibles are installed.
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
