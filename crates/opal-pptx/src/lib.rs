//! Reads `PowerPoint` (`.pptx`) presentations: their slides, in the order
//! they show, with each slide's speaker notes and whether it plays
//! animations on a click ([`Presentation`]), and each slide as something
//! to draw ([`Deck`]): its shapes, pictures and text, with every property
//! worked out through the slide's layout, master and theme.
//!
//! A `.pptx` file is a zip of XML parts. Nothing here draws a slide, and
//! nothing needs `PowerPoint`. A part that is missing or can't be read
//! costs only what it held: the slide is still listed. What a slide has
//! that isn't understood is named ([`Drawing::unknown`]) and left out.

use std::io::{Read, Seek};
use std::path::Path;

mod chart;
mod colour;
mod drawing;
mod fonts;
mod geometry;
mod linked;
mod notes;
mod solid;
mod table;
mod text;
mod timeline;
mod transition;

pub use chart::{Beside, Chart, ChartGroup, ChartKind, LegendSide, Series, Stacking};
pub use colour::Rgba;
pub use drawing::{
    Dash, Deck, Drawing, EndKind, Fill, Frame, Line, LineEnd, Media, MorphBy, Recolour, Reflection,
    Shadow, Shape, ShapeKind,
};
pub use fonts::Carried;
pub use geometry::{Outline, Segment};
pub use linked::{is_midi, linked_address, linked_name, linked_on_web, linked_places};
pub use notes::NoteMark;
pub use solid::Solid;
pub use text::{
    Align, Anchor, Blend, Bullet, Capitals, Paragraph, Run, TabAlign, TextBody, Turn, Warp,
    WarpKind,
};
pub use timeline::{
    Build, Changed, Each, Effect, EffectClass, EffectKind, Moving, Paint, Part, PartState, Seen,
    Side, Timeline,
};
pub use transition::{SlideTransition, Timing, Towards, TransitionKind};

/// The most read of any one part of the file: a slide's XML is far smaller.
const PART_LIMIT: u64 = 32 * 1024 * 1024;

/// The relationships namespace, which `r:id` is in.
const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// The most read of one picture or other file kept in a presentation.
const MEDIA_LIMIT: u64 = 256 * 1024 * 1024;

/// Reads the parts named `names` from the presentation file at `path`,
/// such as its pictures. A part that is missing, or larger than Opal
/// reads, is left out.
#[must_use]
pub fn parts(path: &Path, names: &[String]) -> Vec<(String, Vec<u8>)> {
    let Some(mut zip) = std::fs::File::open(path)
        .ok()
        .and_then(|file| zip::ZipArchive::new(file).ok())
    else {
        return Vec::new();
    };
    names
        .iter()
        .filter_map(|name| {
            let part = zip.by_name(name).ok()?;
            if part.size() > MEDIA_LIMIT {
                return None;
            }
            let mut bytes = Vec::new();
            part.take(MEDIA_LIMIT).read_to_end(&mut bytes).ok()?;
            Some((name.clone(), bytes))
        })
        .collect()
}

/// The videos and sounds the presentation file at `path` links to instead
/// of keeping, as the file writes each link, in the order of its slides'
/// parts and each once. Empty for a file that can't be read.
#[must_use]
pub fn linked_media(path: &Path) -> Vec<String> {
    let Ok(file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let Ok(zip) = zip::ZipArchive::new(file) else {
        return Vec::new();
    };
    let mut names: Vec<String> = zip
        .file_names()
        .filter_map(Result::ok)
        .filter(|name| name.starts_with("ppt/slides/_rels/") && name.ends_with(".rels"))
        .map(std::borrow::Cow::into_owned)
        .collect();
    names.sort_unstable();
    let mut parts = Parts(zip);
    let mut all = Vec::new();
    for name in names {
        for link in parts
            .text(&name)
            .map_or_default(|text| linked::links(&text))
        {
            if !all.contains(&link) {
                all.push(link);
            }
        }
    }
    all
}

/// The most copied out of one video or sound.
const COPY_LIMIT: u64 = 8 * 1024 * 1024 * 1024;

/// Copies the part named `name` of the presentation file at `path` to the
/// file `to`, a little at a time: a video can be far larger than fits in
/// memory. Gives how many bytes were copied.
///
/// # Errors
///
/// When the file or the part can't be read, the part is larger than Opal
/// copies, or `to` can't be written.
pub fn copy_part(path: &Path, name: &str, to: &Path) -> std::io::Result<u64> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path)?)?;
    let part = zip.by_name(name)?;
    if part.size() > COPY_LIMIT {
        return Err(std::io::Error::other("the part is too large"));
    }
    let mut out = std::fs::File::create(to)?;
    std::io::copy(&mut part.take(COPY_LIMIT), &mut out)
}

