# The library’s tabs (Songs, Presentations, Media and Themes), Australian
# English.
#
# Messages about the contents of item files are in library.ftl, and about
# reading and writing them in storage.ftl.

## Kinds of item

# Naming an item’s kind, as in the conflict chooser.
library-panel-kind-song = Song
library-panel-kind-slides = Slides
library-panel-kind-style = Style
library-panel-kind-media = Media
library-panel-kind-presentation = Presentation
library-panel-kind-theme = Theme
library-panel-kind-service = Service
library-panel-kind-countdown = Countdown
library-panel-kind-web = Web page
library-panel-kind-camera = Camera
# $kind is the kind as written in the file, for kinds this version doesn’t know.
library-panel-kind-other = { $kind }

## Searching

library-panel-search = Search
library-panel-search-songs = Search songs
library-panel-search-presentations = Search presentations
library-panel-search-media = Search media
library-panel-search-themes = Search themes
library-panel-search-loops = Search loops
# The Media tab’s switches for what it shows.
library-panel-toggle-image = Images
library-panel-toggle-video = Videos
library-panel-toggle-audio = Audio
library-panel-toggle-live-feed = Live feeds
library-panel-filters = Filters
library-panel-filters-on = Filters ({ $count })
library-panel-filter-any = Any
library-panel-filter-clear = Clear filters

## The table

# Opens the menu of columns to show (also on the table’s header).
library-panel-columns = Columns
library-panel-grid = Grid view
library-panel-list = List view
# Read out after a column’s name in the header.
library-panel-sorted-up = sorted ascending
library-panel-sorted-down = sorted descending
library-column-title = Title
library-column-type = Type
library-column-authors = Authors
library-column-ccli = CCLI number
library-column-key = Key
library-column-tempo = Tempo
library-column-copyright = Copyright
library-column-topics = Topics
library-column-songbooks = Songbooks
library-column-alternate-titles = Other titles
library-column-duration = Length
library-column-size = Size
library-column-items = Items
library-column-file-name = File
library-column-modified = Modified
library-column-created = Added
library-column-folder = Folder
library-column-tags = Tags
library-column-use-for = Used for
# In the Type column.
library-type-song = Song
library-type-slides = Slides
library-type-countdown = Countdown
library-type-web = Web page
library-type-presentation = Presentation
library-type-pdf = PDF
library-type-powerpoint = PowerPoint
library-type-keynote = Keynote
library-type-impress = Impress
library-type-media = Media file
library-type-image = Image
library-type-video = Video
library-type-audio = Audio
library-type-live-feed = Live feed
library-type-theme = Theme
library-type-style = Text style
library-type-service = Service

library-panel-results = Library items
library-panel-empty = Library is empty
library-panel-none-songs = No songs yet
library-panel-none-presentations = No presentations yet
library-panel-none-media = No media yet
library-panel-none-themes = No themes yet
library-panel-none-loops = No loops yet
library-panel-no-matches = No results for “{ $query }”
library-panel-no-matches-filtered = No matching items
library-panel-count-songs = { $count ->
    [one] 1 song
   *[other] { $count } songs
}
library-panel-count-presentations = { $count ->
    [one] 1 item
   *[other] { $count } items
}
library-panel-count-media = { $count ->
    [one] 1 item
   *[other] { $count } items
}
library-panel-count-themes = { $count ->
    [one] 1 item
   *[other] { $count } items
}
library-panel-count-loops = { $count ->
    [one] 1 loop
   *[other] { $count } loops
}
library-panel-read-only = Read-only
library-panel-errors = { $count ->
    [one] 1 error
   *[other] { $count } errors
}
library-panel-warnings = { $count ->
    [one] 1 warning
   *[other] { $count } warnings
}
# Joins an item’s notes, such as “Read-only · 2 errors”.
library-panel-note-separator = { " · " }
# What is wrong with an item, in the tooltip of the mark after its title.
# $problem says why its file can’t be read.
library-panel-problem-unreadable = { $problem } Restore it from a backup.
library-panel-problem-conflict = Item is in more than one file. Choose Review to fix it.
library-panel-problem-errors = { $count ->
    [one] 1 error. Open the item to fix it.
   *[other] { $count } errors. Open the item to fix them.
}
library-panel-problem-warnings = { $count ->
    [one] 1 warning. Open the item to see it.
   *[other] { $count } warnings. Open the item to see them.
}
# A presentation naming fonts this computer doesn't have: the mark after
# its title in the library and the service. Fonts is the item's menu line.
library-panel-problem-fonts = { $count ->
    [one] Missing font: { $fonts }. Locate or replace it in Fonts.
   *[other] Missing fonts: { $fonts }. Locate or replace them in Fonts.
}
library-panel-problem-fonts-more = Missing fonts: { $fonts } and { $more } more. Locate or replace them in Fonts.

