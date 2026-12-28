# The editor window: songs, slides, styles and themes from the library,
# Australian English.

editor-nothing-open = No item open
editor-loading = Opening…
editor-more = More actions
editor-restore = Reset to default
editor-restore-group = Reset { $group }

## Tabs

editor-tab-details = Details
editor-tab-words = Words
editor-tab-arrangements = Arrangements
editor-tab-translations = Translations
editor-tab-style = Formatting
editor-tab-theme = Theme
editor-tab-history = History
editor-tabs = Editor tabs
editor-pages = Pages

## The window

# $title is the item's title; $app is Opal Presenter.
editor-window-title = { $title } – { $app }
editor-window-untitled = Untitled
editor-cancel = Cancel
editor-guard-heading = Save your changes?
# $title is the item's title.
editor-guard-text = “{ $title }” has changes that haven’t been saved.
editor-guard-dont-save = Don’t save

## Saving

editor-save = Save
editor-revert = Discard changes
editor-close = Close
editor-unsaved = Unsaved changes
editor-cant-save = { $count ->
    [one] Fix 1 problem to save
   *[other] Fix { $count } problems to save
}
editor-read-only = Made with a newer Opal. Update Opal to edit it.
# Editing a service entry's own words (Service panel › Edit for this service only).
editor-service-only = Changes apply to this service only.
editor-changed-outside = This item was changed elsewhere.
editor-reload = Reload
editor-keep-mine = Keep mine
editor-deleted = Deleted from the library. Save to restore it.
editor-discard-question = Discard your changes to “{ $title }”?
editor-discard = Discard
editor-keep-editing = Keep editing

## Problems

editor-issues = Issues

# Where a problem is.
editor-place-title = Title
editor-place-metadata = Field { $field }
editor-place-section = { $section }
editor-place-slide = { $section }, slide { $slide }
editor-place-line = { $section }, slide { $slide }, line { $line }
editor-place-variation = Arrangement “{ $variation }”
editor-place-translation = Translation { $language }
editor-place-other = Elsewhere

# Why a name couldn’t be changed.
editor-name-empty = Enter a name.
editor-name-characters = Use only letters, numbers, - and _.
editor-name-taken = Name already in use.

## Details

editor-title = Title
editor-favourite = Favourite
editor-theme-use = Use for
theme-use-all = All
theme-use-bible = Bible
theme-use-countdown = Countdown
theme-use-songs = Songs
theme-use-songsAndPresentations = Songs and presentations
theme-use-presentations = Presentations
editor-countdown-mode = Type
editor-countdown-until-mode = Until a time
editor-countdown-length-mode = Timer
editor-countdown-clock-mode = Clock
editor-countdown-until = Ends at
editor-countdown-length = Length
editor-countdown-length-hint = m:ss
editor-countdown-length-problem = Choose a length from 1 second to 24 hours.
editor-countdown-heading = Heading
editor-countdown-finished = End heading
editor-countdown-finished-help = Replaces the time when the countdown ends.

# A picture’s, video’s or sound’s details.
media-details-playing = Playing
media-details-screen = Display
media-details-start = Start
media-details-end = End
media-details-times-hint = Times look like 0:12 or 1:05.5. Leave empty to play it all.
media-details-time-problem = Use a time like 1:05.5, or leave it empty.
media-details-order-problem = End is before start. Choose a later end.
media-details-loop = Loop
media-details-volume = Volume
media-details-fit = Fit
media-details-cover = Fill
media-details-contain = Fit
media-details-stretch = Stretch
media-details-focus = Anchor
media-details-focus-hint = The part kept in view when the image is cropped.
media-details-background = Background colour
media-details-black = Black
media-details-charcoal = Charcoal
media-details-white = White
media-details-tags = Tags
editor-field-notes = Notes
editor-field-alternate-titles = Alternative titles
editor-field-authors = Authors
editor-field-copyright = Copyright
editor-field-ccli = CCLI song number
editor-field-key = Key
editor-field-cover = Title slide
editor-cover-default = Default
editor-cover-show = Show
editor-cover-hide = Hide
editor-field-tempo = Tempo (BPM)
editor-field-songbooks = Songbooks
editor-field-topics = Topics
editor-titles-topics = Titles and topics
editor-keys-tempos = Keys and tempos
# The footer a song's details make, as its slides show it.
editor-footer = Footer
editor-no-authors = Add an author for the footer.
editor-add-author = Add author
editor-add-title = Add title
editor-add-topic = Add topic
editor-add-tag = Add tag
# The key the song's chords are written in.
editor-song-key-chip = Song’s key
editor-key-note = Label
editor-add-key = Add key and tempo
editor-remove-key = Remove key
# $key is a key and tempo, such as "Eb 66 BPM".
editor-remove-key-named = Remove { $key }
editor-tempo-bpm = { $tempo } BPM
editor-organise = Organise
editor-folder = Folder
# Custom slides at the top of the Presentations tab, in no folder.
editor-folder-none = No folder
editor-default-for = Default theme for
editor-default-for-songs = Songs and presentations
editor-default-for-bible = Bible
editor-author-role = Role
editor-role-none = –
editor-role-words = Words
editor-role-music = Music
editor-role-words-and-music = Words and music
editor-role-translation = Translation
editor-songbook-entry = Number
editor-remove = Remove
editor-no-key = –