/// A presentation's slides, in order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Presentation {
    /// Every slide, hidden ones included.
    pub slides: Vec<Slide>,
}

/// What Opal knows of one slide.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Slide {
    /// Whether it is hidden: a slide show skips it.
    pub hidden: bool,
    /// Whether it has an animation that waits for a click, so it takes
    /// more than one press to get through.
    pub clicks: bool,
    /// How many clicks its animations take before it is all shown: each
    /// brings something in or takes something out.
    pub builds: usize,
    /// Its speaker notes as plain text, a line for each paragraph (a
    /// bulleted or numbered one after its bullet or number); empty when it
    /// has none.
    pub notes: String,
    /// Where the notes are bold, italic, underlined or struck through.
    pub notes_marks: Vec<NoteMark>,
    /// How it comes in, and when the show moves on from it by itself.
    pub timing: Timing,
}

impl Presentation {
    /// Reads the presentation file at `path`. `None` for a file that is
    /// missing, isn't a `.pptx` file, or can't be read.
    #[must_use]
    pub fn open(path: &Path) -> Option<Self> {
        Self::read(std::fs::File::open(path).ok()?)
    }

    /// Reads a presentation from `file`'s bytes. `None` when they aren't a
    /// `.pptx` file.
    #[must_use]
    pub fn read(file: impl Read + Seek) -> Option<Self> {
        let mut parts = Parts(zip::ZipArchive::new(file).ok()?);
        let presentation = parts.text("ppt/presentation.xml")?;
        let presentation = roxmltree::Document::parse(&presentation).ok()?;
        let links = Links::of(&mut parts, "ppt/presentation.xml");
        let slides = presentation
            .descendants()
            .filter(|node| node.has_tag_name("sldId"))
            .filter_map(|node| links.target(node.attribute((RELATIONSHIPS, "id"))?))
            .map(|name| slide(&mut parts, &name))
            .collect();
        Some(Self { slides })
    }

    /// Every shown slide of the presentation file at `path` as something
    /// to draw. `None` for a file that is missing or isn't a `.pptx` file.
    #[must_use]
    pub fn drawings(path: &Path) -> Option<Deck> {
        drawing::deck(std::fs::File::open(path).ok()?)
    }

    /// Every shown slide of the presentation in `file`'s bytes as
    /// something to draw.
    #[must_use]
    pub fn read_drawings(file: impl Read + Seek) -> Option<Deck> {
        drawing::deck(file)
    }

    /// The slides a slide show shows: all but the hidden ones.
    pub fn shown(&self) -> impl Iterator<Item = &Slide> {
        self.slides.iter().filter(|slide| !slide.hidden)
    }

    /// The slides that play an animation on a click, from 0, counting only
    /// the slides a show shows.
    #[must_use]
    pub fn animated(&self) -> Vec<usize> {
        self.shown()
            .enumerate()
            .filter_map(|(at, slide)| slide.clicks.then_some(at))
            .collect()
    }

    /// How many clicks each shown slide's animations take, in order;
    /// empty when none takes any.
    #[must_use]
    pub fn builds(&self) -> Vec<usize> {
        if self.shown().all(|slide| slide.builds == 0) {
            return Vec::new();
        }
        self.shown().map(|slide| slide.builds).collect()
    }

    /// Each shown slide's notes, in order; empty when none has any.
    #[must_use]
    pub fn notes(&self) -> Vec<String> {
        if self.shown().all(|slide| slide.notes.is_empty()) {
            return Vec::new();
        }
        self.shown().map(|slide| slide.notes.clone()).collect()
    }

    /// Each shown slide's timing, in order; empty when no slide has a
    /// transition or moves on by itself.
    #[must_use]
    pub fn timings(&self) -> Vec<Timing> {
        if self.shown().all(|slide| slide.timing == Timing::default()) {
            return Vec::new();
        }
        self.shown().map(|slide| slide.timing).collect()
    }

    /// Each shown slide's formatting of its notes, in order; empty when no
    /// slide's notes have any.
    #[must_use]
    pub fn notes_marks(&self) -> Vec<Vec<NoteMark>> {
        if self.shown().all(|slide| slide.notes_marks.is_empty()) {
            return Vec::new();
        }
        self.shown()
            .map(|slide| slide.notes_marks.clone())
            .collect()
    }
}