## No library open

library-panel-no-library = No library open
library-panel-open = Open library…
library-panel-create = New library…
library-panel-open-other = Open another library…
# Titles of the folder pickers.
library-panel-choose-open = Open library
library-panel-choose-new = New library
# $name is the library’s name.
library-panel-library = { $name }

## Problems with the library

library-panel-conflicts = { $count ->
    [one] 1 item has duplicate files
   *[other] { $count } items have duplicate files
}
library-panel-review-conflicts = Review
# Presentation files being added: a card over the Presentations tab.
library-panel-imports = { $count ->
    [0] Importing presentations
    [one] Importing presentation
   *[other] Importing { $count } presentations
}
library-panel-import-queued = Waiting
library-panel-import-downloading = Downloading…
library-panel-import-downloading-percent = Downloading { $percent }%
library-panel-import-converting = Preparing slides…
library-panel-import-slide = Slide { $slide } of { $slides }
library-panel-import-added = Imported
library-panel-import-failed = Not imported
library-panel-import-cancel = Stop importing
library-panel-import-cancel-all = Stop all
library-panel-import-dismiss = Dismiss
# Songs and more being imported (File › Import): a card over the Songs panel.
library-panel-library-imports = Importing
library-panel-import-starting = Starting…
library-panel-import-reading = Reading…
# $done and $total are counts of songs or files read.
library-panel-import-reading-count = Reading { $done } of { $total }…
# $done and $total are counts of songs and other items, under the
# heading “Importing”.
library-panel-import-adding = { $done } of { $total }…
library-panel-unreadable = { $count ->
    [one] 1 file can’t be read
   *[other] { $count } files can’t be read
}
library-panel-show-unreadable = Review
library-panel-placeholders = { $count ->
    [one] 1 file not downloaded
   *[other] { $count } files not downloaded
}

## Actions

# Opens a menu of new items.
library-panel-new = New
library-panel-new-song = New song
library-panel-new-songselect = From SongSelect…
songselect-window-title = SongSelect
# { $lyrics } and { $button } are where the icons of the Lyrics tab and the
# button are drawn, in that order. SongSelect shows an Export menu in a narrow
# window and a Download button in a wide one.
songselect-export-hint = To import this song, choose { $lyrics } Lyrics › Export { $button } › Download
songselect-download-hint = To import this song, choose { $lyrics } Lyrics › Download { $button }
songselect-unavailable = Can’t open SongSelect. Download songs in a browser, then import them.
songselect-imported = “{ $title }” imported
songselect-imported-several = { $count } songs imported
songselect-nothing-imported = No songs found. In SongSelect, download lyrics, ChordPro or OpenLyrics.
library-panel-new-slides = New slides
library-panel-new-countdown = New countdown
library-panel-new-loop = New loop
# Add to loop › New loop…: a loop of the items chosen, opened in the editor.
library-panel-new-loop-dots = New loop…
library-panel-new-theme = New theme
library-panel-new-from-starter = New theme from
library-panel-new-theme-file = Import theme files…
library-panel-new-style = New text style
library-panel-new-media = Add media…
library-panel-new-feed = Add live feed…
library-panel-new-presentation = Add presentations…
library-panel-new-web = Add web page…
library-panel-add-presentation-title = Add presentations
library-panel-presentation-files = PDFs, PowerPoint, Keynote and Impress files
# The file picker’s title and its list of file kinds.
library-panel-add-media-title = Add media
library-panel-media-files = Images, videos and audio
library-panel-edit = Edit
library-panel-favourite = Favourite
library-panel-favourites = Favourites
library-panel-duplicate = Duplicate
library-panel-history = History…
library-panel-copy-to = Copy to library
# The title of a duplicated item.
library-panel-copy-title = { $title } copy
library-panel-delete = Delete
library-panel-go-live = Go live
library-panel-add-to-service = Add to service
library-panel-import-pack = Import Opal file…
library-panel-export-pack = Opal file…
library-panel-export-title = Save as an Opal file
# Asked before saving items whose added fonts say they may not be embedded.
library-panel-export-fonts-heading = { $count ->
    [one] This font doesn’t allow embedding
   *[other] These fonts don’t allow embedding
}
library-panel-export-fonts-body = { $count ->
    [one] { $fonts } goes in the Opal file with its item. Check its licence before sharing.
   *[other] { $fonts } go in the Opal file with their items. Check their licences before sharing.
}
library-panel-export-fonts-confirm = Save
library-panel-pack-files = Opal files
library-panel-exported = { $file } saved
library-panel-export-openlyrics = OpenLyrics…
library-panel-export-slides = Presentation…
library-panel-export-openlyrics-title = Save as OpenLyrics
library-panel-openlyrics-files = OpenLyrics songs
library-panel-actions = Item actions
# The item menu: what it says beyond the toolbar’s words. “Show in” names
# the file manager of the computer it runs on.
library-panel-preview = Preview
library-panel-delete-menu = Delete…
library-panel-export = Export
library-panel-export-one = Export…
library-panel-show-in-folder = { $system ->
    [macos] Show in Finder
    [windows] Show in File Explorer
   *[other] Show in folder
}
library-panel-convert-pdf = Convert to PDF
library-panel-set-up-show = Set up slide show…
library-panel-edit-in-powerpoint = Edit in PowerPoint
library-panel-edit-file = Open to edit
# In an item's menu: opens the details of an item with no editor (a
# presentation, picture, video, countdown and so on), where a song has Edit.
library-panel-details = Properties…
# In a presentation's menu: opens what only a presentation has.
library-panel-presentation = Presentation
library-panel-fonts = Fonts…
# Shown while an app makes the PDF, and once it is in the library.
library-panel-converting-pdf = Converting “{ $title }” to PDF…
library-panel-converted-pdf = “{ $title }” PDF added

