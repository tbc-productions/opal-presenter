//! Printed running orders: a service's order as a PDF file on A4 or US
//! Letter paper (`service.print_order` and `service.export_order`, Opal
//! Presenter › Print service…).
//!
//! Text is laid out with parley, the same as slides, in Noto Sans (bundled)
//! with the system's fonts as fallbacks for other scripts, and written with
//! `pdf-writer`. Each font used is embedded whole, as a CID font addressed
//! by glyph id, with a map back to the characters so the words can be
//! searched and copied. Icons are the interface's own Fluent icons, drawn
//! as shapes; thumbnails are pictures. Nothing needs a GPU.
//!
//! Each entry is one row: when it starts (the time of day when the service
//! has a starting time), its icon and title with what it is and its
//! variation, its planned length on the right, the operator's notes, and
//! its words slide by slide under each section's name. Headings divide the
//! order. [`Choices`] turn each part on or off. Pages break between lines,
//! never inside one. In colour, headings, icons and section names take
//! their colours, darkened where needed to read on white paper; otherwise
//! everything is black and greys.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::io::Write as _;

use parley::{
    FontContext, FontFamily, FontFamilyName, FontWeight, GenericFamily, Layout, LayoutContext,
    LineHeight, PositionedLayoutItem, StyleProperty,
};
use pdf_writer::types::{CidFontType, FontFlags, SystemInfo, UnicodeCmap};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref, Str, TextStr};
use vello::kurbo::{BezPath, PathEl};

use crate::fonts::Fonts;

/// A service's running order, ready to print.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Order {
    /// The service's title.
    pub title: String,
    /// Its date, `YYYY-MM-DD`, if it has one.
    pub date: Option<String>,
    /// Its starting time, `HH:MM`, if it has one.
    pub time: Option<String>,
    /// The planned length of the whole service, in seconds.
    pub planned_length: f64,
    /// The entries, in running order.
    pub rows: Vec<Row>,
    /// What is printed.
    pub choices: Choices,
    /// Section colours changed from Opal's own, by section type, as
    /// `#rrggbb`.
    pub section_colours: BTreeMap<String, String>,
}

/// One entry of a printed running order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    /// A heading divides the order.
    pub heading: bool,
    /// What it is: `song`, `slides`, `media`, `presentation`, `countdown`,
    /// `web`, `camera`, `passage` or `set`; anything else shows nothing.
    pub kind: String,
    /// The title.
    pub title: String,
    /// The variation shown, if not the default.
    pub variation: Option<String>,
    /// When it is planned to start, in seconds from the start.
    pub start: f64,
    /// Its planned length in seconds.
    pub length: Option<f64>,
    /// The operator's notes.
    pub notes: Option<String>,
    /// Each slide's words, when printed.
    pub words: Vec<String>,
    /// Where each section starts in `words`.
    pub sections: Vec<Section>,
    /// A small picture of it (PNG or JPEG), when thumbnails are printed.
    pub picture: Option<Vec<u8>>,
    /// Small pictures of what it shows, in order, when thumbnails are
    /// printed: a presentation's slides, or the pictures, videos and
    /// presentations in a loop. Printed in a grid under its title.
    pub slides: Vec<Vec<u8>>,
}

/// Where a section starts in a row's words.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Section {
    /// The index of its first slide.
    pub start: usize,
    /// Its type, such as `verse`.
    pub kind: String,
    /// The number in its id, if any.
    pub number: Option<String>,
    /// Its own label, printed instead of its type and number.
    pub label: Option<String>,
}

/// What a printout shows. The defaults are the print dialog's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one of the print dialog's own switches"
)]
pub struct Choices {
    /// The title block on the first page, and the title atop the others.
    pub header: bool,
    /// Each page's number at its foot.
    pub page_numbers: bool,
    /// When each entry starts, when the service has planned times.
    pub start_times: bool,
    /// Each entry's planned length.
    pub lengths: bool,
    /// The operator's notes.
    pub notes: bool,
    /// Each section's name above its words.
    pub sections: bool,
    /// What each entry is, as an icon.
    pub icons: bool,
    /// A column for each entry's picture.
    pub thumbnails: bool,
    /// A line between entries.
    pub dividers: bool,
    /// Colour, rather than black and greys.
    pub colour: bool,
    /// US Letter rather than A4.
    pub letter: bool,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            header: true,
            page_numbers: true,
            start_times: true,
            lengths: true,
            notes: true,
            sections: true,
            icons: true,
            thumbnails: false,
            dividers: true,
            colour: true,
            letter: false,
        }
    }
}

// Paper sizes in points (A4, then US Letter).
const A4: (f32, f32) = (595.28, 841.89);
const LETTER: (f32, f32) = (612.0, 792.0);
const MARGIN: f32 = 50.0;
const FOOT: f32 = 36.0;
// The columns: when it starts, an optional picture, the icon and title,
// and the length on the right.
const START_WIDTH: f32 = 62.0;
const LENGTH_WIDTH: f32 = 56.0;
const ICON: f32 = 11.0;
const ICON_GAP: f32 = 6.0;
const THUMB_WIDTH: f32 = 64.0;
const THUMB_HEIGHT: f32 = 48.0;
const THUMB_GAP: f32 = 10.0;
// The grid of a row's slides: each fits a 16:9 box.
const SLIDE_WIDTH: f32 = 96.0;
const SLIDE_HEIGHT: f32 = 54.0;
const SLIDE_GAP: f32 = 6.0;

// The Fluent selectors for months and days of the week.
const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];
const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

type Rgb = [f32; 3];

const INK: Rgb = [0.1, 0.1, 0.1];
const MUTED: Rgb = [0.4, 0.4, 0.4];
const RULE: Rgb = [0.78, 0.78, 0.78];
/// Headings and the header's rule, in colour: Opal's blue.
const ACCENT: Rgb = [0.059, 0.424, 0.741];

/// Opal's section colours, in the editor's order of types (as
/// `SectionColours` in the interface).
const SECTION_COLOURS: [(&str, u32); 9] = [
    ("verse", 0x3f_7f_c8),
    ("chorus", 0xd0_51_4c),
    ("pre-chorus", 0xd9_8a_2b),
    ("bridge", 0x8a_5a_d0),
    ("intro", 0x2a_97_8a),
    ("ending", 0x5b_6a_80),
    ("tag", 0xc0_55_9a),
    ("instrumental", 0x5f_9a_37),
    ("other", 0x76_7a_85),
];