/// The file's parts, read by name.
struct Parts<R: Read + Seek>(zip::ZipArchive<R>);

impl<R: Read + Seek> Parts<R> {
    fn text(&mut self, name: &str) -> Option<String> {
        let mut text = String::new();
        self.0
            .by_name(name)
            .ok()?
            .take(PART_LIMIT)
            .read_to_string(&mut text)
            .ok()?;
        Some(text)
    }

    fn bytes(&mut self, name: &str) -> Option<Vec<u8>> {
        let mut bytes = Vec::new();
        self.0
            .by_name(name)
            .ok()?
            .take(PART_LIMIT)
            .read_to_end(&mut bytes)
            .ok()?;
        Some(bytes)
    }
}

/// A part's relationships: the other parts it names, by id and by kind.
struct Links {
    /// The folder the part is in, which targets are relative to.
    folder: String,
    /// Each relationship's id, type and target.
    all: Vec<(String, String, String)>,
    /// The id and target of each link to somewhere outside the file.
    outside: Vec<(String, String)>,
}

impl Links {
    /// The relationships of the part named `part` (none when it has no
    /// relationships part).
    fn of<R: Read + Seek>(parts: &mut Parts<R>, part: &str) -> Self {
        let (folder, file) = part.rsplit_once('/').unwrap_or(("", part));
        let mut all = Vec::new();
        let mut outside = Vec::new();
        let text = parts.text(&format!("{folder}/_rels/{file}.rels"));
        let links = text
            .as_deref()
            .and_then(|text| roxmltree::Document::parse(text).ok());
        for node in links.iter().flat_map(roxmltree::Document::descendants) {
            if !node.has_tag_name("Relationship") {
                continue;
            }
            let (Some(id), Some(target)) = (node.attribute("Id"), node.attribute("Target")) else {
                continue;
            };
            // A link to somewhere outside the file is no part.
            if node.attribute("TargetMode") == Some("External") {
                outside.push((id.to_owned(), target.to_owned()));
            } else {
                let kind = node.attribute("Type").unwrap_or_default();
                all.push((id.to_owned(), kind.to_owned(), target.to_owned()));
            }
        }
        Self {
            folder: folder.to_owned(),
            all,
            outside,
        }
    }

    /// Where the link with `id` to somewhere outside the file goes, as
    /// the file writes it.
    fn outside(&self, id: &str) -> Option<&str> {
        self.outside
            .iter()
            .find(|(found, _)| found == id)
            .map(|(_, target)| target.as_str())
    }

    /// The part the relationship with `id` names.
    fn target(&self, id: &str) -> Option<String> {
        self.all
            .iter()
            .find(|(found, ..)| found == id)
            .map(|(.., target)| self.resolve(target))
    }

    /// The id and part of every relationship of the kind ending `kind`.
    fn all_of_kind(&self, kind: &str) -> Vec<(String, String)> {
        self.all
            .iter()
            .filter(|(_, found, _)| found.ends_with(kind))
            .map(|(id, _, target)| (id.clone(), self.resolve(target)))
            .collect()
    }

    /// The part the first relationship of the kind ending `kind` names.
    fn of_kind(&self, kind: &str) -> Option<String> {
        self.all
            .iter()
            .find(|(_, found, _)| found.ends_with(kind))
            .map(|(.., target)| self.resolve(target))
    }

    /// A target as a part's name: from the file's top when it starts with
    /// `/`, else from this part's folder, with `..` and `.` worked out.
    fn resolve(&self, target: &str) -> String {
        let mut names: Vec<&str> = Vec::new();
        let from = match target.strip_prefix('/') {
            Some(absolute) => absolute.to_owned(),
            None => format!("{}/{target}", self.folder),
        };
        for name in from.split('/') {
            match name {
                "" | "." => {}
                ".." => {
                    names.pop();
                }
                name => names.push(name),
            }
        }
        names.join("/")
    }
}

