# Themes

A **theme** sets how slides look: the background (a colour, picture,
video or live feed), where the words sit, their font, size and colour,
logos, and the transition between slides. Themes are kept in the **Themes** tab of the
library, with text styles.

One theme suits every shape of screen, because nothing in it is fixed in
pixels. Words that don’t fit carry
on onto more slides, and only a single line too long for the box shrinks.
A theme can keep the words the same size across a whole song so they don’t
jump between slides.

## The Themes tab

The **Themes** tab lists the library’s themes, each with a picture of a
song drawn with it, and its text styles. A pill beside a theme’s name says
when it is a default: **Songs and slides**, **Bible passages** or
**Everything**.

- **New** (the **+** button): **New theme** makes a plain theme; **New
  theme from** copies one of Opal’s ready-made themes (Evening, Plain,
  Flow, Paper, their Bible partners, or Lower Third) for you to change.
  **Import theme files…** brings in themes saved from OpenLP (`.otz`), and
  **Import Opal file…** themes from an Opal file.
- Right-click a theme (or press the Menu key) for **Edit**, **Rename…**,
  **Delete…**, **Use for**, **Duplicate**, **Export › Opal file…** and
  **Favourite**.
- **Use for** makes the theme the default for **Songs and slides**, for
  **Bible passages**, or for **Everything** (both). Choosing a ticked one
  again stops it being that default. Preview and Live change straight
  away, and **Settings › Songs** and **Settings › Bibles** show the same
  choice.