/// Each kind's icon (a Fluent icon's path) and colour, as the service
/// shows them (`Icons.kind` and `KindColours`).
fn kind_icon(kind: &str) -> Option<(&'static str, u32)> {
    let (svg, colour) = match kind {
        "song" => (
            include_str!("../../opal-ui-slint/icons/ic_fluent_music_note_2_24_regular.svg"),
            0x4f_8f_d6,
        ),
        "slides" => (
            include_str!("../../opal-ui-slint/icons/ic_fluent_slide_content_24_regular.svg"),
            0x2a_97_8a,
        ),
        "countdown" => (
            include_str!("../../opal-ui-slint/icons/ic_fluent_timer_24_regular.svg"),
            0x5f_9a_37,
        ),
        "passage" => (
            include_str!("../../opal-ui-slint/icons/ic_fluent_book_open_24_regular.svg"),
            0xc9_8a_12,
        ),
        "media" => (
            include_str!("../../opal-ui-slint/icons/ic_fluent_video_clip_24_regular.svg"),
            0x8a_5a_d0,
        ),
        "presentation" => (
            include_str!("../../opal-ui-slint/icons/ic_fluent_slide_multiple_24_regular.svg"),
            0xd0_51_4c,
        ),
        "set" => (
            include_str!("../../opal-ui-slint/icons/ic_fluent_arrow_repeat_all_24_regular.svg"),
            0xb4_58_9c,
        ),
        "web" => (
            include_str!("../../opal-ui-slint/icons/ic_fluent_globe_24_regular.svg"),
            0x76_7a_85,
        ),
        "camera" => (
            include_str!("../../opal-ui-slint/icons/ic_fluent_video_24_regular.svg"),
            0x76_7a_85,
        ),
        _ => return None,
    };
    Some((svg, colour))
}

/// `0xrrggbb` as PDF colour.
fn rgb(hex: u32) -> Rgb {
    let channel = |shift: u32| f32::from(u8::try_from((hex >> shift) & 0xff).unwrap_or(0)) / 255.0;
    [channel(16), channel(8), channel(0)]
}

/// `#rrggbb` as PDF colour.
fn parse_hex(text: &str) -> Option<Rgb> {
    let hex = text.trim().strip_prefix('#')?;
    (hex.len() == 6).then_some(())?;
    u32::from_str_radix(hex, 16).ok().map(rgb)
}