/// Reads the slide part named `name`. A slide that can't be read is still
/// a slide, with nothing known about it.
fn slide<R: Read + Seek>(parts: &mut Parts<R>, name: &str) -> Slide {
    let Some(text) = parts.text(name) else {
        return Slide::default();
    };
    let Ok(xml) = roxmltree::Document::parse(&text) else {
        return Slide::default();
    };
    let notes = Links::of(parts, name)
        .of_kind("/notesSlide")
        .and_then(|notes| parts.text(&notes))
        .map_or_else(Default::default, |notes| notes::read(&notes));
    let (notes, notes_marks) = notes;
    let timeline = timeline::timeline(
        drawing::child(xml.root_element(), "timing"),
        None,
        &drawing::clicked_media(&xml),
    );
    let mut timing = transition::read(&xml);
    // A slide that moves on by itself first lets what starts with it
    // play out.
    if let Some(after) = &mut timing.advance_after {
        *after = after.max(timeline.settles().min(600.0));
    }
    Slide {
        hidden: matches!(xml.root_element().attribute("show"), Some("0" | "false")),
        clicks: xml.descendants().any(|node| {
            node.has_tag_name("cTn") && node.attribute("nodeType") == Some("clickEffect")
        }),
        builds: timeline.clicks(),
        notes,
        notes_marks,
        timing,
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;
    use std::io::{Cursor, Write as _};

    use super::*;

    const MAIN: &str = r#"xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
    const NOTES_KIND: &str =
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide";
    const CLICK: &str = r#"<p:timing><p:tnLst><p:par><p:cTn id="1" nodeType="tmRoot"><p:childTnLst><p:seq><p:cTn id="2" nodeType="mainSeq"><p:childTnLst><p:par><p:cTn id="3"><p:childTnLst><p:par><p:cTn id="5" presetClass="entr" nodeType="clickEffect"/></p:par></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:seq></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"#;
    const AFTER: &str = r#"<p:timing><p:tnLst><p:par><p:cTn id="1" nodeType="tmRoot"><p:childTnLst><p:par><p:cTn id="5" presetClass="entr" nodeType="afterEffect"/></p:par></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"#;

    fn slide_xml(show: Option<&str>, timing: &str) -> String {
        format!(
            r#"<?xml version="1.0"?><p:sld {MAIN}{}><p:cSld/>{timing}</p:sld>"#,
            show.map_or_else(String::new, |show| format!(r#" show="{show}""#))
        )
    }

    /// A notes page: the slide's picture, a body with `paragraphs`, and a
    /// page number.
    fn notes_xml(paragraphs: &str) -> String {
        format!(
            r#"<?xml version="1.0"?><p:notes {MAIN}><p:cSld><p:spTree><p:sp><p:nvSpPr><p:nvPr><p:ph type="sldImg"/></p:nvPr></p:nvSpPr></p:sp><p:sp><p:nvSpPr><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:txBody><a:bodyPr/>{paragraphs}</p:txBody></p:sp><p:sp><p:nvSpPr><p:nvPr><p:ph type="sldNum" idx="10"/></p:nvPr></p:nvSpPr><p:txBody><a:p><a:fld type="slidenum"><a:t>7</a:t></a:fld></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:notes>"#
        )
    }

    fn links(all: &[(&str, &str, &str)]) -> String {
        let mut list = String::new();
        for (id, kind, target) in all {
            let _ = write!(
                list,
                r#"<Relationship Id="{id}" Type="{kind}" Target="{target}"/>"#
            );
        }
        format!(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{list}</Relationships>"#
        )
    }

    fn file(parts: &[(&str, String)]) -> Cursor<Vec<u8>> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        for (name, text) in parts {
            zip.start_file(*name, options).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap()
    }

    /// Four slides, in show order: plain with notes; hidden, with a click
    /// and notes; animated after the one before only; a click, with notes
    /// that have nothing in them.
    fn talk() -> Cursor<Vec<u8>> {
        file(&[
            (
                "ppt/presentation.xml",
                format!(
                    r#"<p:presentation {MAIN}><p:sldIdLst><p:sldId id="256" r:id="rId2"/><p:sldId id="257" r:id="rId3"/><p:sldId id="258" r:id="rId4"/><p:sldId id="259" r:id="rId5"/></p:sldIdLst></p:presentation>"#
                ),
            ),
            (
                "ppt/_rels/presentation.xml.rels",
                links(&[
                    ("rId2", "slide", "slides/slide4.xml"),
                    ("rId3", "slide", "slides/slide2.xml"),
                    ("rId4", "slide", "/ppt/slides/slide3.xml"),
                    ("rId5", "slide", "slides/slide1.xml"),
                ]),
            ),
            ("ppt/slides/slide4.xml", slide_xml(None, "")),
            (
                "ppt/slides/_rels/slide4.xml.rels",
                links(&[
                    ("rId1", "slideLayout", "../slideLayouts/slideLayout1.xml"),
                    ("rId2", NOTES_KIND, "../notesSlides/notesSlide2.xml"),
                ]),
            ),
            (
                "ppt/notesSlides/notesSlide2.xml",
                notes_xml(
                    r#"<a:p><a:endParaRPr/></a:p><a:p><a:r><a:t>Welcome </a:t></a:r><a:r><a:rPr b="1"/><a:t>everyone</a:t></a:r></a:p><a:p/><a:p><a:r><a:t>Mention the picnic</a:t></a:r><a:br/><a:r><a:t>on Saturday &amp; Sunday</a:t></a:r></a:p><a:p/>"#,
                ),
            ),
            ("ppt/slides/slide2.xml", slide_xml(Some("0"), CLICK)),
            (
                "ppt/slides/_rels/slide2.xml.rels",
                links(&[("rId1", NOTES_KIND, "../notesSlides/notesSlide1.xml")]),
            ),
            (
                "ppt/notesSlides/notesSlide1.xml",
                notes_xml(r"<a:p><a:r><a:t>Not shown</a:t></a:r></a:p>"),
            ),
            ("ppt/slides/slide3.xml", slide_xml(None, AFTER)),
            ("ppt/slides/slide1.xml", slide_xml(Some("1"), CLICK)),
            (
                "ppt/slides/_rels/slide1.xml.rels",
                links(&[("rId1", NOTES_KIND, "/ppt/notesSlides/notesSlide3.xml")]),
            ),
            (
                "ppt/notesSlides/notesSlide3.xml",
                notes_xml(r"<a:p><a:endParaRPr/></a:p>"),
            ),
        ])
    }

    #[test]
    fn reads_slides_in_show_order() {
        let talk = Presentation::read(talk()).unwrap();
        assert_eq!(talk.slides.len(), 4);
        assert_eq!(
            talk.slides.iter().map(|s| s.hidden).collect::<Vec<_>>(),
            [false, true, false, false]
        );
        assert_eq!(talk.animated(), vec![2]);
    }

    #[test]
    fn reads_notes_as_lines() {
        let talk = Presentation::read(talk()).unwrap();
        assert_eq!(
            talk.slides[0].notes,
            "Welcome everyone\n\nMention the picnic\non Saturday & Sunday"
        );
        assert_eq!(talk.slides[1].notes, "Not shown");
        assert_eq!(talk.slides[3].notes, "");
        // Hidden slides' notes are left out, as the slides are.
        assert_eq!(
            talk.notes(),
            [
                "Welcome everyone\n\nMention the picnic\non Saturday & Sunday",
                "",
                ""
            ]
        );
    }

    #[test]
    fn no_notes_is_an_empty_list() {
        let plain = Presentation::read(file(&[
            (
                "ppt/presentation.xml",
                format!(
                    r#"<p:presentation {MAIN}><p:sldIdLst><p:sldId id="256" r:id="rId1"/></p:sldIdLst></p:presentation>"#
                ),
            ),
            (
                "ppt/_rels/presentation.xml.rels",
                links(&[("rId1", "slide", "slides/slide1.xml")]),
            ),
            ("ppt/slides/slide1.xml", slide_xml(None, "")),
        ]))
        .unwrap();
        assert_eq!(plain.slides.len(), 1);
        assert_eq!(plain.notes(), Vec::<String>::new());
        assert_eq!(plain.animated(), Vec::<usize>::new());
    }

    #[test]
    fn a_slide_that_cannot_be_read_is_still_a_slide() {
        let torn = Presentation::read(file(&[
            (
                "ppt/presentation.xml",
                format!(
                    r#"<p:presentation {MAIN}><p:sldIdLst><p:sldId id="1" r:id="rId1"/><p:sldId id="2" r:id="rId2"/><p:sldId id="3" r:id="rId3"/></p:sldIdLst></p:presentation>"#
                ),
            ),
            (
                "ppt/_rels/presentation.xml.rels",
                links(&[
                    ("rId1", "slide", "slides/slide1.xml"),
                    ("rId2", "slide", "slides/slide2.xml"),
                    ("rId3", "slide", "slides/slide3.xml"),
                ]),
            ),
            ("ppt/slides/slide1.xml", "<not xml".to_owned()),
            ("ppt/slides/slide3.xml", slide_xml(None, CLICK)),
        ]))
        .unwrap();
        assert_eq!(torn.slides.len(), 3);
        assert_eq!(torn.animated(), vec![2]);
    }

    #[test]
    fn other_files_are_not_presentations() {
        assert_eq!(Presentation::read(Cursor::new(b"%PDF-1.7".to_vec())), None);
        assert_eq!(
            Presentation::read(file(&[("word/document.xml", String::new())])),
            None
        );
        assert_eq!(Presentation::open(Path::new("/nowhere/missing.pptx")), None);
    }
}
