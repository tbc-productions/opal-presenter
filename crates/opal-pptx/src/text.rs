//! A shape's text, with each run's font, size and colour worked out: from
//! the run itself, then its paragraph's level in the shape, the matching
//! placeholder of the layout and of the master, the master's text styles,
//! and the presentation's defaults.

use roxmltree::Node;

use crate::colour::{Palette, Rgba};
use crate::drawing::{Context, Shadow, child, number, path, shadow};

/// A shape's text and how it sits in the shape.
#[derive(Debug, Clone, PartialEq)]
pub struct TextBody {
    /// Where the text sits top to bottom.
    pub anchor: Anchor,
    /// The space kept clear inside the shape's left, top, right and bottom.
    pub insets: [f64; 4],
    /// Whether lines wrap at the shape's edge.
    pub wrap: bool,
    /// What the file's author's app shrank the text by to fit: 1 for
    /// none.
    pub scale: f64,
    /// How much of the space between lines that app took away to fit, as
    /// a fraction of the line height: 0 for none.
    pub line_reduction: f64,
    /// Which way the text is turned in its shape.
    pub turn: Turn,
    /// The shape the words are bent into to fill their box, if any.
    pub warp: Option<Warp>,
    /// The paragraphs.
    pub paragraphs: Vec<Paragraph>,
}

/// A shape words are stretched and bent into, as word art is. A point of
/// the words is `across` and `down` them, each from 0 to 1; [`Warp::bent`]
/// says where in their box, measured the same way, it is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Warp {
    /// Which shape.
    pub kind: WarpKind,
    /// How far it bends, as a fraction of the box.
    pub by: f64,
}

/// The shapes words can be bent into: those with straight edges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WarpKind {
    /// Stretched to fill the box, and no more.
    Plain,
    /// Narrower towards the top.
    FadeUp,
    /// Narrower towards the bottom.
    FadeDown,
    /// Shorter towards the left.
    FadeLeft,
    /// Shorter towards the right.
    FadeRight,
    /// Climbing to the right.
    SlantUp,
    /// Falling to the right.
    SlantDown,
    /// Tallest in the middle, its top coming to a point.
    Triangle,
    /// Tallest in the middle, its bottom coming to a point.
    TriangleInverted,
    /// Bent upwards in the middle.
    Chevron,
    /// Bent downwards in the middle.
    ChevronInverted,
}

impl Warp {
    /// The warp a body names, if it is one Opal bends words into.
    fn read(node: Node<'_, '_>) -> Option<Self> {
        let (kind, usual) = match node.attribute("prst")? {
            "textPlain" => (WarpKind::Plain, 0.0),
            "textFadeUp" => (WarpKind::FadeUp, 33_333.0),
            "textFadeDown" => (WarpKind::FadeDown, 33_333.0),
            "textFadeLeft" => (WarpKind::FadeLeft, 33_333.0),
            "textFadeRight" => (WarpKind::FadeRight, 33_333.0),
            "textSlantUp" => (WarpKind::SlantUp, 55_556.0),
            "textSlantDown" => (WarpKind::SlantDown, 44_444.0),
            "textTriangle" => (WarpKind::Triangle, 50_000.0),
            "textTriangleInverted" => (WarpKind::TriangleInverted, 50_000.0),
            "textChevron" => (WarpKind::Chevron, 25_000.0),
            "textChevronInverted" => (WarpKind::ChevronInverted, 75_000.0),
            _ => return None,
        };
        let by = child(node, "avLst")
            .into_iter()
            .flat_map(|list| list.children())
            .filter(|guide| guide.has_tag_name("gd"))
            .find_map(|guide| crate::drawing::sound(guide.attribute("fmla")?.strip_prefix("val ")?))
            .unwrap_or(usual);
        // A fade stops short of a point, as PowerPoint's does.
        let most = match kind {
            WarpKind::FadeUp | WarpKind::FadeDown | WarpKind::FadeLeft | WarpKind::FadeRight => {
                0.49
            }
            _ => 1.0,
        };
        Some(Self {
            kind,
            by: (by / 100_000.0).clamp(0.0, most),
        })
    }

