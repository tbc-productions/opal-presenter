# Opal Presenter interface text, Australian English (the default locale).
# Every string shown to users lives in files like this one.

app-name = Opal Presenter

## The message shown after a command (a toast above the status bar).

message-dismiss = Dismiss

## The help button after a label, and the tip it opens (its words are the
## help itself, which screen readers hear as the button's description).

help-tip-button = Help
help-tip-close = Close help
# The button at the top right of every dialog, which does what Escape does.
dialog-close = Close

## The words screen readers hear before an info bar's message, such as
## “Warning: Not all of the verses are in use”, and before what is wrong
## with a library item or service entry.

info-bar-informational = Information
info-bar-success = Done
info-bar-warning = Warning
info-bar-error = Error

## Tags, wherever they are added.

tags-add = Add tag
tags-remove = Remove tag

## The colour picker, wherever a colour is chosen.

colour-choose = Choose a colour
colour-shade = Saturation and brightness
colour-hue = Hue
colour-hex = Hex
colour-red = R
colour-green = G
colour-blue = B
colour-select = OK
colour-cancel = Cancel
colour-none = None
colour-theme-colours = Theme colours

## The time field: its parts as screen readers say them, an empty part, a
## 12-hour clock's am and pm, and its picker's buttons.
time-field-hours = hours
time-field-minutes = minutes
time-field-seconds = seconds
time-field-period = am or pm
time-field-hours-empty = hh
time-field-minutes-empty = mm
time-field-seconds-empty = ss
time-field-am = am
time-field-pm = pm
time-field-open-picker = Choose a time
time-field-clear = Clear time
time-field-accept = OK
time-field-cancel = Cancel

## The date field and its calendar. $weekday is mon to sun, $month jan to
## dec, $day the day of the month and $year the year.

# A day's name in the date field, such as “Sun 6 Dec 2026”.
date-field-weekday = { $weekday ->
        [mon] Mon
        [tue] Tue
        [wed] Wed
        [thu] Thu
        [fri] Fri
        [sat] Sat
       *[sun] Sun
    }
# The calendar's column headings.
date-field-weekday-heading = { $weekday ->
        [mon] Mo
        [tue] Tu
        [wed] We
        [thu] Th
        [fri] Fr
        [sat] Sa
       *[sun] Su
    }
date-field-month = { $month ->
        [jan] Jan
        [feb] Feb
        [mar] Mar
        [apr] Apr
        [may] May
        [jun] Jun
        [jul] Jul
        [aug] Aug
        [sep] Sep
        [oct] Oct
        [nov] Nov
       *[dec] Dec
    }
# The date in the field, such as “Sun 6 Dec 2026”.
date-field-date = { $weekday } { $day } { $month } { $year }
# The calendar's heading, such as “December 2026”. $month is the month's
# full name.
date-field-month-title = { $month } { $year }
date-field-previous-month = Previous month
date-field-next-month = Next month
date-field-calendar = Calendar
date-field-clear = Clear date
# A toggle switch's state, shown beside it.
toggle-on = On
toggle-off = Off

## The status bar along the bottom of the window.

status-label = Status
# Each part of the status bar shows a short value beside an icon, and names
# itself (the -label messages) in its tooltip.
status-theme-label = Live theme
status-default-theme-label = Default theme
status-open-themes = Show all themes
status-identify-screens = Identify screens
status-sound-label = Live audio device
status-preview-sound-label = Preview audio device
status-sound-missing = “{ $device }” not connected. Using the system default.
status-theme = { $theme }
status-theme-builtin = Default
status-shown-in = Showing in { $app }
status-output-label = Audience screen
status-output-window = Window
status-output-screen = { $screen }
status-output-lost = Disconnected
status-output-failed = Couldn’t open
status-library-label = Library
status-no-library = No library open
status-library-conflicts = { $library }: { $count ->
    [one] 1 conflict
   *[other] { $count } conflicts
}
status-unreadable-label = Unreadable files
status-shared-none = Shared libraries: nothing new
status-shared-one = { $count ->
    [one] 1 change in { $library }
   *[other] { $count } changes in { $library }
}
status-shared-several = { $count ->
    [one] 1 change in shared libraries
   *[other] { $count } changes in shared libraries
}
status-unreadable = { $count ->
    [one] 1 file can’t be read
   *[other] { $count } files can’t be read
}
# In the menu the status bar's library opens.
status-library-settings = Library settings…
# The tooltip of a library whose folder has moved or is on a disk that
# isn't connected (greyed in the menu, by its folder's name).
status-library-missing-tip = Library not found. Connect its disk, or remove it in Library settings.
status-mcp-label = Remote access (MCP)
status-mcp = { $address }
status-mcp-off = Off

