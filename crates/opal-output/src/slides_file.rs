//! Slides as a presentation file (`service.export_slides`,
//! `library.export_slides`): `PowerPoint` (`.pptx`) or `OpenDocument`
//! (`.odp`).
//!
//! Each slide is drawn as the main output draws it, then split in two so
//! it can still be changed: its artwork (the theme's background and every
//! layer but text) as one picture filling the slide, and each of its text
//! boxes as text, where the theme puts it, in the theme's font, size
//! (fitted as it is drawn), colour and alignment. Each service entry or
//! item is a section named after it (`PowerPoint`'s sections; page names in
//! `OpenDocument`), and the file is titled and marked as Opal's. A loop's
//! slides move on by themselves after their own times; the presentation
//! itself isn't set to go round.

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;
use std::sync::Arc;

use opal_core::ports::{SectionEnd, SlideSection, SlidesFormat, SlidesPort};
use opal_model::theme::{Align, VerticalAlign};
use opal_render::{ExportText, HeadlessRenderer, Slide};

/// How large slides are drawn: a 1080p screen.
const WIDTH: u32 = 1920;
const HEIGHT: u32 = 1080;

/// Writes presentation files with Opal's own renderer.
#[derive(Debug, Default, Clone, Copy)]
pub struct SlidesWriter;

/// A slide ready to write: its artwork as a PNG, and its text boxes.
struct Page {
    artwork: Vec<u8>,
    texts: Vec<ExportText>,
    /// Seconds before it moves on by itself (a loop's slide), or `None`
    /// to wait for a click.
    advance: Option<f64>,
}

/// A section of pages.
struct Part {
    name: String,
    pages: Vec<Page>,
}

impl SlidesPort for SlidesWriter {
    fn export(
        &self,
        title: &str,
        sections: &[SlideSection],
        format: SlidesFormat,
        path: &Path,
    ) -> Result<(), String> {
        let mut renderer = HeadlessRenderer::new().map_err(|e| e.to_string())?;
        let mut parts = Vec::new();
        for section in sections {
            let deck = crate::link::main_output_deck(&section.item);
            let times = advances(section.item.looping.as_deref(), deck.len());
            let mut pages = Vec::new();
            for (slide, advance) in deck.iter().zip(times) {
                let mut page = page(&mut renderer, slide)?;
                page.advance = advance;
                pages.push(page);
            }
            // A service's sections each end with the logo, or a blank
            // slide in the section's theme.
            match &section.closing {
                Some(SectionEnd::Logo(logo)) => {
                    let safe = section
                        .item
                        .outputs
                        .get(&opal_api::OutputId::main())
                        .map_or(opal_model::theme::SafeArea::NONE, |look| {
                            crate::link::safe_area(&look.safe_area)
                        });
                    let slide = Arc::new(crate::link::logo_slide(logo, safe));
                    pages.push(page(&mut renderer, &slide)?);
                }
                Some(SectionEnd::Blank) => {
                    if let Some(first) = deck.first() {
                        let mut blank = page(&mut renderer, first)?;
                        blank.texts.clear();
                        pages.push(blank);
                    }
                }
                None => {}
            }
            parts.push(Part {
                name: section.name.clone(),
                pages,
            });
        }
        let bytes = match format {
            SlidesFormat::PowerPoint => pptx(title, &parts),
            SlidesFormat::OpenDocument => odp(title, &parts),
        }
        .map_err(|e| e.to_string())?;
        std::fs::write(path, bytes).map_err(|e| e.to_string())
    }
}

/// `slide`'s artwork and text boxes. A slide without a theme (a picture of
/// a presentation's page, say) is its whole picture, with no text.
fn page(renderer: &mut HeadlessRenderer, slide: &Arc<Slide>) -> Result<Page, String> {
    let (art, texts) = match opal_render::artwork(slide) {
        Some(art) => (
            art,
            renderer.text(|text| opal_render::export_texts(text, slide, WIDTH, HEIGHT)),
        ),
        None => ((**slide).clone(), Vec::new()),
    };
    let artwork = renderer
        .render_slide_png(&art, WIDTH, HEIGHT)
        .map_err(|e| e.to_string())?;
    Ok(Page {
        artwork,
        texts,
        advance: None,
    })
}