    /// Where in the box the point `across` and `down` the words is drawn.
    #[must_use]
    pub fn bent(self, across: f64, down: f64) -> (f64, f64) {
        let by = self.by;
        // 0 at each side and 1 in the middle.
        let peak = 1.0 - (2.0 * across - 1.0).abs();
        let between = |top: f64, bottom: f64| (across, top + (bottom - top) * down);
        let narrowed = by + across * (1.0 - 2.0 * by);
        match self.kind {
            WarpKind::Plain => (across, down),
            WarpKind::FadeUp => (narrowed + (across - narrowed) * down, down),
            WarpKind::FadeDown => (across + (narrowed - across) * down, down),
            WarpKind::FadeLeft => between(by * (1.0 - across), 1.0 - by * (1.0 - across)),
            WarpKind::FadeRight => between(by * across, 1.0 - by * across),
            WarpKind::SlantUp => between(by * (1.0 - across), 1.0 - by * across),
            WarpKind::SlantDown => between(by * across, 1.0 - by * (1.0 - across)),
            WarpKind::Triangle => between(by * (1.0 - peak), 1.0),
            WarpKind::TriangleInverted => between(0.0, by + (1.0 - by) * peak),
            WarpKind::Chevron => between(by * (1.0 - peak), 1.0 - by * peak),
            WarpKind::ChevronInverted => between((1.0 - by) * peak, by + (1.0 - by) * peak),
        }
    }
}

/// Which way text is turned in its shape.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Turn {
    /// Not turned: it reads across.
    #[default]
    None,
    /// A quarter turn clockwise: it reads down the shape.
    Down,
    /// A quarter turn the other way: it reads up the shape.
    Up,
}

/// Where text sits in its shape, top to bottom.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Anchor {
    /// At the top.
    #[default]
    Top,
    /// In the middle.
    Middle,
    /// At the bottom.
    Bottom,
}

/// How a paragraph's lines are set across.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Align {
    /// From the left.
    #[default]
    Left,
    /// Centred.
    Centre,
    /// From the right.
    Right,
    /// To both edges.
    Justify,
}

/// What starts a paragraph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bullet {
    /// A mark, such as "•".
    Mark(String),
    /// Its number in the list, from 1.
    Number(u32),
}

/// One paragraph.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Paragraph {
    /// How its lines are set across.
    pub align: Align,
    /// How deep it is in an outline, from 0.
    pub level: u8,
    /// What starts it, if anything.
    pub bullet: Option<Bullet>,
    /// How far its lines start from the text's left edge.
    pub margin: f64,
    /// How far its first line starts from `margin`; negative hangs the
    /// bullet to the left.
    pub indent: f64,
    /// Its line height as a multiple of the font's own.
    pub line_spacing: f64,
    /// The height of each of its lines in points, when the file fixes
    /// it; `line_spacing` is then not used.
    pub line_height: Option<f64>,
    /// The space above it, in points.
    pub space_before: f64,
    /// The space below it, in points.
    pub space_after: f64,
    /// Its own tab stops, each how far from the text's left edge, in
    /// order.
    pub tabs: Vec<(f64, TabAlign)>,
    /// How far apart the tab stops past its own are.
    pub tab_size: f64,
    /// The text size at its end, in points: how tall it is when empty.
    pub size: f64,
    /// Its text, in runs of one look each. A line break is a run of "\n".
    pub runs: Vec<Run>,
}

/// Which part of the text after a tab sits at the tab stop.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TabAlign {
    /// Its start.
    #[default]
    Left,
    /// Its middle.
    Centre,
    /// Its end.
    Right,
}

/// Text in one look.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is a look a run of text has or has not"
)]
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    /// The words.
    pub text: String,
    /// The font's family name, when the file names one.
    pub font: Option<String>,
    /// The size in points.
    pub size: f64,
    /// The colour.
    pub colour: Rgba,
    /// Bold.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
    /// Underlined.
    pub underline: bool,
    /// Struck through.
    pub strike: bool,
    /// How far it is raised above the line, as a fraction of its size:
    /// above 0 for superscript, below for subscript. Such text is drawn
    /// smaller.
    pub rise: f64,
    /// Whether it is shown in capitals whatever was typed.
    pub capitals: Capitals,
    /// The space added after each letter, in points; below 0 is tighter.
    pub letter_spacing: f64,
    /// The colour behind it, when it is highlighted.
    pub highlight: Option<Rgba>,
    /// The shadow it casts, if any.
    pub shadow: Option<Shadow>,
    /// The line round its letters, if any: its colour, and its width in
    /// points.
    pub outline: Option<(Rgba, f64)>,
    /// The colours that run through its letters in place of `colour`, if
    /// any.
    pub blend: Option<Blend>,
}

