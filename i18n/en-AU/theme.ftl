# Themes: problems validation finds in themes and in items' changes to
# them. Australian English.
#
# Variables are named after the fields of the Rust problem types in
# crates/opal-model. Ids, property names and values are shown as written.

## Layers and masters

theme-problem-duplicate-layer-id = Duplicate layer id “{ $id }”.
theme-problem-invalid-layer-id = “{ $id }” isn’t a layer id. Use letters, digits, - and _.
# $layer_type is the type as written in the file.
theme-problem-unknown-layer-type = Layer “{ $layer }” has an unknown type, “{ $layer_type }”, and isn’t shown.
theme-problem-duplicate-master-id = Duplicate master id “{ $id }”.
theme-problem-invalid-master-id = “{ $id }” isn’t a master id. Use letters, digits, - and _.
theme-problem-empty-master-name = The master “{ $id }” has no name.
theme-problem-unknown-layer = No layer “{ $layer }” to change.
theme-problem-unknown-theme-layer = No layer “{ $layer }” in the theme. Change ignored.
theme-problem-unknown-master = No master “{ $master }” in the theme. Using the default master.
theme-problem-media-without-asset = The layer “{ $layer }” has no image or video.
theme-problem-text-without-placeholder = Text layer “{ $layer }” has no placeholder.
theme-problem-children-outside-group = Layer “{ $layer }” has nested layers but isn’t a group. They’re hidden.

## Values

# $property is a property name as written, such as frame.x.anchor.
theme-problem-unknown-value = Unknown value “{ $value }” for { $property }. Ignored.
theme-problem-out-of-range = { $value } is out of range for { $property }.
theme-problem-gradient-without-stops = A gradient needs at least two colours.

## Files and fonts

theme-problem-asset-not-listed = File “{ $value }” isn’t in the item’s assets.
theme-problem-font-not-embeddable = Font { $family } doesn’t allow embedding. Check its licence before sharing this theme.
theme-problem-empty-font-family = A font has no family name.

## Items’ changes

theme-problem-invalid-slide-key = “{ $key }” isn’t a slide number.
theme-problem-unknown-section = Section “{ $section }” doesn’t exist.

## The copyright footer
#
# Opal's footer template, written out in Settings › Songs for people to change.
# Keep the field names in braces as they are ({"{"}title{"}"} is {title}); a
# field with nothing to show is left out with its part of the line (up to a
# separator such as " – " or " · "), and a line whose fields are all empty is
# left out. The licence shows on every song, with or without a CCLI song
# number, and on nothing else. "CCLI Licence #" is how CCLI writes it.

theme-footer-template =
    {"{"}title{"}"} – {"{"}authors{"}"}
    {"{"}copyright{"}"}
    CCLI Licence # {"{"}licence{"}"}

# The slide-number placeholder, such as "3 / 7".
theme-slide-number = { $number } / { $count }
# A stage display while a loop is live: the item showing, of the loop’s
# items, such as “3 of 8”.
theme-loop-place = { $number } of { $count }

# The clock placeholder on stage displays, such as "10:42 am".
theme-clock-am = { $time } am
theme-clock-pm = { $time } pm
