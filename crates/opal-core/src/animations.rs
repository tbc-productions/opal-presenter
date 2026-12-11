//! Which slides of a `PowerPoint` file play animations on a click, so the
//! operator can see that a slide takes more than one press.

use std::io::Read as _;
use std::path::Path;

/// The most read of any one part of the file: a slide's XML is far smaller.
const PART_LIMIT: u64 = 32 * 1024 * 1024;

/// The relationships namespace, which `r:id` is in.
const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// The slides of the `PowerPoint` file at `path` that play an animation on
/// a click, from 0, counting only the slides its show shows (hidden ones
/// are left out, as they are from its pictures). Empty for any other file,
/// or one that can't be read.
#[must_use]
pub fn animated_slides(path: &Path) -> Vec<usize> {
    read(path).unwrap_or_default()
}

fn read(path: &Path) -> Option<Vec<usize>> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).ok()?).ok()?;
    let mut part = |name: &str| -> Option<String> {
        let mut text = String::new();
        zip.by_name(name)
            .ok()?
            .take(PART_LIMIT)
            .read_to_string(&mut text)
            .ok()?;
        Some(text)
    };
    let presentation = part("ppt/presentation.xml")?;
    let links = part("ppt/_rels/presentation.xml.rels")?;
    let links = roxmltree::Document::parse(&links).ok()?;
    let target = |id: &str| {
        links
            .descendants()
            .find(|node| node.has_tag_name("Relationship") && node.attribute("Id") == Some(id))
            .and_then(|node| node.attribute("Target"))
            .map(|target| match target.strip_prefix('/') {
                Some(absolute) => absolute.to_owned(),
                None => format!("ppt/{target}"),
            })
    };
    let slides: Vec<String> = roxmltree::Document::parse(&presentation)
        .ok()?
        .descendants()
        .filter(|node| node.has_tag_name("sldId"))
        .filter_map(|node| node.attribute((RELATIONSHIPS, "id")).and_then(target))
        .collect();
    let mut animated = Vec::new();
    let mut shown = 0;
    for name in slides {
        let Some(slide) = part(&name) else {
            shown += 1;
            continue;
        };
        let Ok(slide) = roxmltree::Document::parse(&slide) else {
            shown += 1;
            continue;
        };
        if matches!(slide.root_element().attribute("show"), Some("0" | "false")) {
            continue;
        }
        if clicks(&slide) {
            animated.push(shown);
        }
        shown += 1;
    }
    Some(animated)
}

/// Whether a slide has an animation that waits for a click.
fn clicks(slide: &roxmltree::Document<'_>) -> bool {
    slide
        .descendants()
        .any(|node| node.has_tag_name("cTn") && node.attribute("nodeType") == Some("clickEffect"))
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;

    fn slide(show: Option<&str>, timing: &str) -> String {
        format!(
            r#"<?xml version="1.0"?><p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"{}><p:cSld/>{timing}</p:sld>"#,
            show.map_or_else(String::new, |show| format!(r#" show="{show}""#))
        )
    }

    const CLICK: &str = r#"<p:timing><p:tnLst><p:par><p:cTn id="1" nodeType="tmRoot"><p:childTnLst><p:seq><p:cTn id="2" nodeType="mainSeq"><p:childTnLst><p:par><p:cTn id="3"><p:childTnLst><p:par><p:cTn id="4"><p:childTnLst><p:par><p:cTn id="5" presetClass="entr" nodeType="clickEffect"/></p:par></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:seq></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"#;
    const AFTER: &str = r#"<p:timing><p:tnLst><p:par><p:cTn id="1" nodeType="tmRoot"><p:childTnLst><p:par><p:cTn id="5" presetClass="entr" nodeType="afterEffect"/></p:par></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"#;

    #[test]
    fn finds_slides_that_wait_for_a_click() {
        let dir = std::env::temp_dir().join(format!("opal-animations-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("talk.pptx");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        let parts = [
            (
                "ppt/presentation.xml",
                r#"<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><p:sldIdLst><p:sldId id="256" r:id="rId2"/><p:sldId id="257" r:id="rId3"/><p:sldId id="258" r:id="rId4"/><p:sldId id="259" r:id="rId5"/></p:sldIdLst></p:presentation>"#.to_owned(),
            ),
            (
                "ppt/_rels/presentation.xml.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId2" Target="slides/slide4.xml"/><Relationship Id="rId3" Target="slides/slide2.xml"/><Relationship Id="rId4" Target="/ppt/slides/slide3.xml"/><Relationship Id="rId5" Target="slides/slide1.xml"/></Relationships>"#.to_owned(),
            ),
            // In show order: plain, hidden with a click, after the one
            // before only, then a click.
            ("ppt/slides/slide4.xml", slide(None, "")),
            ("ppt/slides/slide2.xml", slide(Some("0"), CLICK)),
            ("ppt/slides/slide3.xml", slide(None, AFTER)),
            ("ppt/slides/slide1.xml", slide(Some("1"), CLICK)),
        ];
        for (name, text) in parts {
            zip.start_file(name, options).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        assert_eq!(animated_slides(&path), vec![2]);
        assert_eq!(
            animated_slides(&dir.join("missing.pptx")),
            Vec::<usize>::new()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