/// Colours that run into each other through letters.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Blend {
    /// Each colour and how far along it sits, from 0 to 1.
    pub stops: Vec<(f64, Rgba)>,
    /// The way the colours run, in degrees clockwise from left to right.
    /// Unused when `radial`.
    pub angle: f64,
    /// Whether the colours run out from the middle instead.
    pub radial: bool,
}

/// How text is shown in capitals whatever was typed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Capitals {
    /// As typed.
    #[default]
    None,
    /// All in capitals.
    All,
    /// All in capitals, those typed as small letters a little smaller.
    Small,
}

/// A space above or below a paragraph, as the file gives it.
#[derive(Clone, Copy)]
enum Space {
    Points(f64),
    /// A share of a line of the paragraph's text.
    Lines(f64),
}

impl Space {
    fn read(node: Node<'_, '_>, name: &str) -> Option<Self> {
        let space = child(node, name)?;
        // Hundredths of a point, or a percentage in thousandths.
        child(space, "spcPts")
            .and_then(|points| number(points, "val"))
            .map(|points| Self::Points((points / 100.0).clamp(0.0, LARGEST)))
            .or_else(|| {
                child(space, "spcPct")
                    .and_then(|share| number(share, "val"))
                    .map(|share| Self::Lines((share / 100_000.0).clamp(0.0, MOST_LINES)))
            })
    }

    /// In points, for text of `size`.
    fn points(self, size: f64) -> f64 {
        match self {
            Self::Points(points) => points,
            Self::Lines(lines) => lines * size * 1.2,
        }
    }
}

/// The text size when nothing sets one.
const DEFAULT_SIZE: f64 = 18.0;

/// The largest text PowerPoint sets, in points. Spacing between letters
/// and lines is held to it too.
const LARGEST: f64 = 4_000.0;

/// The most lines apart a paragraph's lines, or the space around it, can
/// be set as a share of a line.
const MOST_LINES: f64 = 100.0;

/// What a place that lists a run's effects says it casts.
#[derive(Clone, Copy)]
pub(crate) enum Cast {
    Nothing,
    Shadow(Shadow),
}

impl Cast {
    fn shadow(self) -> Option<Shadow> {
        match self {
            Self::Nothing => None,
            Self::Shadow(shadow) => Some(shadow),
        }
    }
}

/// A run's look, as far as one place sets it.
#[derive(Default, Clone)]
pub(crate) struct Look {
    pub(crate) size: Option<f64>,
    pub(crate) bold: Option<bool>,
    pub(crate) italic: Option<bool>,
    pub(crate) underline: Option<bool>,
    pub(crate) strike: Option<bool>,
    pub(crate) rise: Option<f64>,
    pub(crate) capitals: Option<Capitals>,
    pub(crate) letter_spacing: Option<f64>,
    pub(crate) highlight: Option<Rgba>,
    /// Set when the place lists its effects, even as none.
    pub(crate) shadow: Option<Cast>,
    /// Set when the place says what line its letters have: its colour
    /// and width, which is 0 for none.
    pub(crate) outline: Option<(Rgba, f64)>,
    pub(crate) colour: Option<Rgba>,
    /// Set when the place says what fills its letters: the colours that
    /// run through them, with no stops when it is one colour or none.
    pub(crate) blend: Option<Blend>,
    pub(crate) font: Option<String>,
}

