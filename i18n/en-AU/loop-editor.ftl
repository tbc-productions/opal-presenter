# The loop editor: a loop's ribbon, its list of items, and the flyouts of an
# item's time and transition.

# The editor's page with the loop's items.
loop-editor-items = Items

# The ribbon.
loop-editor-group-items = Items
loop-editor-timing = Timing
loop-editor-loop = Loop
loop-editor-defaults = Defaults
loop-editor-add = Add…
loop-editor-remove = Remove
loop-editor-move-up = Move up
loop-editor-move-down = Move down
loop-editor-time-on-screen = Time on screen
loop-editor-sec = sec
# The chosen items have different times.
loop-editor-mixed = –
loop-editor-repeat = Repeat
loop-editor-repeat-forever = Forever
loop-editor-repeat-times = Times
loop-editor-rounds = Rounds
loop-editor-then = then
loop-editor-then-last = Stay on last item
loop-editor-then-black = Black
loop-editor-then-theme = Theme
loop-editor-then-next = Next service item
loop-editor-transition = Transition
loop-editor-duration = Duration

# The list.
loop-editor-column-item = Item
loop-editor-drag-handle = Drag to move
loop-editor-empty = No items yet
# A value that isn't the loop's default, for screen readers.
loop-editor-own-value = custom
loop-editor-seconds-value = { $seconds } sec
loop-editor-until-end = Until it ends
# A transition the loop leaves to each slide.
loop-editor-slides-own = Per slide
loop-editor-transition-value = { $transition } · { $seconds } sec
# Under an item's title: its kind and length, such as “Video · 0:42”.
loop-editor-detail = { $kind } · { $detail }
loop-editor-kind-slides = Slides
loop-editor-kind-picture = Image
loop-editor-kind-video = Video
loop-editor-kind-presentation = Presentation
loop-editor-kind-countdown = Countdown
loop-editor-kind-web = Web page
loop-editor-pages-count = { $count ->
    [one] 1 page
   *[other] { $count } pages
}
loop-editor-slides-count = { $count ->
    [one] 1 slide
   *[other] { $count } slides
}

# An item's time and transition, in the flyout under its cell.
loop-editor-default = Default
loop-editor-default-value = Default ({ $value })
loop-editor-seconds = Seconds
loop-editor-pages = Pages
loop-editor-pages-of = of { $count }
loop-editor-sound = Sound
loop-editor-ends-loop = Ends the loop
loop-editor-this-items = Custom

# Right-click an item.
loop-editor-edit = Edit…
loop-editor-replace = Replace…
loop-editor-duplicate = Duplicate
loop-editor-reset = Reset to default

# Add… and Replace….
loop-editor-search = Search library
loop-editor-no-results = No results

# Beside the list.
loop-editor-each-round = Each round
loop-editor-every-item = Every item
loop-editor-every-item-value = { $time } · { $transition }
# A round's length while an item's length isn't known.
loop-editor-round-at-least = At least { $length }

# The title bar: the loop in brief, and how many items are chosen.
loop-editor-summary = Loop · { $count ->
    [one] 1 item
   *[other] { $count } items
} · { $length }
loop-editor-chosen = { $count } of { $total } items chosen

# The preview.
loop-editor-preview-width = Preview width
loop-editor-play-transition = Play transition
loop-editor-play-loop = Play loop
loop-editor-pause-loop = Pause loop
loop-editor-round-progress = Round
loop-editor-position = { $index } of { $count } · { $time }
