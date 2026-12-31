# Commands, queries, scopes and command bus errors, Australian English.
#
# Each command or query has a message named after its id (`live.next_slide`
# becomes `command-live-next-slide`). The value is the short title shown in
# menus and the command palette; the `.description` attribute is the help
# text. The tests in crates/opal-api check that every command has both.

## Live

command-live-next-slide = Next slide
    .description = Show the next slide live.
command-live-previous-slide = Previous slide
    .description = Show the previous slide live.
command-settings-set-shortcuts = Shortcuts
    .description = Change the keyboard shortcuts for commands.
command-settings-set-section-colours = Change section colours
    .description = Choose the colour for each section type.
command-live-next-item = Next item
    .description = Show the next item in the service live.
command-live-previous-item = Previous item
    .description = Show the previous item in the service live.
command-live-go-to-slide = Go to slide
    .description = Show a slide live by its number.
command-library-loop-items = Loop items
    .description = List a loop’s items and their timings.
command-service-entry-slides = Service item slides
    .description = List a service item’s slides.
command-service-entry-item = Service item text
    .description = Show the text a service item uses.
command-service-entry-theme = Service item theme
    .description = See which theme a service item is shown with, and why.
command-service-add-passage = Add Bible passage
    .description = Add Bible verses to the service.
command-live-show-passage = Show Bible passage
    .description = Show Bible verses live.
command-bible-add-bundled = Install Bibles
    .description = Add the public domain Bibles that come with Opal.
command-bible-import = Import Bible
    .description = Add a Bible translation from a file.
command-bible-set-details = Edit Bible details
    .description = Change a Bible’s name, abbreviation, attribution or copyright.
command-bible-remove = Delete Bible
    .description = Move a Bible to the library’s trash.
command-bible-usage = Bible usage
    .description = List the services that use a Bible.
command-bible-list = Manage Bibles
    .description = List the library’s Bibles.
command-bible-books = Bible books
    .description = See a Bible’s books and their chapters.
command-bible-passage = Look up Bible passage
    .description = Show the verses for a reference.
command-live-show-alert = Show alert
    .description = Show a short message over the live slide.
command-live-hide-alert = Hide alert
    .description = Hide the alert and any waiting alerts.
command-alerts-list = Alert presets
    .description = List the alert presets.
command-alerts-save = Save as preset
    .description = Save an alert message as a preset.
command-alerts-delete = Delete preset
    .description = Delete an alert preset.
command-settings-set-alert-style = Alert style
    .description = Change how alerts look.
command-live-set-advance = Auto-advance
    .description = Advance live slides after a set time.
command-live-go-to-section = Go to section
    .description = Show a song section live by its key.
command-live-blank = Blank
    .description = Hide the live slide.
command-live-unblank = Unblank
    .description = Show the live slide again.
command-live-blank-to-black = Blank to black
    .description = Show black instead of the live slide.
command-live-blank-to-background = Blank to theme
    .description = Hide the text, leaving the theme’s background.
command-live-blank-to-logo = Blank to logo
    .description = Show the logo instead of the live slide.
command-live-blank-to-desktop = Show desktop
    .description = Hide the audience screens to show the desktop.
command-live-clear = Clear live
    .description = Take what is live off the screens.
command-live-load-slides = Load slides
    .description = Show new text slides live.
command-live-load-item = Load song
    .description = Show a song from a file live.
command-live-state = Live state
    .description = Show what’s live and whether it’s blanked.

## Editing

command-edit-undo = Undo
    .description = Reverse the last change.
command-edit-redo = Redo
    .description = Redo the last change you undid.

## Library

command-library-open = Open library
    .description = Open a library folder.
command-library-create = New library
    .description = Create an empty library in a folder.
command-library-save-item = Save item
    .description = Save an item to the library.
command-library-set-favourite = Favourite
    .description = Mark or unmark an item as a favourite.
command-library-delete-item = Delete item
    .description = Move an item to the library’s trash.
command-library-duplicate-item = Duplicate item
    .description = Make a copy of an item.
command-library-add-media = Add media
    .description = Add images, videos and audio to the library.
command-library-add-asset = Add file to library
    .description = Copy a file into the library for items to use.
command-library-resolve-conflict = Resolve conflict
    .description = Choose which copy of a conflicting item to keep.