## Words

editor-help = How to type words
editor-sheet-help = A line like “Chorus” starts a section; a blank line starts a slide. Put chords in brackets: Amazing [G]grace.
editor-slide-count = { $count ->
    [one] 1 slide
   *[other] { $count } slides
}
editor-section-heading = Heading
editor-section-type = Type
editor-section-name = Short name
editor-type-verse = Verse
editor-type-chorus = Chorus
editor-type-pre-chorus = Pre-chorus
editor-type-bridge = Bridge
editor-type-intro = Intro
editor-type-ending = Ending
editor-type-tag = Tag
editor-type-instrumental = Instrumental
editor-type-other = Other

## Formatting words

editor-format = Formatting
editor-undo = Undo
editor-redo = Redo
editor-bold = Bold
editor-italic = Italic
editor-underline = Underline
editor-strikethrough = Strikethrough
editor-all-caps = All caps
editor-small-caps = Small caps
editor-apply-style = Style
editor-no-style = No style
editor-clear-formatting = Clear formatting

## Arrangements

editor-add-arrangement = New arrangement
editor-duplicate-arrangement = Duplicate arrangement
editor-remove-arrangement = Delete arrangement
editor-new-arrangement = New arrangement
editor-default-arrangement-name = Default
editor-arrangements-empty = No arrangements yet
editor-arrangement-make-default = Make default
editor-arrangement-default = Default
editor-arrangement-up = Move up
editor-arrangement-down = Move down
editor-verse-order = Verse order
editor-verse-order-help = Short names in the order they’re sung. Leave empty to show each section once.
editor-copy-of = { $name } (copy)
editor-arrangement-name = Name
editor-arrangement-key = Key
editor-song-key = Song’s key
editor-first-language = Language
editor-second-language = Second language
editor-original = Original
editor-no-second = –
# An arrangement in the list: its sections, short, and its key.
editor-arrangement-summary = { $order } · { $key }
editor-arrangement-order = Order
editor-arrangement-add-section = Add section
editor-arrangement-new-words = New section
editor-arrangement-section-choice = { $name } – { $words }
editor-arrangement-own-words = Change words here
editor-arrangement-song-words = Use song’s words
editor-arrangement-type-words = Type the words
# A section the default arrangement doesn’t show.
editor-arrangement-not-in = Not in { $name }
# A section whose words this arrangement changes.
editor-arrangement-own = Changed here
editor-arrangement-words-of = Words of { $name }
editor-arrangement-move-section-up = Move { $name } up
editor-arrangement-move-section-down = Move { $name } down
editor-arrangement-remove-section = Remove { $name }
editor-arrangement-preview = { $name } preview
editor-arrangement-caption = { $name } · { $count ->
    [one] 1 slide
   *[other] { $count } slides
}

## Translations

editor-translations-empty = No translations yet
editor-original-words = Original
editor-add-language = Add language
editor-search-languages = Search languages
# Languages the library has added of its own, such as a local creole.
editor-your-languages = Your languages
# $query is what was typed in the search box.
editor-no-languages-match = No languages match “{ $query }”
editor-custom-language = Custom language…
editor-custom-language-title = Custom language
editor-custom-language-name = Name
editor-custom-language-spelling = Spell check as
editor-custom-language-no-spelling = –
editor-custom-language-add = Add
editor-change-language = Change language…
editor-change-language-title = Change language
# $language is the translation's language, by its own name.
editor-delete-translation = Delete { $language } translation
# How much of the song is translated, in slides.
editor-translation-count = { $done } of { $count }
editor-translation-done = Translated
editor-translation-none = Not translated
editor-translation-some = { $done } of { $count } slides
# The translation of one slide, for screen readers.
editor-translation-slide-label = { $language }, { $section }, slide { $slide }
editor-translation-show = Show
editor-translation-with-original = With original
editor-translation-alone = Translation only
editor-translation-not-yet = No { $language } words yet
editor-translation-caption = { $section } · slide { $slide }
editor-translation-preview = { $section }, slide { $slide }, { $language } preview