impl Look {
    fn read(node: Option<Node<'_, '_>>, palette: &Palette) -> Self {
        let Some(node) = node else {
            return Self::default();
        };
        let flag = |name: &str| {
            node.attribute(name)
                .map(|value| matches!(value, "1" | "true"))
        };
        Self {
            // Hundredths of a point.
            size: number(node, "sz").map(|size| (size / 100.0).clamp(1.0, LARGEST)),
            bold: flag("b"),
            italic: flag("i"),
            underline: node.attribute("u").map(|line| line != "none"),
            strike: node.attribute("strike").map(|line| line != "noStrike"),
            // Thousandths of a percent of the size.
            rise: number(node, "baseline").map(|rise| (rise / 100_000.0).clamp(-1.0, 1.0)),
            capitals: node.attribute("cap").map(|capitals| match capitals {
                "all" => Capitals::All,
                "small" => Capitals::Small,
                _ => Capitals::None,
            }),
            // Hundredths of a point.
            letter_spacing: number(node, "spc")
                .map(|space| (space / 100.0).clamp(-LARGEST, LARGEST)),
            highlight: child(node, "highlight").and_then(|fill| palette.colour(fill)),
            shadow: child(node, "effectLst")
                .map(|effects| shadow(effects, palette).map_or(Cast::Nothing, Cast::Shadow)),
            outline: child(node, "ln").and_then(|line| {
                if child(line, "noFill").is_some() {
                    return Some(([0; 4], 0.0));
                }
                let colour = child(line, "solidFill").and_then(|fill| palette.colour(fill))?;
                // The file's units to points; a line with no width is the
                // thinnest.
                let width = crate::drawing::line_width(line).unwrap_or(9_525.0) / 12_700.0;
                Some((colour, width))
            }),
            colour: child(node, "solidFill")
                .and_then(|fill| palette.colour(fill))
                // Letters filled with a blend have its first colour where
                // only one can be shown, and hollow ones are clear.
                .or_else(|| {
                    let stops = child(child(node, "gradFill")?, "gsLst")?;
                    palette.colour(stops.children().find(Node::is_element)?)
                })
                .or_else(|| child(node, "noFill").map(|_| [0, 0, 0, 0])),
            blend: node
                .children()
                .find(|fill| {
                    matches!(
                        fill.tag_name().name(),
                        "solidFill" | "gradFill" | "noFill" | "pattFill" | "blipFill"
                    )
                })
                .map(|fill| {
                    Some(fill)
                        .filter(|fill| fill.has_tag_name("gradFill"))
                        .and_then(|fill| crate::drawing::blend(fill, palette))
                        .unwrap_or_default()
                }),
            font: child(node, "latin")
                .and_then(|face| face.attribute("typeface"))
                .and_then(|name| palette.font(name)),
        }
    }

    /// This look, with what it leaves unset taken from `other`.
    pub(crate) fn or(self, other: Self) -> Self {
        Self {
            size: self.size.or(other.size),
            bold: self.bold.or(other.bold),
            italic: self.italic.or(other.italic),
            underline: self.underline.or(other.underline),
            strike: self.strike.or(other.strike),
            rise: self.rise.or(other.rise),
            capitals: self.capitals.or(other.capitals),
            letter_spacing: self.letter_spacing.or(other.letter_spacing),
            highlight: self.highlight.or(other.highlight),
            shadow: self.shadow.or(other.shadow),
            outline: self.outline.or(other.outline),
            colour: self.colour.or(other.colour),
            blend: self.blend.or(other.blend),
            font: self.font.or(other.font),
        }
    }
}

/// What a place says starts a paragraph: nothing, said outright, or a
/// bullet.
#[derive(Clone)]
enum Start {
    Nothing,
    With(Bullet),
}

/// A paragraph's settings, as far as one place sets them.
#[derive(Default, Clone)]
struct Setting {
    align: Option<Align>,
    bullet: Option<Start>,
    margin: Option<f64>,
    indent: Option<f64>,
    line_spacing: Option<f64>,
    line_height: Option<f64>,
    space_before: Option<Space>,
    space_after: Option<Space>,
    tabs: Option<Vec<(f64, TabAlign)>>,
    tab_size: Option<f64>,
}