command-library-list-conflicts = Conflicts
    .description = List items with conflicting copies.
command-library-list-restricted-fonts = Fonts that don’t allow embedding
    .description = List the fonts items carry that don’t allow embedding.
command-library-search = Search library
    .description = Search the library.
command-library-set-columns = Library columns
    .description = Choose the columns a library tab shows.
command-library-set-view = List or grid view
    .description = Show a library tab as a list or a grid.
command-library-thumbnail = Thumbnail
    .description = Get an item’s thumbnail.
command-library-match-songs = Find matching songs
    .description = Find library songs that match text, a title or a CCLI number.
command-library-reindex = Rebuild search index
    .description = Rebuild the library’s search index.
command-library-export-pack = Export as Opal file
    .description = Save items and everything they use as an Opal file.
command-library-export-openlyrics = Export as OpenLyrics
    .description = Save songs or slides as OpenLyrics files.
command-library-import-pack = Import Opal file
    .description = Add the items in an Opal file to the library.
command-library-inspect-pack = Inspect Opal file
    .description = List an Opal file’s items and which are already in the library.
command-library-song-list-report = Export song list
    .description = Save every song’s details as a CSV file.
command-bible-search = Search Bible
    .description = Find verses that contain some text.
command-bible-inspect = Inspect Bible files
    .description = Check Bible files before importing them.
command-library-rescan = Check library for changes
    .description = Find changes made to the library folder outside Opal.
command-library-list = Libraries
    .description = List known libraries.
command-library-stats = Library size
    .description = Count a library’s items and how much room it takes.
command-library-forget = Remove from list
    .description = Remove a library from the list without deleting it.
command-library-rename = Rename library
    .description = Rename a library.
command-library-move = Move library
    .description = Move a library to another folder.
command-library-edit-presentation-file = Edit presentation file
    .description = Open a presentation’s file in its app. Opal reads it again once saved.
command-library-show-in-folder = Show item in folder
    .description = Show an item’s file in Finder or File Explorer.
command-library-show-folder = Show library folder
    .description = Open a library’s folder in Finder or File Explorer.
command-library-show-files = Show files
    .description = Show library files in Finder or File Explorer.
command-library-trash-unreadable = Trash unreadable files
    .description = Move files the library can’t read to its trash.
command-library-create-folder = New folder
    .description = Create a folder in Media or Presentations.
command-library-rename-folder = Rename folder
    .description = Rename a folder.
command-library-delete-folder = Delete folder
    .description = Delete a folder and move its items up a level.
command-library-move-to-folder = Move to folder
    .description = Move items into a folder.
command-library-set-tags = Edit tags
    .description = Change an item’s tags.
command-library-add-language = Add language
    .description = Add a custom language for song translations.
command-library-save-filter = Save filter
    .description = Save the current search and filters under a name.
command-library-delete-filter = Delete saved filter
    .description = Delete a saved filter.
command-library-folders = Folders
    .description = List folders and their item counts.
command-library-tags = Tags
    .description = List tags and their item counts.
command-library-convert-to-pdf = Convert presentation to PDF
    .description = Save a copy of a presentation as a PDF.
command-library-set-up-slide-show = Set up slide show
    .description = Open a presentation’s slide show settings in PowerPoint.
command-library-state = Library details
    .description = Show the open library and any unreadable files.
command-library-get-item = Show item
    .description = Show an item and any problems with it.
command-item-list-versions = List versions
    .description = List an item’s earlier versions.
command-item-compare-versions = Compare versions
    .description = Compare two versions of an item.
command-item-get-version = Show version
    .description = Show an earlier version of an item.
command-item-make-version-current = Restore version
    .description = Restore an earlier version of an item.
command-item-copy-version-as-new = Save version as a copy
    .description = Save an earlier version as a new item.
command-library-set-history = Library history settings
    .description = Choose sharing and version settings for a library.

## Panels

command-editor-open = Edit item
    .description = Open an item in the editor.
command-editor-close = Close editor
    .description = Close the editor without saving.
command-editor-transpose-up = Transpose up a semitone
    .description = Raise the song’s chords a semitone.
command-editor-transpose-down = Transpose down a semitone
    .description = Lower the song’s chords a semitone.