## The menu bar.

menu-file = File
menu-new-service = New service
menu-open-service = Open service…
menu-recent-services = Recent services
menu-save-service = Save service
menu-save-service-as = Save service as…
menu-service-properties = Service properties…
menu-print-service = Print service…
# The Export submenu, below Import.
menu-export = Export
export-slides-title = Export as a presentation
export-slides-kind = PowerPoint or OpenDocument presentation
export-slides-saving = Saving { $file }…
export-slides-saved = { $file } saved
menu-import = Import
menu-import-files = Files…
menu-import-format-title = Import { $format } files
menu-import-format-kind = { $format } files
# Shown in the folder picker (as its message on a Mac, its title on Windows).
menu-import-easyworship-title = Choose the EasyWorship folder. It’s usually in Public Documents › Softouch › EasyWorship.
menu-import-openlp-title = Choose the OpenLP data folder. In OpenLP, Tools › Open data folder… shows it.
# What the import card calls the import while it runs.
menu-import-easyworship-name = EasyWorship library
menu-import-openlp-name = OpenLP data folder
# After an import: the button that shows the Songs panel.
menu-import-show-songs = Show songs
menu-import-stopped = Import stopped.
# Songs left out because the library already had them.
menu-import-duplicates = { $count ->
    [one] Skipped 1 song already in the library.
   *[other] Skipped { $count } songs already in the library.
}
menu-export-openlyrics-title = Choose a folder for the songs
menu-export-openlyrics-done = Songs exported
menu-import-pack = Opal file…
menu-import-bible = From a file…
menu-get-bible = Download…
menu-library = Library
menu-library-open = Open library…
menu-library-new = New library…
menu-recent-libraries = Recent libraries
menu-show-in-finder = Show in Finder
menu-show-in-explorer = Show in Explorer
menu-group-bible = Bible
menu-group-service = Service
menu-group-songs = Songs
menu-format-chordpro = ChordPro
menu-format-easyworship = EasyWorship
menu-format-opal = Opal
menu-format-openlp = OpenLP
menu-format-opendocument = OpenDocument Presentation
menu-format-openlyrics = OpenLyrics
menu-format-opensong = OpenSong
menu-format-powerpoint = PowerPoint
menu-format-songselect = SongSelect
menu-format-songshowplus = SongShow Plus
menu-starter-styles = Starter text styles
menu-starter-themes = Starter themes
menu-cut = Cut
menu-copy = Copy
menu-paste = Paste
menu-select-all = Select all
menu-edit-item = Edit item…
menu-duplicate-item = Duplicate item
menu-delete-item = Delete item…
menu-panels = Panels
menu-show-times = Show times
menu-identify = Identify screens
menu-manage-bibles = Manage Bibles…
menu-shared-values = Authors, topics and songbooks…
menu-crash-reports = Crash reports…
menu-quit = Quit Opal Presenter
menu-edit = Edit
menu-undo = Undo
menu-redo = Redo
menu-search = Search…
menu-view = View
menu-layout = Layout
menu-layout-workspace = Workspace
menu-layout-prepare = Prepare
menu-layout-live = Live
menu-layout-save-as = Save layout as…
menu-layout-rename = Rename layout…
menu-layout-delete = Delete layout…
menu-layout-name = Name
menu-layout-reset = Reset layout
menu-display-output = Display output
menu-lock-panels = Lock panels
menu-keep-pointer-off = Keep pointer off audience screens
menu-window = Window
menu-minimise = Minimise
# Zoom on macOS; Maximise elsewhere.
menu-zoom = Zoom
menu-maximise = Maximise
menu-full-screen = Full screen
menu-bring-to-front = Bring all to front
# A screen showing in a window of its own, in the Window menu.
menu-screen-window = Screen { $number }
menu-tools = Tools
menu-tidy = Clean up…
menu-ccli-report = Song usage report…
menu-rescan = Check for changes
menu-compare-libraries = Compare libraries…
menu-rescan-unchanged = Library up to date
menu-rescan-done = { $added } added, { $removed } removed, { $updated } updated
menu-song-list = Song list
menu-song-list-title = Save song list
menu-song-list-file = Song list.csv
menu-song-list-kind = Spreadsheet (CSV)
menu-song-list-saved = Song list saved
menu-setup = Setup assistant…
menu-shortcuts = Shortcuts…
menu-configure = Settings…
menu-help = Help
menu-user-guide = User guide
# The user guide's window: its title and the buttons that move through the
# pages already seen.
guide-title = User guide
guide-back = Back
guide-forward = Forward
guide-open-in-browser = Open in browser
menu-check-updates = Check for updates…
menu-about = About Opal Presenter
# After importing files: $count items were added.
menu-imported = { $count ->
    [one] 1 item imported
   *[other] { $count } items imported
}
menu-import-title = Choose files to import