/// The relative luminance of `colour`, as WCAG measures it.
fn luminance(colour: Rgb) -> f32 {
    let linear = |c: f32| {
        if c <= 0.039_28 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(colour[0]) + 0.7152 * linear(colour[1]) + 0.0722 * linear(colour[2])
}

/// `colour` darkened just enough to have 4.5:1 contrast with white paper,
/// as text needs.
fn on_paper(colour: Rgb) -> Rgb {
    let mut shade = colour;
    for _ in 0..40 {
        if 1.05 / (luminance(shade) + 0.05) >= 4.5 {
            break;
        }
        shade = shade.map(|c| c * 0.94);
    }
    shade
}

/// How a piece of text looks.
#[derive(Clone, Copy)]
struct Look {
    size: f32,
    bold: bool,
    colour: Rgb,
}

impl Look {
    fn coloured(self, colour: Rgb) -> Self {
        Self { colour, ..self }
    }
}

const TITLE: Look = Look {
    size: 20.0,
    bold: true,
    colour: INK,
};
const SUBTITLE: Look = Look {
    size: 10.5,
    bold: false,
    colour: MUTED,
};
const HEADING: Look = Look {
    size: 11.5,
    bold: true,
    colour: INK,
};
const ENTRY: Look = Look {
    size: 11.0,
    bold: true,
    colour: INK,
};
const DETAIL: Look = Look {
    size: 9.0,
    bold: false,
    colour: MUTED,
};
const BODY: Look = Look {
    size: 9.5,
    bold: false,
    colour: INK,
};
const WORDS: Look = Look {
    size: 9.0,
    bold: false,
    colour: [0.25, 0.25, 0.25],
};
const SECTION: Look = Look {
    size: 8.0,
    bold: true,
    colour: MUTED,
};
const RUNNING_HEAD: Look = Look {
    size: 8.5,
    bold: false,
    colour: MUTED,
};

/// Something drawn on a page.
enum Mark {
    /// Glyphs of one font at one size, each at its place (PDF points, from
    /// the bottom left).
    Glyphs {
        font: usize,
        size: f32,
        colour: Rgb,
        glyphs: Vec<(u16, f32, f32)>,
    },
    /// A thin line across, `y` up from the bottom.
    Rule {
        x0: f32,
        x1: f32,
        y: f32,
        colour: Rgb,
        width: f32,
    },
    /// A shape filled with `colour`, already in page points.
    Shape { path: BezPath, colour: Rgb },
    /// Picture `image`, with its bottom left at `x`, `y`.
    Picture {
        image: usize,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    },
    /// A hairline box, its bottom left at `x`, `y`.
    Frame {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    },
}

/// A picture used in the file: its pixels, without alpha, as RGB or grey.
struct UsedImage {
    width: u32,
    height: u32,
    grey: bool,
    pixels: Vec<u8>,
}

/// A font used in the file: its data, and each glyph's width and
/// characters.
struct UsedFont {
    data: Vec<u8>,
    cff: bool,
    /// Width in thousandths of an em, and the characters, by glyph id.
    glyphs: BTreeMap<u16, (f32, String)>,
}

/// Lays text out and collects pages.
struct Writer {
    font_cx: FontContext,
    layout_cx: LayoutContext<()>,
    pages: Vec<Vec<Mark>>,
    /// How far down the current page the next line goes, from the top.
    y: f32,
    /// Where a page's first line goes: under its running head, if any.
    top: f32,
    fonts: Vec<UsedFont>,
    font_ids: HashMap<(u64, u32), usize>,
    images: Vec<UsedImage>,
    /// The paper's width and height in points.
    width: f32,
    height: f32,
}

impl Writer {
    fn new(letter: bool) -> Self {
        let mut font_cx = FontContext::new();
        let _fonts = Fonts::new(&mut font_cx);
        let (width, height) = if letter { LETTER } else { A4 };
        Self {
            font_cx,
            layout_cx: LayoutContext::new(),
            pages: vec![Vec::new()],
            y: MARGIN,
            top: MARGIN,
            fonts: Vec::new(),
            font_ids: HashMap::new(),
            images: Vec::new(),
            width,
            height,
        }
    }

    /// The right margin's edge.
    fn right(&self) -> f32 {
        self.width - MARGIN
    }

    fn lay_out(&mut self, text: &str, look: Look, width: Option<f32>) -> Layout<()> {
        let mut builder = self
            .layout_cx
            .ranged_builder(&mut self.font_cx, text, 1.0, false);
        builder.push_default(StyleProperty::FontFamily(FontFamily::List(Cow::Owned(
            vec![
                FontFamilyName::Named(Cow::Borrowed("Noto Sans")),
                FontFamilyName::Generic(GenericFamily::SansSerif),
            ],
        ))));
        builder.push_default(StyleProperty::FontSize(look.size));
        builder.push_default(StyleProperty::FontWeight(if look.bold {
            FontWeight::BOLD
        } else {
            FontWeight::NORMAL
        }));
        builder.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(1.3)));
        let mut layout = builder.build(text);
        layout.break_all_lines(width);
        layout
    }

    /// Starts a new page when `height` more would not fit on this one.
    fn room_for(&mut self, height: f32) {
        if self.y + height > self.height - MARGIN - FOOT && self.y > self.top {
            self.pages.push(Vec::new());
            self.y = self.top;
        }
    }

    /// Draws `layout` (of `text`) on the current page from `top` (down the
    /// page) at `x`, and returns its height.
    fn draw(&mut self, layout: &Layout<()>, text: &str, x: f32, top: f32, look: Look) -> f32 {
        let page = self.pages.len() - 1;
        self.draw_on(page, layout, text, (x, top), look)
    }

    fn draw_on(
        &mut self,
        page: usize,
        layout: &Layout<()>,
        text: &str,
        (x, top): (f32, f32),
        look: Look,
    ) -> f32 {
        for line in layout.lines() {
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                    continue;
                };
                let run = glyph_run.run();
                let font = self.font(run.font());
                let size = run.font_size();
                // Each glyph's characters, from the clusters it shapes.
                if let Some(font) = font {
                    for cluster in run.clusters() {
                        let chars = text.get(cluster.text_range()).unwrap_or_default();
                        for (n, glyph) in cluster.glyphs().enumerate() {
                            let Ok(id) = u16::try_from(glyph.id) else {
                                continue;
                            };
                            let width = glyph.advance / size * 1000.0;
                            let entry = self.fonts[font]
                                .glyphs
                                .entry(id)
                                .or_insert_with(|| (width, String::new()));
                            if n == 0 && entry.1.is_empty() {
                                chars.clone_into(&mut entry.1);
                            }
                        }
                    }
                }
                let Some(font) = font else { continue };
                let glyphs = glyph_run
                    .positioned_glyphs()
                    .filter_map(|glyph| {
                        Some((
                            u16::try_from(glyph.id).ok()?,
                            x + glyph.x,
                            self.height - (top + glyph.y),
                        ))
                    })
                    .collect();
                self.pages[page].push(Mark::Glyphs {
                    font,
                    size,
                    colour: look.colour,
                    glyphs,
                });
            }
        }
        layout.height()
    }

    /// Writes `text` at `x` in `width` on the current page, line by line,
    /// moving to a new page between lines when it runs out of room.
    fn flow(&mut self, text: &str, x: f32, width: f32, look: Look) {
        for paragraph in text.split('\n') {
            let shown = if paragraph.trim().is_empty() {
                " "
            } else {
                paragraph
            };
            let layout = self.lay_out(shown, look, Some(width));
            let height = layout.height();
            self.room_for(height);
            let top = self.y;
            self.draw(&layout, shown, x, top, look);
            self.y += height;
        }
    }

    fn rule(&mut self, x0: f32, x1: f32) {
        self.rule_in(x0, x1, RULE, 0.6);
    }

    fn rule_in(&mut self, x0: f32, x1: f32, colour: Rgb, width: f32) {
        let y = self.height - self.y;
        if let Some(page) = self.pages.last_mut() {
            page.push(Mark::Rule {
                x0,
                x1,
                y,
                colour,
                width,
            });
        }
    }

    /// Draws `svg` (a 24-unit Fluent icon) `size` points square with its
    /// top left at `x`, `top` (down the page), in `colour`.
    fn icon(&mut self, svg: &str, left: f32, top: f32, size: f32, colour: Rgb) {
        let scale = f64::from(size) / 24.0;
        let (left, bottom) = (f64::from(left), f64::from(self.height - top));
        let mut path = BezPath::new();
        for d in path_data(svg) {
            let Ok(part) = BezPath::from_svg(d) else {
                continue;
            };
            // Down the icon is down the page, which is up in PDF.
            let at = |p: vello::kurbo::Point| {
                vello::kurbo::Point::new(left + p.x * scale, bottom - p.y * scale)
            };
            let (mut start, mut pen) = (vello::kurbo::Point::ZERO, vello::kurbo::Point::ZERO);
            for element in part.elements() {
                match *element {
                    PathEl::MoveTo(p) => {
                        (start, pen) = (at(p), at(p));
                        path.move_to(pen);
                    }
                    PathEl::LineTo(p) => {
                        pen = at(p);
                        path.line_to(pen);
                    }
                    PathEl::QuadTo(a, b) => {
                        // PDF has only cubic curves: the same curve, raised.
                        let curve = vello::kurbo::QuadBez::new(pen, at(a), at(b)).raise();
                        path.curve_to(curve.p1, curve.p2, curve.p3);
                        pen = curve.p3;
                    }
                    PathEl::CurveTo(first, second, end) => {
                        pen = at(end);
                        path.curve_to(at(first), at(second), pen);
                    }
                    PathEl::ClosePath => {
                        pen = start;
                        path.close_path();
                    }
                }
            }
        }
        if let Some(page) = self.pages.last_mut() {
            page.push(Mark::Shape { path, colour });
        }
    }

    /// Draws `picture` (PNG or JPEG) to fit `width` × `height` with its
    /// top left at `x`, `top`; the space it takes down the page, or
    /// `None` when it can't be read.
    fn picture(&mut self, picture: &[u8], left: f32, top: f32, grey: bool) -> Option<f32> {
        self.picture_in(picture, (left, top), (THUMB_WIDTH, THUMB_HEIGHT), grey)
    }

    /// Draws `picture` (PNG or JPEG) to fit a `room` (width, height) box
    /// with its top left at `at`; the space it takes down the page, or
    /// `None` when it can't be read.
    fn picture_in(
        &mut self,
        picture: &[u8],
        at: (f32, f32),
        room: (f32, f32),
        grey: bool,
    ) -> Option<f32> {
        let (left, top) = at;
        let (most_width, most_height) = room;
        let decoded = crate::theme::decode_rgba(picture)?;
        if decoded.width == 0 || decoded.height == 0 {
            return None;
        }
        #[allow(clippy::cast_precision_loss, reason = "thumbnail sizes")]
        let aspect = decoded.width as f32 / decoded.height as f32;
        let (width, height) = if aspect >= most_width / most_height {
            (most_width, most_width / aspect)
        } else {
            (most_height * aspect, most_height)
        };
        // Transparent parts go on white paper.
        let mut pixels = Vec::with_capacity(decoded.pixels.len());
        for [red, green, blue, alpha] in decoded.pixels.as_chunks::<4>().0 {
            let alpha = u16::from(*alpha);
            let over = |c: u8| {
                u8::try_from((u16::from(c) * alpha + 255 * (255 - alpha)) / 255).unwrap_or(255)
            };
            let shade = [over(*red), over(*green), over(*blue)];
            if grey {
                let [red, green, blue] = shade.map(u32::from);
                let light = (red * 299 + green * 587 + blue * 114) / 1000;
                pixels.push(u8::try_from(light).unwrap_or(255));
            } else {
                pixels.extend_from_slice(&shade);
            }
        }
        self.images.push(UsedImage {
            width: decoded.width,
            height: decoded.height,
            grey,
            pixels,
        });
        let image = self.images.len() - 1;
        let y = self.height - top - height;
        if let Some(page) = self.pages.last_mut() {
            page.push(Mark::Picture {
                image,
                x: left,
                y,
                width,
                height,
            });
            // A hairline round it, so a white picture has an edge.
            page.push(Mark::Frame {
                x: left,
                y,
                width,
                height,
            });
        }
        Some(height)
    }

    /// The font's place in the file, adding it the first time. `None` for
    /// a font that can't be embedded.
    fn font(&mut self, font: &parley::FontData) -> Option<usize> {
        let key = (font.data.id(), font.index);
        if let Some(&at) = self.font_ids.get(&key) {
            return Some(at);
        }
        let data = single_font(font.data.as_ref(), font.index)?;
        let cff = data.starts_with(b"OTTO");
        self.fonts.push(UsedFont {
            data,
            cff,
            glyphs: BTreeMap::new(),
        });
        let at = self.fonts.len() - 1;
        self.font_ids.insert(key, at);
        Some(at)
    }
}