command-editor-toggle-chords = Show chords
    .description = Show or hide chords in the song editor.
command-editor-toggle-section-numbering = Automatic numbering
    .description = Number sections automatically.
command-editor-insert-copyright = Insert copyright symbol
    .description = Insert © in the song’s copyright.
command-editor-change-slide = Format slide
    .description = Change a slide’s formatting, overriding its theme.
command-editor-reset-slide = Reset slide formatting
    .description = Reset a slide to its theme’s formatting.
command-editor-reset-group = Reset group
    .description = Reset one group of a slide’s formatting to its theme.
command-app-open-user-guide = User guide
    .description = Open the user guide.
command-app-open-download-page = Download page
    .description = Open Opal’s download page in your browser.
command-app-check-for-updates = Check for updates
    .description = Check for a newer version of Opal.
command-app-crash-reports = Crash reports
    .description = List new crash reports.
command-app-show-crash-report = Show crash report
    .description = Show a crash report’s file.
command-app-dismiss-crash-reports = Dismiss crash reports
    .description = Mark crash reports as seen.
command-editor-state = Editor state
    .description = Show the item open in the editor.
command-layout-show-panel = Show panel
    .description = Open a panel, or bring its tab to the front.
command-layout-close-panel = Close panel
    .description = Close a panel.
command-layout-move-panel = Move panel
    .description = Move a panel.
command-layout-resize-split = Resize panels
    .description = Move the divider between two panels.
command-layout-set-editor-split = Resize editor column
    .description = Set the width of an editor column.
command-layout-set-theme-shapes = Theme editor aspect ratios
    .description = Choose the aspect ratios the theme editor shows.
command-layout-reset = Reset layout
    .description = Reset the panels to the Workspace layout.
command-layout-restore = Restore layout
    .description = Restore a saved panel layout.
command-layout-state = Panel layout
    .description = See how the panels are arranged.

## Outputs

command-output-set-monitor = Audience screen
    .description = Choose the screen for the audience output.
command-output-set-screen-role = Screen use
    .description = Choose what a screen is used for.
command-output-list = List outputs
    .description = List outputs and connected screens.

## Other

command-commands-list = List commands
    .description = List every command and its shortcuts.
command-output-screenshot = Screenshot output
    .description = Capture what an output is showing.

## MCP tools, one per area, shown by assistants

mcp-tool-live = Live
mcp-tool-preview = Preview
mcp-tool-output = Outputs
mcp-tool-service = Service
mcp-tool-library = Library
mcp-tool-loop = Loops
mcp-tool-editor = Editor
mcp-tool-theme = Themes
mcp-tool-bible = Bibles
mcp-tool-layout = Layout
mcp-tool-settings = Settings
mcp-tool-plugin = Plugins
mcp-tool-app = App
mcp-tool-plugin-command = Plugin commands

## Blank modes

blank-mode-black = Black
blank-mode-background = Theme
blank-mode-logo = Logo
blank-mode-desktop = Desktop

## Scopes, shown when creating access tokens

scope-read = Read
    .description = View slides, outputs and the library.
scope-control = Control
    .description = Control slides and blanking live.
scope-edit = Edit
    .description = Control live and edit the library and services.

## Errors

error-unknown-command = No command called “{ $command }”.
error-invalid-arguments = Couldn’t run “{ $command }”. Try again from its menu.
error-permission-denied = Needs { $required } access. Make a new token in Remote access.
error-no-slides = No slides loaded. Choose something to show first.
error-slide-out-of-range = Slide not found. There { $count ->
        [one] is 1 slide.
       *[other] are { $count } slides.
    }
error-nothing-to-undo = Nothing to undo
error-nothing-to-redo = Nothing to redo
error-output-not-found = No output called “{ $output }”.
error-output-unavailable = No Audience screen. Choose one with Audience screen in Live.
error-output-timed-out = Output didn’t respond. Try again, or restart Opal.
error-monitor-not-found = Screen not connected. Reconnect it, or choose another.
error-unknown-panel = No panel called “{ $panel }”.
error-invalid-layout = The panels can’t be arranged that way.
error-panels-locked = Panels are locked. Turn off View › Lock panels.
error-invalid-settings-file = “{ $path }” isn’t an Opal settings file. Choose an exported settings file.
error-no-library = No library open. Open or create one in File › Library.
error-no-service = No service open. Create or open one in the File menu.
error-tour-showing = A tour is running. End it to edit your service.
error-entry-not-found = Item not in service. Choose it again.
error-nothing-in-editor = No song open. Open one from the library.
error-not-a-library = No Opal library in { $path }.
error-already-a-library = { $path } already has a library.
error-library-unreadable = Can’t open the library. Check that the folder still exists.
error-item-not-found = Item not in library. Search for it again.
error-item-read-only = Made with a newer Opal. Update Opal to edit it.
error-invalid-item = { $count ->
        [one] Can’t save. { $problem }
       *[other] Can’t save. { $problem } ({ $count } problems in all)
    }