## Settings › Export Settings… and Import Settings…, and quitting.

settings-export-title = Export settings
settings-file-kind = Opal Presenter settings
# The file name offered when exporting.
settings-file-name = Opal Presenter settings.opal-settings
settings-exported = Settings exported
settings-import-title = Import settings
settings-import-heading = Import settings from “{ $file }”?
# $changes is a list of the settings that change, one per line.
settings-import-body = These settings will be replaced:
    { $changes }
settings-import-confirm = Import settings
settings-import-same = “{ $file }” matches the current settings
settings-imported = Settings imported
# One line in the list of settings an import changes.
settings-import-line = • { $setting }
settings-area-ccli_licence = CCLI licence number
settings-area-start_empty = Startup
settings-area-outputs = Screens
settings-area-library_columns = Library columns
settings-area-defaults = Defaults for new items
settings-area-sound_output = Live audio device
settings-area-preview_sound_output = Preview audio device
settings-area-shortcuts = Shortcuts
settings-area-section_colours = Section colours
settings-area-logo_fill = Logo size
settings-area-logo_background = Logo background colour
settings-area-appearance = Appearance
settings-area-theme_level = Theme level
settings-area-usage_off = CCLI usage log
settings-area-obs = OBS
settings-area-live = Preview and Live
settings-area-alerts = Saved alerts
settings-area-alert_style = Alert style
settings-area-general = General
settings-area-panels_locked = Lock panels
quit-heading = Quit Opal Presenter?
quit-body = Quitting takes what’s live off the audience screens.
quit-confirm = Quit
quit-cancel = Cancel
quit-service-heading = Save the service before quitting?
document-service-heading = Save the service before opening another?
document-item-added = “{ $title }” added to library
quit-service-save = Save
quit-service-discard = Don’t save
setup-dialog = Set up Opal Presenter
setup-app = Opal Presenter
setup-step-welcome = Welcome
setup-step-library = Library
setup-step-screens = Screens
setup-step-theme = Theme and Bible
setup-step-preferences = Preferences
setup-step-ready = Ready
setup-heading = Welcome to Opal Presenter
setup-sample-credit = Eleanor Hull, Mary Elizabeth Byrne · Public domain
setup-library-heading = Your library
setup-library-intro = Songs, slides, media and themes in one folder.
setup-library-new = Start a new library
setup-library-open-choice = Open an Opal library
setup-library-openlp = Import OpenLP library
setup-library-openlp-detail = Copies it into a new Opal library. OpenLP isn’t changed.
setup-openlp-found = Found on this computer
setup-new-folder = Location
setup-open-folder = Library folder
setup-openlp-folder = OpenLP data folder
setup-no-folder = No folder chosen
setup-choose = Choose…
setup-choose-new = Choose a folder
setup-choose-open = Choose an Opal library
setup-library-name = Opal Library
setup-need-folder = Choose a folder first.
setup-library-none = No library yet
setup-library-open = Using “{ $name }”
setup-import = Import from OpenLP…
setup-import-title = Choose the OpenLP data folder
setup-importing = Importing from OpenLP…
setup-imported = { $count ->
    [one] 1 item imported
   *[other] { $count } items imported
}
setup-screens-heading = What’s on each screen?
setup-screen-number = Screen { $number }
setup-screens-hint = Projector missing? Connect it, then look again.
setup-theme-heading = Theme and Bible
setup-theme-label = Default theme
setup-starters = Add starter themes
setup-bible-label = Bible
setup-no-bibles = No Bibles yet
setup-get-bible = Download a Bible…
setup-preferences-heading = Preferences
setup-appearance = Appearance
setup-licence = CCLI licence number
setup-optional = Optional
setup-logo = Logo
setup-logo-hint = Shown when you blank to the logo.
setup-no-logo = Opal logo
setup-logo-title = Choose a logo
setup-logo-kind = Images
setup-updates = Check for updates
setup-reopen = Open the last library and service
setup-remote = Remote access
setup-remote-hint = Lets assistants and remote apps on this computer control Opal.
setup-ready-heading = You’re ready
setup-summary-library = Library
setup-summary-screens = Screens
setup-summary-theme = Theme
setup-summary-bible = Bible
setup-summary-licence = CCLI
setup-licence-none = –
setup-screens-none = No audience screen yet
setup-summary-none = –
setup-change = Change
setup-tour = Take a tour
setup-later = Set up later
setup-back = Back
setup-next = Next
setup-start = Get started
setup-finish = Get started
setup-start-tour = Start tour
access-heading = Remote access
access-intro = Give each device or assistant its own token.
access-remote-control = Remote access
access-remote-control-detail = Let assistants and remote apps control Opal.
access-caution = Not encrypted. Use only on a network you trust.
access-copy = Copy
access-copied = Copied
access-new-token = New token…
access-name = Name
access-cancel = Cancel
access-revoke-heading = Revoke “{ $name }”?
access-revoke-body = Anything using this token loses access. This can’t be undone.
access-revoke-confirm = Revoke
access-network = Allow network connections
access-network-on = Address: { $address }
access-network-no-address = No network connection
access-tokens = Tokens
access-revoke = Revoke…
access-column-name = Name
access-column-access = Access
access-empty = No tokens yet
access-new = New token
access-create = Create token
access-new-intro = Copy the token now. It won’t be shown again.
access-address = Address
access-token = Token
access-scope-read = View only
access-scope-control = Control Live
access-scope-edit = Edit library and services
access-this-computer = { $scope }, on this computer only