# Asked before an item is deleted.
library-panel-delete-heading = Delete “{ $title }”?
library-panel-delete-body = It stays in the library’s trash for 30 days.
# Deleting several items chosen together.
library-panel-delete-several-heading = Delete { $count } items?
library-panel-delete-several-body = They stay in the library’s trash for 30 days.
# Added to either question when what is deleted is on the screens or in the
# service. $count is how many of the items are in the service.
library-panel-delete-live = It’s live, and stays live until something else is.
library-panel-delete-in-service = It’s in the service, which will show it as missing.
library-panel-delete-several-live = One is live, and stays live until something else is.
library-panel-delete-several-in-service = { $count ->
    [one] One is in the service, which will show it as missing.
   *[other] { $count } are in the service, which will show them as missing.
}
library-panel-cancel = Cancel
# A theme's delete question says where it is used.
library-panel-delete-theme-body = It stays in the library’s trash for 30 days.
library-panel-theme-default = It’s the default theme.
library-panel-theme-bible = It’s the theme for Bible passages.
library-panel-theme-default-both = It’s the default theme and the theme for Bible passages.
# $names are the first few, in quotes; $more how many others.
library-panel-theme-users = { $more ->
    [0] { $count ->
        [one] { $names } uses it.
       *[other] { $names } use it.
    }
    [one] { $names } and one more use it.
   *[other] { $names } and { $more } more use it.
}
library-panel-theme-in-use = They’ll switch to another theme. You can undo this.

# Titles of new items until they are renamed.
library-panel-untitled-song = New song
library-panel-untitled-slides = New slides
library-panel-untitled-style = New style
library-panel-untitled-theme = New theme
# A new theme made from a starter theme.
library-panel-starter-copy = { $title } copy
library-panel-untitled-countdown = Countdown
library-panel-untitled-loop = Loop

# Shown after deleting, with an Undo button.
library-panel-deleted = “{ $title }” deleted
library-panel-deleted-several = { $count } items deleted
# Several items chosen together, while they are dragged.
library-panel-items-dragged = { $count } items
library-panel-undo = Undo

# Themes in the Themes tab.
library-panel-rename-item = Rename
library-panel-rename-label = Title
library-panel-loop-items = Show items
library-panel-use-for = Use for
library-panel-use-songs = Songs/presentations
library-panel-use-bibles = Bible
library-panel-use-everything = All
library-panel-theme-wrong-use = This theme isn’t for these items. Change its Use for setting.
library-panel-import-theme-title = Import theme files
library-panel-theme-files = Theme files
library-panel-themes-imported = { $count ->
    [one] 1 theme imported
   *[other] { $count } themes imported
}

tidy-dialog = Clean up library
tidy-heading = Clean up library
tidy-view-duplicates = Duplicate songs
tidy-view-authors = Authors
tidy-view-topics = Topics
tidy-view-songbooks = Songbooks
tidy-column-song = Song
tidy-column-name = Name
tidy-column-similar = Similar names
tidy-column-songs = Songs
tidy-no-duplicates = No duplicate songs
tidy-no-values = None yet
tidy-open = Open
tidy-delete = Delete
tidy-rename = Rename
tidy-merge = Merge
tidy-undo = Undo
tidy-songs = { $count ->
    [one] 1 song
   *[other] { $count } songs
}
# $value is the name being renamed.
tidy-rename-label = New name for “{ $value }”
tidy-renamed = “{ $from }” renamed to “{ $to }”
tidy-deleted = “{ $title }” deleted
tidy-reason-ccli = Same CCLI number
tidy-reason-title = Same title, words { $percent }% alike
tidy-reason-words = Words { $percent }% alike