/// The words a printout uses, in the interface's language.
pub struct Words {
    localiser: opal_i18n::Localiser,
}

impl Words {
    /// The printout's words in Australian English.
    ///
    /// # Panics
    ///
    /// If the bundled Fluent file does not parse, which the tests rule out.
    #[must_use]
    pub fn en_au() -> Self {
        Self {
            localiser: opal_i18n::Localiser::new(
                "en-AU",
                &[include_str!("../../../i18n/en-AU/print.ftl")],
            )
            .expect("the print text parses"),
        }
    }

    fn text(&self, id: &str) -> String {
        self.localiser.text(id)
    }

    fn text_with(&self, id: &str, args: &[(&str, &str)]) -> String {
        self.localiser.text_with(id, args)
    }

    /// A section's name: its own label, or its type and number
    /// ("Verse 1", "Chorus").
    fn section(&self, section: &Section) -> String {
        if let Some(label) = section.label.as_deref().filter(|l| !l.trim().is_empty()) {
            return label.trim().to_owned();
        }
        self.text_with(
            "print-section",
            &[
                ("type", section.kind.as_str()),
                ("number", section.number.as_deref().unwrap_or("")),
            ],
        )
        .trim()
        .to_owned()
    }

    fn kind(&self, kind: &str) -> Option<String> {
        let id = format!("print-kind-{kind}");
        self.localiser.has(&id).then(|| self.text(&id))
    }

    /// `2026-12-06` as "Sunday 6 December 2026".
    fn date(&self, date: &str) -> String {
        let parts: Vec<&str> = date.split('-').collect();
        let [year, month, day] = parts.as_slice() else {
            return date.to_owned();
        };
        let (Ok(y), Ok(m), Ok(d)) = (
            year.parse::<i64>(),
            month.parse::<u32>(),
            day.parse::<u32>(),
        ) else {
            return date.to_owned();
        };
        if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
            return date.to_owned();
        }
        let weekday = DAYS[weekday(y, m, d)];
        self.text_with(
            "print-date",
            &[
                ("weekday", weekday),
                ("day", &d.to_string()),
                ("month", MONTHS[(m - 1) as usize]),
                ("year", &y.to_string()),
            ],
        )
    }
}

/// The day of the week, Monday 0 to Sunday 6.
fn weekday(year: i64, month: u32, day: u32) -> usize {
    // Days since 1970-01-01 (a Thursday), by the civil calendar.
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    usize::try_from((days + 3).rem_euclid(7)).unwrap_or(0)
}

/// A number of seconds as `m:ss`, or `h:mm:ss` from an hour.
fn clock(seconds: f64) -> String {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a service lasts hours and is never negative here"
    )]
    let total = seconds.max(0.0).round() as u64;
    let (h, m, s) = (total / 3600, (total / 60) % 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// When a row starts: the time of day from the service's start, or the time
/// from the start of the service.
fn start_text(time: Option<&str>, offset: f64) -> String {
    let parsed = time.and_then(|time| {
        let (h, m) = time.split_once(':')?;
        Some((h.trim().parse::<u32>().ok()?, m.trim().parse::<u32>().ok()?))
    });
    match parsed {
        Some((h, m)) => {
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a planned start is hours, not years"
            )]
            let minutes = h * 60 + m + (offset.max(0.0) / 60.0).round() as u32;
            let (hour, minute) = ((minutes / 60) % 24, minutes % 60);
            crate::theme::clock_text(
                u8::try_from(hour).unwrap_or(0),
                u8::try_from(minute).unwrap_or(0),
            )
        }
        None => clock(offset),
    }
}

/// `order` as a PDF file.
#[must_use]
pub fn order_pdf(order: &Order, words: &Words) -> Vec<u8> {
    let choices = order.choices;
    let mut w = Writer::new(choices.letter);
    let columns = Columns::of(&w, order);
    lay_out_order(&mut w, order, words, &columns);
    let count = w.pages.len();
    // The title atop every page but the first, which has the header.
    if choices.header && !order.title.trim().is_empty() {
        for page in 1..count {
            let layout = w.lay_out(&order.title, RUNNING_HEAD, Some(w.right() - MARGIN));
            w.draw_on(
                page,
                &layout,
                &order.title,
                (MARGIN, MARGIN - 22.0),
                RUNNING_HEAD,
            );
        }
    }
    // Each page's number at its foot.
    if choices.page_numbers {
        for number in 1..=count {
            let text = words.text_with(
                "print-page",
                &[("page", &number.to_string()), ("count", &count.to_string())],
            );
            let layout = w.lay_out(&text, DETAIL, None);
            let x = w.right() - layout.width();
            let top = w.height - MARGIN;
            w.draw_on(number - 1, &layout, &text, (x, top), DETAIL);
        }
    }
    write_pdf(&w, order)
}

