## The Service panel: the running order for this service.

service-panel-new = New service
service-new-heading = Start a new service?
service-new-body = “{ $title }” has changes that haven’t been saved.
service-new-confirm = Start new service
# Opens a menu of saved services, most recently changed first.
service-panel-open = Open
service-panel-empty = No items yet
service-panel-save = Save
# The name of a service that has never been saved.
service-panel-unsaved = Unsaved service
# The tooltip of the mark after a saved service’s name.
service-panel-unsaved-changes = Unsaved changes
service-panel-actions = Item actions
service-panel-show = Show live
service-panel-move-up = Move up
service-panel-move-down = Move down
service-panel-to-top = Move to start
service-panel-to-bottom = Move to end
service-panel-remove = Remove from service
# Several entries chosen with Shift or Command/Ctrl.
service-panel-remove-chosen = Remove { $count } items
# Dragging several chosen entries.
service-panel-entries-dragged = { $count } items
service-panel-preview = Preview
service-panel-rename = Rename
service-panel-rename-label = Item title
service-panel-edit = Edit in library…
service-panel-edit-here = Edit for this service only…
service-panel-library-words = Revert to library version
# On an entry whose words were changed for this service only.
service-panel-own-words = Own words
# On a library loop, in the Service panel's right-click menu.
service-panel-library-loop = Revert to library version
# On a library loop changed for this service only.
service-panel-own-changes = Own changes
service-panel-expand-all = Expand all
service-panel-collapse-all = Collapse all
service-panel-notes = Notes
service-panel-length = Duration
service-panel-length-hint = m:ss
service-panel-length-problem = Type a duration, such as 4:30.
service-panel-list = Running order
service-panel-recovered = Recovered

# The selected entry's setting for moving on by itself, such as
# "Next slide every [8] seconds  [x] Loop".
service-panel-advance = Next slide every
service-panel-seconds = seconds
service-panel-loop = Loop
service-panel-advance-problem = Type 0.5 to 3600 seconds, or leave it empty.

# What is wrong with a service entry, in the tooltip of the mark after its
# title. $bible is the missing Bible's short name.
service-entry-item-missing = Item not in library. Remove it, or add it again.
service-entry-item-unreadable = Can’t read the item’s file. Restore it from a backup.
service-entry-file-missing = File missing. Add it to the library again, then replace this item.
service-entry-bible-missing = Bible “{ $bible }” not in library. Import it, or choose another.
service-entry-theme-missing = Theme not in library. Choose another in Properties.
service-entry-variation-missing = Arrangement not found. Remove the item and add it again.

# In the details of a Bible passage whose Bible now has other words for its
# verses than the passage keeps (it keeps showing its own).
service-panel-passage-changed = The Bible’s text for these verses has changed.
service-panel-passage-refresh = Refresh text
# A Bible passage's reference, typed, and its Bibles.
service-panel-passage-reference = Reference
service-panel-passage-bible = Bible
service-panel-passage-second-bible = Second Bible
# The first choice of Second Bible.
service-panel-passage-no-second = –

# The window's title while a service is open.
window-title-service = { $service } – Opal Presenter
window-title-unsaved = { $service }* – Opal Presenter

# The toggle that shows an entry's slides under it.
service-panel-expand = Show slides
# Said by screen readers about the entry that is live.
service-panel-live = Live

## Loops: images, videos, presentations and slides shown one
## after another and round again, as one entry.