error-item-unreadable = Couldn’t open “{ $path }”. Check that it’s an Opal file.
error-changed-outside = { $path } changed outside Opal. Open it again to see the changes.
error-file-error = Couldn’t save or read { $path }. Check disk space and permissions.
error-invalid-pack = Can’t open this file. It may be damaged or too new.
error-variation-not-found = No variation called “{ $variation }”. Choose another.
error-item-has-no-slides = This { $kind } item has no slides to show.
error-item-has-no-theme = { $kind } items don’t use themes.
error-theme-is-default = { $default_for ->
    [bible] Can’t delete the default Bible theme. Make another theme the default first.
    [both] Can’t delete a default theme. Make another theme the default first.
   *[songs] Can’t delete the default theme. Make another theme the default first.
}
error-last-bible-theme = Can’t delete the only Bible theme. Make another first.
error-name-required = { $library } needs your name. Add it, then try again.
error-library-unavailable = Can’t reach { $library }. Connect its drive, then try again.
error-lookalike-found = { $count ->
    [one] { $library } already has “{ $theirs }”. Add anyway to keep both.
   *[other] { $count } items look like ones in { $library }. Add anyway to keep both.
}
error-arrangements-differ = { $count ->
    [one] { $library } has its own “{ $arrangement }” for { $title }. Choose which to keep.
   *[other] { $count } arrangements differ in { $library }. Choose which to keep.
}
error-version-not-found = Version not found. Choose another in History.
error-no-theme-to-blank-to = No theme to blank to. Blank to black or logo instead.
error-no-presentation-app = { $kind ->
    [pdf] Can’t show PDFs. Reinstall Opal.
    [keynote] No app can show this presentation. Install Keynote.
    [impress] No app can show this presentation. Install LibreOffice.
   *[other] No app can show this presentation. Install PowerPoint or Keynote.
}
error-presentation-app-not-allowed = Opal can’t control { $app }. Allow it in System Settings › Privacy & Security › Automation.
error-presentation-app-failed = { $app } couldn’t show the presentation: { $problem }
error-not-media = { $others ->
    [0] { $file } isn’t a media file.
    [one] { $file } and 1 other file aren’t media files.
   *[other] { $file } and { $others } other files aren’t media files.
}
error-not-imported = { $reason ->
    [not_easyworship] { $path } isn’t an EasyWorship library. Choose the folder with a Databases folder.
    [easyworship_2009] Can’t import EasyWorship 2009. Open the songs in EasyWorship 6 or 7 first.
    [not_openlp] { $path } isn’t an OpenLP data folder. In OpenLP, choose Tools › Open data folder… to find it.
    [stopped] Import stopped
    [unknown_format] Can’t import { $path }. Choose a song, slides or service file.
    [database] Couldn’t read { $path }: { $problem }. Check the folder is complete.
   *[unreadable] Couldn’t read { $path }: { $problem }. Check that it opens in its own app.
}
error-presentation-not-imported = { $reason ->
    [unknown] { $file } isn’t a presentation. Choose a PDF, PowerPoint, Keynote or Impress file.
    [empty] { $file } is empty.
    [unreadable] Can’t read { $file }. Check that it opens in its own app.
    [no_slides] { $file } has no slides.
    [missing] { $file } was moved or deleted. Add it again.
    [changed] { $file } changed while importing. Add it again.
    [offline] Couldn’t download { $file }. Check your internet connection.
    [fault] Couldn’t add { $file }. Report the problem.
   *[other] Couldn’t add { $file }. Try again.
}
error-obs-unavailable = Can’t reach OBS: { $problem }. Check that its WebSocket server is on.
error-download-failed = Download failed: { $problem }. Check your connection.
error-plugin-not-added = { $reason ->
    [unsupported] “{ $name }” doesn’t work with this version of Opal. Check for updates.
   *[damaged] Can’t add this plugin. Check that it’s an Opal plugin file.
}
error-plugin-not-found = No plugin or plugin command called “{ $id }”. Check Settings › Integrations.
error-plugin-unavailable = { $reason ->
    [code] “{ $name }” can’t run its code here. Check for an update.
   *[off] “{ $name }” is turned off. Turn it on in Settings › Integrations.
}
error-plugin-command-failed = “{ $name }”: { $message }
error-plugin-stopped = “{ $name }” stopped working and was turned off. Turn it on again in Settings › Integrations, or check for an update.
error-no-update-source = This copy can’t check for updates.
error-plugin-invalid = This plugin has problems: { $problems }. Fix them, then try again.
error-plugin-update-failed = Couldn’t update “{ $name }”: { $problem }. Try again later, or ask its author.
error-update-check-failed = Couldn’t check for updates: { $problem }. Check your connection.
error-core-stopped = Opal stopped responding. Restart Opal.
error-internal = Unexpected error. Try again, or report the problem.