/// How long each of `count` slides shows before moving on by itself: a
/// loop's slides their own times (a video its length; a countdown to a
/// time of day waits for a click), anything else none.
fn advances(plan: Option<&opal_core::loops::LoopPlan>, count: usize) -> Vec<Option<f64>> {
    (0..count)
        .map(|at| {
            plan.and_then(|plan| plan.slides.get(at))
                .and_then(opal_core::loops::LoopSlide::fixed_seconds)
                .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
        })
        .collect()
}

/// Text safe in XML.
fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if (c as u32) < 0x20 && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

/// `[r, g, b, a]` as `RRGGBB`.
fn hex([r, g, b, _]: [u8; 4]) -> String {
    format!("{r:02X}{g:02X}{b:02X}")
}

/// One run of words with everything about how it looks decided.
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent marks of the words"
)]
struct Run<'a> {
    text: &'a str,
    font: &'a str,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    caps: bool,
    colour: [u8; 4],
    /// Points, on a slide 540 points high.
    points: f32,
    script: opal_render::slide::Script,
    shadow: Option<([f32; 3], [u8; 4])>,
}

/// The lines of `text`, each a list of runs.
fn runs(text: &ExportText) -> Vec<Vec<Run<'_>>> {
    let font = text.families.first().map_or("Inter", String::as_str);
    let points = text.size * 540.0;
    text.block
        .lines
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| {
                    let style = &span.style;
                    Run {
                        text: &span.text,
                        font: style.font.as_deref().unwrap_or(font),
                        bold: style.bold.unwrap_or(text.bold),
                        italic: style.italic.unwrap_or(text.italic),
                        underline: style.underline || text.underline,
                        strike: style.strikethrough || text.strikethrough,
                        caps: text.capitals || style.caps == opal_render::Caps::All,
                        colour: style.colour.map_or(text.colour, |c| c.0),
                        points: points * style.size,
                        script: style.script,
                        shadow: text.shadow,
                    }
                })
                .collect()
        })
        .collect()
}

/// A presentation file of `parts`, titled `title`, as a ZIP.
struct Zip {
    zip: zip::ZipWriter<std::io::Cursor<Vec<u8>>>,
}

impl Zip {
    fn new() -> Self {
        Self {
            zip: zip::ZipWriter::new(std::io::Cursor::new(Vec::new())),
        }
    }

    fn add(&mut self, name: &str, bytes: &[u8], stored: bool) -> zip::result::ZipResult<()> {
        let options = zip::write::SimpleFileOptions::default().compression_method(if stored {
            zip::CompressionMethod::Stored
        } else {
            zip::CompressionMethod::Deflated
        });
        self.zip.start_file(name, options)?;
        self.zip.write_all(bytes)?;
        Ok(())
    }

    fn finish(self) -> zip::result::ZipResult<Vec<u8>> {
        Ok(self.zip.finish()?.into_inner())
    }
}

/// Now, as `2026-12-04T09:30:00Z`.
fn now() -> String {
    jiff::Timestamp::now()
        .strftime("%Y-%m-%dT%H:%M:%SZ")
        .to_string()
}

/// A fresh identifier in braces, as `PowerPoint` names sections.
fn guid() -> String {
    format!("{{{}}}", opal_model::ItemId::generate()).to_uppercase()
}

// PowerPoint ------------------------------------------------------------------

/// Slides are 13.333 × 7.5 inches (16:9), in EMUs.
const CX: u64 = 12_192_000;
const CY: u64 = 6_858_000;

const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

