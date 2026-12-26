# Dialogs over the operator window: items with more than one file, and
# importing a pack. Australian English.

## Items with more than one file

conflicts-dialog = File conflicts
# $title is the item's title; $count how many files have it.
conflicts-heading = “{ $title }” has { $count } files
conflicts-none-heading = No conflicts
conflicts-position = { $number } of { $count }
conflicts-previous = Previous item
conflicts-next = Next item
conflicts-close = Close
conflicts-more = More options
# $client is a sync service, such as Dropbox.
conflicts-kind-sync = { $client } kept both versions after edits on two computers.
conflicts-kind-sync-unknown = A sync service kept both versions after edits on two computers.
conflicts-kind-copy = This file looks like a copy of another item.
conflicts-kind-duplicate = Two files hold the same item.
conflicts-role-primary = Main file
conflicts-role-sync = { $client }’s copy
conflicts-role-copy = Copy
conflicts-role-other = Other file
conflicts-changed = Changed { $when }
conflicts-identical = Same as main file
conflicts-read-only = Needs a newer version of Opal
conflicts-keep = Keep this one
conflicts-keep-separate = Keep as a separate item
conflicts-add-as-variation = Add as arrangement
conflicts-suggest-keep = Suggested: keep { $file } and move the others to the trash.
conflicts-suggest-separate = Suggested: keep { $file } as a separate item.
conflicts-suggest-variation = Suggested: add { $file } to the main file as an arrangement.
conflicts-resolve = Apply
conflicts-resolved = Resolved
conflicts-client-dropbox = Dropbox
conflicts-client-one-drive = OneDrive
conflicts-client-i-cloud = iCloud
conflicts-client-syncthing = Syncthing
conflicts-client-nextcloud = Nextcloud
# A file's time, such as "28 Nov 2026, 15:10 UTC".
conflicts-when = { $day } { $month } { $year }, { $time } UTC
conflicts-month-1 = Jan
conflicts-month-2 = Feb
conflicts-month-3 = Mar
conflicts-month-4 = Apr
conflicts-month-5 = May
conflicts-month-6 = Jun
conflicts-month-7 = Jul
conflicts-month-8 = Aug
conflicts-month-9 = Sep
conflicts-month-10 = Oct
conflicts-month-11 = Nov
conflicts-month-12 = Dec

## Importing a pack

pack-dialog = Import Opal file
pack-heading = Import Opal file
pack-choose = Choose another file…
pack-choose-title = Import Opal file
pack-summary = { $items ->
    [one] 1 item
   *[other] { $items } items
}
pack-summary-clashes = { $items ->
    [one] 1 item
   *[other] { $items } items
} · { $clashes ->
    [one] 1 is already in your library
   *[other] { $clashes } are already in your library
}
pack-row = { $kind } · { $status }
pack-new = New
pack-same = Already in your library
pack-same-id = your library has “{ $title }”
pack-style-name = another style has this name
pack-choice-copy = Import as a copy
pack-choice-update = Replace mine
pack-choice-skip = Skip
pack-choice-keep-both = Keep both
pack-choice-map-to-mine = Use my style
pack-choice-use-theirs = Use theirs
pack-import = Import
pack-cancel = Cancel
pack-imported = { $added } added, { $updated } replaced
# Before the pack’s summary when it holds a service sent as one file.
pack-holds-service = Service “{ $title }” and everything it uses

## History: the earlier versions a library keeps of an item.

history-label = History
history-heading = History of { $title }
history-keeps = { $count ->
    [0] No versions kept. Turn on in Settings › Libraries.
    [one] This library keeps 1 version of each item.
   *[other] This library keeps { $count } versions of each item.
}
history-empty = No versions kept yet
history-current = Current
history-current-version = Current version
history-unknown = Unknown
history-added-by = Added by { $who }
history-copied-from = Copied from { $library }
history-version-label = { $who }, { $when }
history-version-current-label = { $who }, { $when }, current
history-today = Today { $time }
history-yesterday = Yesterday { $time }
history-compare = Compare with current
history-make-current = Make current
history-copy-to = Copy to library
history-save-copy = Save as a copy
history-more = More
history-close = Close
history-made-current = { $who }’s version made current
history-made-current-unnamed = Version made current
history-copy-title = { $title } (earlier version)
history-saved-copy = Saved as “{ $title }”
history-detail-title = Title
history-detail-authors = Authors
history-detail-copyright = Copyright
history-detail-ccli = CCLI number
history-detail-songbooks = Songbooks
history-detail-order = Order: { $name }
history-same = No differences to show
history-missing = Not in this version
history-different = different text

