# Theme format

**Status:** draft, version 1 of the item format. Part of the
[library item format](library-item.md); a theme is an item of kind `theme`.
The Rust model is `crates/opal-model/src/theme/`, the schema is the
`themeContent` definition in
[`schemas/opal-item.v1.schema.json`](../../schemas/opal-item.v1.schema.json). Examples: [`opal-dark.opal`](../../schemas/examples/opal-dark.opal) (lyrics
over a video background), [`opal-light.opal`](../../schemas/examples/opal-light.opal)
(no masters, with a 4:3 layout) and
[`lower-third.opal`](../../schemas/examples/lower-third.opal) (a lower third for
streaming, with a portrait layout). [`welcome.opal`](../../schemas/examples/welcome.opal)
shows an item changing its theme.

A theme is how slides look: one layered theme system for themes and slide
layouts alike. It has **layers** (text placeholders, shapes, images, video and
groups), and **masters** (Lyrics, Title, Blank…) that add layers of their own.
A theme has one layout, which adapts to every aspect ratio. Items choose a
theme and may change it for the whole item, a section or a single slide.

Two rules hold throughout:

1. **Nothing is in pixels.** Layers are placed by constraints relative to the
   canvas or its safe area; font sizes are fractions of the canvas height; text
   outlines and shadows are fractions of the font size. A theme looks the same
   in proportion at 720p and at 4K, and works at any aspect ratio.
2. **Every level changes only what it sets.** A master or an item that sets
   a text colour leaves the size alone. Each property is resolved on its
   own, and Opal records which level set it.

## A theme item

```jsonc
{
  "format": "opal-item", "version": 1, "id": "0193…", "kind": "theme",
  "title": "Opal Dark",
  "core": {}, "metadata": {},
  "content": {
    "background": "#000000",
    "format": {"font": "Source Sans 3", "weight": 600, "size": 0.075},
    "fitting": {"mode": "shrink", "consistent": true},
    "transition": {"type": "fade", "duration": 0.6},
    "styleOverrides": {"0193…emphasis": {"color": "#FFD36E"}},
    "fonts": [{"family": "Source Sans 3", "faces": [{"asset": "blake3:…", "weight": 600}]}],
    "layers": [
      {"id": "background", "type": "video", "asset": "blake3:…", "focus": {"y": 0.35}}
    ],
    "masters": [
      {"id": "lyrics", "name": "Lyrics", "for": ["song", "slides"], "layers": [
        {"id": "lyrics", "type": "text", "placeholder": "lyrics",
         "frame": {"area": "safe", "x": {"size": 0.9, "max": {"h": 1.6}},
                   "y": {"anchor": "start", "start": 0.06, "size": 0.66}}}
      ]},
      {"id": "blank", "name": "Blank",
       "layerOverrides": {"background": {"filters": [{"type": "brightness", "amount": 0.4}]}}}
    ]
  },
  "styleFallbacks": {"0193…emphasis": {"name": "Emphasis", "i": true}},
  "assets": ["blake3:…", "blake3:…"]
}
```

## Content