ccli-dialog = Song usage report
ccli-heading = Song usage report
ccli-first-day = From
ccli-last-day = To
ccli-first-placeholder = YYYY-MM-DD
ccli-last-placeholder = YYYY-MM-DD
ccli-column-song = Song
ccli-column-number = CCLI number
ccli-column-authors = Authors
ccli-column-uses = Uses
ccli-empty = No CCLI songs shown in this period
ccli-export = Save as CSV…
ccli-tracking = Record song usage
ccli-delete-label = Delete entries before
ccli-delete = Delete
ccli-delete-older = Delete older entries…
ccli-export-title = Save song usage report
ccli-export-kind = CSV spreadsheet
ccli-exported = { $file } saved
ccli-licence = Licence { $licence }
ccli-no-licence = No licence number. Add it in Settings › General.
ccli-summary = { $songs ->
    [one] 1 song
   *[other] { $songs } songs
}, { $uses ->
    [one] 1 use
   *[other] { $uses } uses
}

## Folders, tags and saved filters (Media and Presentations)

library-panel-folders = Folders
# The heading over Media's and Presentations' types of item, each shown or
# hidden.
library-panel-types = Types
# The divider beside the folders column, for screen readers.
library-panel-folders-width = Folders width
library-panel-tags-heading = Tags
# The sidebar's folder tree: a folder holding others opens and closes.
library-panel-open-folder = Expand
library-panel-close-folder = Collapse
# With many tags, the sidebar shows the most used until asked for all.
library-panel-more-tags = Show all { $count } tags
library-panel-fewer-tags = Show fewer tags
library-panel-tag-filter = Search tags
library-panel-saved = Saved filters
library-panel-all-media = All media
library-panel-all-presentations = All presentations
library-panel-new-folder = New folder…
library-panel-rename-folder = Rename…
library-panel-delete-folder = Delete folder
library-panel-move-to-folder = Move to folder
# The first choice under Move to folder.
library-panel-no-folder = No folder
library-panel-tags = Tags…
library-panel-save-filter = Save filter…
library-panel-delete-saved = Delete saved filter
# Read out before a filter chip’s name, on its × button.
library-panel-remove-chip = Remove
library-panel-new-folder-heading = New folder
library-panel-new-folder-in-heading = New folder in “{ $folder }”
library-panel-rename-folder-heading = Rename “{ $folder }”
library-panel-folder-name = Name
library-panel-folder-name-problem = Names can’t use / \ : * ? < > | or quotation marks, or start or end with a full stop.
library-panel-folder-exists = “{ $name }” already exists. Choose another name.
library-panel-create-folder = Create
library-panel-rename = Rename
library-panel-save-filter-heading = Save filter
library-panel-filter-name = Name
library-panel-filter-saved-hint = Everyone using this library can see it.
library-panel-save = Save
library-panel-tags-for = Tags for “{ $title }”
library-panel-tags-for-several = Tags for { $count } items
library-panel-tags-label = Tags
library-panel-tags-in-use = Tags in use
library-panel-moved = “{ $title }” moved to { $folder }
library-panel-moved-out = “{ $title }” moved out of folder
library-panel-moved-several = { $count } items moved to { $folder }
library-panel-moved-out-several = { $count } items moved out of folders
library-panel-folder-deleted = Folder “{ $folder }” deleted. Its items moved up a level.

## New › Add a live feed… and Add a web page…

source-from = From
source-camera = Camera
source-stream = Network stream
source-no-cameras = No cameras found
source-ndi = NDI source
source-ndi-placeholder = Source name
source-no-ndi = No NDI sources found
# The image of the chosen camera or stream in Add a live feed…
source-preview = Live feed preview
source-preview-opening = Opening…
source-preview-failed-camera = Can’t show this camera. Check it’s connected and not in use.
source-preview-failed-stream = Can’t show this stream. Check the address and network.
source-preview-failed-ndi = Can’t find this NDI source. Check that it’s on.
source-add = Add
source-feed-title = Live feed
source-page-title = Web page
source-stream-address = Address
source-page-address = Address

## Files that can’t be read: the dialog the Library panel’s notice and the
## status bar open.

unreadable-heading = { $count ->
    [one] 1 file can’t be read
   *[other] { $count } files can’t be read
}
unreadable-file = File
unreadable-problem = Problem
unreadable-table = Files that can’t be read
unreadable-none = No unreadable files
unreadable-trash = Move to trash…
unreadable-copy = Copy list
unreadable-copied = List copied
unreadable-check = Check again
unreadable-close = Close
unreadable-trash-heading = Move to trash?
# $file is the file’s place in the library, such as “songs/holy.opal”.
unreadable-trash-body = { $file } stays in the library’s trash for 30 days.
unreadable-trash-confirm = Move to trash
