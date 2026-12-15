# Interface design

Opal's operator window follows Microsoft's Fluent design (the WinUI 3 look),
the same language as its icons and Slint's Fluent widgets. The window stays
quiet: the slides are the brightest thing on screen, and every control
earns its place.

## Principles

- **Icons, not sentences.** Toolbars are rows of icon buttons, each with a
  tooltip and an accessible name. A word appears beside an icon only for the
  one main action in a panel, such as **Go live**. Above a web page (the
  user guide's strip), where the page would hide a tooltip's lower part,
  the tooltip shows beside the button instead (`tip-beside`).
- **One line for an empty panel.** An empty state is an icon, a short title
  and at most one button or one short hint. Longer help belongs in the
  tooltip, the command palette or the user guide.
- **Controls look like the platform's Fluent controls.** Use Slint's
  `std-widgets` (Fluent style) for buttons, fields, lists and menus, and
  build custom controls only from the tokens below, so they match.
- **Shared controls work in any app.** Every Fluent control Opal builds
  (fields, pickers, info bars, dialogs, tables, the ribbon) lives in the
  `opal-fluent` library, which has its own repository
  ([tbc-productions/opal-fluent](https://github.com/tbc-productions/opal-fluent))
  and which Opal pins by tag, and other apps use it. A control there holds no words, icons or colours of Opal's own:
  labels come in as properties, shared words through globals the app fills
  (`opal_fluent::install!`), and what only Opal needs stays in `opal-ui`.
  The file names below are the library's unless they say otherwise. A
  change to a control is made there, checked in its gallery in light and
  dark, with **Worst-case text** and a narrow window, and released as a
  new tag that Opal then moves to.
- **Colour means something.** The accent marks the selection and the main
  action. Red means live; amber means held (blanked). Item kinds have their
  own colours, used as thin bars and dots. Section types have theirs too,
  and fill the row headers of Preview and Live (below).
- **No explanations in the window.** A label, a state or a short message
  ("Automatically recovered", "No results"), never a sentence about how
  something works or why it happened.
- **Keyboard first.** Every control takes focus, shows the Fluent focus
  ring, and has a shortcut in the palette.

## Tokens

The shared ones are `FluentTheme`, in the `opal-fluent` library
(`ui/theme.slint`); Opal's own (`on-air`, `held`,
`spotlight` and the section and kind colours) are `OpalColours`,
`SectionColours` and `KindColours` in `crates/opal-ui-slint/ui/theme.slint`.
Dark values follow WinUI 3's dark theme; light values its light theme.

| Token | Dark | Light | Use |
|---|---|---|---|
| `gap` | `#1a1a1a` | `#e8e8e8` | Between panels |
| `strip` | `#202020` | `#f3f3f3` | Rail, status bar, tab strips |
| `panel` | `#272727` | `#fbfbfb` | Panel surface |
| `flyout` | `#2c2c2c` | `#fcfcfc` | A flyout over the panels, such as a help tip |
| `control` | `#ffffff0f` | `#ffffffb3` | Resting control fill |
| `tab-hover` | `#ffffff0f` | `#0000000a` | Subtle hover fill |
| `pressed` | `#ffffff0a` | `#00000005` | Subtle pressed fill |
| `divider` | `#ffffff14` | `#00000014` | Lines and strokes |
| `text` | `#ffffff` | `#000000e6` | Primary text |
| `text-muted` | `#ffffffc9` | `#00000099` | Secondary text: labels, hints, empty states |
| `text-faint` | `#ffffff8a` | `#0000008f` | Tertiary only: disabled, an empty value in a field |
| `accent` | system accent (default `#60cdff`) | system accent (default `#005fb8`) | Selection, main action, Preview |
| `on-air` | `#e5484d` | `#c42b1c` | On air: Live's current slide, the badge |
| `held` | `#d59a1c` | `#9d5d00` | Blanked: the same places while blanked |
| `critical`, `critical-fill` | `#ff99a4`, `#442726` | `#c42b1c`, `#fde7e9` | Errors (text and icons; toasts and banners) |
| `caution`, `caution-fill` | `#fce100`, `#433519` | `#9d5d00`, `#fff4ce` | Warnings |
| `success`, `success-fill` | `#6ccb5f`, `#393d1b` | `#0f7b0f`, `#dff6dd` | Done |
| `critical-stroke`, `caution-stroke`, `success-stroke` | the colour above at 30% | the colour above at 25% | An info bar's edge |
| `info-fill`, `info-stroke` | `#ffffff0b`, `#ffffff1a` | `#0000000a`, `#00000014` | An informational info bar |
| `smoke` | `#0000004d` | `#0000004d` | Behind a dialog (`smoke-light`, `#00000026`, behind the palette) |
| `card-stroke` | `#ffffff1a` | `#0000000f` | A dialog's or toast's edge |
| `focus-outer`, `focus-inner` | `#ffffff`, `#000000b3` | `#000000e6`, `#ffffff` | The focus ring |

No status colour is written as a hex value anywhere else; section and item
kind colours stay palettes of their own (`SectionColours`, `KindColours`).

Corner radius is 4 px for controls and 8 px for panels and dialogs.

Text comes in four sizes (`TypeScale`), and no others: 13 px for
`caption` (column headers, hints, badges, keycaps, the status bar) and
`body-compact` (tabs, toolbars, dense rows, dialog text), `body` 14 px
(slide text, list titles, and every label beside or above a field),
`subtitle` 16 px semibold (headings in dialogs and the editor's words) and
`title` 20 px semibold (dialog titles).

- **No text below 13 px**, the size of a dock tab's title. The only
  exceptions are pictures of slides (thumbnails, previews of a footer or an
  alert), which draw the slide's own text to scale, and the Service panel's
  planned start times: 11 px at 80 % opacity with figures of one width
  (the clock button hides them).
- **Labels are readable.** A field's label is `body` in `text-muted`, the
  same size as the text in the field. Hints, empty states, units ("seconds")
  and notes under a field are `text-muted` too.
- **`text-faint` is tertiary only:** disabled controls, an empty value
  standing in a field ("No logo yet"), and the icons of empty states. It
  is never a label or a hint.

Contrast, measured on the panel, strip, gap, selected row and control
fills: `text-muted` is 7.4–11.1:1 in dark and 5.4–5.7:1 in light;
`text-faint` 4.4–5.9:1 in dark (below 4.5:1 only on a selected row) and
4.7–4.9:1 in light. Weight never changes with selection; colour says
which tab or row is chosen.

- **The system's font.** The interface is set in the system's own font:
  SF Pro on macOS, Segoe UI Variable on Windows (Segoe UI where it isn't
  installed) and the desktop's font on Linux (`TypeScale.family`, from
  `interface_font`). Inter is for slides, themes and alerts only, whose
  fonts travel with them.
- **Times keep still.** Slint 1.19 can't turn on a font's fixed-width
  digits, so a time that counts or sits in a column is a `ClockText`,
  which gives each digit a cell as wide as the widest digit.

## Focus, dialogs and messages

- **Focus ring.** `FocusRing` (in `widgets.slint`) draws WinUI's focus
  visual, 2 px of `focus-outer` and 1 px of `focus-inner` just outside the
  control, for keyboard focus only. Every focusable control uses it; none
  draws its own.
- **One dialog shell.** Every dialog is a `DialogFrame`: the window dimmed
  to `smoke`, a card with a hairline edge and two soft shadows, a
  `DialogHeader` (20 px semibold title, 24 px padding), the content, and a
  `DialogFooter` band along the foot. Reset and destructive actions sit
  bottom-left; Cancel then the main action bottom-right, each at least
  96 px wide. Escape cancels; Return runs the main action; other keys
  reach the dialog's own shortcuts (`other-key`), such as Print
  service's zoom (⌘/Ctrl +, − and 0) and Page Up and Page Down. Dialogs that
  hold unsaved changes (Configure, Shortcuts, the editor's guard) don't
  close on a click beside them.
- **Menus.** Every menu (the menu bar and each right-click or button
  menu) is written once, as a list of lines (`MenuChoice`: id, words,
  icon, shortcut, tick, off, hidden, divider, and a level for submenus),
  with one `chosen(id)` that runs it, and drawn from that list (see
  ). A menu item
  that switches something on or off (a library column, Favourite, a
  panel, Lock panels, Display output) is `checkable` and shows a tick
  while it's on, from the state it shows. A ticked item has no icon (the
  tick takes its place). Parts that come and go are lines marked `hidden`;
  lists from a model are made into lines by Rust and joined in
  (`Menus.join`).
  On Windows, Opal draws the menus itself, as Windows 11 draws WinUI's
  MenuBar and MenuFlyout (`opal-fluent`'s `menus.slint`): 33 px rows with
  a 29 px highlight, 14 px words, 12 px shortcuts on the right in
  secondary text, a hairline edge outside acrylic's solid fallback, 1 px
  dividers across the menu and the flyout shadow. Alt or F10 puts key
  tips on the menu bar, and the arrow keys, Home, End, Return, Escape and
  first letters work as in Windows' own menus. While the bar has the
  keyboard with no menu open, a click anywhere else goes where it was
  clicked and gives the keyboard back, as in WinUI. A click beside an open
  menu closes it and also reaches what it lands on, as in Windows, except
  the button that opened that menu: clicking it again only closes it.
  Menus are drawn inside the window, so a menu always opens at the
  pointer: below it when there's room, above it when only that side has
  room, and otherwise on the side with more room, scrolling.
  macOS draws its own menus from the same lists; Linux has Slint's.
- **Messages.** A command's message is a toast over the panels at the top
  of the window, in the middle, so the layout (the Live picture above all)
  never moves for it. It drops in a little as it comes. It has an icon for
  how it went, the words, an action such as Undo, and a dismiss button; Escape dismisses it too. Errors stay until
  dismissed; a message with an action stays 10 s and others 6 s, and the
  time waits while the pointer is over it.
- **Flyouts.** What belongs to one thing on screen and is changed in
  passing (alerts) opens in a `Flyout` (`widgets.slint`), Fluent's flyout: a card beside what opened it, with
  no title and nothing dimmed. Opened from a toolbar button at a panel's
  foot, it opens above the button (`above`), or below it when there is no
  room. Changes show as they are made; a click elsewhere or Escape closes
  it. (`cancellable` gives a flyout Cancel and OK, Escape cancelling.) A
  service item's properties are a dialog with Cancel and OK: changes show
  as they are made, OK keeps them and Cancel or Escape undoes them. It
  fades in and grows a little from its corner (167 ms), and closes at once.
- **Dialogs that change things as they go** (Clean up library, a service
  item's properties) still have Cancel and OK: OK keeps the changes,
  Cancel and Escape undo them.
- **Print service** groups its choices in two cards beside the page:
  Items (start times and lengths; words, section names and notes; icons
  and thumbnails, each set apart by space) and Page (header, page numbers
  and dividers). Paper and colour sit under the page they change, with
  the page arrows; the zoom buttons float in the preview's corner. With no
  preview, paper and colour move into the Page card.
- **Tables in dialogs** are a `DataTable` (`table.slint`): headings fixed
  above rows that scroll, a set height so the dialog never changes size,
  dividers between headings that can be dragged, a gutter so the scroll
  bar never covers the last column, and rows that can open to show lines
  under them.
- **Font pickers** are a `FontPicker` (`font-picker.slint`): a select you
  can type into. Typing moves to the nearest font; closing the list
  (Return, Tab, a click elsewhere) chooses the font it is on; Escape
  doesn't.
- **Info bars.** A warning or an error about a field, a control or a
  dialog is an `InfoBar` (`widgets.slint`), as Fluent's InfoBar: a 1 px
  edge and a tint in the severity's colour (`caution-fill` and
  `caution-stroke` for a warning, `critical-…` for an error, `success-…`,
  or `info-fill` with the icon in the accent), the severity's Fluent icon
  (16 px), and the message in 13 px primary text that wraps rather than
  cutting short. An optional semibold title goes above it and an optional
  action link (a `Link`, a tab stop) below it, such as **Refresh from the
  Bible**. There is no close button: a bar goes when what it says stops
  being true. The exception is news rather than a standing fact (a service
  that was recovered): that bar is `dismissible`, with a close button. It
  sits directly under the control it is about, within its column. Screen readers hear one element, "Warning: …", a polite live
  region. Where one place can show either a warning or an error, both are
  bars, so it never switches between two styles. Bars say what to do next.
- **Bars never move the page while typing.** Choose per place: keep room
  for the bar (`keep-lines`, so it takes the same height whether shown or
  not: Shortcuts, the Bible panel, the prompt dialog, CCLI, Download a Bible,
  the libraries dialog, media times, a passage's reference), show it only
  when the field is left or Return is pressed (the verse order), or put it
  where it changes only on a deliberate choice and little sits below it
  (the font, a background video's times, a pack that can't be read).
- **Inline field messages** (`FieldMessage`) are for plain facts only: a
  grey line under a field, with no icon, in room kept for it, such as the
  theme an entry shows with. Never for a warning or an error.
- **Marks on items.** A library item or service entry with something
  wrong has a `ProblemMark` right after its title: Fluent's warning icon
  in `caution` (it shows, but not as meant) or its error icon in
  `critical` (it can't be shown, read or saved), with the whole message,
  and what to do, in its tooltip. The row's accessible description starts
  with the same message, since rows are not tab stops. Quiet facts, such
  as **Read-only** or where a search matched, stay as muted text.
- **Help tips.** See below.
- **Live and Preview.** Each slide's row header is filled with its
  section type's colour, in a shade that depends on the section's number
  (the colour itself, then lighter and darker in turn), so verse 1 and
  verse 3, or chorus 1 and chorus 2, can be told apart; the label on it is
  black or white, whichever reads. The header keeps its colour whichever
  slide is current. Live's current slide is marked in `on-air` (red),
  or `held` (amber) while blanked, Preview's in the accent: a tint across
  the row and a bar beside the header.
  The list the slide keys move has a 2 px accent border. Both lists keep
  their current slide in view, with a little context, instantly. The row
  header is as wide as the widest tag in the list (a Bible reference such
  as "119:176" shows whole).

## Help tips

Forms carry no grey sentences under their settings. Where a setting needs
more than its label, a `HelpButton` (in `widgets.slint`) sits right after
the label: a 20 px question mark in a circle (Fluent's `question_circle`,
16 px), muted until hovered. It opens Fluent's teaching tip: a `flyout` card
240 to 420 px wide (never wider than the window less 32 px) with the help,
a close button top-right and a beak pointing at the button. The tip goes
below the button, centred on it and kept 8 px inside the window, and flips
above when only above has room. A click anywhere else, Escape or the close
button closes it, and focus returns to the button; opening another closes
it, so one is open at a time. It fades in and grows from 96% out of its beak
(167 ms, decelerate); with reduced motion it only fades. The button is a tab
stop (Space or Return opens it), named "Help", with the help as its
accessible description, so a screen reader reads both.

Where it goes: `Row`, `Check`, `Card` and `DialogHeader` (or `DialogTitle`)
take a `help` property, as do the editor's and media details' fields. A
toolbar can carry one at 32 px with a tooltip of its own (`label`), as the
song editor's "How to type words" does.

When to use one, and when to keep text visible:

- **A help tip** for something non-obvious about one setting or field: what
  the off state does, where a value shows up, the codes a template takes, a
  setting's knock-on effects. Help about a whole card or dialog goes after
  its heading or title.
- **Nothing at all** when the help only restates the label. Cut it.
- **Visible text** for what the operator needs to see while working: a live
  example (the service name as typed, the footer preview), a status ("Shows
  with Opal Light (global level)", "Not in the order: V3"), an error, a
  warning before something that can't be undone, an empty state, a
  placeholder showing the format, and the command palette's prompts (it is
  driven by the keyboard). A wizard's questions (first-run setup) are its
  content, not help.

Write tips like any other copy: a sentence or two, plain words, what happens
rather than how it works.

**Placeholders** are used only where a field's format is not obvious, and
kept to two or three words: the format itself ("m:ss", "#rrggbb",
"YYYY-MM-DD", "host:port") or what an unlabelled search covers ("Search
songs", "Name or language"). Nothing in an empty field may look like a
value, so never an example value ("5:00", "Stage iPad", "Sermon") or a
default. None at all when it would only repeat the field's label. A
placeholder is never an instruction; that goes in a help tip. A live
example or result, such as the name a new service will get, is caption text under the
field (`TypeScale.caption` in `text-muted`), never a placeholder.

## Motion

`Motion` (in `opal-fluent`'s `theme.slint`) holds Fluent's timings: 83,
167 and 250 ms. Only pointer feedback and what shows where something came
from moves; the keyboard and the live output never wait for an animation.

| What | How |
|---|---|
| Pressing a button, rail or page item | Scales to 96% in 83 ms, back in 167 ms (decelerate) |
| Hover on buttons, tabs and links | The fill fades in 150 ms (`ease`); list rows change at once |
| The selection pill (rail, Settings, editor pages) | Travels to the new item, 250 ms, a spring with no bounce |
| A dialog opening | The dimming fades in 167 ms; the card fades and grows from 98% in 200 ms; it takes input at once, and closes at once |
| The toast | Rises 8 px and fades in, 200 ms; fades out in 120 ms |
| A help tip | Fades and grows from 96% out of its beak in 167 ms; closes at once |
| A service entry just added | Lit at once, held 150 ms, faded over 450 ms, and scrolled into view at once |
| The expand chevron | Turns in 150 ms |
| A splitter | Lights after 200 ms of hover (at once when pressed) |
| The docking preview | Slides between places in 120 ms |
| Slide changes, blanking, the On air badge, Preview to Live, keyboard selection, the palette, scrolling | Never animated |

The system's reduce-motion setting (and every screenshot) sets
`Motion.reduce`: nothing moves or grows, and fades shorten to 83 ms.

## Layout

- A 48 px **rail** on the left: the command palette at the top, then the
  modes (Prepare, Run), and the panel menu at the bottom.
- **Panels** sit on the gap colour with 4 px between them. Each tab shows its
  panel's icon and name; the showing tab has a filled chip and a short accent
  bar under it.
- A **toolbar** sits under each list (the service, the library, Preview and
  Live): icon buttons grouped by separators, with the main action last.
- The **status bar** holds a few short facts (library, theme, screen,
  remote access) and only turns red when something needs attention. Each
  is a button: the library lists the libraries and Library settings…, the
  theme opens the Themes tab, the screen lists the screens, and remote
  access opens its dialog.
- A dock's **tab strip** that is too narrow folds the tabs that aren't
  showing to their icons, then scrolls so that the showing tab, with its
  name, is always in view.
- The library's **Media and Presentations** tabs put their folders,
  types, tags, favourites and saved filters in a column beside the table,
  in a `SplitView` (below) whose width is remembered
  (`layout.set_editor_split` `library_folders`). Every library tab's
  controls row starts with **New**, then the search field, then the other
  buttons.
- **Right-click selects.** A right-click on a row (library, service,
  folders) chooses it first, then opens its menu after `Motion.menu-delay`
  (30 ms), so the row is drawn chosen first.
- Columns side by side in the editor window sit in a **`SplitView`** (in
  `widgets.slint`): a 1 px `divider` line, or none where a pane draws its own
  edge, with an 8 px grab area and the resize cursor. It lights in the accent
  (2 px) after 200 ms of hover, at once while dragged or focused, and never
  animates while dragged. One press takes hold of it and drags it, even when
  another control has the keyboard; the press also gives it the keyboard,
  without a focus ring until a key is pressed. Tab reaches it; the arrow
  keys move it 16 px (64 px with Shift), Home and End as far as the panes' minimums allow, and
  a double-click puts it back. One pane keeps its width as the window
  changes; each has a minimum (the theme inspector 340 px beside a 360 px
  canvas, the slide and its properties 240 px beside 300 px of words, a
  loop's preview 260 px beside 420 px of its items), and the window's
  minimum allows for them. Where it is goes through `layout.set_editor_split`
  and is remembered on the computer.

## Shared pickers

- **Numbers.** Every number is a `NumberField` (`widgets.slint`), Fluent's
  NumberBox: the value, with spin buttons one above the other at its right
  edge (hold one to keep stepping) and the unit after it. Whole numbers
  (a font size, a count) step by 1; everything else shows one decimal
  place and steps by 0.1.
- **Colour.** Every colour is a `ColourPicker` (`colour-picker.slint`): a
  wide swatch filled with the colour and showing it as #rrggbb, with a
  picker button at its right. It opens a flyout with a square of the
  hue's shades, a hue bar, the hex and the red, green and blue values,
  and **Select** and **Cancel** (and **None** where a colour may be left
  to the theme). Nothing changes until Select.
- **Font.** Every font is a `FontPicker` (`font-picker.slint`): a
  drop-down whose names are each drawn in their own font.
- **Tags.** Tags are a `TagsField` (`widgets.slint`): one field with a +
  button (Return adds too), and the tags added as pills under it, each
  with a × to take it off.

- **Anchor.** Where a cropped picture or video is held is one of nine
  positions, chosen in an `AnchorGrid` (`widgets.slint`): a 3 × 3 grid of
  cells with a dot each, the chosen one filled in the accent. Click a cell
  or use the arrow keys; the focus ring shows for the keyboard only. The
  theme editor and media details both use it.
- **Media.** A picture or video (a theme's background, the logo) is always
  chosen from the library's media in the `MediaPicker` dialog
  (`media-picker.slint`, in both windows): thumbnails in a grid, a search
  field, the Media tab's folders and tags on the left, and **Add media…**,
  which imports a file and chooses it. No file dialog opens first.
- **Galleries.** A row of choices (styles, themes, transitions) is drawn
  as Word draws its galleries: one frame holding as many tiles as fit,
  stretched to fill it, and a narrow column at its right with a chevron
  that shows every choice. There are no page arrows. In a ribbon it is a
  `Gallery` (`ribbon.slint`), whose chevron opens a ribbon flyout
  (`RibbonFlyouts`) drawn by the window with a `GalleryGrid` in it.
  Anywhere else it is a `GalleryPicker`, which drops its own flyout from
  the chevron: the choices under headings (`groups`), commands under them
  (`actions`, such as **Save as a new style set…**), and a search box only
  when asked for. Choosing a tile or a command, Escape or a click beside
  it closes it. A tile without a picture draws its name in its own look,
  ending in "…" when it is too long.

## Drag and drop

Inside the operator window only (Slint's `DragArea` and `DropArea`, in
`crates/opal-ui-slint/ui/drag.slint`); nothing is dragged in from the desktop or
out of the window. Every drag has a keyboard or menu alternative, and every
drop runs the same command those do.

- **What drags:** library rows (not themes and styles), the Bible panel's
  passage (by its heading or any verse), and service entries and headings.
  The source row dims while it is dragged, and a ghost with the item's kind icon and title follows the
  pointer 1:1.
- **Where it drops:** the service list, at a 2 px accent insertion line with
  a ring at its start, which only places what is dragged; Preview's slide
  list, with an accent tint and "Drop to preview"; Live's slide list, with
  a red (`on-air`) tint and "Drop to go live" (the Preview and Live
  pictures are never tinted, outlined or labelled, and aren't drop
  targets); and a folder (or "All media") in the Media and Presentations
  folders column, which fills with `drop-fill` and an accent border and moves the row there.
  Targets that can't take what is dragged stay plain.
- **Loops:** a picture, video, presentation, web page, countdown or slides
  (or a service entry of one) dragged over the middle half of a service
  entry a loop can show fills that row and says "Drop to make a loop with
  …"; over a loop it says "Drop to add to …". Dropping makes a loop of the
  two for this service only (`service.new_loop`), or adds to the loop
  (`service.add_to_loop`). Between rows it only places it. Library rows
  are never loop targets: a library loop is made by choosing several
  items and right-clicking (**New loop from N items**).
- **Backgrounds:** a picture, video or live feed dragged over the middle
  half of a song, slides, countdown or Bible passage in the service
  list fills that row like a theme drop and says "Drop to use as
  background"; its top and bottom quarters still place it in the running
  order. Over Preview's or Live's slide list, while they show any of
  those (a service entry, or an item shown straight from the library),
  the list splits into two zones: the top half keeps "Drop to preview" or
  "Drop to go live", the bottom half says "Drop to use as background" with the
  media icon. The zone under the pointer is tinted and outlined, with a
  filled pill; the other shows a hairline outline and a plain pill, so
  both choices read at once. When only one applies, it fills the list.
  For a service entry, the drop changes its background for this service
  only (`service.set_entry_background`, one step to undo). For an item
  shown straight from the library, it changes what is shown for now only,
  until something else is shown (`preview.set_background`,
  `live.set_background`); from Preview it goes live with it. Neither ever
  changes the library's item, and Preview and Live follow at once.
- **Motion:** the insertion line moves between gaps in 120 ms (decelerate)
  and the drop never waits for it; the ghost and target tints fade.
  `Motion.reduce` (the system's reduce-motion setting, and always for
  screenshots) stops the line moving and shortens the fades.