command-library-set-default-theme = Set default theme
    .description = Choose the default theme.
command-library-set-bible-theme = Set Bible theme
    .description = Choose the default theme for Bible passages.
command-settings-set-ccli-licence = Set CCLI licence number
    .description = Set the CCLI licence number shown in song footers.
command-settings-set-contributor-name = Set your name
    .description = Set the name shown with your changes.
command-output-set-keying = Fill and key
    .description = Use an output as fill or key for a vision mixer.
command-output-set-region = Output region
    .description = Show an output on part of its screen.
command-output-identify = Identify screens
    .description = Show each screen’s number on it.
command-live-play-track = Play song track
    .description = Play the live song’s backing or guide track, or stop it.
command-library-add-presentation = Add presentations
    .description = Add presentations to the library.
command-library-cancel-import = Stop import
    .description = Stop importing one or all presentations.
command-library-add-web-page = Add web page
    .description = Add a web page to the library.
command-library-add-live-feed = Add live feed
    .description = Add a camera, capture device or network stream to the library.
command-library-add-track = Add a track to a song
    .description = Add a backing, guide or rehearsal track to a song.
command-live-control-media = Control live media
    .description = Play, pause, seek or change the volume of live media.
command-preview-control-media = Control Preview media
    .description = Play, pause, seek or change the volume of Preview media.
command-settings-set-sound-output = Audio device
    .description = Choose the audio devices for Live and Preview.
command-settings-set-live-behaviour = Preview and Live settings
    .description = Change how Preview and Live behave.
command-live-set-display-output = Display output
    .description = Show or hide the audience screens.
command-layout-set-locked = Lock panels
    .description = Stop panels being moved or closed.
command-settings-set-remote-control = Remote access
    .description = Turn remote access on or off.
command-output-set-keep-pointer-off = Keep pointer off audience screens
    .description = Keep the pointer off audience screens while live.
command-settings-set-general = Settings
    .description = Change Opal’s settings.
command-settings-set-spelling = Spelling settings
    .description = Turn spell checking on or off and choose its language.
command-spelling-ignore = Ignore spelling
    .description = Ignore a misspelt word until Opal quits.
command-spelling-learn = Add to dictionary
    .description = Add a word to the dictionary.
command-spelling-languages = Spelling languages
    .description = List the spelling languages available.
command-settings-set-bible-choice = Remember chosen Bibles
    .description = Remember the chosen Bibles between sessions.
command-settings-export = Export settings
    .description = Save settings and shortcuts to a file.
command-settings-import = Import settings
    .description = Replace settings and shortcuts with an exported file’s.
command-settings-check-import = Check settings file
    .description = List the settings a file would change.
command-settings-set-presentations = Presentation settings
    .description = Choose how presentations are shown.
command-settings-presentation-apps = Presentation apps
    .description = List the presentation apps installed and used.
command-settings-set-defaults = Item defaults
    .description = Change the defaults for songs, Bible passages, slides and countdowns.
command-settings-set-reopen = Reopen last library
    .description = Open the last library and service at start.