/// Where each part of a row goes across the page.
struct Columns {
    /// When it starts, if starts are printed.
    start: Option<f32>,
    /// The picture, if pictures are printed.
    picture: Option<f32>,
    /// The icon, if icons are printed.
    icon: Option<f32>,
    /// The title and everything under it.
    text: f32,
    /// How wide the title and what is under it may be.
    text_width: f32,
    /// Where headings start: under the starts, across the rest.
    heading: f32,
}

impl Columns {
    fn of(w: &Writer, order: &Order) -> Self {
        let choices = order.choices;
        let starts = choices.start_times && has_times(order);
        let mut x = MARGIN;
        let start = starts.then_some(x);
        if starts {
            x += START_WIDTH;
        }
        let heading = x;
        let picture = choices.thumbnails.then_some(x);
        if choices.thumbnails {
            x += THUMB_WIDTH + THUMB_GAP;
        }
        let icon = choices.icons.then_some(x);
        if choices.icons {
            x += ICON + ICON_GAP;
        }
        let lengths = if choices.lengths {
            LENGTH_WIDTH + 8.0
        } else {
            0.0
        };
        Self {
            start,
            picture,
            icon,
            text: x,
            text_width: (w.right() - lengths - x).max(80.0),
            heading,
        }
    }
}

/// Whether the order has planned times to print: a start time, a planned
/// length, or an entry that doesn't start at the beginning.
fn has_times(order: &Order) -> bool {
    order.planned_length > 0.0
        || order.time.is_some()
        || order
            .rows
            .iter()
            .any(|row| row.start > 0.0 || row.length.is_some())
}

fn lay_out_order(w: &mut Writer, order: &Order, words: &Words, columns: &Columns) {
    let choices = order.choices;
    if choices.header {
        lay_out_header(w, order, words);
        // Later pages start under their running head.
        w.top = MARGIN;
    }
    for (index, row) in order.rows.iter().enumerate() {
        let next_is_entry = order.rows.get(index + 1).is_some_and(|next| !next.heading);
        if row.heading {
            lay_out_heading(w, row, order, columns);
        } else {
            lay_out_entry(w, row, order, words, columns);
            if choices.dividers && next_is_entry {
                w.y -= 4.5;
                w.rule(
                    columns.text.min(columns.picture.unwrap_or(columns.text)),
                    w.right(),
                );
                w.y += 4.5;
            }
        }
    }
}

/// The title, and the date, start and planned length under it.
fn lay_out_header(w: &mut Writer, order: &Order, words: &Words) {
    let colour = order.choices.colour;
    let right = w.right();
    w.flow(&order.title, MARGIN, right - MARGIN, TITLE);
    let mut facts = Vec::new();
    if let Some(date) = &order.date {
        facts.push(words.date(date));
    }
    if let Some(time) = &order.time {
        facts.push(words.text_with("print-starts", &[("time", &start_text(Some(time), 0.0))]));
    }
    if order.planned_length > 0.0 {
        facts.push(words.text_with("print-planned", &[("length", &clock(order.planned_length))]));
    }
    if !facts.is_empty() {
        w.y += 2.0;
        w.flow(&facts.join("  ·  "), MARGIN, right - MARGIN, SUBTITLE);
    }
    w.y += 12.0;
    if colour {
        w.rule_in(MARGIN, right, ACCENT, 1.2);
    } else {
        w.rule_in(MARGIN, right, INK, 0.8);
    }
    w.y += 12.0;
}

fn lay_out_heading(w: &mut Writer, row: &Row, order: &Order, columns: &Columns) {
    let choices = order.choices;
    let look = if choices.colour {
        HEADING.coloured(ACCENT)
    } else {
        HEADING
    };
    let right = w.right();
    let title = w.lay_out(
        &row.title,
        look,
        Some(right - columns.heading - LENGTH_WIDTH),
    );
    w.room_for(title.height() + 30.0);
    w.y += 8.0;
    let top = w.y;
    if let Some(x) = columns.start {
        let start = start_text(order.time.as_deref(), row.start);
        let layout = w.lay_out(&start, DETAIL, None);
        w.draw(&layout, &start, x, top + 2.0, DETAIL);
    }
    let height = w.draw(&title, &row.title, columns.heading, top, look);
    if let Some(length) = row.length.filter(|_| choices.lengths) {
        draw_length(w, length, top + 1.5);
    }
    w.y += height + 3.0;
    w.rule(columns.heading, right);
    w.y += 8.0;
}

fn draw_length(w: &mut Writer, length: f64, top: f32) {
    let text = clock(length);
    let layout = w.lay_out(&text, DETAIL, None);
    let x = w.right() - layout.width();
    w.draw(&layout, &text, x, top, DETAIL);
}

/// A row's slides as small pictures, as many to a line as fit `width`,
/// starting at `left`; a line that doesn't fit goes on the next page.
fn lay_out_slides(w: &mut Writer, slides: &[Vec<u8>], left: f32, width: f32, grey: bool) {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a handful of pictures to a line"
    )]
    let per_line = (((width + SLIDE_GAP) / (SLIDE_WIDTH + SLIDE_GAP)).floor() as usize).max(1);
    w.y += 6.0;
    for line in slides.chunks(per_line) {
        w.room_for(SLIDE_HEIGHT + SLIDE_GAP);
        let top = w.y;
        let mut x = left;
        for slide in line {
            // A picture that can't be read leaves its place empty.
            let _ = w.picture_in(slide, (x, top), (SLIDE_WIDTH, SLIDE_HEIGHT), grey);
            x += SLIDE_WIDTH + SLIDE_GAP;
        }
        w.y += SLIDE_HEIGHT + SLIDE_GAP;
    }
}

