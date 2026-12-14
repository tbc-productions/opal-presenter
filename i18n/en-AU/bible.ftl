# The Bible panel, Australian English.

bible-panel-bible = Bible
bible-panel-reference = Reference
bible-panel-reference-hint = Reference or keyword
bible-panel-second = Second Bible
bible-panel-second-none = –
bible-panel-show = Go live
bible-panel-add = Add to service
bible-panel-verses = Verses
# The verse table’s headings, and what it says before a passage is found.
bible-panel-verse-column = Verse
bible-panel-text-column = Text
# In the table when a reference or a search finds nothing.
bible-panel-none = No results
bible-panel-count = { $count ->
        [one] 1 verse
       *[other] { $count } verses
    }
# How many verses are chosen in the table, of how many it shows.
bible-panel-chosen-count = { $chosen } of { $count ->
        [one] 1 verse
       *[other] { $count } verses
    }
bible-panel-not-found = Passage not found. Check the reference, or choose another Bible.
bible-panel-unreadable = Type a reference, such as Romans 8:28.
bible-panel-empty = No Bibles yet
bible-panel-bundled-heading = Public domain
bible-panel-bundled-done = installed
bible-panel-bundled-installing = installing
bible-panel-bundled-waiting = waiting
bible-panel-installing = Installing { $number } of { $total }…
bible-panel-import = Import Bible…
bible-panel-get = Download a Bible…
bible-panel-add-bundled = Install Bibles
bible-panel-import-title = Choose a Bible file
bible-panel-files = Bible files

## Download a Bible: translations from fetch.bible.

get-bible-heading = Download a Bible
get-bible-close = Close
get-bible-intro = Translations from fetch.bible.
get-bible-search = Name or language
get-bible-download = Download
get-bible-installed = In your library
get-bible-empty = No matches
get-bible-loading = Loading…
get-bible-whole = All 66 books
# $count is how many books the translation has (fewer than 66).
get-bible-some = { $count } books
# $name is the translation's name.
get-bible-downloading = Downloading { $name }…
get-bible-added = { $name } added

# Naming a Bible before it is imported.
bible-name-heading = Add a Bible
# $books is a number; $file is the chosen file's name.
bible-name-summary = { $books ->
    [one] 1 book
   *[other] { $books } books
}, from { $file }
bible-name-summary-files = { $books ->
    [one] 1 book
   *[other] { $books } books
}, from { $count } files
# $names lists books the file has that Opal can't place among the 66.
bible-name-unplaced = Unrecognised books keep the file’s names: { $names }.
bible-name-name = Name
bible-name-abbreviation = Abbreviation
bible-name-abbreviation-hint = Shown with each reference.
bible-name-language = Language
bible-name-licence = Only add Bibles your church is licensed to use.
bible-name-add = Add
bible-name-cancel = Cancel

# A Bible's details, from the button beside the chosen Bible.
bible-panel-details = Edit Bible details
bible-panel-select-all = Select all verses
bible-details-heading = Bible details
bible-details-name = Name
bible-details-abbreviation = Abbreviation
bible-details-attribution = Attribution
bible-details-attribution-hint = Shown on each passage’s slides.
bible-details-copyright = Copyright
bible-details-copyright-hint = For your records. Not shown on slides.
bible-details-save = OK
bible-details-cancel = Cancel

# Searching a Bible by its words. $words is what was typed.
bible-panel-found = { $total ->
    [one] 1 verse with “{ $words }”
   *[other] { $total } verses with “{ $words }”
}
bible-panel-found-some = First { $shown } of { $total } verses with “{ $words }”
bible-panel-found-none = No verses with “{ $words }”

## How a passage's verses go on its slides: the Bible panel, Settings ›
## Bibles and Service item properties.

bible-layout = Layout style
bible-layout-verse-per-slide = Verse per slide
bible-layout-verse-per-line = Verse per line
bible-layout-continuous = Continuous
bible-layout-continuous-whole-verses = Continuous (whole verses)

## Manage Bibles.
bibles-manage = Manage Bibles…
bibles-heading = Manage Bibles
bibles-empty = No Bibles yet
bibles-add = Add
bibles-add-download = Download…
bibles-add-import = Import file…
bibles-add-free = Install Bibles
bibles-set-default = Set as default
bibles-details = Details…
bibles-remove = Delete…
bibles-more = More options
bibles-column-name = Name
bibles-column-short = Abbreviation
bibles-column-language = Language
bibles-column-paragraphs = Paragraphs
bibles-column-words-of-jesus = Jesus’ words
bibles-column-headings = Headings
bibles-column-notes = Footnotes
bibles-column-default = Default
bibles-default = Default
bibles-yes = Yes
bibles-no = No
bibles-cancel = Cancel
bibles-ok = OK
bibles-remove-heading = Delete “{ $name }”?
bibles-remove-body = Its file goes to the library’s trash for 30 days.
bibles-remove-used = { $count ->
    [one] Passages from it in this service keep their text but can’t change verses:
   *[other] Passages from it in these services keep their text but can’t change verses:
}
bibles-remove-confirm = Delete