command-settings-set-logo = Set church logo
    .description = Choose the image shown when you blank to logo.
command-settings-get = Settings
    .description = List this computer’s settings.
command-library-add-starter-themes = Add starter themes
    .description = Add the starter themes to the library.
command-library-add-starter-styles = Add starter text styles
    .description = Add the starter text styles to the library.
command-library-theme-for = Item theme
    .description = Show which theme an item uses, and why.
command-output-set-theme = Set output theme
    .description = Give an output its own theme.
command-output-set-safe-area = Safe area
    .description = Keep text inside a screen’s safe area.
command-output-set-stage = Stage display
    .description = Use an output as a stage display.
command-service-new = New service
    .description = Create an empty service.
command-service-discard-changes = Don’t save service
    .description = Quit without saving the service.
command-service-export-slides = Export service
    .description = Save the service as a PowerPoint or OpenDocument file.
command-library-export-slides = Export as presentation
    .description = Save songs or slides as a PowerPoint or OpenDocument file.
command-service-open = Open service
    .description = Open a service file.
command-service-add = Add to service
    .description = Add an item to the service.
command-service-add-heading = Add heading
    .description = Add a heading to the service.
command-service-remove = Remove from service
    .description = Remove items from the service.
command-service-move = Move in service
    .description = Move items within the service.
command-service-expand = Expand all
    .description = Show every item’s slides.
command-service-collapse = Collapse all
    .description = Hide every item’s slides.
command-service-toggle-times = Show times
    .description = Show or hide each item’s start time.
command-service-edit-here = Edit for this service only
    .description = Edit an item for this service without changing the library.
command-service-use-library-copy = Revert to library version
    .description = Discard this service’s changes to an item.
command-service-new-loop = New loop from items
    .description = Make a loop from the chosen items.
command-service-add-to-loop = Add to loop
    .description = Move the chosen items into a loop.
command-service-save-loop-to-library = Save loop to library
    .description = Save a service loop to the library.
command-service-set-details = Service properties
    .description = Change the service’s title, date and start time.
command-service-set-entry = Item properties
    .description = Change a service item’s properties.
command-service-set-entry-background = Item background
    .description = Set the background for an item in this service.
command-service-set-theme = Service theme
    .description = Choose themes for this service.
command-service-export-order = Save service as PDF
    .description = Save the service as a PDF.
command-service-print-order = Print service
    .description = Print the service.
command-service-preview-order = Print preview
    .description = Show the printed service’s pages.
command-service-save = Save service
    .description = Save the service to its file.
command-service-save-as = Save service as…
    .description = Save the service to a new file.
command-live-go-to-entry = Show service item
    .description = Show an item of the service live.
command-preview-load-entry = Preview service item
    .description = Show a service item in Preview.
command-preview-load-item = Preview item
    .description = Show an item in Preview.
command-preview-show-passage = Preview Bible passage
    .description = Show Bible verses in Preview.
command-preview-go-to-slide = Go to Preview slide
    .description = Choose the slide Go live starts from.
command-preview-next-slide = Next in Preview
    .description = Play the Preview slide’s next animation, or go to the next slide.
command-preview-previous-slide = Previous in Preview
    .description = Undo the Preview slide’s last animation, or go to the slide before.
command-preview-show-notes = Speaker notes in Preview
    .description = Show or hide speaker notes beside the slides in Preview.
command-live-show-notes = Speaker notes in Live
    .description = Show or hide speaker notes beside the live slides.
command-library-set-presentation-notes = Set presentation’s speaker notes
    .description = Choose whether a presentation’s notes show beside its slides.
command-preview-go-live = Go live
    .description = Show Preview live.
command-preview-state = Preview state
    .description = Show what’s in Preview.
command-service-state = Service
    .description = Show the open service and what’s live.
command-bible-download = Download a Bible
    .description = Download a Bible into the library.
command-bible-catalogue = Downloadable Bibles
    .description = List the Bibles available to download.
command-library-import = Import songs
    .description = Import songs from other apps’ files.
command-library-find-duplicates = Find duplicate songs
    .description = List songs that are probably duplicates.
command-library-list-shared-values = Authors, topics and songbooks
    .description = List authors, topics or songbooks and their song counts.