## Styles

editor-style-preview-label = Preview
editor-mark-text-colour = Text colour
editor-mark-unset = Not set
editor-mark-on = On
editor-mark-off = Off
editor-mark-superscript = Superscript
editor-mark-subscript = Subscript
editor-mark-highlight = Highlight
editor-mark-colour-hint = #rrggbb
editor-mark-size = Size
editor-mark-size-hint = 1 is normal
editor-mark-font = Font
editor-style-preview = Be thou my vision

## File


## Where the theme an item is shown with comes from.
editor-theme-builtin = Opal
editor-theme-source-builtin = built-in
editor-theme-source-default = default
editor-theme-source-bible = Bible
editor-theme-source-service = service
editor-theme-source-service-bible = service Bible
editor-theme-source-item = this item
editor-theme-source-entry = this entry
editor-theme-source-service-level = service level
editor-theme-source-global-level = global level
editor-theme-source-output = output
editor-theme-source-direct = chosen

## The theme editor (the Theme tab for theme items).
theme-editor-pages = Part of the theme
theme-editor-background = Background
theme-editor-text = Text
theme-editor-footer = Footer
theme-editor-transition = Transition
theme-editor-shapes = Aspect ratios
theme-editor-guides = Show safe area

## The theme editor's ribbon

# The part of the slide the ribbon changes: the words, the footer, a picture…
theme-ribbon-group-area = Area
theme-ribbon-area = Area
theme-ribbon-remove-area = Remove
theme-ribbon-spacing = Spacing
theme-ribbon-fitting-options = Fitting options
theme-ribbon-group-text-areas = Text areas
theme-ribbon-group-pictures = Images
theme-ribbon-logo = Logo
theme-ribbon-picture = Image
theme-ribbon-footer-tip = Show footer
theme-ribbon-group-options = Options
theme-ribbon-group-safe-area = Safe area
theme-ribbon-reset-position = Reset position
theme-ribbon-picture-note = Move and size the image on the Layout tab.
# Why an Insert button is off: a theme has one area of each kind, except
# Fixed text and images.
theme-ribbon-insert-taken = Already in this theme
# The text a new Fixed text area starts with.
theme-ribbon-fixed-words-start = Your text
## The text style editor's ribbon
theme-ribbon-group-text-style = Text style
theme-ribbon-clear = Clear
theme-ribbon-larger = Larger
theme-ribbon-smaller = Smaller
theme-ribbon-size-same = Body text size
theme-ribbon-font-same = Default
theme-ribbon-tab-bible = Bible
theme-ribbon-tab-song = Song
## A theme's six named colours.
theme-colour-background = Background
theme-colour-text = Text
theme-colour-subtle = Subtle text
theme-colour-accent = Accent
theme-colour-accent2 = Accent 2
theme-colour-surface = Surface
theme-ribbon-group-words-of-jesus = Jesus’ words
theme-ribbon-group-headings = Section headings
theme-ribbon-group-footnotes = Footnotes
theme-ribbon-group-section-label = Section label
theme-ribbon-show = Show
theme-ribbon-rule = Rule
theme-ribbon-continued = Continued
theme-ribbon-colours = Colours
theme-ribbon-palettes = Palettes
theme-ribbon-reset-colours = Reset colours
theme-palette-default = Default
theme-editor-undo = Undo
theme-editor-redo = Redo
theme-editor-text-too-small = Text is below its minimum size at this aspect ratio. Enlarge the box or lower the minimum.
theme-editor-small = Text too small
# The divider between the canvas and the inspector, for screen readers.
theme-editor-inspector-width = Inspector width
theme-editor-move-box = Text box