# The rail beside the panels: the layout presets.
layout-presets = Layouts

## Opal Presenter › Settings…

settings-heading = Settings
settings-search = Search settings
settings-search-none = No results for “{ $query }”
settings-page-general = General
settings-page-screens = Screens
settings-page-service = Service
settings-page-songs = Songs
settings-page-bibles = Bibles
settings-page-media = Media
settings-page-integrations = Integrations
settings-page-obs = OBS
settings-page-remote = Remote access
settings-page-ndi = NDI
settings-page-advanced = Libraries
settings-reset = Reset to defaults
settings-reset-all-heading = Reset all settings?
settings-reset-all-body = Every page of Settings goes back to its defaults.
settings-reset-all-confirm = Reset all
settings-reset-footer-heading = Reset song footer?
settings-reset-bible-footer-heading = Reset Bible footer?
settings-reset-bible-reference-heading = Reset reference line?
settings-reset-colours-heading = Reset section colours?
settings-reset-colours-confirm = Reset
settings-reset-confirm = Reset
settings-export = Export…
settings-import = Import…
settings-cancel = Cancel
settings-ok = OK
settings-startup = Starting and quitting
settings-reopen = Open the last library and service
settings-check-updates = Check for updates
settings-check-updates-hint = Checks each time Opal opens. Nothing is installed.
settings-check-plugin-updates = Check for plugin updates
settings-check-plugin-updates-hint = Checks once a day. Nothing is installed.
settings-developer-mode = Developer mode
settings-developer-mode-hint = Shows the commands for making plugins.
settings-working = Interface
settings-recent-services = Recent services to show
settings-message-seconds = Notifications stay for
settings-message-seconds-hint = Errors stay until you close them.
settings-search-as-you-type = Search as you type
settings-confirm-quit = Ask before quitting when live
settings-spelling = Check spelling
settings-spelling-unavailable-hint = No spell checker found. Install Enchant and a dictionary, then restart Opal.
settings-spelling-language = Spelling language
settings-spelling-system = System
# The menu of a text field: a misspelt word's suggestions, then these.
spelling-ignore = Ignore spelling
spelling-learn = Add to dictionary
spelling-no-guesses = No suggestions
spelling-undo = Undo
spelling-redo = Redo
spelling-cut = Cut
spelling-copy = Copy
spelling-paste = Paste
spelling-select-all = Select all
settings-appearance = Appearance
settings-appearance-system = System
settings-appearance-light = Light
settings-appearance-dark = Dark
settings-window-backdrop = Show the Mica backdrop
settings-window-backdrop-hint = If panels show black, turn this off.
settings-logo = Logo
settings-logo-hint = Shown when you blank to the logo.
settings-logo-image = Image
# The picture chosen for the logo is another kind, such as a GIF or HEIC.
settings-logo-format = Logo must be a PNG or JPEG. Choose another image.
settings-logo-fit = Size
settings-logo-fit-stretch = Stretch
settings-logo-fit-cover = Fill
settings-logo-fit-contain = Fit
settings-logo-background = Background colour
settings-choose = Choose…
settings-remove = Remove
settings-no-logo = Opal logo
settings-ccli = CCLI details
settings-licence = Licence number
settings-licence-hint = Shown under songs’ copyright lines and on the song usage report.
settings-screen = Selected screen
settings-screens-label = Screens
settings-screens-none = No screens found
settings-screen-mirrored = Mirrored
# After the name of the screen the main window is on, in Settings › Screens
# and first-time setup. Output chosen for it opens as an ordinary window.
screen-this-window = { $name } (main window)
settings-screen-size = { $width } × { $height }
settings-screen-role = Use for
settings-screen-role-none = –
settings-screen-role-audience = Audience
settings-screen-role-stage = Stage display
settings-safe = Safe area
settings-safe-hint = Margin kept clear of text, as a percentage of the screen.
settings-safe-top = Top
settings-safe-right = Right
settings-safe-bottom = Bottom
settings-safe-left = Left
settings-slides = New items
settings-advance = Timed slide interval
settings-seconds-unit = seconds
settings-advance-problem = Type 0.5 to 3600 seconds, or leave it empty.
settings-countdown = Countdown length
settings-minutes-unit = minutes
settings-service-name-heading = New services
settings-transitions-heading = Transitions
# How one item replaces another live, unless a service item chooses its own.
settings-item-transition = Item transition
settings-service-day = Usually on
settings-service-day-monday = Monday
settings-service-day-tuesday = Tuesday
settings-service-day-wednesday = Wednesday
settings-service-day-thursday = Thursday
settings-service-day-friday = Friday
settings-service-day-saturday = Saturday
settings-service-day-sunday = Sunday
# New services are dated the day they’re made, at the time they’re made.
settings-service-day-today = The day it’s made
# Between the day and the time: “Usually on [Sunday] at [10:00]”.
settings-service-at = at
settings-service-time-hint = hh:mm
settings-service-time-problem = Type a time such as 10:00 or 18:30.
settings-service-name = Name
# Where Save Service As… and Open Service… start.
settings-service-folder = Default folder
settings-service-folder-choose = Choose…
settings-service-folder-title = Choose the folder for services
# The pills under Name, each putting its part of the date or time in
# the name.
settings-service-name-field-weekday = Weekday
settings-service-name-field-date = Date
settings-service-name-field-day = Day
settings-service-name-field-month = Month
settings-service-name-field-year = Year
settings-service-name-field-time = Time
settings-service-name-field-time-of-day = Time of day
settings-live = Preview and Live
settings-at-end = At the last slide
settings-at-end-stay = Stay on the last slide
settings-at-end-wrap = Loop to the first slide
settings-at-end-next = Go to the next item
settings-unblank-go-live = Unblank when something goes live
settings-unblank-click = Unblank when a Live slide is clicked
settings-preview-next = Preview next item when one goes live
# How the Preview and Live slide lists scroll as the current slide changes.
settings-follow = When the slide changes
settings-follow-off = Don’t scroll
settings-follow-current = Keep current in view
settings-follow-next = Keep current and next in view
settings-follow-top = Current at top
settings-follow-middle = Current in middle
settings-clicking = Clicking
settings-click-previews = Preview items when chosen
settings-double-click-live = Double-click to go live
settings-double-click-hint = When off, double-clicking adds the item to the service.
settings-theme = Theme
settings-theme-own = Default
settings-song-theme = Song and slide theme
settings-theme-level = Theme level
settings-theme-level-item = Item
settings-theme-level-service = Service
settings-theme-level-global = Global
settings-theme-level-item-hint = Item themes win, then the service theme.
settings-theme-level-service-hint = The service theme wins over item themes.
settings-theme-level-global-hint = The theme above is used for everything.
settings-words = Text
settings-song-capitals = Show song words in capitals
settings-update-service = Update services when songs change
settings-song-cover = Show a title slide before each song
settings-song-cover-hint = A song can override this in its details.
settings-footer = Footer
settings-footer-hint = Fields in braces fill in from each song. Lines with an empty field are left out.
settings-footer-label = Footer template
settings-reference = Reference line
settings-reference-label = Reference line template
settings-footer-example = Example
settings-template = Template
settings-template-fields = Fields
settings-footer-reset = Reset to default
settings-footer-field-title = Title
settings-footer-field-passage = Passage
settings-footer-field-bible = Bible
settings-footer-field-abbreviation = Abbreviation
settings-footer-field-authors = Authors
settings-footer-field-words = Words by
settings-footer-field-music = Music by
settings-footer-field-translation = Translated by
settings-footer-field-copyright = Copyright
settings-footer-field-attribution = Attribution
settings-footer-field-ccli = CCLI song number
settings-footer-field-songbook = Songbook and number
settings-footer-field-licence = CCLI licence number
settings-chords = Chords
settings-chord-notation = Chord names
settings-chord-notation-english = English (B and B♭)
settings-chord-notation-german = German (H and B)
settings-chord-notation-neo-latin = Neo-Latin (Do, Re, Mi…)
settings-chord-notation-hint = Also sets how typed chords are read.
settings-editor-chords = Show chords in the song editor
settings-section-colours = Section colours
settings-restore-defaults = Reset to defaults
settings-colour = Colour
settings-colour-hint = #rrggbb
settings-bible-theme = Bible theme
settings-verses-heading = Verses
settings-manage-bibles-label = Bibles in this library
settings-manage-bibles = Manage…
settings-verse-numbers = Show verse numbers
settings-verse-brackets = Verse number style
settings-new-chapters = Only show new chapter numbers
settings-references-heading = References
settings-book-names = Book names
settings-book-names-bible = Bible language
settings-book-names-application = Interface language
settings-book-names-english = English
settings-verse-separator = Verse separator
settings-range-separator = Range separator
settings-list-separator = List separator
settings-end-separator = End mark
settings-separators-hint = Separate alternatives with “|”. The first is shown on slides.
settings-sound = Audio
settings-sound-label = Live audio device
settings-preview-sound-label = Preview audio device
settings-presentations = Presentations
settings-presentation-apps = Apps
settings-presentation-app = { $installed ->
    [yes] { $app }
   *[no] { $app } (not installed)
}
settings-presentation-apps-hint = LibreOffice Impress is used only to convert presentations.
settings-presentation-timings = Advance on slide timings
settings-presentation-timings-detail = Slides move on after the time set in the presentation.
settings-presentation-notes = Show speaker notes
settings-presentation-notes-detail = Beside the slides in Preview and Live.
settings-powerpoint = Microsoft PowerPoint
settings-powerpoint-timings = Use each slide’s own timings
settings-powerpoint-presenter = Show Presenter View
settings-powerpoint-builds = Click the current slide for the next animation
settings-powerpoint-screen = Show on the audience screen
settings-obs = OBS
settings-obs-address = Address
settings-obs-address-hint = host:port
settings-obs-password = Password
settings-obs-password-hint = Unchanged
settings-obs-source = Text source
settings-obs-help = Opal switches OBS to the scene you choose for what’s live, and can send the words on screen to a text source for your stream.
settings-obs-on = Connect to OBS
settings-obs-on-detail = Switch scenes and send lyrics to OBS.
settings-obs-scenes = Scenes
settings-obs-scenes-help = The OBS scene to switch to when each goes live. Leave one empty to stay on the current scene.
settings-obs-scene-song = Song
settings-obs-scene-scripture = Bible passage
settings-obs-scene-slides = Slides
settings-obs-scene-media = Media
settings-obs-scene-presentation = Presentation
settings-obs-scene-blank = Blank screen
settings-obs-source-help = The OBS text source that shows the live slide’s words, such as a lower third.
settings-ndi = NDI®
settings-ndi-help = NDI sends video and sound over your network. Opal can show NDI sources as live feeds, and send the audience screen and stage display.
settings-ndi-website = ndi.video
settings-ndi-on = Use NDI
settings-ndi-on-detail = Show NDI sources and send streams.
settings-ndi-runtime = Runtime
settings-ndi-runtime-version = NDI { $version }
settings-ndi-no-runtime = NDI runtime not installed
settings-ndi-no-runtime-detail = Install it, then turn on NDI.
settings-ndi-download = Download NDI runtime
settings-ndi-check = Check again
settings-ndi-audience-stream = Audience stream
settings-ndi-stage-stream = Stage display stream
settings-ndi-send-audience = Send the audience screen
settings-ndi-send-stage = Send the stage display
settings-ndi-name = Name
settings-ndi-resolution = Resolution
settings-ndi-same-as-screen = Same as its screen
settings-ndi-frame-rate = Frame rate
settings-ndi-transparent = Transparent background
settings-ndi-transparent-detail = For keying over cameras.
settings-ndi-sound = Sound
settings-ndi-sound-detail = Live videos and audio.
settings-ndi-unavailable = Can’t use NDI
settings-ndi-unavailable-detail = { $system ->
        [no-video] This copy of Opal can’t play video.
        [linux] Install GStreamer’s NDI plugin, then restart Opal.
       *[other] Reinstall Opal.
    }