impl Setting {
    fn read(node: Option<Node<'_, '_>>) -> Self {
        let Some(node) = node else {
            return Self::default();
        };
        let bullet = if child(node, "buNone").is_some() {
            Some(Start::Nothing)
        } else if let Some(mark) = child(node, "buChar").and_then(|mark| mark.attribute("char")) {
            Some(Start::With(Bullet::Mark(mark.to_owned())))
        } else {
            child(node, "buAutoNum").map(|list| {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let start = number(list, "startAt").map_or(1, |start| start.max(1.0) as u32);
                Start::With(Bullet::Number(start))
            })
        };
        Self {
            align: node.attribute("algn").map(|align| match align {
                "ctr" => Align::Centre,
                "r" => Align::Right,
                "just" | "dist" => Align::Justify,
                _ => Align::Left,
            }),
            bullet,
            margin: number(node, "marL"),
            indent: number(node, "indent"),
            tabs: child(node, "tabLst").map(|list| {
                let mut tabs: Vec<(f64, TabAlign)> = list
                    .children()
                    .filter(|tab| tab.tag_name().name() == "tab")
                    .filter_map(|tab| {
                        let align = match tab.attribute("algn") {
                            Some("ctr") => TabAlign::Centre,
                            // A decimal stop lines numbers up on their
                            // point: whole numbers sit as at a right one.
                            Some("r" | "dec") => TabAlign::Right,
                            _ => TabAlign::Left,
                        };
                        Some((number(tab, "pos")?, align))
                    })
                    .collect();
                tabs.sort_by(|a, b| a.0.total_cmp(&b.0));
                tabs
            }),
            tab_size: number(node, "defTabSz"),
            // A percentage in thousandths.
            line_spacing: path(node, &["lnSpc", "spcPct"])
                .and_then(|spacing| number(spacing, "val"))
                .map(|spacing| (spacing / 100_000.0).clamp(0.0, MOST_LINES)),
            // Hundredths of a point.
            line_height: path(node, &["lnSpc", "spcPts"])
                .and_then(|spacing| number(spacing, "val"))
                .map(|spacing| (spacing / 100.0).clamp(0.0, LARGEST)),
            space_before: Space::read(node, "spcBef"),
            space_after: Space::read(node, "spcAft"),
        }
    }

    fn or(self, other: Self) -> Self {
        Self {
            align: self.align.or(other.align),
            bullet: self.bullet.or(other.bullet),
            margin: self.margin.or(other.margin),
            indent: self.indent.or(other.indent),
            line_spacing: self.line_spacing.or(other.line_spacing),
            line_height: self.line_height.or(other.line_height),
            space_before: self.space_before.or(other.space_before),
            space_after: self.space_after.or(other.space_after),
            tabs: self.tabs.or(other.tabs),
            tab_size: self.tab_size.or(other.tab_size),
        }
    }
}

/// The layout's and the master's placeholder that the slide's `placeholder`
/// stands in for, each if there is one.
pub(crate) fn patterns<'a>(
    placeholder: Node<'a, 'a>,
    context: &Context<'a>,
) -> [Option<Node<'a, 'a>>; 2] {
    let find = |root: Node<'a, 'a>, kind: Option<&str>, index: Option<&str>| {
        let all = || {
            path(root, &["cSld", "spTree"])
                .into_iter()
                .flat_map(|tree| tree.children())
                .filter_map(|shape| Some((shape, path(shape, &["nvSpPr", "nvPr", "ph"])?)))
        };
        let by_index =
            index.and_then(|index| all().find(|(_, found)| found.attribute("idx") == Some(index)));
        by_index
            .or_else(|| {
                all().find(|(_, found)| {
                    kind.is_some() && family(found.attribute("type")) == family(kind)
                })
            })
            .map(|(shape, _)| shape)
    };
    let (kind, index) = (placeholder.attribute("type"), placeholder.attribute("idx"));
    let layout = context
        .layout
        .and_then(|layout| find(layout.xml, kind, index));
    // The layout's placeholder says what kind it is when the slide's
    // doesn't; the master's are matched by kind alone.
    let kind = kind.or_else(|| {
        path(layout?, &["nvSpPr", "nvPr", "ph"]).and_then(|found| found.attribute("type"))
    });
    let master = context
        .master
        .and_then(|master| find(master.xml, Some(kind.unwrap_or("body")), None));
    [layout, master]
}

/// The kind of placeholder a kind behaves as: a centred title is a title,
/// and a subtitle or content is body text.
fn family(kind: Option<&str>) -> &str {
    match kind {
        Some("title" | "ctrTitle") => "title",
        Some("body" | "subTitle" | "obj") | None => "body",
        Some(other) => other,
    }
}

/// Where a shape's text looks for what it doesn't set itself, nearest
/// first.
pub(crate) struct Chain<'a> {
    /// Elements that hold a style for each level (`lvl1pPr` and so on).
    styles: Vec<Node<'a, 'a>>,
    /// The shape's own text settings, then its patterns'.
    bodies: Vec<Node<'a, 'a>>,
}