#[allow(
    clippy::too_many_lines,
    reason = "the package's parts in order, each a few lines"
)]
fn pptx(title: &str, parts: &[Part]) -> zip::result::ZipResult<Vec<u8>> {
    let count: usize = parts.iter().map(|part| part.pages.len()).sum();
    let mut zip = Zip::new();

    let mut types = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/><Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/><Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/><Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/><Override PartName="/ppt/presProps.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presProps+xml"/><Override PartName="/ppt/viewProps.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.viewProps+xml"/><Override PartName="/ppt/tableStyles.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.tableStyles+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/><Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/>"#,
    );
    for n in 1..=count {
        let _ = write!(
            types,
            r#"<Override PartName="/ppt/slides/slide{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>"#
        );
    }
    types.push_str("</Types>");
    zip.add("[Content_Types].xml", types.as_bytes(), false)?;

    zip.add(
        "_rels/.rels",
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="ppt/presentation.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/><Relationship Id="rId3" Type="{REL}/extended-properties" Target="docProps/app.xml"/></Relationships>"#
        )
        .as_bytes(),
        false,
    )?;

    let now = now();
    zip.add(
        "docProps/core.xml",
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:title>{title}</dc:title><dc:creator>Opal Presenter</dc:creator><cp:lastModifiedBy>Opal Presenter</cp:lastModifiedBy><dc:description>Exported from Opal Presenter</dc:description><dcterms:created xsi:type="dcterms:W3CDTF">{now}</dcterms:created><dcterms:modified xsi:type="dcterms:W3CDTF">{now}</dcterms:modified></cp:coreProperties>"#,
            title = esc(title)
        )
        .as_bytes(),
        false,
    )?;
    zip.add(
        "docProps/app.xml",
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Application>Opal Presenter</Application><Slides>{count}</Slides><PresentationFormat>Widescreen</PresentationFormat></Properties>"#
        )
        .as_bytes(),
        false,
    )?;

    // The presentation: the master, the slides in order, their size, and
    // the sections.
    let mut ids = String::new();
    let mut rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{REL}/slideMaster" Target="slideMasters/slideMaster1.xml"/><Relationship Id="rId2" Type="{REL}/theme" Target="theme/theme1.xml"/><Relationship Id="rId3" Type="{REL}/presProps" Target="presProps.xml"/><Relationship Id="rId4" Type="{REL}/viewProps" Target="viewProps.xml"/><Relationship Id="rId5" Type="{REL}/tableStyles" Target="tableStyles.xml"/>"#
    );
    let mut sections = String::new();
    let mut n = 0usize;
    for part in parts {
        let mut members = String::new();
        for _ in &part.pages {
            n += 1;
            let id = 255 + n;
            let _ = write!(ids, r#"<p:sldId id="{id}" r:id="rId{}"/>"#, n + 10);
            let _ = write!(
                rels,
                r#"<Relationship Id="rId{}" Type="{REL}/slide" Target="slides/slide{n}.xml"/>"#,
                n + 10
            );
            let _ = write!(members, r#"<p14:sldId id="{id}"/>"#);
        }
        let _ = write!(
            sections,
            r#"<p14:section name="{}" id="{}"><p14:sldIdLst>{members}</p14:sldIdLst></p14:section>"#,
            esc(&part.name),
            guid()
        );
    }
    rels.push_str("</Relationships>");
    let presentation = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:a="{A}" xmlns:r="{R}" xmlns:p="{P}" saveSubsetFonts="1"><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx="{CX}" cy="{CY}"/><p:notesSz cx="{CY}" cy="9144000"/><p:extLst><p:ext uri="{{521415D9-36F7-43E2-AB2F-B90AF26B5E84}}"><p14:sectionLst xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main">{sections}</p14:sectionLst></p:ext></p:extLst></p:presentation>"#
    );
    zip.add("ppt/presentation.xml", presentation.as_bytes(), false)?;
    zip.add("ppt/_rels/presentation.xml.rels", rels.as_bytes(), false)?;
    zip.add(
        "ppt/presProps.xml",
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentationPr xmlns:a="{A}" xmlns:r="{R}" xmlns:p="{P}"/>"#
        )
        .as_bytes(),
        false,
    )?;
    zip.add(
        "ppt/viewProps.xml",
        format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:viewPr xmlns:a="{A}" xmlns:r="{R}" xmlns:p="{P}"><p:normalViewPr><p:restoredLeft sz="15620"/><p:restoredTop sz="94660"/></p:normalViewPr><p:gridSpacing cx="76200" cy="76200"/></p:viewPr>"#)
        .as_bytes(),
        false,
    )?;
    zip.add(
        "ppt/tableStyles.xml",
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:tblStyleLst xmlns:a="{A}" def="{{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}}"/>"#
        )
        .as_bytes(),
        false,
    )?;
    zip.add("ppt/theme/theme1.xml", OFFICE_THEME.as_bytes(), false)?;
    zip.add(
        "ppt/slideMasters/slideMaster1.xml",
        format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:a="{A}" xmlns:r="{R}" xmlns:p="{P}"><p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr></p:spTree></p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/><p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst><p:txStyles><p:titleStyle><a:lvl1pPr><a:defRPr sz="4400"/></a:lvl1pPr></p:titleStyle><p:bodyStyle><a:lvl1pPr><a:defRPr sz="2800"/></a:lvl1pPr></p:bodyStyle><p:otherStyle><a:lvl1pPr><a:defRPr sz="1800"/></a:lvl1pPr></p:otherStyle></p:txStyles></p:sldMaster>"#)
        .as_bytes(),
        false,
    )?;
    zip.add(
        "ppt/slideMasters/_rels/slideMaster1.xml.rels",
        format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{REL}/slideLayout" Target="../slideLayouts/slideLayout1.xml"/><Relationship Id="rId2" Type="{REL}/theme" Target="../theme/theme1.xml"/></Relationships>"#)
        .as_bytes(),
        false,
    )?;
    zip.add(
        "ppt/slideLayouts/slideLayout1.xml",
        format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="{A}" xmlns:r="{R}" xmlns:p="{P}" type="blank" preserve="1"><p:cSld name="Blank"><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>"#)
        .as_bytes(),
        false,
    )?;
    zip.add(
        "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
        format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{REL}/slideMaster" Target="../slideMasters/slideMaster1.xml"/></Relationships>"#)
        .as_bytes(),
        false,
    )?;

    let mut n = 0usize;
    for part in parts {
        for page in &part.pages {
            n += 1;
            zip.add(&format!("ppt/media/image{n}.png"), &page.artwork, true)?;
            zip.add(
                &format!("ppt/slides/_rels/slide{n}.xml.rels"),
                format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{REL}/slideLayout" Target="../slideLayouts/slideLayout1.xml"/><Relationship Id="rId2" Type="{REL}/image" Target="../media/image{n}.png"/></Relationships>"#)
                .as_bytes(),
                false,
            )?;
            zip.add(
                &format!("ppt/slides/slide{n}.xml"),
                pptx_slide(page).as_bytes(),
                false,
            )?;
        }
    }
    zip.finish()
}