integrations-configure = Configure
integrations-remove = Remove
integrations-add-plugin = Add plugin…
integrations-plugin-picker = Add plugin
integrations-plugin-kind = Opal plugins
integrations-turn-on = Turn on
integrations-turn-off = Turn off
integrations-built-in-remove = Built-in integrations can’t be removed
integrations-built-in-folder = Built-in integrations aren’t in a folder
integrations-name = Name
integrations-description = Description
integrations-version = Version
plugin-version = Version { $version }
plugin-not-signed = Not signed
plugin-signed-by = Signed by { $owner }
plugin-signed-key = Signed · { $key }
plugin-key-changed = This version isn’t signed with the same key as the one you have. Update only if you trust where it came from.
plugin-check-updates = Check for updates
plugin-update-available = Version { $version } is available.
plugin-update-action = Update…
plugin-updates-found = { $count ->
    [one] A plugin update is available. See Settings › Integrations.
   *[other] { $count } plugin updates are available. See Settings › Integrations.
}
plugin-updates-none = Your plugins are up to date.
plugin-updates-unchecked = Couldn’t check some plugins for updates. Check your connection.
plugin-stopped = “{ $name }” stopped working and was turned off.
plugin-on = Use { $name }
plugin-settings = Settings
plugin-website = Website
plugin-remove-heading = Remove “{ $name }”?
plugin-remove-body = Its commands, menus and layouts go, along with its settings.
plugin-remove-confirm = Remove
plugin-add-heading = Add “{ $name }”?
plugin-update-heading = Update “{ $name }”?
plugin-by = Version { $version } by { $author }
plugin-replaces = Replaces version { $version }.
plugin-can = It can
plugin-can-read = See slides, services and the library
plugin-can-control = Control slides and services
plugin-can-edit = Change songs, services and the library
plugin-can-network = Connect to { $host }
plugin-can-files = Open files you choose
plugin-add = Add
plugin-update = Update
integrations-state = State
integrations-on = On
integrations-off = Off
settings-remote = Remote access
settings-remote-hint = Let assistants and remote apps control Opal.
settings-library = Libraries
settings-library-name = Name
settings-library-items = Items
settings-library-size = Size
settings-library-folder = Folder
settings-library-current = Open now
settings-library-missing = Missing
settings-library-add = Add library…
settings-library-open = Open
settings-library-rename = Rename library
settings-library-move = Move…
settings-library-move-title = Choose a new folder
settings-library-remove = Remove from list
settings-library-export = Export as Opal file…
settings-library-import = Import Opal file…
settings-library-moved = Library moved
settings-library-removed = Library removed from list. Its files are kept.
settings-library-exported = Library exported
settings-library-all = All libraries
settings-library-your-name = Your name
settings-library-your-name-help = Shown in item history and shared libraries.
settings-library-shared = Shared library
settings-library-shared-help = Shows changes others make.
settings-library-versions = Versions to keep
settings-library-versions-help = Earlier versions kept for each item. 0 keeps none.
settings-library-require-name = Require a name to make changes
library-stop-sharing-heading = Stop sharing this library?
library-stop-sharing-body = Others’ changes won’t be shown. This is logged with your name.
library-stop-sharing = Stop sharing
library-allow-no-name-heading = Allow changes without a name?
library-allow-no-name-body = History won’t always show who made a change. This is logged with your name.
library-allow-no-name = Allow
name-prompt-heading = Add your name
name-prompt-hint = “{ $library }” shows who changes each item.