# Background
theme-editor-kind = Background
theme-editor-kind-colour = Colour
theme-editor-kind-gradient = Gradient
theme-editor-kind-picture = Image
theme-editor-kind-video = Video
theme-editor-kind-feed = Live feed
theme-editor-kind-transparent = None
theme-editor-colour = Colour
theme-editor-gradient-type = Type
theme-editor-gradient-linear = Linear
theme-editor-gradient-radial = Radial
theme-editor-angle = Angle
theme-editor-centre = Centre
theme-editor-stops = Colours
theme-editor-add-stop = Add colour
theme-editor-remove-stop = Remove colour
theme-editor-gradient-animation = Animation
theme-editor-gradient-motion = Motion
theme-editor-gradient-motion-wave = Wave
theme-editor-gradient-motion-flow = Flow
theme-editor-gradient-motion-swirl = Swirl
theme-editor-gradient-motion-pulse = Pulse
theme-editor-gradient-duration = Duration
theme-editor-file = File
theme-editor-choose-picture = Choose image…
theme-editor-choose-video = Choose video…
theme-editor-choose-feed = Choose live feed…
theme-editor-live-feed = Live feed
theme-editor-media-file = { $type } file
theme-editor-fit = Fit
theme-editor-fit-cover = Fill
theme-editor-fit-contain = Fit
theme-editor-fit-stretch = Stretch
theme-editor-focus = Anchor
theme-editor-focus-hint = The part kept in view when the image is cropped.
# The nine anchor positions, top left first.
anchor-top-left = Top left
anchor-top = Top
anchor-top-right = Top right
anchor-left = Left
anchor-centre = Centre
anchor-right = Right
anchor-bottom-left = Bottom left
anchor-bottom = Bottom
anchor-bottom-right = Bottom right
theme-editor-playback = Playback
theme-editor-play-video = Play
theme-editor-pause-video = Pause
theme-editor-video-start = Start
theme-editor-video-end = End
editor-video-no-playback = Video playback isn’t available. Install Opal with video support.
editor-video-unplayable = Can’t play this video. Choose another, or convert it to MP4.
editor-video-start-past-clip = Start is after the clip ends. Choose an earlier start.
editor-video-end-before-start = End is before the start. Choose a later end.
editor-video-missing = Video not in library. Choose it again.

# Text and footer
theme-editor-layer = Text area
theme-editor-placeholder-lyrics = Body text
theme-editor-placeholder-secondary = Second language
theme-editor-placeholder-title = Title
theme-editor-placeholder-copyright = Copyright
theme-editor-placeholder-slide-number = Slide number
theme-editor-placeholder-custom = Fixed text
theme-editor-placeholder-next = Next slide
theme-editor-placeholder-clock = Clock
theme-editor-placeholder-reference = Reference
theme-editor-placeholder-footnotes = Footnotes
theme-editor-font-group = Typography
theme-editor-font = Font
theme-editor-font-missing = Font not installed. Install it, or choose another.
theme-editor-weight = Weight
theme-editor-weight-thin = Thin
theme-editor-weight-extra-light = Extra light
theme-editor-weight-light = Light
theme-editor-weight-regular = Regular
theme-editor-weight-medium = Medium
theme-editor-weight-semibold = Semibold
theme-editor-weight-bold = Bold
theme-editor-weight-extra-bold = Extra bold
theme-editor-weight-black = Black
theme-editor-italic = Italic
theme-editor-size = Size
theme-editor-caps = Capitals
theme-editor-caps-none = As typed
theme-editor-caps-all = All caps
theme-editor-caps-small = Small caps
theme-editor-lines = Lines
theme-editor-lines-none = None
theme-editor-lines-underline = Underline
theme-editor-lines-strike = Strikethrough
theme-editor-position-normal = Normal
theme-editor-position-super = Superscript
theme-editor-position-sub = Subscript
theme-editor-paragraph = Paragraph
theme-editor-align = Horizontal
theme-editor-align-start = Left
theme-editor-align-centre = Centre
theme-editor-align-end = Right
theme-editor-align-justify = Justified
theme-editor-valign = Vertical
theme-editor-valign-start = Top
theme-editor-valign-centre = Middle
theme-editor-valign-end = Bottom
theme-editor-line-height = Line spacing
theme-editor-letter-spacing = Letter spacing
theme-editor-outline = Outline
theme-editor-width = Width
theme-editor-shadow = Shadow
theme-editor-across = Across
theme-editor-down = Down
theme-editor-blur = Blur
theme-editor-fitting = Text fitting
theme-editor-fit-mode = Mode
theme-editor-fit-fixed = Fixed
theme-editor-fit-shrink = Shrink
theme-editor-fit-fill = Fill
theme-editor-smallest = Minimum
theme-editor-largest = Maximum
theme-editor-consistent = Same size on every slide
theme-editor-position = Position
theme-editor-left = X
theme-editor-top = Y
theme-editor-box-width = Width
theme-editor-box-height = Height
theme-editor-safe = Keep inside the safe area
theme-editor-add-shape = Add aspect ratio
theme-editor-remove-shape = Remove aspect ratio
theme-editor-custom-shape = Custom…
theme-editor-shape-width = Width
theme-editor-shape-height = Height
theme-editor-add = Add
theme-editor-no-text = No text areas