command-library-rename-shared-value = Rename author, topic or songbook
    .description = Rename it in every song, merging it with any match.
command-ccli-usage-report = Song usage report
    .description = List CCLI songs shown between two dates.
command-settings-set-logo-look = Logo layout
    .description = Choose how the logo fits and its background colour.
command-settings-set-appearance = Appearance
    .description = Choose light, dark or system appearance.
command-settings-set-theme-level = Theme level
    .description = Choose which theme takes priority.
command-settings-set-chords = Chord settings
    .description = Choose chord notation and whether the editor shows chords.
command-ccli-set-tracking = Record song usage
    .description = Turn song logging for the song usage report on or off.
command-ccli-delete-usage = Delete usage entries
    .description = Delete usage entries before a date.
command-ccli-export-usage = Export song usage report
    .description = Save the song usage report as a CSV file.
command-mcp-create-token = New token
    .description = Create an access token for an assistant or remote.
command-mcp-revoke-token = Revoke token
    .description = Revoke an access token.
command-mcp-set-network = Allow network access
    .description = Allow or block remote access from other computers.
command-mcp-access = Access tokens
    .description = List access tokens and network access.
command-settings-set-obs = OBS connection
    .description = Connect to OBS through its WebSocket server.
command-settings-set-obs-enabled = OBS
    .description = Turn OBS on or off.
command-settings-set-obs-text-source = OBS text source
    .description = Choose the OBS text source for the live slide’s text.
command-settings-set-obs-scene = OBS scenes
    .description = Choose the OBS scene for each kind of item.
command-obs-switch-scene = Switch OBS scene
    .description = Switch OBS to a scene.
command-obs-state = OBS connection
    .description = Show the OBS connection and its scenes.
command-settings-set-ndi = NDI
    .description = Turn NDI on or off.
command-output-set-ndi = NDI stream
    .description = Start or stop an NDI stream, or change its settings.
command-ndi-open-website = NDI website
    .description = Open NDI’s website, or the NDI runtime download.
command-ndi-status = NDI runtime
    .description = Show whether the NDI runtime is installed.
command-layout-apply-preset = Apply layout
    .description = Arrange the panels using a saved layout.
command-layout-save-preset = Save current layout as
    .description = Save the panel layout under a name.
command-layout-rename-preset = Rename layout
    .description = Rename a saved layout.
command-layout-delete-preset = Delete layout
    .description = Delete a saved layout.
command-app-start-tour = Take a tour
    .description = Start a guided tour.
command-app-end-tour = End tour
    .description = End the tour and reopen your service.
command-settings-finish-setup = Finish setup
    .description = Mark setup as finished.
command-library-add-song-from-text = Add song from text
    .description = Make a song from pasted text.
command-theme-change = Edit theme
    .description = Change a theme’s settings.
command-theme-change-layer = Edit theme layer
    .description = Change one layer of a theme.
command-theme-set-background = Theme background
    .description = Set a theme’s background.
command-theme-reset-group = Reset group
    .description = Reset one group of a theme to its default.
command-library-rename-item = Rename item
    .description = Rename an item.
command-library-set-presentation-show = Show presentation in
    .description = Choose how a presentation is shown: by Opal, in its app or as still pictures.
command-library-set-presentation-timings = Presentation slide timings
    .description = Choose whether a presentation’s slides move on after the times set in it.
command-live-set-timings = Slide timings
    .description = Start or stop the live presentation’s slides moving on by themselves.
command-preview-play-timings = Play slide timings in Preview
    .description = Start or stop Preview moving through a presentation’s slides by its timings.
command-library-set-presentation-font = Presentation font
    .description = Add a presentation font’s file, or use another font in its place.
command-library-file-details = File details
    .description = Read a file’s size and type, and a presentation’s slides and last change.
command-library-presentation-fonts = Presentation fonts
    .description = List the fonts a presentation uses and which are missing.
command-library-missing-fonts = Missing fonts
    .description = List the presentations that use fonts this computer doesn’t have.
command-library-new-theme = New theme
    .description = Create a theme, from a starter theme or blank.
command-library-read-item-file = Read item file
    .description = Read a song or theme from a file without adding it to the library.
command-library-theme-usage = Theme usage
    .description = List the items and services that use a theme.
command-preview-set-theme = Preview theme
    .description = Show Preview with another theme.