| Field | Meaning |
|---|---|
| `for` | What may choose the theme: `bible` (Bible passages), `countdown`, `songs`, `songsAndPresentations` (songs and custom slides) or `presentations` (custom slides). Theme lists offer it only to those items, and it can only be their default; an item that chose it before keeps it. A `bible` theme's editor sample and thumbnail show a passage (John 3:16–17, with its reference and footer) instead of a song. Left out for everything (the default). |
| `palette` | The theme's [colours](#theme-colours): six named colours that its text, shapes and background can use by name. |
| `background` | The canvas colour under every layer (a hex colour or a [theme colour](#theme-colours) name). Default `#000000`; `#00000000` is transparent (for keying). |
| `format` | [Text formatting](#text-formatting) for every text layer. |
| `bible` | How [Bible passages' parts](#bible-passages-and-song-labels) look: Jesus' words, section headings and footnotes. |
| `song` | How songs' [section labels](#bible-passages-and-song-labels) look. |
| `fitting` | [Text fitting](#text-fitting) for every text layer. |
| `transition` | The [transition](#transitions) into each slide. |
| `styleOverrides` | The theme's changes to [reusable styles](#style-overrides), by style id. |
| `fonts` | The [font families](#fonts) the theme uses, with their files. |
| `layers` | Shared layers, on every master's slides, bottom first. |
| `masters` | The theme's [masters](#masters). A theme with none shows only its shared layers. |


All are optional. Every object here keeps fields it does not know and writes
them back, as everywhere in the item format.

## Layers

Every layer has:

| Field | Meaning |
|---|---|
| `id` | Letters, digits, `-` and `_`. **Unique across the whole theme** (shared layers, every master's layers and every group's children). |
| `type` | `text`, `shape`, `image`, `video` or `group`. A type Opal does not know is kept and not drawn. |
| `name` | For the theme editor. Optional. |
| `frame` | Where it goes ([frames](#frames)). Without one, it covers its area. |
| `z` | Stacking order: higher is drawn on top. Default 0. Layers with the same `z` keep their order in the file, the theme's shared layers before the master's. |
| `hidden` | Not drawn. Default `false`. Changes use it to remove a layer from some slides. |
| `opacity` | 0 to 1. Default 1. |
| `rotation` | Turned about the middle of its box, in degrees clockwise (-360 to 360). Default 0. |
| `blend` | `normal` (default), `multiply`, `screen`, `overlay`, `darken` or `lighten`. |
| `filters` | Effects, applied in order ([filters](#filters)). |
| `layers` | A group's layers, bottom first. |

and the properties of its type, below. Properties that do not apply to the
layer's type are kept but ignored.

A **group** places its layers inside its own box: their frames' area is the
group's box (and the safe area, inside a group, is the part of the group's box
that is in the output's safe area). A group's opacity, blend and filters apply
to the group as a whole.

## Frames

A frame places a layer with constraints on each axis, inside an area:

```jsonc
"frame": {
  "area": "safe",
  "x": {"anchor": "centre", "size": 0.9, "max": {"h": 1.6}},
  "y": {"anchor": "end", "end": 0.05, "size": 0.2},
  "aspect": 1
}
```

| Field | Meaning |
|---|---|
| `area` | `canvas` (default) or `safe`: the output's [safe area](#safe-areas). Inside a group, the group's box or its safe part. |
| `x`, `y` | The constraints across and down. |
| `aspect` | A fixed shape (width ÷ height) for images and logos: the largest box of that shape inside the one the axes give, placed by their anchors. |

Each axis has:

| Field | Meaning |
|---|---|
| `anchor` | `start` (left or top), `centre` (default), `end` (right or bottom) or `stretch`. |
| `start`, `end` | Margins that inset the area at each end. Default 0. May be negative to bleed past the area. |
| `size` | The box's length. Default: everything between the margins. Ignored by `stretch`. |
| `min`, `max` | Clamp the length (`min` wins if they conflict). |

The rule, per axis: the margins inset the area to an available span;
`stretch` fills it; `start`, `centre` and `end` put a box of `size` at its
start, centre or end. Without a size the box fills the span, so a frame that
sets nothing covers its area. `min` and `max` then clamp the length, and
`aspect` fits a box of that shape inside the result.

### Lengths

A length is never in pixels. It is either a bare number, a fraction of the
property's own basis, or an object that adds up fractions of several things:

| Key | Fraction of |
|---|---|
| `base` | the property's own basis (what a bare number means) |
| `w`, `h` | the canvas width, height |
| `min`, `max` | the canvas's shorter, longer side |

So `0.9` in `frame.x.size` is 90% of the area's width; `{"h": 0.12}` is 12% of
the canvas height whatever the axis (a square logo is `{"h": 0.12}` on both
axes); `{"min": 0.03}` is the same margin at every aspect ratio; and
`{"base": 1, "min": -0.08}` is the whole area less a margin. Unknown keys are
kept, count as 0 and are reported as warnings.

| Property | Basis of a bare number |
|---|---|
| `frame.x.*`, `frame.y.*` | the area's width (for `x`) or height (for `y`) |
| `format.size`, `fitting.min`, `fitting.max` | the canvas height |
| `radius`, `stroke.width`, a blur's `radius` | the canvas's shorter side |

Other relative values are plain numbers: outline width, shadow offsets and
blur are fractions of the font size; letter spacing is in ems; line height is
a multiple of the font size; gradient positions and focal points are
fractions of the box.

## Text placeholders

A `text` layer's `placeholder` says what fills it:

| Placeholder | Shows |
|---|---|
| `lyrics` | The slide's text in the main language. |
| `secondary` | The slide's text in the second language, when two are shown. |
| `title` | The item's title. |
| `copyright` | The [copyright footer](#the-copyright-footer): the title, authors, copyright and CCLI song number, and the church's CCLI licence number. Empty on a song's [cover slide](#cover-slides), unless the theme has a cover master. |
| `slide-number` | The slide's number, such as "3 / 7". |
| `custom` | Fixed words, from the layer's `text`. |
| `next` | The next slide's text (stage displays). |
| `clock` | The time of day, such as "10:42 am" (stage displays). |
| `reference` | A Bible passage's reference line, from the `bible_reference` [setting](settings.md). Empty for anything else. |
| `notes` | A presentation slide's speaker notes, with their bold, italic, underlined and struck-through words (stage displays). Empty for anything else. |
| `footnotes` | A Bible passage slide's footnotes, one a line, each after its raised letter, under a short rule when the theme's footnotes have one. Empty for anything else. |

A passage shown with a theme that has no `reference` area puts the
reference line first in the footer. With no `footnotes` area, the
footnotes follow the body text in the `lyrics` area, at 60% of its size.

Its `format` and `fitting` are the base its text's [styles and run
marks](library-item.md#reusable-styles) sit on.

### Text formatting

| Field | Meaning | Default |
|---|---|---|
| `font` | A font family. Opal tries the theme's fallbacks for it, then its own bundled fonts. | Opal's bundled sans-serif |
| `weight` | 1 to 1000 (400 regular, 700 bold). A run marked bold is drawn at least at 700, one marked not bold at 400. The theme editor offers the weights the font has; a font with one weight is offered Regular and Bold, Bold drawn by thickening the letters. | 400 |
| `italic` | Italic. | `false` |
| `size` | Font size, a [length](#lengths) (a bare number is a fraction of the canvas height; `{"min": 0.07}` suits portrait screens too). | 0.075 |
| `color` | `#RRGGBB` or `#RRGGBBAA`. | `#FFFFFF` |
| `highlight` | A colour behind the text. | none |
| `underline`, `strikethrough` | A line under or through the words. Runs change them with their `u` and `s` marks. | `false` |
| `lineHeight` | Distance between baselines, a multiple of the font size. | 1.2 |
| `letterSpacing` | Extra space between letters, in ems. | 0 |
| `align` | `start`, `centre`, `end` or `justify`. | `centre` |
| `verticalAlign` | `start`, `centre` or `end`. | `centre` |
| `caps` | `all` (all capitals), `small` (small capitals) or `none`. Drawing only; the words are not changed. Small capitals come from the font's `smcp` feature, or are capitals drawn smaller when it has none. Runs change it with their `caps` mark. | `none` |
| `position` | `normal`, `super` (superscript: smaller and raised) or `sub` (subscript: smaller and lowered), for every run that doesn't set its own with its `sup` or `sub` mark. | `normal` |
| `outline` | `{"width", "color"}`: width a fraction of the font size. The outline is drawn centred on the letters' edges, under the fill, so half its width shows outside them. | none (width 0; colour black) |
| `shadow` | `{"color", "x", "y", "blur"}`: offsets and blur fractions of the font size. A transparent colour turns it off. | none; when given, `#000000B3`, 0.04, 0.04, 0.06 |

Fields Opal does not know are kept as they are, in `format` as everywhere
else. The theme editor shows letter spacing as a percentage of the font
size (stored in ems: 5 % is `0.05`) and line spacing as a multiple (×).

Outline and shadow stay in proportion when text is fitted smaller, when a
run is a different size, and at every output size.

### Text fitting

| Field | Meaning | Default |
|---|---|---|
| `mode` | `fixed` (always the set size; text that does not fit is clipped), `shrink` (smaller when it would not fit) or `fill` (as large as fits, up to `max`). | `shrink` |
| `min` | The smallest the font may become (like `format.size`). Text that still does not fit is clipped to the box. | 0.025 |
| `max` | The largest `fill` may make it. | no limit but the box |
| `consistent` | One size for every slide of the item: the size the slide needing the smallest would get. | `false` |
| `balance` | Even out wrapped lines rather than filling each line first. | `false` |
| `group` | Placeholders with the same group name are fitted together, scaled by the factor the tightest needs, so the main and second language keep their relative sizes. | none |

Author line breaks are always kept: fitting only changes the size and where
long lines wrap.

### The copyright footer

A `copyright` placeholder is filled in from the item and the church's CCLI
licence number:

| Field | From |
|---|---|
| `title` | the item's title |
| `authors` | every author, in order, each once, joined with commas |
| `words`, `music`, `translation` | the authors with that role (`words-and-music` counts for both) |
| `copyright` | the song's copyright, as written |
| `ccli` | the song's CCLI number |
| `songbook` | each songbook the song is in, with its entry (`Hymns 103`), joined with commas |
| `licence` | the church's CCLI licence number, for songs with a CCLI number |

Without `text`, the placeholder uses the computer's footer template
(`song_footer` in [settings](settings.md#songs), Settings › Songs ›
Footer); without that either, Opal's default template in the interface
language (`theme-footer-template`: the title in quotes, the authors, the
copyright, and `CCLI song {ccli} · CCLI licence {licence}`). All three are
templates, filled in the same way: fields in braces (`“{title}” words by
{words}`) and lines separated by `\n`. A line's parts are separated by ` · `,
` | `, ` • `, ` – `, ` — ` or ` / `; a field with nothing to show is left out
with its part of the line and the separator before it, so `CCLI song {ccli} ·
CCLI licence {licence}` reads `CCLI song 22025` without a licence number. A
line whose fields all have nothing to show is left out; a line of plain words
stays. `{{` and `}}` are literal braces; unknown fields are left as written.

The licence number is never stored in items, packs or the library
manifest. It is a setting on each computer, kept in `settings.json`, and
handed to layout with the item.

## Cover slides

A song can be shown with a cover slide before its words: its title, then
smaller lines for its authors, copyright and songbooks (those it has). The
computer's setting (`song_cover` in [settings](settings.md#songs)) decides,
unless the song says (`content.cover` in
[songs](library-item.md#songs)). The slide is made when the song is shown and
never stored. Its section is `opal-cover`, which no section of the song's
uses, so the item's changes for sections and slides never reach it.

A theme draws the cover slide with its **cover master**, the master whose
`id` is `cover`, when it has one: its `title`, `copyright` and other
placeholders fill in as on any slide, and its `lyrics` placeholder, if it
has one, shows the cover's lines. The cover master wins over a master the
item's changes name, and is never chosen for other slides unless it is the
theme's only master. A theme without one draws the cover slide with the
master the song would use: the lines in the lyrics placeholder (the title
at the placeholder's size, the rest at half), and `copyright` placeholders
left empty. The cover slide is never
split and keeps its own text size when the theme shares one size across
the song.

```jsonc
{"id": "cover", "name": "Cover", "layers": [
  {"id": "cover-title", "type": "text", "placeholder": "title",
   "frame": {"area": "safe", "y": {"anchor": "centre", "size": 0.3}},
   "format": {"size": 0.1, "weight": 700}},
  {"id": "cover-footer", "type": "text", "placeholder": "copyright",
   "frame": {"area": "safe", "y": {"anchor": "end", "size": 0.2}}}
]}
```

## Shapes

A `shape` layer fills its box with `shape`:

| Field | Meaning |
|---|---|
| `shape` | `rectangle` (default), `rounded-rectangle`, `ellipse` or `line` (from the box's top-left to its bottom-right corner: give the box no height for a horizontal rule). |
| `radius` | A `rounded-rectangle`'s corner radius, a length (bare: the canvas's shorter side), at most half the box's shorter side. |
| `fill` | A paint. None by default. |
| `stroke` | `{"width", "paint"}`: width a length (bare: the canvas's shorter side; default 0.005), paint default white. |

A **paint** is a colour (`"#2F6F73"`) or a gradient:

```jsonc
{"type": "linear", "angle": 90, "stops": [{"at": 0, "color": "#2F6F73"}, {"at": 1, "color": "#8FC1B5"}]}
{"type": "radial", "centre": {"x": 0.5, "y": 0.3}, "radius": 1, "stops": […]}
```

A linear gradient's `angle` is in degrees clockwise from pointing up (90 runs
left to right, 180, the default, top to bottom); its first and last stops land
on opposite corners of the box. A radial gradient's `centre` is a fraction of
the box (default the middle) and its `radius` a fraction of the distance to the
box's farthest corner (default 1). A gradient needs at least two stops.

A background gradient may also carry an optional `animation`:

```jsonc
"animation": {"effect": "wave", "duration": 12}
```

- `effect`: `wave` (undulating waves), `flow` (currents drifting along the
  gradient), `swirl` (slow swirls) or `pulse` (soft pulsing clouds). Unknown
  effects are kept, warned about and shown as
  `wave`.
- `duration`: seconds for one seamless cycle (greater than 0; default 12).

## Images and video

| Field | Meaning | Default |
|---|---|---|
| `asset` | The file, from the library's assets. It must also be in the item's `assets`. | |
| `assetName` | What the file is called, as it was chosen (the media item's title), for the editors to show. Optional; without it they name the file's type. | |
| `fit` | `cover` (fill the box, cropping), `contain` (show all of it, centred) or `stretch`. | `cover` |
| `focus` | `{"x", "y"}`: the point to keep in view when cropping, as fractions of the picture from its top left. | the middle |
| `loop` | Video: start again at the end. | `true` |
| `muted` | Video: no sound. | `true` |
| `start` | Video: where the part that plays begins, in seconds from the clip's start. | the clip's start |
| `end` | Video: where the part that plays ends, in seconds from the clip's start. | the clip's end |
| `device` | Live feed: instead of `asset`, a camera or capture device, by the name the computer lists it under (as a [live feed](library-item.md#live-feeds) names it). Each computer finds its own device by this name. | |
| `url` | Live feed: instead of `asset`, a network stream's address, as a live feed's. | |

**The part that plays.** A video plays from `start` to `end`, and with `loop`
goes round inside that part. A `start` past the clip's end plays only its last
moment; an `end` past the clip's end is its end; an `end` that isn't after
`start` is ignored (the clip plays to its end). Thumbnails and screenshots show
the frame at `start`.

**Live feeds.** A video layer with a `device` or `url` instead of an `asset`
shows a live feed: what the camera, capture device or stream shows now,
fitted as a video is. It has no part that plays, no loop and no sound.
Where the device or stream can't be opened, the layer shows nothing and the
background colour shows through. A video layer needs one of `asset`,
`device` or `url`.

**Cropping.** `cover` draws the largest part of the picture with the box's
shape, centred on the focal point as far as the picture's edges allow. The
crop always contains the focal point.

## Filters

Each filter is `{"type", …}`. The renderer applies them in order to the
layer's pixels; unknown types are kept and skipped.

| Type | Fields | Default |
|---|---|---|
| `blur` | `radius`: a length (bare: the canvas's shorter side). | 0.01 |
| `brightness`, `contrast`, `saturation` | `amount`: 1 leaves the layer as it is, 0 is black, flat grey or no colour. | 1 |
| `tint` | `color`, `amount` (0 none to 1 full). A tint without a colour is skipped. | 0.5 |
| `greyscale` | `amount`: 0 none to 1 full. | 1 |
| `vignette` | `amount` (darkness at the corners), `size` (how much, from the centre, is left clear, 0 to 1). | 0.5, 0.5 |
| `noise` | `amount`: 0 none to 1 full film grain. | 0.25 |

## Masters

A master is a layout within the theme:

| Field | Meaning |
|---|---|
| `id` | Letters, digits, `-` and `_`, unique within the theme (`lyrics`, `title`, `blank`). |
| `name` | Its name in the theme editor. |
| `for` | Kinds of item that use it unless they choose another (`["song", "slides"]`). |
| `background`, `format`, `fitting`, `transition` | Defaults for its slides, over the theme's. |
| `layers` | Its own layers, drawn over the theme's shared layers. |
| `layerOverrides` | Changes to the theme's shared layers on its slides, by layer id: the same properties a layer has (not `id`, `type` or `layers`). |

**Choosing a master.** A slide uses the master its slide's, section's or
item's changes name (highest first; a name the theme does not have is
ignored), or else the first master whose `for` lists the item's kind, or else
the first master. A theme with no masters shows its shared layers alone.


## Items' changes

An item chooses a theme with `theme.ref` and changes it with
`theme.overrides`:

```jsonc
"theme": {
  "ref": "0193…",
  "overrides": {
    "master": "lyrics",
    "background": {"kind": "colour", "color": "#101820"},
    "footer": false,
    "transition": {"type": "slide", "duration": 0.4},
    "layers": {"lyrics": {"format": {"weight": 600}}},
    "sections": {
      "wifi": {
        "layers": {"logo": {"hidden": true}},
        "slides": {"0": {"transition": {"type": "cut"},
                         "layers": {"lyrics": {"format": {"size": 0.06}}}}}
      }
    }
  }
}
```

Each level (the item, a section by section id, and a slide of a section by its
index from 0, written as a string with no leading zeros) can set:

- `master`: the master to use;
- `background`: the background, below;
- `footer`: `false` hides every `copyright` placeholder (the footer) on
  its slides, `true` shows them again under a level that hid them;
- `transition`: the transition into its slides;
- `layers`: changes to layers by id, with any layer property except `id`,
  `type` and `layers`.

The `background` is an object whose members each come from the highest
level that sets them (a slide that sets only `fit` keeps the picture its
section chose):

| Member | Meaning |
|---|---|
| `kind` | `colour`, `gradient`, `picture`, `video`, `feed` (a live feed) or `transparent`. With a kind, the background becomes that kind for the level's slides, as the theme editor makes a theme's: a colour removes the theme's background layer, and a gradient, picture, video or live feed replaces it (or is added under every other layer). Without one, the other members change the theme's own background. |
| `color` | The canvas colour (and what shows around a picture that fits inside the screen). |
| `gradient` | A gradient, as for a shape's fill. |
| `asset` | A picture or video; it must also be in the item's `assets`. |
| `assetName` | What the picture or video is called, as for image layers. |
| `device`, `url` | A live feed's camera or stream, as for video layers. A level that sets one takes the other away. |
| `fit`, `focus` | How a picture or video fills the screen, as for image layers. |
| `start`, `end` | The part of a video that plays, in seconds, as for video layers. `null` takes the level's part away (the whole clip plays). |
| `filters` | [Effects](#filters) on the background layer, in order. |

```jsonc
"sections": {"v1": {"slides": {"1": {
  "background": {"kind": "picture", "asset": "blake3:…", "fit": "cover",
                 "filters": [{"type": "brightness", "amount": 0.7}]}
}}}}
```

The song and slides editor makes these changes a property at a time
(`editor.change_slide`), for one slide, a section or the whole item, and
takes them away, a group of them (`editor.reset_group`) or all of them
(`editor.reset_slide`). Taking a property away at a level
also takes it away from the levels under it.

Changes cannot add or remove layers; `hidden` takes a layer off some slides.
Media changed by an item (a different background video, say) must be in the
item's own `assets`. A change to a layer or master the theme does not have
does nothing, and Opal warns about it.

### How changes merge

- A property a level sets replaces the one below it; a property it leaves out
  (or writes as `null`) is untouched.
- Objects that group properties (`frame`, `frame.x`, `frame.y`, `format`,
  `format.outline`, `format.shadow`, `fitting`, `stroke`, and an item's
  `background`) merge member by member, so a change to `format.size` keeps
  the colour from below.
- Everything else is one value and replaces whole: numbers, strings, lengths
  (`{"h": 0.1}` replaces `{"w": 0.2}`, it is not added to it), paints and
  gradients, focal points, transitions and the filter list.
- Unknown fields replace by key.

### Resolution order

A layer's properties are resolved lowest first:

1. Opal's defaults (the tables above).
2. The theme's `format` and `fitting` (text layers).
3. The master's `format` and `fitting` (text layers).
4. The layer as the theme or master defines it.
5. The master's `layerOverrides` for it (shared layers only).
6. The item's change, then the section's, then the slide's.

Before all of these, [the rule](#which-theme-applies) has picked the theme.
A text run's formatting then continues, as in [reusable
styles](library-item.md#reusable-styles): the run's style (from the library,
or only if the library does not have it, the item's snapshot), the theme's
override for that style, and the run's own marks, highest last.

## Which theme applies

One rule picks the theme for whatever is shown, highest first:

- **Songs, slides and everything else:** the service entry's own theme
  (chosen for that entry in a service), the item's own theme
  (`theme.ref`), the service's theme, the library's default theme, then
  Opal's built-in theme.
- **Bible passages:** the entry's own theme, the passage's own theme, the
  service's Bible theme, the library's Bible theme, then as for
  everything else (the service's theme, the library's default, Opal's
  built-in).

### The theme level

Each computer has a theme level (`settings.set_theme_level`, kept in its
`settings.json`, never in a library) that leaves themes out of the rule:

| Level | Songs, slides and everything else | Bible passages |
|---|---|---|
| `item` (the default) | entry, item, service, default | entry, passage, service Bible, library Bible, service, default |
| `service` | entry, service, default | entry, service Bible, library Bible, service, default |
| `global` | entry, default | entry, library Bible, default |

Two themes apply at every level: an entry's own theme, and the library's
Bible theme for passages. At global level the service's Bible theme is left
out with the service's other theme.

Changing the level shows Preview and Live again at once with the themes it
picks, on the same slides. The service's details name the level when it
is why a theme shows: “Shows with Opal Dark (global level)”.

The library's default and Bible themes are in its manifest
(`"themes": {"default": …, "bible": …}`); services (M4) carry their own
theme and Bible theme. A theme the library does not have is skipped, and
the next in the rule is used (the interface says which were skipped). An
output with a theme of its own, such as a stage display, uses it whatever the
rule says.

An item's `theme.overrides` change whichever theme the rule picked.

## Transitions

```jsonc
"transition": {"type": "slide", "duration": 0.4, "direction": "left"}
```

| Field | Meaning |
|---|---|
| `type` | `cut`, `fade`, `through-black` (the old slide fades to black, then the new one fades in), `blur-in` (the old slide goes out of focus as the new one comes into focus), `drop-in` (it drops a little way into place as it fades in), `fade-and-scale` (it grows into place as it fades in), `rise` (the old slide rises out of its place as the new one rises into it), `reveal` (the old slide drifts away as it fades, and the new one drifts into place behind it), `film-dissolve` (a fade in which bright parts stay bright, as on film), `slide` (the new slide moves in as the old one moves out ahead of it), `wipe` (a soft edge sweeps across, uncovering the new slide), `cover` (the new slide moves in over the old one), `uncover` (the old slide moves away from over the new one), `split` (two soft edges part from the middle or meet there, uncovering the new slide), `zoom` (the old slide grows or shrinks away as it fades and the new one settles into place), `circle`, `diamond`, `box` or `plus` (the shape opens from the middle or closes on it, uncovering the new slide), `clock` (an edge sweeps round from the top), `wedge` (two edges sweep round from the top, one each way), `wheel` (four edges sweep round like spokes), `blinds` (slats open), `checkerboard` (squares open in two lots), `bars` (thin bars show a few at a time), `strips` (a stepped edge crosses from one corner to the one opposite), `comb` (the new slide comes in as strips from both sides), `newsflash` (the new slide spins in from the middle as it grows), `dissolve` (the new slide shows through specks, a few at a time), `flash` (the old slide flashes to white and the new one comes out of it), `ripple` (a ripple spreads from the middle, leaving the new slide), `honeycomb` (the new slide shows through six-sided cells), `glitter` (small diamonds turn to the new slide in a wave), `shred` (the new slide’s strips come in from above and below, or the old one’s leave) `window` (the old slide parts in the middle and its halves move away), `cube` (the two slides are faces of a cube that turns), `flip` (the old slide turns over like a card, with the new one on its back), `doors` (the old slide’s halves swing away like doors and the new one comes forward between them), `pan` (the old slide moves out as the new one moves in, with a soft join between them), `ferris-wheel` (the two slides ride a great wheel), `conveyor` (the slides step back and travel along as on a belt), `gallery` (the slides hang side by side on a wall that is walked along) or `fly-through` (the old slide flies past the viewer or off into the distance as the new one comes from the other way). Types Opal does not know are shown as a fade. |
| `duration` | Seconds, to one decimal place. Default 0.5 (a cut is always 0). |
| `direction` | `left` (default), `right`, `up` or `down` for `slide`, `reveal`, `wipe`, `cover`, `uncover`, `glitter`, `cube`, `flip`, `pan`, `ferris-wheel`, `conveyor` and `gallery`: the way the slides, the edge or the wave move, or the cube, card or wheel turns. `in` (default) or `out` for `zoom`, `shred` and `fly-through`. `out` (default: from the middle) or `in` for `split`, `circle`, `diamond`, `box` and `plus`. `horizontal` (default) or `vertical` for `blinds`, `checkerboard`, `bars`, `comb` and `window`: the way the slats and bars lie, the squares open, the strips move, or the line the window parts along. `vertical` (default) or `horizontal` for `doors`: the line the doors meet along. `down-right` (default), `down-left`, `up-right` or `up-left` for `strips`: the corner the edge crosses to. One that isn’t the type’s own is ignored. |
| `animateFooter` | `true` for the footer (the `copyright` placeholder) to take part in the transition as the rest of the slide does. Absent or `false` (the default): it shows the new slide's footer at once and stays still while the words and background change. |

The transition into a slide comes from, highest first: the slide's change, the
section's, the item's, the master, the theme, then Opal's default (a 0.5
second fade). A level's transition replaces the one below whole. A service
entry's own `transition` is above all of these for its slides.

## Fonts

```jsonc
"fonts": [
  {"family": "Source Sans 3",
   "faces": [{"asset": "blake3:…", "weight": 600, "italic": false, "embeddable": true}],
   "fallbacks": ["Noto Sans"]}
]
```

A theme that uses a font outside Opal's bundled set keeps the font files as
assets. Text formatting names
fonts by `family` only; the files are found through this list.

| Field | Meaning |
|---|---|
| `family` | The family name formatting uses. Compared ignoring case. |
| `faces` | One per file: `asset`, `weight` (default 400), `italic` (default `false`), and `embeddable`, whether the font's licence allows embedding it, as the file said when it was added (left out when unknown). |
| `fallbacks` | Families to try, in order, before Opal's bundled fonts, when the family cannot be used or lacks a letter. |

Exporting a theme warns when a face's `embeddable` is `false`. Every face's
asset must also be in the item's `assets`.

## Style overrides

`styleOverrides` maps a style id to marks (the same marks runs use). Where a
run uses that style, the theme's marks win over the style's, and the run's
own marks win over both. A theme keeps snapshots of the styles it overrides
in its `styleFallbacks`, so the theme editor can name them on a computer whose
library does not have them.

## Safe areas

Each output has its own safe area: insets from each edge, top and bottom as
fractions of the canvas height and left and right of its width.
Broadcast title safe is 5% on each edge (90% of each dimension) and action
safe 3.5%. Frames with `"area": "safe"` are placed inside it. Insets are
clamped to 0..1, and opposite insets that add up to more than the whole side
are scaled down so the safe area is empty rather than inside out. Outputs and
their safe areas are configured on the computer, not in themes.

## Stage displays

An output can be a stage display (`output.set_stage`): it shows the live
slide with its chords above the words, the next slide, the item's title and
the time. It uses the output's own theme
(`output.set_theme`) if it has one; otherwise Opal's stage theme
(`ThemeContent::stage`): large left-aligned lyrics, the next slide in grey
below, the title top left and a gold clock top right. Any theme can be
used as a stage theme by giving it `next` and `clock` placeholders.

## Managing themes

Themes are listed in the library's Themes tab with a thumbnail of each,
drawn by the renderer: the first slide of a sample song at 16:9, or of a
sample passage for a [Bible theme](#content). New
themes are a copy of a starter theme or a plain one
(`library.new_theme`); a copy of a theme (`library.duplicate_item`) is
the library's own, without the starter mark. `library.rename_item` changes
a title and nothing else, so everything that uses the theme keeps using
it. `library.theme_usage` lists what uses a theme (the library's default
or Bible theme, items' own themes, services' themes and their entries'),
which the interface shows before a theme is deleted; a deleted theme is
skipped by [the rule](#which-theme-applies) like any theme the library
lacks. `preview.set_theme` and `live.set_theme` show what Preview or Live
holds with a theme for now, ahead of the rule, until something else is
shown. OpenLP theme files (`.otz`) import as Opal themes (`library.import`).

## Bible passages and song labels

`bible` and `song` say how a theme shows the parts of a passage and a
song's section labels:

```jsonc
"bible": {
  "wordsOfJesus": {"color": "accent2"},
  "headings": {"color": "accent", "weight": 600, "caps": "all", "size": {"min": 0.04}},
  "footnotes": {"color": "subtle", "rule": true}
},
"song": {
  "sectionLabel": {"show": true, "color": "accent", "caps": "all", "continued": "(cont.)"}
}
```

Each part takes `show`, `color`, `weight`, `italic`, `size` (a
[length](#lengths) like `format.size`, which shrinks with the body text
when it is fitted), `font` and `caps`. Footnotes also take `rule` (a short
line above them, default `true`), and section labels `continued` (what
follows the label on the second and later slides of a section, default
`(cont.)`; empty for nothing). An unset field takes the body text's value.

- `wordsOfJesus` is shown by default; without a colour the words are drawn
  as the body text. Off, they are drawn as the body text.
- `headings` and `footnotes` are shown by default. Off, they (and the
  footnotes' callers) are left out.
- `sectionLabel` is hidden by default. On, every song slide starts with
  its section's label ("Verse 1", "Chorus") as the first line of the body
  text. Custom slides, passages and the second language aren't labelled.

## Theme colours

`palette` names six colours:

| Key | Used for |
|---|---|
| `background` | The background, or a gradient's main colour. |
| `text` | The words. |
| `subtle` | Footers, second languages and footnotes. |
| `accent` | Section labels, references and headings. |
| `accent2` | A second accent, such as Jesus' words. |
| `surface` | Panels and bands behind text. |

Each is a hex colour (`#RRGGBB` or `#RRGGBBAA`). Wherever the format takes a
colour (`color`, `background`, `fill`, `highlight`, gradient stops, run
marks, the Bible and song looks, and text styles used in the theme), it may
instead give one of these keys, such as `"color": "accent"`. The key is
resolved when the theme is drawn, so changing the palette changes every
place that uses it. A key the palette leaves out falls back to `text`, then
to white. A theme without a palette treats every key that way; Opal's
editor gives new themes the default palette (black, white, grey, light grey,
coral, near black).

When a theme with a palette is given a plain hex background in the editor,
Opal stores it as `palette.background` and the content's `background` as
`"background"`, so the two stay linked.

## Starter themes

Opal has eight ready-made themes in four pairs, one for songs and
presentations and one for the Bible, plus Lower Third. They are kept as
canonical theme items in `crates/opal-model/themes/` and built into Opal
(`opal_model::theme::starters`):

| Theme | Look |
|---|---|
| Evening, Evening Bible | White text over a deep blue glow; soft blue labels and coral Jesus' words. The default for new libraries. |
| Plain, Plain Bible | White text on black. Plain Bible is the default Bible theme. |
| Flow | Dark text over a slowly moving lilac gradient. |
| Paper | Bold serif text on warm white, with a fine grain. |
| Lower Third | Lyrics in a rounded panel along the bottom, over a transparent background, for streaming and key outputs. |

Each pair shares a palette. The song themes (`for: songsAndPresentations`)
label song sections in the accent colour; the Bible themes (`for: bible`)
put the reference at the top and the footnotes in their own area under a
rule. Sizes use `{"min": …}` lengths, so one layout suits wide, 4:3 and
portrait screens. Every starter's text passes 4.5:1 contrast against every
part of its background (a test checks this).

They use only the fonts Opal bundles and no images, so they need no
assets. Each has a fixed id (adding them twice adds
nothing) and `"opal:starter": true` in its metadata.
`library.add_starter_themes` adds the ones a library lacks and makes Evening
the default if the library has none, and Plain Bible the Bible default if it
has none. A library always keeps at least one Bible theme: deleting the last
one is refused (`last_bible_theme`). The rest can be changed or deleted.

### Starter text styles

Six text styles come with Opal too, in `crates/opal-model/styles/`:
Heading, Subheading, Speaker (in the accent colour), Emphasis, Quote and
Small print. `library.add_starter_styles` adds the ones a library lacks.

## What Opal draws so far

Opal 0.1 draws themes as specified here, except:

- filters on layers above the first text layer are not drawn yet (filters on
  layers below it, such as a darkened background image, are);
- a video layer plays only as the theme's background: the lowest visible
  video layer below the text plays full screen behind the layers above it
  (looping and silent unless the layer says otherwise), in copies of Opal
  built with video playback, filling the screen as its `fit` and `focus`
  say (`contain` shows the theme's `background` colour around it). Its
  own frame and filters are not used yet, and other video layers draw
  nothing. An item's own background video plays when the whole item
  chooses it; a video chosen for one section or slide is not played.

## Changing a theme a property at a time

Besides saving a whole theme item (`library.save_item`, which is how the
theme editor's Save writes its changes), three commands change one part of
a saved theme, each saved at once and undone on its own, for assistants
through MCP:

- `theme.change` changes the theme's own `bible` mark, `background` (the
  canvas colour), `format`, `fitting` and `transition`;
- `theme.change_layer` changes one layer by its id, wherever it is (a
  shared layer, a master's, or inside a group);
- `theme.set_background` makes the background a colour, a gradient, a
  picture, a video, a live feed (`device` or `url`) or transparent.

Changes are written as [items' changes](#how-changes-merge) are, with one
difference: `null` **removes** a property, so the layer follows the theme
(or Opal's default) again, and a group left empty is removed. A change
cannot touch `id`, `type` or `layers`, and a theme that would no longer
validate is refused.

**The background.** A theme's background is its `background` colour and,
for a gradient, picture or video, its lowest shared layer when that is a
shape with a fill, an image or a video (or live feed) with no frame
(covering the canvas). `theme.set_background` changes that layer in place, keeping its
id, name, opacity and filters (so masters' changes to it still apply), or adds one at the bottom with the id `background`. A
colour or transparent background removes the layer and every change to it.
The item's `assets` are brought up to date.

## Validation

As for all items, loading needs only the right shape and validation reports
the rest. **Errors:** duplicate or malformed layer and master ids, numbers out
of range (opacity above 1, a negative size or duration, a weight outside 1 to
1000), malformed colours and asset references, assets missing from `assets`,
changes to layers that do not exist (in the theme's own `layerOverrides`),
malformed slide keys, and changes for sections the item does not
have. **Warnings:** values Opal does not know (an anchor, a blend, a filter, a layer type), a text layer without a placeholder, an image or
video without a file, layers inside a layer that is not a group, a gradient
with fewer than two stops, a master without a name, and fonts whose licence
does not allow embedding. Checking an item against its theme adds warnings for
masters and layers the theme does not have. Messages are in
`i18n/en-AU/theme.ftl`.

## Canonical form

Themes follow the item format's [canonical form](library-item.md#canonical-form).
Known keys are written in the order of the tables above (a layer as `id`,
`type`, `name`, `frame`, `z`, `hidden`, `opacity`, `blend`, `filters`,
`placeholder`, `text`, `format`, `fitting`, `shape`, `radius`, `fill`,
`stroke`, `asset`, `assetName`, `fit`, `focus`, `loop`, `muted`, `start`,
`end`, then `layers`); maps keyed
by data (`styleOverrides`, `layerOverrides`, `layers` in changes,
`sections`, `slides`) are in code point order.