## Copy to library

copy-lookalike-heading = Add anyway?
arrangement-differs-heading = { $name } is different in { $library }
arrangement-differs-body = { $title } in { $library } has its own { $name } arrangement.
arrangement-differs-key = Key { $key }
arrangement-differs-keep-both = Keep both
arrangement-differs-keep-both-note = Adds “{ $name } (from { $library })”
arrangement-differs-use-copied = Use the copied one
arrangement-differs-use-copied-note = Mine stays in History
arrangement-differs-keep-mine = Keep mine
arrangement-differs-same = { $count ->
    [one] Do the same for the other arrangement that differs
   *[other] Do the same for the other { $count } arrangements that differ
}
arrangement-differs-ok = OK
copy-add-anyway = Add anyway
copy-done = Copied to { $library }.
copy-added = { $count ->
    [one] 1 added.
   *[other] { $count } added.
}
copy-updated = { $count ->
    [one] 1 updated.
   *[other] { $count } updated.
}
copy-unchanged = { $count ->
    [one] 1 was already there.
   *[other] { $count } were already there.
}
copy-kept-both = { $count ->
    [one] 1 differing arrangement kept as a copy.
   *[other] { $count } differing arrangements kept as copies.
}

## Compare libraries

compare-heading = Compare libraries
compare-with = Compare { $library } with
compare-only-theirs = In { $library }, not here
compare-only-mine = In { $library }, not there
compare-all-kinds = All types
compare-search = Search
compare-added-by = Added by
compare-changed = Changed
compare-arrangement = Arrangement
compare-nothing = Nothing to copy
compare-no-match = Nothing matches
compare-no-other = No other library. Add one in Settings › Libraries.
compare-count = { $count ->
    [one] 1 item chosen · { $size } to copy
   *[other] { $count } items chosen · { $size } to copy
}
compare-copy = { $count ->
    [one] Copy 1 item to { $library }
   *[other] Copy { $count } items to { $library }
}

## What’s new

whats-new-heading = What’s new in { $library }
whats-new-library = Shared library
whats-new-library-count = { $library } ({ $count })
whats-new-kind = Type
whats-new-change = Change
whats-new-by = By
whats-new-when = When
whats-new-new = New
whats-new-updated = Updated
whats-new-nothing = Nothing new
whats-new-no-shared = No shared libraries
whats-new-count = { $count ->
    [one] 1 item
   *[other] { $count } items
}
whats-new-copy = Copy to library
whats-new-copy-to = Copy to { $library }
whats-new-copy-arrangement = Copy arrangement to { $library }
whats-new-copied = Copied to { $library }
whats-new-history = History…
whats-new-back = Previous slide
whats-new-forward = Next slide
whats-new-position = { $at } of { $count }
whats-new-no-picture = No picture
whats-new-open = Open { $library }

## A presentation's fonts

presentation-fonts-heading = Fonts
presentation-fonts-missing-heading = Missing fonts
presentation-fonts-body = Fonts used by “{ $title }”.
presentation-fonts-missing-body = “{ $title }” uses fonts this computer doesn’t have. Locate each font’s file or choose a font to use instead.
presentation-fonts-slides = { $count ->
    [one] 1 slide
   *[other] { $count } slides
}
presentation-fonts-installed = Installed
presentation-fonts-stand-in = Shown in { $font }
presentation-fonts-in-file = In the file
presentation-fonts-added = Font file added
presentation-fonts-replaced = Replaced with { $font }
presentation-fonts-missing = Missing
presentation-fonts-replace = Replace with
presentation-fonts-locate = Locate…
presentation-fonts-reset = Reset
presentation-fonts-close = Close
presentation-fonts-locate-title = Locate { $font }
presentation-fonts-files = Font files