# Transition
theme-editor-effect = Effect
theme-editor-seconds = Duration
theme-editor-seconds-unit = seconds
# Points, the unit of font sizes.
unit-points = pt
theme-editor-size-help = Sizes are for a 1080-pixel-high screen and scale on others.
theme-editor-direction = Direction
theme-editor-play = Preview
theme-editor-animate-footer = Animate footer
# Transition names, the same in the song editor, the theme editor, the
# service panel and Settings.
transition-cut = Cut
transition-fade = Fade
transition-through-black = Through black
transition-blur-in = Blur
transition-drop-in = Drop
transition-fade-and-scale = Fade & scale
transition-rise = Rise
transition-reveal = Reveal
transition-film-dissolve = Film dissolve
transition-slide = Slide
transition-wipe = Wipe
transition-cover = Cover
transition-uncover = Uncover
transition-split = Split
transition-zoom = Zoom
transition-circle = Circle
transition-diamond = Diamond
transition-box = Box
transition-plus = Plus
transition-clock = Clock
transition-wedge = Wedge
transition-wheel = Wheel
transition-blinds = Blinds
transition-checkerboard = Checkerboard
transition-bars = Random bars
transition-strips = Strips
transition-comb = Comb
transition-newsflash = Newsflash
transition-dissolve = Dissolve
transition-flash = Flash
transition-ripple = Ripple
transition-honeycomb = Honeycomb
transition-glitter = Glitter
transition-shred = Shred
transition-window = Window
transition-cube = Cube
transition-flip = Flip
transition-doors = Doors
transition-pan = Pan
transition-ferris-wheel = Ferris wheel
transition-conveyor = Conveyor
transition-gallery = Gallery
transition-fly-through = Fly through
# With a direction, where a list names each one.
transition-reveal-left = Reveal left
transition-reveal-right = Reveal right
transition-reveal-up = Reveal up
transition-reveal-down = Reveal down
transition-slide-left = Slide left
transition-slide-right = Slide right
transition-slide-up = Slide up
transition-slide-down = Slide down
transition-wipe-left = Wipe left
transition-wipe-right = Wipe right
transition-wipe-up = Wipe up
transition-wipe-down = Wipe down
transition-cover-left = Cover left
transition-cover-right = Cover right
transition-cover-up = Cover up
transition-cover-down = Cover down
transition-uncover-left = Uncover left
transition-uncover-right = Uncover right
transition-uncover-up = Uncover up
transition-uncover-down = Uncover down
transition-split-out = Split out
transition-split-in = Split in
transition-zoom-in = Zoom in
transition-zoom-out = Zoom out
transition-circle-out = Circle out
transition-circle-in = Circle in
transition-diamond-out = Diamond out
transition-diamond-in = Diamond in
transition-box-out = Box out
transition-box-in = Box in
transition-plus-out = Plus out
transition-plus-in = Plus in
transition-blinds-horizontal = Blinds horizontal
transition-blinds-vertical = Blinds vertical
transition-checkerboard-horizontal = Checkerboard horizontal
transition-checkerboard-vertical = Checkerboard vertical
transition-bars-horizontal = Random bars horizontal
transition-bars-vertical = Random bars vertical
transition-strips-down-right = Strips down right
transition-strips-down-left = Strips down left
transition-strips-up-right = Strips up right
transition-strips-up-left = Strips up left
transition-comb-horizontal = Comb horizontal
transition-comb-vertical = Comb vertical
transition-glitter-left = Glitter left
transition-glitter-right = Glitter right
transition-glitter-up = Glitter up
transition-glitter-down = Glitter down
transition-shred-in = Shred in
transition-shred-out = Shred out
transition-window-horizontal = Window horizontal
transition-window-vertical = Window vertical
transition-cube-left = Cube left
transition-cube-right = Cube right
transition-cube-up = Cube up
transition-cube-down = Cube down
transition-flip-left = Flip left
transition-flip-right = Flip right
transition-flip-up = Flip up
transition-flip-down = Flip down
transition-doors-vertical = Doors vertical
transition-doors-horizontal = Doors horizontal
transition-pan-left = Pan left
transition-pan-right = Pan right
transition-pan-up = Pan up
transition-pan-down = Pan down
transition-ferris-wheel-left = Ferris wheel left
transition-ferris-wheel-right = Ferris wheel right
transition-ferris-wheel-up = Ferris wheel up
transition-ferris-wheel-down = Ferris wheel down
transition-conveyor-left = Conveyor left
transition-conveyor-right = Conveyor right
transition-conveyor-up = Conveyor up
transition-conveyor-down = Conveyor down
transition-gallery-left = Gallery left
transition-gallery-right = Gallery right
transition-gallery-up = Gallery up
transition-gallery-down = Gallery down
transition-fly-through-in = Fly through in
transition-fly-through-out = Fly through out
theme-editor-direction-left = Left
theme-editor-direction-right = Right
theme-editor-direction-up = Up
theme-editor-direction-down = Down
theme-editor-direction-in = In
theme-editor-direction-out = Out
theme-editor-direction-horizontal = Horizontal
theme-editor-direction-vertical = Vertical
theme-editor-direction-down-right = Down right
theme-editor-direction-down-left = Down left
theme-editor-direction-up-right = Up right
theme-editor-direction-up-left = Up left