/// One slide: its artwork filling it, then its text boxes.
fn pptx_slide(page: &Page) -> String {
    let mut shapes = format!(
        r#"<p:pic><p:nvPicPr><p:cNvPr id="2" name="Artwork"/><p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{CX}" cy="{CY}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#
    );
    for (i, text) in page.texts.iter().enumerate() {
        let emu = |f: f32, whole: u64| (f64::from(f.max(0.0)) * whole as f64).round() as u64;
        let [x, y, w, h] = text.frame;
        let anchor = match text.vertical {
            VerticalAlign::Start => "t",
            VerticalAlign::End => "b",
            _ => "ctr",
        };
        let align = match text.align {
            Align::Start => "l",
            Align::End => "r",
            Align::Justify => "just",
            _ => "ctr",
        };
        // Opal's line height is a multiple of the size; PowerPoint's 100%
        // is about 1.2 of it.
        let spacing = ((text.line_height / 1.2) * 100_000.0)
            .round()
            .clamp(50_000.0, 300_000.0) as u32;
        let mut paragraphs = String::new();
        for line in runs(text) {
            let _ = write!(
                paragraphs,
                r#"<a:p><a:pPr algn="{align}"><a:lnSpc><a:spcPct val="{spacing}"/></a:lnSpc></a:pPr>"#
            );
            for run in &line {
                let size = (run.points * 100.0).round().clamp(100.0, 400_000.0) as u32;
                let mut attributes = format!(r#"lang="en-AU" sz="{size}""#);
                if run.bold {
                    attributes.push_str(r#" b="1""#);
                }
                if run.italic {
                    attributes.push_str(r#" i="1""#);
                }
                if run.underline {
                    attributes.push_str(r#" u="sng""#);
                }
                if run.strike {
                    attributes.push_str(r#" strike="sngStrike""#);
                }
                if run.caps {
                    attributes.push_str(r#" cap="all""#);
                }
                match run.script {
                    opal_render::slide::Script::Super => {
                        attributes.push_str(r#" baseline="30000""#);
                    }
                    opal_render::slide::Script::Sub => attributes.push_str(r#" baseline="-25000""#),
                    opal_render::slide::Script::Normal => {}
                }
                // The theme's shadow, as PowerPoint draws one: its blur,
                // distance and direction in EMUs and 60,000ths of a degree.
                let effects = run.shadow.map_or_else(String::new, |([x, y, blur], colour)| {
                    let emu = |f: f32| (f * run.points * 12_700.0).abs().round() as u64;
                    let distance = emu(x.hypot(y));
                    let direction = (y.atan2(x).to_degrees().rem_euclid(360.0) * 60_000.0).round() as u64;
                    let alpha = u32::from(colour[3]) * 100_000 / 255;
                    format!(
                        r#"<a:effectLst><a:outerShdw blurRad="{}" dist="{distance}" dir="{direction}" algn="ctr" rotWithShape="0"><a:srgbClr val="{}"><a:alpha val="{alpha}"/></a:srgbClr></a:outerShdw></a:effectLst>"#,
                        emu(blur),
                        hex(colour)
                    )
                });
                let _ = write!(
                    paragraphs,
                    r#"<a:r><a:rPr {attributes} dirty="0"><a:solidFill><a:srgbClr val="{colour}"/></a:solidFill>{effects}<a:latin typeface="{font}"/><a:cs typeface="{font}"/></a:rPr><a:t>{words}</a:t></a:r>"#,
                    colour = hex(run.colour),
                    font = esc(run.font),
                    words = esc(run.text)
                );
            }
            paragraphs.push_str("</a:p>");
        }
        if paragraphs.is_empty() {
            continue;
        }
        let _ = write!(
            shapes,
            r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{name}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap="square" lIns="0" tIns="0" rIns="0" bIns="0" anchor="{anchor}"><a:noAutofit/></a:bodyPr><a:lstStyle/>{paragraphs}</p:txBody></p:sp>"#,
            id = i + 3,
            name = if text.footer { "Footer" } else { "Slide text" },
            x = emu(x, CX),
            y = emu(y, CY),
            w = emu(w, CX),
            h = emu(h, CY),
        );
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="{A}" xmlns:r="{R}" xmlns:p="{P}"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>{shapes}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>{transition}</p:sld>"#,
        // Moving on by itself after its time, in milliseconds.
        transition = page.advance.map_or_else(String::new, |seconds| {
            format!(
                r#"<p:transition advTm="{}"/>"#,
                (seconds * 1000.0).round() as u64
            )
        })
    )
}

/// A plain theme, which every presentation needs.
const OFFICE_THEME: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Opal"><a:themeElements><a:clrScheme name="Opal"><a:dk1><a:srgbClr val="000000"/></a:dk1><a:lt1><a:srgbClr val="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="1F2937"/></a:dk2><a:lt2><a:srgbClr val="F3F4F6"/></a:lt2><a:accent1><a:srgbClr val="005FB8"/></a:accent1><a:accent2><a:srgbClr val="C42B1C"/></a:accent2><a:accent3><a:srgbClr val="0F7B0F"/></a:accent3><a:accent4><a:srgbClr val="9D5D00"/></a:accent4><a:accent5><a:srgbClr val="6B21A8"/></a:accent5><a:accent6><a:srgbClr val="0E7490"/></a:accent6><a:hlink><a:srgbClr val="005FB8"/></a:hlink><a:folHlink><a:srgbClr val="6B21A8"/></a:folHlink></a:clrScheme><a:fontScheme name="Opal"><a:majorFont><a:latin typeface="Inter"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont><a:minorFont><a:latin typeface="Inter"/><a:ea typeface=""/><a:cs typeface=""/></a:minorFont></a:fontScheme><a:fmtScheme name="Opal"><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:fillStyleLst><a:lnStyleLst><a:ln w="6350"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln><a:ln w="12700"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln><a:ln w="19050"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln></a:lnStyleLst><a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst><a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>"#;

// OpenDocument ----------------------------------------------------------------

/// Pages are 28 × 15.75 cm (16:9).
const PAGE_W: f32 = 28.0;
const PAGE_H: f32 = 15.75;

#[allow(
    clippy::too_many_lines,
    clippy::many_single_char_names,
    reason = "the document's parts in order; a box's x, y, w and h"
)]
fn odp(title: &str, parts: &[Part]) -> zip::result::ZipResult<Vec<u8>> {
    let mut zip = Zip::new();
    // The kind of file first, and not compressed, as the format asks.
    zip.add(
        "mimetype",
        b"application/vnd.oasis.opendocument.presentation",
        true,
    )?;
    let mut manifest = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.3"><manifest:file-entry manifest:full-path="/" manifest:version="1.3" manifest:media-type="application/vnd.oasis.opendocument.presentation"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="styles.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="meta.xml" manifest:media-type="text/xml"/>"#,
    );
    // Text styles, one for each different look of words.
    let mut text_styles: Vec<String> = Vec::new();
    let mut paragraph_styles: Vec<String> = Vec::new();
    let mut frame_styles: Vec<String> = Vec::new();
    let mut page_styles: Vec<String> = Vec::new();
    let style_of = |list: &mut Vec<String>, props: String| -> usize {
        if let Some(i) = list.iter().position(|p| *p == props) {
            i
        } else {
            list.push(props);
            list.len() - 1
        }
    };
    let mut pages = String::new();
    let mut n = 0usize;
    for part in parts {
        for (at, page) in part.pages.iter().enumerate() {
            n += 1;
            let picture = format!("Pictures/slide{n}.png");
            zip.add(&picture, &page.artwork, true)?;
            let _ = write!(
                manifest,
                r#"<manifest:file-entry manifest:full-path="{picture}" manifest:media-type="image/png"/>"#
            );
            let name = if part.pages.len() > 1 {
                format!("{} {}", part.name, at + 1)
            } else {
                part.name.clone()
            };
            // Moving on by itself after its time: a page style of its own.
            let style = page.advance.map_or_else(String::new, |seconds| {
                let at = style_of(
                    &mut page_styles,
                    format!(
                        r#"presentation:transition-type="automatic" presentation:duration="PT{}S""#,
                        (seconds * 1000.0).round() / 1000.0
                    ),
                );
                format!(r#" draw:style-name="dpa{at}""#)
            });
            let _ = write!(
                pages,
                r#"<draw:page draw:name="{name}"{style} draw:master-page-name="Default"><draw:frame draw:name="Artwork" svg:x="0cm" svg:y="0cm" svg:width="{PAGE_W}cm" svg:height="{PAGE_H}cm"><draw:image xlink:href="{picture}" xlink:type="simple" xlink:show="embed" xlink:actuate="onLoad"/></draw:frame>"#,
                name = esc(&name)
            );
            for text in &page.texts {
                let [x, y, w, h] = text.frame;
                let vertical = match text.vertical {
                    VerticalAlign::Start => "top",
                    VerticalAlign::End => "bottom",
                    _ => "middle",
                };
                let frame = style_of(
                    &mut frame_styles,
                    format!(
                        r#"draw:stroke="none" draw:fill="none" draw:auto-grow-height="false" draw:textarea-vertical-align="{vertical}" fo:padding="0cm""#
                    ),
                );
                let align = match text.align {
                    Align::Start => "start",
                    Align::End => "end",
                    Align::Justify => "justify",
                    _ => "center",
                };
                let paragraph = style_of(
                    &mut paragraph_styles,
                    format!(
                        r#"fo:text-align="{align}" fo:line-height="{}%""#,
                        ((text.line_height / 1.2) * 100.0)
                            .round()
                            .clamp(50.0, 300.0)
                    ),
                );
                let _ = write!(
                    pages,
                    r#"<draw:frame draw:style-name="gr{frame}" draw:name="{name}" svg:x="{x:.3}cm" svg:y="{y:.3}cm" svg:width="{w:.3}cm" svg:height="{h:.3}cm"><draw:text-box>"#,
                    name = if text.footer { "Footer" } else { "Slide text" },
                    x = x * PAGE_W,
                    y = y * PAGE_H,
                    w = w * PAGE_W,
                    h = h * PAGE_H,
                );
                for line in runs(text) {
                    let _ = write!(pages, r#"<text:p text:style-name="P{paragraph}">"#);
                    for run in &line {
                        // 540 points high in PowerPoint is 15.75 cm here.
                        let points = run.points * (PAGE_H / 19.05);
                        let mut props = format!(
                            r##"fo:font-family="'{}'" fo:font-size="{points:.1}pt" fo:color="#{}""##,
                            esc(run.font),
                            hex(run.colour)
                        );
                        if run.bold {
                            props.push_str(r#" fo:font-weight="bold""#);
                        }
                        if run.italic {
                            props.push_str(r#" fo:font-style="italic""#);
                        }
                        if run.underline {
                            props.push_str(
                                r#" style:text-underline-style="solid" style:text-underline-width="auto" style:text-underline-color="font-color""#,
                            );
                        }
                        if run.strike {
                            props.push_str(r#" style:text-line-through-style="solid""#);
                        }
                        if run.caps {
                            props.push_str(r#" fo:text-transform="uppercase""#);
                        }
                        if let Some(([x, y, _], _)) = run.shadow {
                            let _ = write!(
                                props,
                                r#" fo:text-shadow="{:.1}pt {:.1}pt""#,
                                x * points,
                                y * points
                            );
                        }
                        match run.script {
                            opal_render::slide::Script::Super => {
                                props.push_str(r#" style:text-position="super 58%""#);
                            }
                            opal_render::slide::Script::Sub => {
                                props.push_str(r#" style:text-position="sub 58%""#);
                            }
                            opal_render::slide::Script::Normal => {}
                        }
                        let span = style_of(&mut text_styles, props);
                        let _ = write!(
                            pages,
                            r#"<text:span text:style-name="T{span}">{}</text:span>"#,
                            esc(run.text)
                        );
                    }
                    pages.push_str("</text:p>");
                }
                pages.push_str("</draw:text-box></draw:frame>");
            }
            pages.push_str("</draw:page>");
        }
    }
    manifest.push_str("</manifest:manifest>");

    let mut automatic = String::new();
    for (i, props) in page_styles.iter().enumerate() {
        let _ = write!(
            automatic,
            r#"<style:style style:name="dpa{i}" style:family="drawing-page"><style:drawing-page-properties {props}/></style:style>"#
        );
    }
    for (i, props) in frame_styles.iter().enumerate() {
        let _ = write!(
            automatic,
            r#"<style:style style:name="gr{i}" style:family="graphic"><style:graphic-properties {props}/></style:style>"#
        );
    }
    for (i, props) in paragraph_styles.iter().enumerate() {
        let _ = write!(
            automatic,
            r#"<style:style style:name="P{i}" style:family="paragraph"><style:paragraph-properties {props}/></style:style>"#
        );
    }
    for (i, props) in text_styles.iter().enumerate() {
        let _ = write!(
            automatic,
            r#"<style:style style:name="T{i}" style:family="text"><style:text-properties {props}/></style:style>"#
        );
    }
    let namespaces = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" xmlns:presentation="urn:oasis:names:tc:opendocument:xmlns:presentation:1.0""#;
    zip.add(
        "content.xml",
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content {namespaces} office:version="1.3"><office:automatic-styles>{automatic}</office:automatic-styles><office:body><office:presentation>{pages}</office:presentation></office:body></office:document-content>"#
        )
        .as_bytes(),
        false,
    )?;
    zip.add(
        "styles.xml",
        format!(
            r##"<?xml version="1.0" encoding="UTF-8"?>
<office:document-styles {namespaces} office:version="1.3"><office:automatic-styles><style:page-layout style:name="PM1"><style:page-layout-properties fo:margin-top="0cm" fo:margin-bottom="0cm" fo:margin-left="0cm" fo:margin-right="0cm" fo:page-width="{PAGE_W}cm" fo:page-height="{PAGE_H}cm" style:print-orientation="landscape"/></style:page-layout><style:style style:name="dp1" style:family="drawing-page"><style:drawing-page-properties draw:fill="solid" draw:fill-color="#000000"/></style:style></office:automatic-styles><office:master-styles><style:master-page style:name="Default" style:page-layout-name="PM1" draw:style-name="dp1"/></office:master-styles></office:document-styles>"##
        )
        .as_bytes(),
        false,
    )?;
    let now = now();
    zip.add(
        "meta.xml",
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-meta {namespaces} office:version="1.3"><office:meta><meta:generator>Opal Presenter</meta:generator><dc:title>{title}</dc:title><dc:description>Exported from Opal Presenter</dc:description><meta:initial-creator>Opal Presenter</meta:initial-creator><dc:creator>Opal Presenter</dc:creator><meta:creation-date>{now}</meta:creation-date><dc:date>{now}</dc:date></office:meta></office:document-meta>"#,
            title = esc(title)
        )
        .as_bytes(),
        false,
    )?;
    zip.add("META-INF/manifest.xml", manifest.as_bytes(), false)?;
    zip.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(name: &str, pages: usize) -> Part {
        Part {
            name: name.into(),
            pages: (0..pages)
                .map(|_| Page {
                    artwork: vec![0x89, b'P', b'N', b'G'],
                    texts: vec![ExportText {
                        frame: [0.1, 0.1, 0.8, 0.7],
                        block: opal_render::slide::TextBlock::plain(
                            "Amazing grace & peace\nHow sweet",
                        ),
                        families: vec!["Georgia".into()],
                        bold: true,
                        italic: false,
                        underline: false,
                        strikethrough: false,
                        capitals: false,
                        colour: [255, 255, 255, 255],
                        size: 0.08,
                        line_height: 1.25,
                        align: Align::Centre,
                        vertical: VerticalAlign::Centre,
                        footer: false,
                        shadow: Some(([0.03, 0.03, 0.1], [0, 0, 0, 255])),
                    }],
                    advance: None,
                })
                .collect(),
        }
    }

    fn files(bytes: Vec<u8>) -> std::collections::BTreeMap<String, String> {
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        (0..archive.len())
            .map(|i| {
                let mut file = archive.by_index(i).unwrap();
                let mut text = String::new();
                let _ = std::io::Read::read_to_string(&mut file, &mut text);
                let name = file
                    .name()
                    .map_or_else(|_| String::new(), std::borrow::Cow::into_owned);
                (name, text)
            })
            .collect()
    }

    #[test]
    fn a_pptx_has_its_slides_sections_and_title() {
        let parts = [part("Amazing Grace", 2), part("Notices", 1)];
        let files = files(pptx("Sunday <service>", &parts).unwrap());
        for n in 1..=3 {
            assert!(files.contains_key(&format!("ppt/slides/slide{n}.xml")));
            assert!(files.contains_key(&format!("ppt/media/image{n}.png")));
        }
        let presentation = &files["ppt/presentation.xml"];
        assert!(presentation.contains(r#"p14:section name="Amazing Grace""#));
        assert!(presentation.contains(r#"p14:section name="Notices""#));
        assert!(files["docProps/core.xml"].contains("Sunday &lt;service&gt;"));
        let slide = &files["ppt/slides/slide1.xml"];
        assert!(slide.contains("Amazing grace &amp; peace"));
        assert!(slide.contains(r#"typeface="Georgia""#));
        assert!(slide.contains(r#"b="1""#));
        // 0.08 of 540 points.
        assert!(slide.contains(r#"sz="4320""#));
    }

    #[test]
    fn an_odp_names_its_pages_by_section() {
        let parts = [part("Amazing Grace", 2)];
        let bytes = odp("Sunday", &parts).unwrap();
        let archive = zip::ZipArchive::new(std::io::Cursor::new(bytes.clone())).unwrap();
        let first = archive
            .name_for_index(0)
            .and_then(Result::ok)
            .map(std::borrow::Cow::into_owned);
        assert_eq!(first.as_deref(), Some("mimetype"));
        let files = files(bytes);
        let content = &files["content.xml"];
        assert!(content.contains(r#"draw:name="Amazing Grace 1""#));
        assert!(content.contains(r#"draw:name="Amazing Grace 2""#));
        assert!(content.contains("How sweet"));
        assert!(files["meta.xml"].contains("<dc:title>Sunday</dc:title>"));
    }

    #[test]
    fn a_loops_slides_move_on_after_their_own_times() {
        use opal_core::loops::{LoopPlan, LoopSlide, LoopSource, SlotTime};
        let slide = |time, item| LoopSlide {
            time,
            item,
            ends_loop: false,
        };
        let plan = LoopPlan {
            slides: vec![
                slide(SlotTime::Seconds(8.0), 0),
                slide(SlotTime::UntilEnd(Some(12.5)), 1),
                slide(SlotTime::UntilTime(36_000), 2),
            ],
            items: 3,
            rounds: None,
            then: opal_model::loops::RepeatThen::Last,
            source: LoopSource::default(),
        };
        let times = advances(Some(&plan), 3);
        assert_eq!(times, vec![Some(8.0), Some(12.5), None]);
        assert_eq!(advances(None, 2), vec![None, None]);

        let mut notices = part("Notices", 3);
        for (page, advance) in notices.pages.iter_mut().zip(times) {
            page.advance = advance;
        }
        let parts = [part("Amazing Grace", 1), notices];
        let files = files(pptx("Sunday", &parts).unwrap());
        assert!(!files["ppt/slides/slide1.xml"].contains("p:transition"));
        assert!(files["ppt/slides/slide2.xml"].contains(r#"<p:transition advTm="8000"/>"#));
        assert!(files["ppt/slides/slide3.xml"].contains(r#"<p:transition advTm="12500"/>"#));
        assert!(!files["ppt/slides/slide4.xml"].contains("p:transition"));
        // The presentation itself isn't set to go round.
        assert!(!files["ppt/presProps.xml"].contains("loop"));

        let files_odp = files_of_odp(&parts);
        assert!(
            files_odp.contains(
                r#"presentation:transition-type="automatic" presentation:duration="PT8S""#
            )
        );
        assert!(files_odp.contains(r#"presentation:duration="PT12.5S""#));
        assert_eq!(files_odp.matches("draw:style-name=\"dpa").count(), 2);
    }

    fn files_of_odp(parts: &[Part]) -> String {
        files(odp("Sunday", parts).unwrap())["content.xml"].clone()
    }
}