## Opal Presenter › About Opal Presenter

# $version is the app's version, such as 0.1.0.
about-version = Version { $version }
about-summary = Songs, Bible passages, slides, images, videos and presentations on your church’s screens.
about-licence = Free software under the Mozilla Public Licence, version 2.0. Interface icons by Microsoft (MIT). NDI® is a registered trademark of Vizrt NDI AB.
about-close = Close
about-check = Check for updates
about-checking = Checking for updates…
about-up-to-date = You have the latest version
# $version is the newest version, such as 1.1.0.
about-newer = Version { $version } is available
about-download = Download
about-check-failed = Couldn’t check for updates. Check your internet connection.
# In the status bar, a few seconds after Opal opens. $version is the newest
# version, such as 1.1.0.
update-available = Opal Presenter { $version } is available
# The button beside it, which opens the download page in the browser.
update-download = Download

## Settings › Shortcuts…

shortcuts-heading = Shortcuts
shortcuts-search = Search shortcuts
shortcuts-category = Category
shortcuts-action = Action
shortcuts-primary = Primary shortcut
shortcuts-alternate = Alternate shortcut
shortcuts-none-selected = No action chosen
shortcuts-press = Press shortcut…
shortcuts-clear = Clear
shortcuts-clear-primary = Clear primary shortcut
shortcuts-clear-alternate = Clear alternate shortcut
shortcuts-restore = Reset to default
shortcuts-restore-all = Reset all
shortcuts-restore-all-heading = Reset all shortcuts?
shortcuts-restore-all-body = Every action goes back to its default shortcut.
shortcuts-restore-all-confirm = Reset all
shortcuts-save = OK
# A key the user gave to the chosen action belonged to another.
shortcuts-moved = { $keys } moves here from { $action }. Choose Cancel to keep it there.
shortcuts-area-live = Live
shortcuts-area-preview = Preview
shortcuts-area-service = Service
shortcuts-area-library = Library
shortcuts-area-bible = Bible
shortcuts-area-edit = Edit
shortcuts-area-editor = Editor
shortcuts-area-layout = View
shortcuts-area-output = Screens
shortcuts-area-settings = Settings
shortcuts-area-ccli = CCLI
shortcuts-area-mcp = Remote access
shortcuts-area-obs = OBS
shortcuts-area-commands = General
shortcuts-area-list = Service list
# Keys that work while the Service panel's list has the keyboard.
list-key-previous = Previous item or slide
list-key-next = Next item or slide
list-key-extend-previous = Extend selection up
list-key-extend-next = Extend selection down
list-key-first = First item
list-key-last = Last item
list-key-expand = Expand item
list-key-collapse = Collapse item
list-key-preview = Preview item
list-key-show = Go live
list-key-rename = Rename item
list-key-properties = Item properties
list-key-remove = Remove items
list-key-move-up = Move up
list-key-move-down = Move down
list-key-move-to-top = Move to top
list-key-move-to-bottom = Move to bottom
list-key-leave = Return focus to Live