- **Delete…** asks first, and says what uses the theme: the songs and
  services that chose it, and whether it is a default. They use the next
  theme in line instead (see [Which theme wins](#which-theme-wins)), and
  **Undo** brings it back.
- Drag a theme onto a service item to give that item the theme, onto
  **Preview** to see what’s there with it, or onto **Live** to show it with
  the theme straight away. A theme dropped on Preview or Live lasts until
  something else is shown there; on a service item, it stays.

## Starter themes

Opal comes with ready-made themes in four pairs: **Evening**, **Plain**,
**Flow** and **Paper**, each with a matching Bible theme, plus **Lower
Third** for streaming. To add them to a library, open the
[command palette](main-window.md#finding-any-command)
(<kbd>Ctrl</kbd>+<kbd>K</kbd>) and run **Add starter themes**. Themes
imported from another app appear in the Themes tab too.

## Title slides and footers

A song can start with a **title slide**: its title, with its authors,
copyright and songbooks under it. Turn title slides on for every song in
**Settings › Songs**, or decide for one song in its
[details](song-editor.md#details). A theme draws the title slide with its
**cover** layout if it has one; otherwise the words go where the lyrics
usually go, and the copyright line is left off.

The copyright line under the words follows **Settings › Songs › Footer**
(see [Settings](settings-and-shortcuts.md#songs)), unless the theme has
wording of its own. Every song shows your church’s CCLI licence number
there once it is set in Settings, even a song without a CCLI number of its
own.

## Changing a theme

Double-click a theme in the **Themes** tab to open it in the editor. Its
**Theme** page shows the theme large, with a sample song, under a
ribbon.
**Use for**, beside its title, says what can choose it: **All** (as it
starts), **Bible**, **Countdown**, **Songs**, **Songs and presentations**
(custom slides) or **Presentations**. Only those items offer it in their
theme lists, and only a theme for them can be their default; something
that chose it before keeps it. A **Bible** theme’s Theme page and
thumbnail show John 3:16–17 instead of a song, with its reference and
footer. The Themes tab’s **Type** column shows each
theme’s use.

Every change shows straight away, but nothing is kept until you click
**Save**; **Cancel** discards them, and closing the editor with
changes asks first. **Undo** (<kbd>Ctrl</kbd>+<kbd>Z</kbd>, or
<kbd>Cmd</kbd>+<kbd>Z</kbd> on a Mac, the Edit menu, or the **Home**
tab) takes back your changes one at a time, and **Redo** puts them back.
Once saved, songs and slides using the theme, in Preview and Live too,
change with it.

The ribbon has these tabs:

- **Home**: **Undo** and **Redo**, the **Area** you’re changing, and its
  font, paragraph and text fitting.
- **Insert**: more areas for the slide.
- **Design**: the **Background**, its **Effects**, and the **Footer**. In a
  theme without a footer, **Footer** adds one along the bottom of the slide.
- **Transitions**: the change between slides.
- **Layout**: where the chosen area sits, and the safe area.
- **Bible**, for themes used for Bible passages: how Jesus’ words, section
  headings and footnotes look.
- **Song**, for themes used for songs: section labels.

A button with a small arrow opens a flyout under it with more settings;
click beside it, or press <kbd>Esc</kbd>, to close it. A dot beside a
button means its settings differ from how a new theme starts (the plain
theme **New theme** makes). In a narrow window the ribbon scrolls
sideways: use the trackpad or the arrows at its ends.

### Areas

A theme’s slide is made of areas: the **Body text**, the **Footer** (the
copyright line) and any you add. Choose one in **Area** (on the **Home**
and **Layout** tabs), or click it on the slide, and the other controls
change it.

The **Insert** tab adds an area:

- **Title**: the song’s or passage’s title.
- **Translation**: a song’s second language, when an arrangement shows
  one.
- **Slide number**, such as “2 / 5”.
- **Fixed words**: words of your own, the same on every slide. Type them
  in **Fixed words** on the **Home** tab.
- **Clock**: the time of day, for a stage display. The editor shows a
  sample time.
- **Next slide**: the next slide’s words, for a stage display.
- **Reference** and **Footnotes**, for Bible themes: the passage’s
  reference along the top, and its footnotes under the body text.
- **Logo** and **Picture**: a picture from the library’s media (see
  [Choosing a picture or video](#choosing-a-picture-or-video)). Move and
  size it on the **Layout** tab.

A theme has at most one area of each kind, except **Fixed words** and
**Picture**, which can be added more than once. Once a theme has
one, its button is turned off, and its tooltip says why.

**Remove**, under **Area**, takes away an area you added. The body text and
the footer always stay; turn the footer off with **Footer** on the
**Design** tab.

### Screen shapes

A theme has one layout, which suits every shape of screen. Under the slide
is the theme at **16:9** (most projectors and TVs). To check other screens,
click **+** and choose a shape (16:10, 4:3, 21:9, 32:9, 9:16 or 1:1), or
**Other shape…** to type one such as 5:4. Click a shape, or use the arrow
keys, to show it large; hover over one and click its **×**, or press
<kbd>Delete</kbd>, to take it away. The shapes you add are remembered on
this computer. A yellow dot marks a shape where the words would be smaller
than their smallest size, and a note above the slide says what to do.

### Text

The **Home** tab changes the chosen area’s words:

- **Font**: the **Font** (the theme’s own fonts, Opal’s, and the fonts on
  this computer), its size in points, its weight, *italic* and **Colour**.
  A point is measured on a screen 1080 pixels high, and the words grow and
  shrink with bigger and smaller screens. **Outline** and **Shadow** turn those on; the flyout beside
  them sets their width, colour, how far the shadow falls (**X offset** and
  **Y offset**) and how soft it is.
- **Paragraph**: how lines sit across the box (left, centre, right or
  justified) and up and down it (top, middle or bottom), and the line
  height. **Spacing** has line and letter spacing, and **Capitals** (as
  typed, all capitals or small capitals; the words themselves don’t
  change).
- **Text fitting**: words that don’t fit carry on onto more slides first,
  whatever the fitting. **Fixed** keeps the size; **Shrink** makes a line
  too long for the box smaller, down to the **Minimum** size; **Fill**
  makes the words as big as the box allows, up to the **Maximum** if you
  set one (both under **Fitting options**). **Same size on every slide**
  stops the size jumping between slides of a song.

A warning above the slide says when the font isn’t on this computer, so
Opal’s own font shows instead. Install the font, or choose another.

### Layout

Drag an area on the slide to move it, or its handles to resize it (the
arrow keys move it too, <kbd>Shift</kbd> further). A pink line shows when
it is centred. Or type where it goes on the **Layout** tab (**X**, **Y**,
**Width** and **Height**), as percentages. **Reset position** puts it
back where it started. An area near an edge stays by that edge on other
shapes of screen, and a centred one stays centred.

**Show the safe area** shows the part of the screen kept clear of its
edges, as set for the audience screen in
[Settings](settings-and-shortcuts.md#screens), or the usual broadcast
margin when none is set. **Keep inside the safe area** places the area
within it.

### Bible and Song tabs

The **Bible** tab has a group each for **Jesus’ words**, **Section
headings** and **Footnotes**. **Show** turns each on or off; when it’s off,
the group’s other settings stay in place but can’t be changed. Choose
their colour, weight, italic and, for headings, size, font and capitals.
**Rule** draws a short line above the footnotes. The sample is Mark
12:28–31, with a heading, Jesus’ words and two footnotes.

The **Song** tab’s **Section label** shows each section’s name, such as
“Verse 1” or “Chorus”, as the first line of every song slide. A section
that runs onto a second slide adds **Continued**, “(cont.)” as it starts.

### Colours

Every theme has six **theme colours**: background, text, subtle text,
accent, accent 2 and surface. **Colours** on the **Design** tab shows them;
change one and every part of the theme that uses it changes too. Choose a
**Palette** to change all six at once, or **Reset to the theme’s colours**
to go back. The theme colours also sit at the top of every colour picker in
the theme editor, so text, labels and shapes can follow them.

### Background

**Background** on the **Design** tab chooses what is behind the words:

- **Colour**: one colour.
- **Gradient**: colours blending into each other, in a straight line at any
  **Angle**, or **Radial**, round from a **Centre** you click. Add and
  remove colours, and slide each along the gradient.
- **Picture** or **Video**: choose one from the library’s media (see
  [Choosing a picture or video](#choosing-a-picture-or-video)). **Fill**
  covers the screen, cropping what doesn’t fit; **Fit** shows all of it;
  **Stretch** changes its shape to the screen’s. With **Fill**, the
  **Anchor** says which part stays on screen when it’s cropped: one of nine
  positions, from top left to bottom right.
- A video plays behind the words in the editor too, silently and going
  round, while you keep editing. **Playback** pauses it on its frame (and
  plays it on), with how far it has got beside it; it opens paused when
  your computer is set to reduce motion, and stops when the editor closes.
  **Start** and **End** choose the part of the video that plays, everywhere
  the theme is used, as minutes and seconds (`1:05.5`) or seconds. Leave
  **End** empty for the end of the clip. The end must come after the start,
  and a time past the end of the clip means its end. The theme’s picture in
  the Themes tab shows the frame at the start.
- **Live feed**: a camera or network stream from the library’s live feeds,
  behind the words wherever the theme is used. **Choose live feed…** picks
  it; **Fill**, **Fit** and **Stretch** work as for a picture. The editor
  shows the feed behind the words. If the
  camera isn’t connected or the stream can’t be reached, the **Colour**
  shows instead, with a line saying what to check.
- **None**: nothing, for keying the words over a camera.

With a picture or video, the **Colour** shows around it when it fits
inside the screen, and until it loads.

**Effects** blurs the background, or changes its **Brightness**,
**Contrast**, **Saturation** and **Greyscale**. The reset button at the
top of the **Background** flyout puts the background back as a new theme
has it; **Undo** takes it back in one step.

### Choosing a picture or video

Choosing a picture or video, for a theme or for the church logo in
Settings, opens the library’s media: pictures (or videos, each shown by a
frame from a little way in) as thumbnails, with a search box and the
folders and tags from the [Media tab](media-and-presentations.md). Click one and **Choose**, or
double-click it. **Add media…** brings a file from your computer into the
library (into the folder showing) and chooses it.

### Transition

The **Transitions** tab chooses the effect between slides from a gallery:
the arrows beside it page through the effects, and the last one shows them
all under headings (**Subtle**, **Movement**, **Shapes**, **Patterns** and
**Exciting**), with a search box. Rest the pointer on an effect for a
moment to see it play on the slide before choosing it. Set its **Duration** in seconds (to a tenth of a
second) and, for an effect that can go more than one way, its
**Direction**. **Preview** shows it on the slide as the audience screen
does.

| Effect | What it looks like |
|---|---|
| **Cut** | The new slide appears at once |
| **Fade** | The new slide fades in over the old one |
| **Through black** | The old slide fades to black, then the new one fades in |
| **Blur** | The old slide goes out of focus as the new one comes into focus |
| **Drop** | The new slide drops gently into place as it fades in, and the old one sinks away |
| **Fade & scale** | The new slide grows into place as it fades in, and the old one comes forward as it fades |
| **Rise** | The old slide rises out of its place as the new one rises into it, like lines of a song rolling on |
| **Reveal** | The old slide drifts away as it fades, and the new one drifts into place behind it: left, right, up or down |
| **Film dissolve** | A fade like film’s: light words stay bright through it, rather than dimming halfway |
| **Slide** | The old slide moves out as the new one moves in behind it, so the words never overlap |
| **Wipe** | A soft edge sweeps across the screen, uncovering the new slide |
| **Cover** | The new slide moves in over the old one, which stays still |
| **Uncover** | The old slide moves away, uncovering the new one behind it |
| **Split** | Two soft edges part from the middle (**Out**) or meet there (**In**), uncovering the new slide |
| **Zoom** | The old slide grows towards you (**In**) or shrinks away (**Out**) as it fades, and the new one settles into place |
| **Circle**, **Diamond**, **Box**, **Plus** | The shape opens from the middle (**Out**) or closes on it (**In**), uncovering the new slide |
| **Clock** | An edge sweeps round from the top like a clock’s hand |
| **Wedge** | Two edges sweep round from the top, one each way, and meet at the bottom |
| **Wheel** | Four edges sweep round like a wheel’s spokes |
| **Blinds** | Slats open, **Horizontal** or **Vertical** |
| **Checkerboard** | Squares open in two lots, one after the other |
| **Random bars** | Thin bars show a few at a time until all have |
| **Strips** | A stepped edge crosses from one corner to the one opposite |
| **Comb** | The new slide comes in as strips from both sides, like two combs meeting |
| **Newsflash** | The new slide spins in from the middle as it grows |
| **Dissolve** | The new slide shows through specks, a few at a time |
| **Flash** | The old slide flashes to white, and the new one comes out of it |
| **Ripple** | A ripple spreads from the middle, leaving the new slide |
| **Honeycomb** | The new slide shows through six-sided cells, a few at a time |
| **Glitter** | Small diamonds turn to the new slide in a wave across the screen |
| **Shred** | The new slide’s strips come in from above and below (**In**), or the old one’s leave (**Out**) |
| **Window** | The old slide parts in the middle and its halves move away |
| **Cube** | The two slides are faces of a cube that turns |
| **Flip** | The old slide turns over like a card, with the new one on its back |
| **Doors** | The old slide’s halves swing away like doors and the new one comes forward between them |
| **Pan** | The old slide moves out as the new one moves in behind it, with a soft join between them rather than an edge |
| **Ferris wheel** | The two slides ride a great wheel: the old one swings away round it as the new one swings in |
| **Conveyor** | The slides step back and travel along as on a conveyor belt, and the new one comes forward |
| **Gallery** | The slides hang side by side on a wall, and the view walks along it from one to the other |
| **Fly through** | The old slide flies out past you as the new one comes up from far away (**In**), or flies off into the distance as the new one comes in from behind you (**Out**) |

The footer (the copyright line) stays still while the slide changes: when
the next slide’s footer is different, it fades in over the old one as the
slide changes, taking just as long. Turn on **Animate footer** for it
to move and fade with the rest.

### Exporting and importing a theme

The theme editor’s **⋯** menu has **Export theme…**, which saves the theme
as an Opal file, and **Import theme from
file…**, which replaces the theme in the editor with one from a file (an
Opal file, or a theme from another app). Nothing is kept until you
**Save**.

## Which theme wins

Several places can choose a theme:

- **The default theme**, for songs and slides that don’t choose their own:
  **Opal Presenter › Settings… › Songs › Song and slide theme**.
- **The Bible theme**, for Bible passages: **Opal Presenter › Settings… ›
  Bibles › Bible theme**.
- **The service’s themes**, from **Themes for this service** in the
  Service panel.
- **The item’s own theme**.
- **An entry’s theme**, from its [properties](services.md#an-entrys-properties)
  in the service. It always wins.

### The theme level

**Opal Presenter › Settings… › Songs › Theme level** chooses whose
theme wins:

- **Item**: an item’s own theme wins, then its service’s theme, then the
  default theme.
- **Service**: a service’s theme wins over items’ own themes; without
  one, the default theme is used.
- **Global**: the default theme is used for everything, over services’ and
  items’ own themes.

Whatever the level, Bible passages use the Bible theme, and an entry given
its own theme in a service keeps it. Preview and Live change straight
away.

To see why a slide looks the way it does, look under **Theme** in an
entry’s properties in the service (**Shows with …**, and why), or at
**Formatting at the cursor** in the song editor, which lists the theme, master, style and
changes that set the words’ look.

## Text styles

A **text style** is a named set of formatting, such as a colour and italics
for a congregational response. Make one with **Themes › New › New text
style**. Its window shows a large preview under a ribbon: the font
(**Default** leaves the words’ own), the size as a percentage of the
theme’s, with **Larger** and **Smaller**, bold, italic, underline,
strikethrough, superscript and subscript (right-click one to set it
**Off**, which takes it away where the theme has it), the text colour and
a highlight. **Clear** takes everything off the style at once. Opal also
comes with six (Heading, Subheading, Speaker, Emphasis, Quote and Small
print), added with the starter themes. Use a style from the **Styles**
gallery on the song editor’s **Home** tab. Songs and
slides that use a style change when it does, and each keeps a copy so it
looks right in a library without the style.