command-live-set-theme = Live theme
    .description = Show Live with another theme.
command-preview-set-background = Preview background
    .description = Show Preview over a picture, video or live feed until something else is previewed.
command-live-set-background = Live background
    .description = Show Live over a picture, video or live feed until something else goes live.
command-service-refresh-passage = Refresh passage
    .description = Update a passage’s text from its Bible.
command-service-passage-status = Passage status
    .description = Show whether a passage’s Bible text has changed.
command-library-add-song = Import song
    .description = Add a song from text or a document.
command-library-prepare-song = Read a song
    .description = Read a song from text or a document, ready to check.
command-settings-set-language-model = Language model settings
    .description = Turn the language model on or off and choose its model.
command-language-model-download = Download language model
    .description = Download the language model and the engine that runs it.
command-language-model-cancel = Stop language model
    .description = Stop the language model download or task.
command-language-model-remove = Delete language model
    .description = Delete the downloaded language model from this computer.
command-plugin-install = Add plugin…
    .description = Add a plugin from an Opal plugin file.
command-plugin-remove = Remove plugin
    .description = Remove a plugin and its settings from this computer.
command-plugin-check-updates = Check for plugin updates
    .description = Look for newer versions of the installed plugins.
command-plugin-download-update = Download plugin update
    .description = Download a plugin’s newer version, ready to install.
command-plugin-new = New plugin
    .description = Make a new plugin in a folder.
command-plugin-load-folder = Load plugin from folder
    .description = Add the plugin you’re making, or reload it after a change.
command-plugin-pack = Pack plugin
    .description = Pack the plugin you’re making into a plugin file.
command-plugin-validate = Check plugin
    .description = List what’s wrong with the plugin you’re making.
command-plugin-log = Plugin log
    .description = Show what a plugin’s code has logged.
command-plugin-notify = Plugin message
    .description = Show a message from a plugin.
command-plugin-open-website = Plugin website
    .description = Open a plugin’s web page in the browser.
command-plugin-show-folder = Show plugin folder
    .description = Show a plugin’s folder on this computer.
command-plugin-set-enabled = Turn plugin on or off
    .description = Show or hide everything a plugin adds.
command-plugin-set-setting = Change plugin setting
    .description = Set one of a plugin’s settings.
command-plugin-run = Run plugin command
    .description = Run a command a plugin adds.
command-plugin-list = Plugins
    .description = List installed plugins and what they add.
command-plugin-inspect = Check plugin file
    .description = Show what a plugin file adds and may do, without adding it.
command-language-model-status = Language model status
    .description = Show the language model and whether it’s ready.

## Loops

command-live-control-loop = Control live loop
    .description = Play, pause, restart or stop the live loop.
command-preview-control-loop = Control loop in Preview
    .description = Play, pause, restart or stop the loop in Preview.
command-loops-new = New loop
    .description = Add an empty loop to the library.
command-loop-add-items = Add to loop
    .description = Add library items to the loop in the editor.
command-loop-remove-items = Remove from loop
    .description = Remove items from the loop in the editor.
command-loop-move-items = Move in loop
    .description = Reorder items in the loop.
command-loop-set-timing = Set duration
    .description = Set how long loop items show.
command-loop-set-transition = Set loop transition
    .description = Set the transition for loop items.
command-loop-reset-items = Reset to default
    .description = Reset loop items to the loop’s Default timing.
command-loop-set-repeat = Repeat
    .description = Set how many times the loop repeats.
command-loop-set-item = Loop item properties
    .description = Change a loop item’s settings.
command-library-compare = Compare libraries
    .description = Compare the open library with another.
command-library-differing-arrangements = Arrangements that differ
    .description = List arrangements a copy would find different in the other library.
command-library-item-preview = Item preview
    .description = Get the words or file an item shows, for a preview.
command-library-list-changes = What’s new list
    .description = List others’ recent changes in shared libraries.
command-library-show-changes = What’s new
    .description = Show recent changes in shared libraries.
command-library-mark-seen = Mark as seen
    .description = Clear the What’s new list.
command-library-copy-items = Copy to library
    .description = Copy items into another library.
command-item-show-history = History
    .description = Show an item’s earlier versions.
command-palette-open = Search
    .description = Open search.