# Colours
theme-editor-opacity = Opacity
theme-editor-hex = Colour

# Problems
theme-editor-problem-colour = Use a colour like #1F2A37.
theme-editor-problem-shape = Enter a width and height from 1 to 100.
theme-editor-problem-shapes = You can add up to 8 aspect ratios. Remove one first.
theme-editor-problem-change = Couldn’t make that change: { $problem }.

## The Words tab's slide picture, quick inserts, order and copyright.

editor-slide-picture = Slide preview
# The eyedropper in a colour picker, which takes a colour from that slide.
editor-sample-colour = Pick a colour from the slide
# In a corner of that slide when its words don't fit one slide and flow
# onto more: which of them is shown (the one with the cursor).
editor-slide-part = { $part } of { $parts }
editor-slide-part-label = Part { $part } of { $parts }
# The words page's divider, between the words and the slide, for screen
# readers.
editor-words-width = Words column width
editor-insert-type = Section type
editor-insert-section = Add section
editor-new-slide = New slide
editor-optional-break = Optional break
# Insert › Date: a field that shows the service’s date on the slide.
editor-insert-date = Insert service date
# What a date field shows in the words while the service’s date isn’t known.
editor-date = Date
# $order is the section names in order, such as "Verse 1, Chorus, Verse 2".
editor-with-keys = { $action } ({ $keys })
editor-chords-show = Show chords
editor-chords-hide = Hide chords
editor-transpose = Transpose
editor-transpose-up = Transpose up a semitone
editor-transpose-down = Transpose down a semitone
editor-arrangement-transpose-up = Transpose up a semitone
editor-arrangement-transpose-down = Transpose down a semitone
# Shown between the transpose buttons when the song has no key.
editor-transpose-no-key = Key
editor-transpose-nothing = No chords or key to transpose. Add chords, or set the key in Details.
editor-transpose-needs-key = Set the song’s key in Details first.
editor-copyright-symbol = Show © before copyright

editor-song-information = Song details
editor-add = Add
editor-add-all = Add all
editor-list-duplicate = “{ $name }” is already in the list.
editor-multiple-authors = Add authors
editor-multiple-topics = Add topics
editor-multiple-songbooks = Add songbooks
editor-multiple-alternative-titles = Add alternative titles
editor-multiple-tags = Add tags
editor-multiple-new = { $name } (new)
editor-copyright-missing = Copyright missing
editor-section = Section
editor-theme = Theme
editor-theme-default = Default ({ $name })
editor-theme-default-built-in = Default
editor-superscript = Superscript
editor-subscript = Subscript
editor-styles = Styles
editor-verse-order-none = No verse order
editor-verse-order-unused = Not in the verse order: { $tags }.
editor-verse-order-unknown = { $count ->
    [one] Unknown section “{ $tags }”. Use one of: { $valid }.
   *[other] Unknown sections: { $tags }. Use one of: { $valid }.
}
editor-add-to-order = Add to order
editor-export-openlyrics = Export as OpenLyrics…
editor-export-package = Export as Opal file…
editor-export-theme = Export theme…
editor-import-song = Import from file…
editor-import-theme = Import theme…
editor-import-song-title = Import song
editor-import-theme-title = Import theme
editor-import-files = Songs and themes
editor-import-nothing = Nothing to import from { $file }. Choose another file.
editor-imported = Replaced with { $file }. Save to keep it.
editor-export-title = Export
editor-author-missing = Add at least one author
editor-colour-problem = Use #rrggbb, or leave empty for the theme colour.