fn lay_out_entry(w: &mut Writer, row: &Row, order: &Order, words: &Words, columns: &Columns) {
    let choices = order.choices;
    let width = columns.text_width;
    let title = w.lay_out(&row.title, ENTRY, Some(width));
    let detail: Vec<String> = words
        .kind(&row.kind)
        .into_iter()
        .chain(row.variation.clone())
        .collect();
    let detail_text = detail.join("  ·  ");
    let detail_layout =
        (!detail_text.is_empty()).then(|| w.lay_out(&detail_text, DETAIL, Some(width)));
    let mut height = title.height() + detail_layout.as_ref().map_or(0.0, Layout::height);
    let picture = row.picture.as_deref().filter(|_| columns.picture.is_some());
    if picture.is_some() {
        height = height.max(THUMB_HEIGHT);
    }
    w.room_for(height + 6.0);
    let top = w.y;
    if let Some(x) = columns.start {
        let start = start_text(order.time.as_deref(), row.start);
        let layout = w.lay_out(&start, DETAIL, None);
        w.draw(&layout, &start, x, top + 2.0, DETAIL);
    }
    let pictured = match (picture, columns.picture) {
        (Some(picture), Some(x)) => w.picture(picture, x, top + 2.0, !choices.colour),
        _ => None,
    };
    if let (Some(x), Some((svg, colour))) = (columns.icon, kind_icon(&row.kind)) {
        let colour = if choices.colour {
            on_paper(rgb(colour))
        } else {
            MUTED
        };
        // Centred on the title's first line.
        let line = ENTRY.size * 1.3;
        w.icon(svg, x, top + (line - ICON) / 2.0, ICON, colour);
    }
    w.y += w.draw(&title, &row.title, columns.text, top, ENTRY);
    if let Some(length) = row.length.filter(|_| choices.lengths) {
        draw_length(w, length, top + 2.0);
    }
    if let Some(layout) = detail_layout {
        let top = w.y;
        w.y += w.draw(&layout, &detail_text, columns.text, top, DETAIL);
    }
    if let Some(notes) = row
        .notes
        .as_deref()
        .filter(|n| choices.notes && !n.trim().is_empty())
    {
        w.y += 2.0;
        w.flow(notes, columns.text, width, BODY);
    }
    if !row.slides.is_empty() && columns.picture.is_some() {
        lay_out_slides(w, &row.slides, columns.text, width, !choices.colour);
    }
    if !row.words.is_empty() {
        w.y += 4.0;
        for (index, slide) in row.words.iter().enumerate() {
            let section = row
                .sections
                .iter()
                .find(|s| s.start == index)
                .filter(|_| choices.sections);
            if let Some(section) = section {
                let name = words.section(section);
                let look = if choices.colour {
                    SECTION.coloured(section_colour(&section.kind, order))
                } else {
                    SECTION
                };
                // A section's name stays with its first line.
                let label = w.lay_out(&name, look, Some(width - 10.0));
                let first = w.lay_out(
                    slide.lines().next().unwrap_or(" "),
                    WORDS,
                    Some(width - 10.0),
                );
                if index > 0 {
                    w.y += 2.0;
                }
                w.room_for(label.height() + first.height());
                let top = w.y;
                w.y += w.draw(&label, &name, columns.text + 10.0, top, look);
            }
            w.flow(slide, columns.text + 10.0, width - 10.0, WORDS);
            w.y += 5.0;
        }
    }
    // A picture taller than what is beside it keeps the next row clear.
    if let Some(drawn) = pictured {
        w.y = w.y.max(top + 2.0 + drawn);
    }
    w.y += 9.0;
}

/// The colour section type `kind` is printed in: the one chosen in
/// Settings, or Opal's own, darkened to read on white paper.
fn section_colour(kind: &str, order: &Order) -> Rgb {
    let chosen = order
        .section_colours
        .get(kind)
        .and_then(|hex| parse_hex(hex));
    let colour = chosen.unwrap_or_else(|| {
        let own = SECTION_COLOURS
            .iter()
            .find(|(name, _)| *name == kind)
            .map_or(SECTION_COLOURS[8].1, |(_, hex)| *hex);
        rgb(own)
    });
    on_paper(colour)
}

/// The `d` of each path in `svg`.
fn path_data(svg: &str) -> impl Iterator<Item = &str> {
    svg.split(" d=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
}

#[allow(clippy::too_many_lines, reason = "the file is written top to bottom")]
fn write_pdf(w: &Writer, order: &Order) -> Vec<u8> {
    let mut next = 1;
    let mut alloc = || {
        let id = Ref::new(next);
        next += 1;
        id
    };
    let catalog = alloc();
    let tree = alloc();
    let info = alloc();
    let mut pdf = Pdf::new();
    pdf.catalog(catalog).pages(tree);
    pdf.document_info(info)
        .title(TextStr(&order.title))
        .creator(TextStr("Opal Presenter"));

    // The fonts: a Type 0 font over one CID font, keyed by glyph id.
    let mut font_refs = Vec::new();
    for (index, font) in w.fonts.iter().enumerate() {
        let type0 = alloc();
        let cid = alloc();
        let descriptor = alloc();
        let file = alloc();
        let cmap = alloc();
        font_refs.push(type0);
        let base = format!("OpalPrint{}", index + 1);
        let base = Name(base.as_bytes());
        pdf.type0_font(type0)
            .base_font(base)
            .encoding_predefined(Name(b"Identity-H"))
            .descendant_font(cid)
            .to_unicode(cmap);
        let mut cid_font = pdf.cid_font(cid);
        cid_font
            .subtype(if font.cff {
                CidFontType::Type0
            } else {
                CidFontType::Type2
            })
            .base_font(base)
            .system_info(SystemInfo {
                registry: Str(b"Adobe"),
                ordering: Str(b"Identity"),
                supplement: 0,
            })
            .font_descriptor(descriptor)
            .default_width(500.0);
        if !font.cff {
            cid_font.cid_to_gid_map_predefined(Name(b"Identity"));
        }
        {
            let mut widths = cid_font.widths();
            for (id, (width, _)) in &font.glyphs {
                widths.consecutive(*id, [*width]);
            }
        }
        cid_font.finish();
        let mut descriptor_dict = pdf.font_descriptor(descriptor);
        descriptor_dict
            .name(base)
            .flags(FontFlags::NON_SYMBOLIC)
            .bbox(Rect::new(-500.0, -300.0, 1500.0, 1100.0))
            .italic_angle(0.0)
            .ascent(1000.0)
            .descent(-300.0)
            .cap_height(700.0)
            .stem_v(80.0);
        if font.cff {
            descriptor_dict.font_file3(file);
        } else {
            descriptor_dict.font_file2(file);
        }
        descriptor_dict.finish();
        let mut stream = pdf.stream(file, &font.data);
        if font.cff {
            stream.pair(Name(b"Subtype"), Name(b"OpenType"));
        } else {
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_possible_wrap,
                reason = "fonts are far under 2 GB"
            )]
            stream.pair(Name(b"Length1"), font.data.len() as i32);
        }
        stream.finish();
        let mut unicode = UnicodeCmap::new(
            Name(b"Custom"),
            SystemInfo {
                registry: Str(b"Adobe"),
                ordering: Str(b"UCS"),
                supplement: 0,
            },
        );
        for (id, (_, chars)) in &font.glyphs {
            if !chars.is_empty() {
                unicode.pair_with_multiple(*id, chars.chars());
            }
        }
        pdf.stream(cmap, unicode.finish().as_slice());
    }

    // The pictures, each compressed.
    let mut image_refs = Vec::new();
    for image in &w.images {
        let id = alloc();
        image_refs.push(id);
        let mut packed =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        let data = packed
            .write_all(&image.pixels)
            .and_then(|()| packed.finish())
            .unwrap_or_default();
        let mut xobject = pdf.image_xobject(id, &data);
        xobject.filter(Filter::FlateDecode);
        #[allow(
            clippy::cast_possible_wrap,
            clippy::cast_possible_truncation,
            reason = "thumbnails are small"
        )]
        {
            xobject.width(image.width as i32);
            xobject.height(image.height as i32);
        }
        if image.grey {
            xobject.color_space().device_gray();
        } else {
            xobject.color_space().device_rgb();
        }
        xobject.bits_per_component(8);
        xobject.finish();
    }

    // The pages.
    let mut page_refs = Vec::new();
    for marks in &w.pages {
        let page = alloc();
        let content_id = alloc();
        page_refs.push(page);
        let mut content = Content::new();
        for mark in marks {
            draw_mark(&mut content, mark);
        }
        pdf.stream(content_id, &content.finish());
        let mut page_dict = pdf.page(page);
        page_dict
            .media_box(Rect::new(0.0, 0.0, w.width, w.height))
            .parent(tree)
            .contents(content_id);
        let mut resources = page_dict.resources();
        let mut fonts = resources.fonts();
        for (index, font) in font_refs.iter().enumerate() {
            fonts.pair(Name(format!("F{index}").as_bytes()), *font);
        }
        fonts.finish();
        if !image_refs.is_empty() {
            let mut xobjects = resources.x_objects();
            for (index, image) in image_refs.iter().enumerate() {
                xobjects.pair(Name(format!("Im{index}").as_bytes()), *image);
            }
            xobjects.finish();
        }
        resources.finish();
        page_dict.finish();
    }
    let count = i32::try_from(page_refs.len()).unwrap_or(i32::MAX);
    pdf.pages(tree).kids(page_refs).count(count);
    pdf.finish()
}

