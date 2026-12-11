# Library items: problems reading files, problems validation finds, and
# arranging slides. Australian English.
#
# Variables are named after the fields of the Rust error types in
# crates/opal-model. Ids, keys and section names are shown as written.

library-severity-error = Error
library-severity-warning = Warning

## Reading files

# $line and $column count from 1.
library-load-not-json = Syntax error at line { $line }, column { $column }.
# $expected is a format name such as opal-item.
library-load-wrong-format = This isn’t an Opal file ({ $expected }).
library-load-missing-version = File has no format version.
library-load-invalid-version = Invalid format version: { $version }.
library-load-migration = Couldn’t update file from format version { $from }: { $problem }
# $path points to the value, such as /content/sections/0/slides.
library-load-invalid = Invalid value at { $path }: { $problem }
library-load-too-new = This file needs a newer version of Opal. Update Opal to open it.

## Arranging slides

library-resolve-unknown-variation = There’s no variation called “{ $variation }”.
library-resolve-not-lyrics = A { $kind } item has no slides to arrange.

## Problems in items

library-problem-empty-title = The title is empty.
library-problem-invalid-timestamp = “{ $value }” isn’t a date and time.
library-problem-invalid-metadata-key = “{ $key }” isn’t a valid field name. Use the form org.mychurch:campus.
library-problem-invalid-asset-ref = “{ $value }” isn’t a reference to a file in the library.
library-problem-duplicate-asset = The same file is listed more than once.
library-problem-invalid-asset-hash = “{ $value }” isn’t a valid file hash. Add the file again.
library-problem-invalid-asset-path = “{ $value }” isn’t inside the library. Add the file again.
library-problem-unknown-kind = “{ $kind }” items need a newer version of Opal. Update Opal to use them.
library-problem-missing-style-fallback = This item has no copy of the style { $style }.
library-problem-invalid-colour = “{ $value }” isn’t a colour. Colours look like #F5C542.
library-problem-invalid-size = The text size { $value } must be more than 0.
library-problem-unknown-mark-value = Unknown { $mark } value “{ $value }” ignored.
library-problem-mark-out-of-range = { $mark } value { $value } is out of range and ignored.
library-problem-unknown-break-kind = Unknown break “{ $kind }” ignored.
library-problem-pointless-break = This optional break does nothing here.
library-problem-empty-runs = A line has no text.
library-problem-run-text-and-chord = Part of a line has both text and a chord.
library-problem-empty-chord = A chord is empty.
library-problem-unrecognised-chord = Unknown chord “{ $chord }” won’t be transposed.
library-problem-duplicate-section-id = More than one section is called “{ $id }”.
library-problem-invalid-section-id = The section name “{ $id }” can only use letters, numbers, - and _.
library-problem-unknown-section-type = Unknown section type “{ $section_type }”.
library-problem-empty-section = The section “{ $id }” has no slides.
library-problem-duplicate-variation-id = More than one variation is called “{ $id }”.
library-problem-invalid-variation-id = The variation name “{ $id }” can only use letters, numbers, - and _.
library-problem-empty-variation-name = The variation “{ $id }” needs a name.
library-problem-unknown-section-in-order = The variation “{ $variation }” uses the section “{ $section }”, which doesn’t exist.
library-problem-empty-order = The variation “{ $variation }” doesn’t show any sections.
library-problem-unknown-section-in-override = The variation “{ $variation }” changes the section “{ $section }”, which doesn’t exist.
library-problem-invalid-key = “{ $value }” isn’t a key. Keys look like G, F#m or Bb.
library-problem-variation-key-without-song-key = “{ $variation }” has a key but the song doesn’t. Set the song’s key.
library-problem-key-mode-mismatch = The variation “{ $variation }” is in { $key }, but the song is in { $song_key }.
library-problem-invalid-language = “{ $value }” isn’t a language code. Codes look like en or zh-Hant.
library-problem-too-many-languages = The variation “{ $variation }” lists { $count } languages, but only two can be shown at once.
library-problem-duplicate-language = The variation “{ $variation }” lists { $language } twice.
library-problem-duplicate-translation = There’s more than one { $language } translation.
library-problem-unknown-section-in-translation = The { $language } translation has the section “{ $section }”, which doesn’t exist.
library-problem-invalid-ccli = “{ $value }” isn’t a CCLI song number.
library-problem-invalid-tempo = The tempo { $value } must be more than 0.
library-problem-empty-author-name = An author has no name.

## Problems in the library’s custom fields

library-problem-duplicate-field-key = More than one custom field is called “{ $key }”.
library-problem-choice-without-choices = The custom field “{ $key }” is a list of choices, but has none.
library-problem-empty-field-label = The custom field “{ $key }” needs a label.
library-problem-unknown-field-type = Unknown field type “{ $field_type }” in “{ $key }”.
# $expected is a field type: text, number, date, choice or tags.
library-problem-metadata-type-mismatch = The value of “{ $key }” doesn’t suit its field type ({ $expected }).
library-problem-metadata-not-for-kind = The custom field “{ $key }” isn’t used for { $kind } items.

## Services.
library-problem-duplicate-entry-id = More than one service item is called “{ $id }”.
library-problem-invalid-entry-id = The item name “{ $id }” can only use letters, numbers, - and _.
library-problem-invalid-loop-item-id = The loop item name “{ $id }” can only use letters, numbers, - and _.
library-problem-duplicate-loop-item-id = More than one item in the loop is called “{ $id }”.
library-problem-entry-without-item = Service item “{ $id }” doesn’t say what it shows.
library-problem-invalid-seconds = “{ $value }” isn’t a number of seconds.
library-problem-end-before-start = Service item “{ $id }” ends before it starts.
library-problem-countdown-both = A countdown counts to a time or for a length, not both.
library-problem-invalid-countdown-time = “{ $value }” isn’t a time of day like 10:30.
library-problem-invalid-countdown-length = A countdown must last between 1 second and 24 hours.
library-problem-unknown-media-type = Unknown media type “{ $value }”. Use image, video or audio.
library-problem-invalid-media-times = The start must be 0 or later, and the end after the start.
library-problem-invalid-volume = The volume must be from 0 to 1.
library-problem-live-feed-source = A live feed needs either a camera or a stream address, not both.
library-problem-invalid-stream-url = “{ $value }” isn’t a supported stream address.
library-problem-unknown-presentation-type = Unknown presentation type “{ $value }”.
library-problem-invalid-web-url = “{ $value }” isn’t a web address. Use https or http.
library-problem-passage-without-reference = Service item “{ $id }” is a Bible passage with no reference.
library-problem-invalid-service-when = “{ $value }” isn’t a date like 2026-12-06 or a time like 10:00.