impl<'a> Chain<'a> {
    pub(crate) fn new(
        shape: Node<'a, 'a>,
        placeholder: Option<Node<'a, 'a>>,
        patterns: [Option<Node<'a, 'a>>; 2],
        context: &Context<'a>,
    ) -> Self {
        let shapes = std::iter::once(shape).chain(patterns.into_iter().flatten());
        let mut styles = Vec::new();
        let mut bodies = Vec::new();
        for shape in shapes {
            styles.extend(path(shape, &["txBody", "lstStyle"]));
            bodies.extend(path(shape, &["txBody", "bodyPr"]));
        }
        if let Some(placeholder) = placeholder {
            let kind = placeholder
                .attribute("type")
                .or_else(|| path(patterns[0]?, &["nvSpPr", "nvPr", "ph"])?.attribute("type"));
            let style = match family(kind) {
                "title" => "titleStyle",
                "body" => "bodyStyle",
                _ => "otherStyle",
            };
            styles.extend(
                context
                    .master
                    .and_then(|master| path(master.xml, &["txStyles", style])),
            );
        }
        styles.extend(context.defaults);
        Self { styles, bodies }
    }

    /// Each place's settings for paragraphs at `level`, nearest first.
    fn levels(&self, level: u8) -> impl Iterator<Item = Node<'a, 'a>> + '_ {
        let name = format!("lvl{}pPr", level + 1);
        self.styles
            .iter()
            .filter_map(move |style| child(*style, &name))
    }

    /// A text setting's value from the nearest place that has it.
    fn body(&self, name: &str) -> Option<&'a str> {
        self.bodies.iter().find_map(|body| body.attribute(name))
    }
}

/// Reads the text in `body`.
pub(crate) fn body(
    body: Node<'_, '_>,
    chain: &Chain<'_>,
    style: Option<Node<'_, '_>>,
    context: &Context<'_>,
) -> TextBody {
    let palette = context.palette;
    // The shape's style can colour its text; then the theme's text colour.
    let fallback = Look {
        colour: style
            .and_then(|style| child(style, "fontRef"))
            .and_then(|font| palette.colour(font))
            .or_else(|| palette.text()),
        ..Look::default()
    };
    body_with(body, chain, &fallback, context)
}

/// Reads the text in `body`, with `fallback` for what nothing else sets.
pub(crate) fn body_with(
    body: Node<'_, '_>,
    chain: &Chain<'_>,
    fallback: &Look,
    context: &Context<'_>,
) -> TextBody {
    let inset = |name: &str, usual: f64| {
        chain
            .body(name)
            .and_then(crate::drawing::length)
            .unwrap_or(usual)
    };
    let mut counts: Vec<(u8, u32)> = Vec::new();
    let mut paragraphs: Vec<Paragraph> = body
        .children()
        .filter(|node| node.has_tag_name("p"))
        .map(|paragraph| self::paragraph(paragraph, chain, fallback, context, &mut counts))
        .collect();
    // Text that is all empty paragraphs is no text: a placeholder nobody
    // typed in shows nothing in a show.
    if paragraphs
        .iter()
        .all(|paragraph| paragraph.runs.iter().all(|run| run.text.trim().is_empty()))
    {
        paragraphs.clear();
    }
    TextBody {
        anchor: match chain.body("anchor") {
            Some("ctr") => Anchor::Middle,
            Some("b") => Anchor::Bottom,
            _ => Anchor::Top,
        },
        insets: [
            inset("lIns", 91_440.0),
            inset("tIns", 45_720.0),
            inset("rIns", 91_440.0),
            inset("bIns", 45_720.0),
        ],
        wrap: chain.body("wrap") != Some("none"),
        turn: match chain.body("vert") {
            Some("vert" | "eaVert" | "mongolianVert") => Turn::Down,
            Some("vert270") => Turn::Up,
            _ => Turn::None,
        },
        // A percentage in thousandths, on the shape's own settings only.
        scale: path(body, &["bodyPr", "normAutofit"])
            .and_then(|fit| number(fit, "fontScale"))
            .map_or(1.0, |scale| scale / 100_000.0),
        line_reduction: path(body, &["bodyPr", "normAutofit"])
            .and_then(|fit| number(fit, "lnSpcReduction"))
            .map_or(0.0, |less| less / 100_000.0),
        // On the shape's own settings only.
        warp: path(body, &["bodyPr", "prstTxWarp"]).and_then(Warp::read),
        paragraphs,
    }
}