## Tours

menu-tours = Tours
rail-settings = Settings
rail-help = Help
tour-label = Tour
tour-count = { $stop } of { $stops }
tour-back = Back
tour-next = Next
tour-done = Done
tour-end = End tour
tour-title-main-window = Main window
tour-title-bibles = Bible verses
tour-search = Search
tour-search-body = Find songs, passages and commands.
tour-presets = Layouts
tour-presets-body = Each arranges the panels for one job.
tour-library = Your library
tour-library-body = Songs, presentations, media and themes. Drag one into the service.
tour-service = The service
tour-service-body = Everything you’ll show, in order.
tour-preview = Preview
tour-preview-body = Check a slide here first. Only you can see it.
tour-go-live = Go live
tour-go-live-body = Sends what’s in Preview to the screens.
tour-live = Live
tour-live-body = What the audience sees. Red means live.
tour-blank = Blank the screens
tour-blank-body = Hide the slide behind the background, logo, black or desktop. Amber means blanked.
tour-settings = Settings
tour-settings-body = Screens, themes and shortcuts.
tour-help = Help
tour-help-body = The user guide and these tours.
tour-bible = Bibles
tour-bible-body = Choose a translation here, then find the passage.
tour-bible-reference = Find a passage
tour-bible-reference-body = Type a reference such as John 3:16. Return shows it live.
tour-bible-service = Add it to the service
tour-bible-service-body = Drag the passage here to show it later.

## When a bug stops something in Opal: just now (Opal kept running), or
## last time (Opal couldn’t say at the time). The report box holds the
## whole crash report, to attach to a bug report.

crash-caught-heading = Unexpected error
crash-caught-body = The last action didn’t finish.
crash-earlier-heading = Opal quit unexpectedly
crash-earlier-body = { $count ->
    [one] The crash report is below.
   *[other] The newest crash report is below.
}
# The box with the whole report, as screen readers name it.
crash-details = Crash report
crash-copy = Copy details
crash-copied = Copied
crash-show = { $system ->
    [macos] Show in Finder
    [windows] Show in Explorer
   *[other] Show in folder
}
crash-close = Close