fn draw_mark(content: &mut Content, mark: &Mark) {
    match mark {
        Mark::Glyphs {
            font,
            size,
            colour,
            glyphs,
        } => {
            content.save_state();
            content.set_fill_rgb(colour[0], colour[1], colour[2]);
            content.begin_text();
            content.set_font(Name(format!("F{font}").as_bytes()), *size);
            for (id, x, y) in glyphs {
                content.set_text_matrix([1.0, 0.0, 0.0, 1.0, *x, *y]);
                content.show(Str(&id.to_be_bytes()));
            }
            content.end_text();
            content.restore_state();
        }
        Mark::Rule {
            x0,
            x1,
            y,
            colour,
            width,
        } => {
            content.save_state();
            content.set_stroke_rgb(colour[0], colour[1], colour[2]);
            content.set_line_width(*width);
            content.move_to(*x0, *y);
            content.line_to(*x1, *y);
            content.stroke();
            content.restore_state();
        }
        Mark::Shape { path, colour } => {
            content.save_state();
            content.set_fill_rgb(colour[0], colour[1], colour[2]);
            #[allow(clippy::cast_possible_truncation, reason = "page points")]
            let p = |point: vello::kurbo::Point| (point.x as f32, point.y as f32);
            for element in path.elements() {
                match *element {
                    PathEl::MoveTo(a) => {
                        let (x, y) = p(a);
                        content.move_to(x, y);
                    }
                    // `Writer::icon` makes quadratic curves cubic, so none
                    // are left.
                    PathEl::LineTo(a) | PathEl::QuadTo(_, a) => {
                        let (x, y) = p(a);
                        content.line_to(x, y);
                    }
                    PathEl::CurveTo(a, b, c) => {
                        let ((x1, y1), (x2, y2), (x3, y3)) = (p(a), p(b), p(c));
                        content.cubic_to(x1, y1, x2, y2, x3, y3);
                    }
                    PathEl::ClosePath => {
                        content.close_path();
                    }
                }
            }
            content.fill_nonzero();
            content.restore_state();
        }
        Mark::Picture {
            image,
            x,
            y,
            width,
            height,
        } => {
            content.save_state();
            content.transform([*width, 0.0, 0.0, *height, *x, *y]);
            content.x_object(Name(format!("Im{image}").as_bytes()));
            content.restore_state();
        }
        Mark::Frame {
            x,
            y,
            width,
            height,
        } => {
            content.save_state();
            content.set_stroke_rgb(RULE[0], RULE[1], RULE[2]);
            content.set_line_width(0.5);
            content.rect(*x, *y, *width, *height);
            content.stroke();
            content.restore_state();
        }
    }
}