/// Reads one paragraph. `counts` is how far each level's numbered list
/// has got.
fn paragraph(
    paragraph: Node<'_, '_>,
    chain: &Chain<'_>,
    fallback: &Look,
    context: &Context<'_>,
    counts: &mut Vec<(u8, u32)>,
) -> Paragraph {
    let palette = context.palette;
    {
        let own = child(paragraph, "pPr");
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let level = own
            .and_then(|own| number(own, "lvl"))
            .map_or(0, |level| level.clamp(0.0, 8.0) as u8);
        let setting = chain
            .levels(level)
            .fold(Setting::read(own), |setting, level| {
                setting.or(Setting::read(Some(level)))
            });
        let base = chain.levels(level).fold(Look::default(), |look, level| {
            look.or(Look::read(child(level, "defRPr"), palette))
        });
        let runs: Vec<Run> = paragraph
            .children()
            .filter_map(|node| {
                let text = match node.tag_name().name() {
                    "br" => "\n".to_owned(),
                    "fld" if node.attribute("type") == Some("slidenum") => {
                        context.number.to_string()
                    }
                    "r" | "fld" => child(node, "t")?.text().unwrap_or_default().to_owned(),
                    _ => return None,
                };
                let look = Look::read(child(node, "rPr"), palette)
                    .or(base.clone())
                    .or(fallback.clone());
                Some(Run {
                    text,
                    font: look.font.or_else(|| palette.minor.clone()),
                    size: look.size.unwrap_or(DEFAULT_SIZE),
                    colour: look.colour.unwrap_or([0, 0, 0, 255]),
                    bold: look.bold.unwrap_or(false),
                    italic: look.italic.unwrap_or(false),
                    underline: look.underline.unwrap_or(false),
                    strike: look.strike.unwrap_or(false),
                    rise: look.rise.unwrap_or(0.0),
                    capitals: look.capitals.unwrap_or_default(),
                    letter_spacing: look.letter_spacing.unwrap_or(0.0),
                    highlight: look.highlight,
                    shadow: look.shadow.and_then(Cast::shadow),
                    outline: look.outline.filter(|(_, width)| *width > 0.0),
                    blend: look.blend.filter(|blend| blend.stops.len() > 1),
                })
            })
            .collect();
        // A numbered paragraph counts on from the one before it at its
        // level; anything else at that level, or shallower, starts again.
        counts.retain(|(depth, _)| *depth <= level);
        let start = match setting.bullet {
            Some(Start::With(bullet)) if !runs.is_empty() => Some(bullet),
            _ => None,
        };
        let bullet = match start {
            Some(Bullet::Number(start)) => {
                let number = match counts.last_mut() {
                    Some((depth, count)) if *depth == level => {
                        *count += 1;
                        *count
                    }
                    _ => {
                        counts.push((level, start));
                        start
                    }
                };
                Some(Bullet::Number(number))
            }
            other => {
                counts.retain(|(depth, _)| *depth < level);
                other
            }
        };
        // A space given in lines is of the paragraph's largest text.
        let tallest = runs
            .iter()
            .map(|run| run.size)
            .fold(0.0, f64::max)
            .max(if runs.is_empty() { DEFAULT_SIZE } else { 0.0 });
        Paragraph {
            align: setting.align.unwrap_or_default(),
            level,
            bullet,
            margin: setting.margin.unwrap_or(0.0),
            indent: setting.indent.unwrap_or(0.0),
            line_spacing: setting.line_spacing.unwrap_or(1.0),
            line_height: setting.line_height,
            space_before: setting
                .space_before
                .map_or(0.0, |space| space.points(tallest)),
            space_after: setting
                .space_after
                .map_or(0.0, |space| space.points(tallest)),
            tabs: setting.tabs.unwrap_or_default(),
            // An inch, unless the file says.
            tab_size: setting.tab_size.unwrap_or(914_400.0),
            size: Look::read(child(paragraph, "endParaRPr"), palette)
                .or(base)
                .size
                .unwrap_or(DEFAULT_SIZE),
            runs,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_bent_into_the_shape_their_body_names() {
        let read = |inner: &str| {
            let xml = format!(r#"<w xmlns:a="a">{inner}</w>"#);
            let doc = roxmltree::Document::parse(&xml).unwrap();
            Warp::read(doc.root_element().first_element_child().unwrap())
        };
        let near = |(x, y): (f64, f64), (to_x, to_y): (f64, f64)| {
            assert!(
                (x - to_x).abs() < 1e-9 && (y - to_y).abs() < 1e-9,
                "{x}, {y}"
            );
        };
        // A fade is narrower at the top by its usual third each side.
        let fade = read(r#"<a:prstTxWarp prst="textFadeUp"/>"#).unwrap();
        assert_eq!(fade.kind, WarpKind::FadeUp);
        near(fade.bent(0.0, 0.0), (33_333.0 / 100_000.0, 0.0));
        near(fade.bent(1.0, 0.0), (1.0 - 33_333.0 / 100_000.0, 0.0));
        near(fade.bent(0.0, 1.0), (0.0, 1.0));
        near(fade.bent(0.5, 0.5), (0.5, 0.5));
        // An inverted chevron, by what the file says: its middle hangs.
        let chevron = read(
            r#"<a:prstTxWarp prst="textChevronInverted"><a:avLst><a:gd name="adj" fmla="val 60000"/></a:avLst></a:prstTxWarp>"#,
        )
        .unwrap();
        near(chevron.bent(0.0, 0.0), (0.0, 0.0));
        near(chevron.bent(0.5, 0.0), (0.5, 0.4));
        near(chevron.bent(0.0, 1.0), (0.0, 0.6));
        near(chevron.bent(0.5, 1.0), (0.5, 1.0));
        // A slant climbs: its left end is lower than its right.
        let slant = read(r#"<a:prstTxWarp prst="textSlantUp"/>"#).unwrap();
        assert!(slant.bent(0.0, 0.0).1 > slant.bent(1.0, 0.0).1);
        // A fade never comes to a point, whatever the file says.
        let most = read(
            r#"<a:prstTxWarp prst="textFadeDown"><a:avLst><a:gd name="adj" fmla="val 99999999"/></a:avLst></a:prstTxWarp>"#,
        )
        .unwrap();
        assert!(most.bent(0.0, 1.0).0 < most.bent(1.0, 1.0).0);
        // No shape, and a shape that isn't bent yet, leave the words be.
        assert_eq!(read(r#"<a:prstTxWarp prst="textNoShape"/>"#), None);
        assert_eq!(read(r#"<a:prstTxWarp prst="textWave1"/>"#), None);
    }

    #[test]
    fn letters_keep_a_blend_until_a_nearer_place_fills_them_otherwise() {
        let palette = Palette::default();
        let look = |inner: &str| {
            let xml = format!(r#"<a:rPr xmlns:a="a">{inner}</a:rPr>"#);
            let doc = roxmltree::Document::parse(&xml).unwrap();
            Look::read(Some(doc.root_element()), &palette)
        };
        let blend = r#"<a:gradFill><a:gsLst><a:gs pos="100000"><a:srgbClr val="0000FF"/></a:gs><a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs></a:gsLst><a:lin ang="5400000"/></a:gradFill>"#;
        // The colours in order, and a quarter turn from left to right.
        let read = look(blend).blend.unwrap();
        assert_eq!(
            read.stops,
            vec![(0.0, [255, 0, 0, 255]), (1.0, [0, 0, 255, 255])]
        );
        assert!((read.angle - 90.0).abs() < 1e-9 && !read.radial);
        // A place that says nothing of the fill leaves the blend be.
        let kept = look(r#"<a:latin typeface="Inter"/>"#).or(look(blend));
        assert_eq!(kept.blend.unwrap().stops.len(), 2);
        // One colour nearer the words takes its place.
        let one = look(r#"<a:solidFill><a:srgbClr val="00FF00"/></a:solidFill>"#).or(look(blend));
        assert_eq!(one.blend, Some(Blend::default()));
        assert_eq!(one.colour, Some([0, 255, 0, 255]));
    }
}