## The media picker, where a picture or video is chosen from the library.
media-picker-title-picture = Choose an image
media-picker-title-video = Choose a video
media-picker-title-feed = Choose a live feed
media-picker-title-logo = Choose the logo
media-picker-search = Search media
media-picker-add = Add media…
media-picker-add-title = Add media
media-picker-picture-files = Images
media-picker-video-files = Videos
media-picker-choose = Choose
media-picker-cancel = Cancel
media-picker-all = All media
media-picker-folders = Folders
media-picker-tags = Tags
media-picker-empty-picture = No images
media-picker-empty-video = No videos
media-picker-empty-feed = No live feeds
media-picker-feed-unset = No camera or address set. Add one in the feed’s details.

## The slide's own properties in the song and slides editor.
# Which slides a change applies to: the slide at the cursor, its section
# (shown by its heading), or every slide.
slide-props-apply-to = Apply changes to
slide-props-scope-slide = This slide
slide-props-scope-song = Whole song
slide-props-scope-slides = All slides
slide-props-reset-scope = Reset to theme
slide-props-reset = Reset to theme
slide-props-changed-section = Changed for { $section }
slide-props-changed-song = Changed for the whole song
slide-props-changed-slides = Changed for all slides
slide-props-text-box = Text box
slide-props-typography = Typography
slide-props-background = Background
slide-props-effects = Effects
slide-props-slide = Slide
slide-props-anchor = Anchor
slide-props-width = Width
slide-props-height = Height
slide-props-margin-across = Side margins
slide-props-margin-down = Top and bottom
slide-props-rotation = Rotation
slide-props-opacity = Opacity
slide-props-blur = Blur
slide-props-brightness = Brightness
slide-props-contrast = Contrast
slide-props-saturation = Saturation
slide-props-greyscale = Greyscale
slide-props-noise = Noise
slide-props-effects-help = Effects apply to images, videos and gradients, not plain colours.
slide-props-footer = Show footer
slide-props-footer-group = Footer
slide-props-footer-text = Footer text
slide-props-layout = Layout
slide-props-no-words = No text in this layout
slide-props-kind-theme = Theme
# A custom slide's text boxes, beside the words: the slide for screen
# readers, and putting the chosen box back where the theme has it.
slide-props-boxes = Slide text boxes
slide-props-reset-place = Reset to theme
slide-props-reset-place-tip = Reset box position
# Where a box is while it is dragged, as percentages of the slide: across
# from the left, down from the top, its width and its height.
box-readout = X { $x }% · Y { $y }% · W { $w }% · H { $h }%

item-details-heading = Item properties

# The details dialog of a picture, video, sound, presentation, web page or
# live feed: how many slides a presentation has.
item-details-ok = OK
item-details-show-in = Show in
item-details-fonts = Fonts…
item-details-show-in-opal = Opal
item-details-timings = Slide timings
item-details-timings-default = Default
item-details-timings-on = On
item-details-timings-off = Off
item-details-timings-help = Slides move on after the time set in the presentation. Default follows Settings.
item-details-notes = Speaker notes
item-details-notes-help = Notes show beside the slides in Preview and Live. Default follows Settings.
item-details-type = Type
item-details-resolution = Resolution
item-details-length = Length
item-details-slide-count = Slides
item-details-slide-size = Slide size
item-details-file-size = File size
item-details-modified = Modified
item-details-added = Added
item-details-show-in-pictures = Still pictures
item-details-show-in-help = Opal draws the slides itself. { $app } shows them in its own app, with animations and videos. Still pictures shows a picture of each slide.
item-details-show-in-help-app = { $app } shows the slides in its own app, with its animations and videos. Still pictures shows a picture of each slide.