/// The font at `index` of a font file or collection, as a font file of its
/// own: PDF files embed single fonts. `None` when it can't be read.
fn single_font(data: &[u8], index: u32) -> Option<Vec<u8>> {
    let read32 = |at: usize| -> Option<u32> {
        Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
    };
    let read16 = |at: usize| -> Option<u16> {
        Some(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?))
    };
    if !data.starts_with(b"ttcf") {
        return (index == 0).then(|| data.to_vec());
    }
    let fonts = read32(8)?;
    if index >= fonts {
        return None;
    }
    let start = read32(12 + 4 * index as usize)? as usize;
    let tables = usize::from(read16(start + 4)?);
    let mut out = Vec::new();
    out.extend_from_slice(data.get(start..start + 12)?);
    let mut body: Vec<u8> = Vec::new();
    let header = 12 + 16 * tables;
    let mut records = Vec::new();
    for table in 0..tables {
        let record = start + 12 + 16 * table;
        let tag = data.get(record..record + 4)?;
        let checksum = read32(record + 4)?;
        let offset = read32(record + 8)? as usize;
        let length = read32(record + 12)? as usize;
        let bytes = data.get(offset..offset + length)?;
        let place = header + body.len();
        body.extend_from_slice(bytes);
        while !body.len().is_multiple_of(4) {
            body.push(0);
        }
        records.push((
            tag.to_vec(),
            checksum,
            u32::try_from(place).ok()?,
            u32::try_from(length).ok()?,
        ));
    }
    for (tag, checksum, offset, length) in records {
        out.extend_from_slice(&tag);
        out.extend_from_slice(&checksum.to_be_bytes());
        out.extend_from_slice(&offset.to_be_bytes());
        out.extend_from_slice(&length.to_be_bytes());
    }
    out.extend_from_slice(&body);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order() -> Order {
        Order {
            title: "Sunday 6 December, morning".into(),
            date: Some("2026-12-06".into()),
            time: Some("10:00".into()),
            planned_length: 1980.0,
            rows: vec![
                Row {
                    kind: "media".into(),
                    title: "Before the service".into(),
                    picture: Some(tiny_png()),
                    ..Row::default()
                },
                Row {
                    heading: true,
                    title: "Worship".into(),
                    ..Row::default()
                },
                Row {
                    kind: "song".into(),
                    title: "Amazing Grace".into(),
                    variation: Some("Short".into()),
                    length: Some(240.0),
                    notes: Some("Band drops out for verse 3.".into()),
                    words: vec![
                        "Amazing grace, how sweet the sound\nThat saved a wretch like me".into(),
                        "Sublime gracia del Señor".into(),
                    ],
                    sections: vec![
                        Section {
                            start: 0,
                            kind: "verse".into(),
                            number: Some("1".into()),
                            label: None,
                        },
                        Section {
                            start: 1,
                            kind: "chorus".into(),
                            number: None,
                            label: None,
                        },
                    ],
                    ..Row::default()
                },
                Row {
                    heading: true,
                    title: "Sermon".into(),
                    start: 240.0,
                    length: Some(1500.0),
                    ..Row::default()
                },
            ],
            choices: Choices::default(),
            section_colours: BTreeMap::new(),
        }
    }

    /// A 2 × 1 PNG: one red pixel and one see-through.
    fn tiny_png() -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, 2, 1);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer
                .write_image_data(&[255, 0, 0, 255, 0, 0, 0, 0])
                .unwrap();
        }
        bytes
    }

    #[test]
    fn choices_turn_each_part_on_and_off() {
        let words = Words::en_au();
        let text = |choices: Choices| {
            let mut order = order();
            order.choices = choices;
            String::from_utf8_lossy(&order_pdf(&order, &words)).into_owned()
        };
        let all = text(Choices {
            thumbnails: true,
            ..Choices::default()
        });
        assert!(all.contains("/XObject"), "the thumbnail is in the file");
        assert!(
            all.contains("/MediaBox [0 0 595.28 841.89]"),
            "A4: {all:.0}"
        );
        let plain = text(Choices {
            icons: false,
            thumbnails: false,
            letter: true,
            ..Choices::default()
        });
        assert!(!plain.contains("/XObject"));
        assert!(plain.contains("/MediaBox [0 0 612 792]"), "US Letter");
        // The icons are filled shapes; with none, nothing is filled but text.
        assert!(
            all.contains(" f\n") || all.contains("\nf\n"),
            "icons are drawn"
        );
    }

    #[test]
    fn a_rows_slides_print_as_pictures_only_with_thumbnails() {
        let words = Words::en_au();
        let images = |thumbnails: bool| {
            let order = Order {
                title: "Sunday".into(),
                rows: vec![Row {
                    kind: "presentation".into(),
                    title: "Announcements".into(),
                    slides: vec![tiny_png(); 9],
                    ..Row::default()
                }],
                choices: Choices {
                    thumbnails,
                    ..Choices::default()
                },
                ..order()
            };
            String::from_utf8_lossy(&order_pdf(&order, &words))
                .matches("/Subtype /Image")
                .count()
        };
        assert_eq!(images(true), 9, "one picture a slide");
        assert_eq!(images(false), 0);
    }

    #[test]
    fn sections_are_named_and_colours_read_on_paper() {
        let words = Words::en_au();
        let named = |kind: &str, number: Option<&str>, label: Option<&str>| {
            words.section(&Section {
                start: 0,
                kind: kind.into(),
                number: number.map(Into::into),
                label: label.map(Into::into),
            })
        };
        assert_eq!(named("verse", Some("1"), None), "Verse 1");
        assert_eq!(named("chorus", None, None), "Chorus");
        assert_eq!(named("pre-chorus", Some("2"), None), "Pre-chorus 2");
        assert_eq!(named("verse", Some("1"), Some("Coda")), "Coda");
        assert_eq!(named("anything", Some("3"), None), "Other 3");
        // Every colour is darkened to 4.5:1 against white, and no more
        // than it needs.
        for (_, hex) in SECTION_COLOURS {
            let shade = on_paper(rgb(hex));
            assert!(1.05 / (luminance(shade) + 0.05) >= 4.5, "{hex:06x}");
        }
        assert_eq!(on_paper(INK), INK);
        let order = Order {
            section_colours: BTreeMap::from([("verse".to_owned(), "#ffff00".to_owned())]),
            ..order()
        };
        let verse = section_colour("verse", &order);
        assert!(
            verse[2] < 0.01 && verse[0] > 0.3,
            "a darker yellow: {verse:?}"
        );
    }

    #[test]
    fn every_kind_has_an_icon_that_reads() {
        for kind in [
            "song",
            "slides",
            "countdown",
            "passage",
            "media",
            "presentation",
            "set",
            "web",
            "camera",
        ] {
            let (svg, _) = kind_icon(kind).unwrap();
            let d: Vec<&str> = path_data(svg).collect();
            assert!(!d.is_empty(), "{kind}");
            for d in d {
                assert!(BezPath::from_svg(d).is_ok(), "{kind}");
            }
        }
        assert!(kind_icon("heading").is_none());
    }

    #[test]
    fn writes_a_pdf_with_its_words_and_fonts() {
        let bytes = order_pdf(&order(), &Words::en_au());
        assert!(bytes.starts_with(b"%PDF-"));
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("/FontFile2"), "the font is embedded");
        assert!(text.contains("/ToUnicode"));
        assert!(
            text.contains("Sunday 6 December, morning"),
            "the title is in its info"
        );
        assert!(text.contains("/Count 1"));
    }

    #[test]
    fn long_orders_break_onto_more_pages() {
        let mut order = order();
        let words: Vec<String> = (0..40).map(|n| format!("Line {n}\nAnd another")).collect();
        for row in &mut order.rows {
            row.words.clone_from(&words);
        }
        let bytes = order_pdf(&order, &Words::en_au());
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains("/Count 1\n"), "more than one page");
    }

    #[test]
    fn dates_and_times_read_naturally() {
        let words = Words::en_au();
        assert_eq!(words.date("2026-12-06"), "Sunday 6 December 2026");
        assert_eq!(words.date("2027-01-01"), "Friday 1 January 2027");
        assert_eq!(words.date("soon"), "soon");
        assert_eq!(start_text(Some("10:00"), 270.0), "10:05 am");
        assert_eq!(start_text(None, 270.0), "4:30");
    }
}