# The + menu at the top of the Service panel: each kind opens the search
# limited to it.
service-panel-add = Add
service-panel-undo = Undo
service-panel-redo = Redo
service-panel-times = Show times
service-add-song = Song…
service-add-bible = Bible passage…
service-add-slides = Slides…
service-add-media = Media…
service-add-presentation = Presentation…
service-add-countdown = Countdown…
service-add-web = Web page…
service-add-heading = Heading
service-add-loop = New loop…
# The words a heading starts with, chosen to type over.
service-add-heading-title = Heading
# The bottom toolbar's main action.
service-panel-go-live = Go live
# The entry menu, with several entries chosen that can all be in a loop.
service-panel-new-loop-from = New loop from { $count } items
service-panel-add-to-loop = Add to loop
# On a loop only in this service.
service-panel-save-loop = Save to library
service-panel-edit-loop = Edit…
# A loop's line in the running order, such as “6 items · 2 min 34 sec”.
service-loop-items = { $count ->
    [one] 1 item
   *[other] { $count } items
}
service-loop-summary = { $items } · { $length }
service-loop-seconds = { $seconds } sec
service-loop-minutes = { $minutes } min
service-loop-minutes-seconds = { $minutes } min { $seconds } sec
# A video or countdown that shows to its end.
service-loop-until-end = Until it ends
service-loop-item-missing = Item not in library. The loop skips it.
# Removing a loop always asks first.
service-remove-loop-heading = Remove “{ $title }”?
service-remove-loop-body = { $count ->
    [one] Its item and timing will be lost.
   *[other] Its { $count } items and timings will be lost.
}
service-remove-loop-library = The library’s copy isn’t affected.
service-remove-entries-heading = Remove { $count } items?
service-remove-loops-body = { $count ->
    [one] 1 loop isn’t in the library. Its items and timings will be lost.
   *[other] { $count } loops aren’t in the library. Their items and timings will be lost.
}
service-remove-loops-library = Library copies of loops aren’t affected.
service-remove-confirm = Remove

## Service properties: the service's own title, date and start time.

service-details-heading = Service properties
service-details-date = Date
service-details-date-hint = YYYY-MM-DD
service-details-time = Start time
service-details-time-hint = hh:mm
service-details-date-problem = Type the date as YYYY-MM-DD, such as 2026-12-07.
service-details-time-problem = Type a time, such as 10:30 am.


## The selected entry's theme, transition and the part of a video to play.

service-panel-themes = Service themes
service-panel-theme = Theme
# In the Service themes dialog: the theme for songs and presentations.
service-panel-songs-theme = Songs/presentations
service-panel-bible-theme = Bible
# Under an entry’s theme: the theme it actually shows with, and why
# ($source is a phrase such as “this item”, “default” or “global level”).
service-panel-shows-with = Shows with { $title } ({ $source })
service-panel-themes-unused = Not used while the theme level is Global.
# The first choice: the theme the entry would have anyway.
service-panel-usual-theme = Default
service-panel-transition = Slide transition
service-panel-transition-own = Use theme
# How the entry comes in when it replaces the item before it live.
service-panel-item-transition = Item transition
# The first choice: the transition set in Settings › Service.
service-panel-item-transition-default = Default
service-panel-transition-problem = Type 0 to 10 seconds.
# A Bible passage's layout style: the first choice is what Settings ›
# Bibles chooses.
service-panel-passage-default = Default
# "Plays from [0:10] to [2:30]".
service-panel-plays = Plays from
service-panel-plays-to = to
service-panel-time-hint = m:ss
service-panel-time-problem = Type a time, such as 1:30.

## Service item properties: one entry's title, length, notes and how it
## shows, in a dialog (from the entry's menu, the toolbar or Alt+Return).

# The entry menu's item, and the toolbar button's tooltip.
service-panel-properties = Properties…
service-panel-properties-tooltip = Item properties
service-properties-heading = Item properties
# The dialog's sections.
service-properties-general = General
service-properties-showing = Appearance
service-properties-playing = Playing
service-properties-bible = Bible passage
# The entry's title in this service; empty goes back to its item's.
service-properties-title = Title
service-properties-arrangement = Arrangement
# An arrangement in the list: its name, then its order, such as “Short · V1 C B C”.
service-properties-arrangement-choice = { $name } · { $order }
service-properties-ok = OK

## Printing the service.

print-dialog-heading = Print service
print-dialog-page = Page { $page } of { $count }
# The page box under the preview, “[1] of 9”: the box is named Page.
print-dialog-page-field = Page
print-dialog-page-of = of { $count }
print-dialog-previous = Previous page
print-dialog-next = Next page
print-dialog-zoom-in = Zoom in
print-dialog-zoom-out = Zoom out
# Shows the whole page in the preview again.
print-dialog-fit = Fit page
print-dialog-print = Print…
print-dialog-save = Save PDF…
print-dialog-cancel = Cancel
# The card of choices for what each item shows.
print-dialog-items = Items
print-dialog-start-times = Start times
print-dialog-lengths = Lengths
print-dialog-notes = Notes
print-dialog-words = Words
# Under Words: “Verse 1”, “Chorus” and so on above their words.
print-dialog-sections = Section names
print-dialog-icons = Icons
print-dialog-thumbnails = Thumbnails
# The card of choices for each page.
print-dialog-on-page = Page
print-dialog-header = Header
print-dialog-page-numbers = Page numbers
# Lines between the entries.
print-dialog-dividers = Dividers
print-dialog-colour = Colour
print-dialog-full-colour = Full colour
print-dialog-black-and-white = Black and white
print-dialog-paper = Paper
print-dialog-a4 = A4
print-dialog-letter = US Letter
# The saved PDF’s name before the service’s title: “Running order – Sunday”.
print-dialog-file = Running order
print-save-title = Save as PDF
print-save-kind = PDF document

# Shown over Preview and Live while something is dragged onto them.
drag-preview-hint = Drop to preview
drag-live-hint = Drop to go live
drag-theme-preview-hint = Drop to apply theme
drag-theme-live-hint = Drop to apply theme
# Shown over a service entry, or the bottom half of Preview or Live, while a
# picture, video or live feed dragged there would become the entry's
# background.
drag-background-hint = Drop to use as background
# Shown on a service entry or library item while something a loop can show
# is dragged over its middle. $title is the entry's or item's title.
drag-loop-make = Drop to make a loop with “{ $title }”
drag-loop-add = Drop to add to “{ $title }”

## What new services are called: the words for the placeholders in
## Settings › Service › Name new services. The placeholders themselves,
## such as {date}, are written in English in every language.

# $weekday is mon to sun.
service-name-weekday = { $weekday ->
        [mon] Monday
        [tue] Tuesday
        [wed] Wednesday
        [thu] Thursday
        [fri] Friday
        [sat] Saturday
       *[sun] Sunday
    }
# $month is jan to dec.
service-name-month = { $month ->
        [jan] January
        [feb] February
        [mar] March
        [apr] April
        [may] May
        [jun] June
        [jul] July
        [aug] August
        [sep] September
        [oct] October
        [nov] November
       *[dec] December
    }
# {date}: $day is the day of the month and $month its name, such as
# “6 December”.
service-name-date = { $day } { $month }
# {time}: such as “10:00 am”. $period is am or pm.
service-name-time = { $hour }:{ $minute } { $period ->
        [am] am
       *[pm] pm
    }
# {time of day}: $part is morning (before noon), afternoon (before 5 pm)
# or evening.
service-name-time-of-day = { $part ->
        [morning] morning
        [afternoon] afternoon
       *[evening] evening
    }

## The service's date on slides (Insert › Date). $weekday and $month are
## the names above, $day the day of the month, $year the year and $number
## the month's number.

# Such as “Sunday 7 December”.
field-date-weekday-day-month = { $weekday } { $day } { $month }
# Such as “7 December 2026”.
field-date-day-month-year = { $day } { $month } { $year }
# Such as “Sunday 7 December 2026”.
field-date-weekday-day-month-year = { $weekday } { $day } { $month } { $year }
# Such as “7/12/2026”.
field-date-short = { $day }/{ $number }/{ $year }

## The service as a file (Opal Presenter › Open Service…, Save Service
## As…).

open-service-title = Open service
save-service-as-title = Save service as
# A checkbox in the Save service as dialog: whether the file carries the
# service's pictures, videos and presentation files.
save-include-media = Include media
# The kind of file, in the open and save dialogs.
service-file-kind = Opal services
# $file is the service file's name.
save-without-media-done = Saved { $file } without media

## Loops in the service.

# The title of a new loop, until it is given one.
service-loop-title = Loop
