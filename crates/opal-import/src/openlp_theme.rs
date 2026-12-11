//! OpenLP themes (`themes/<name>/<name>.json`, or `.xml` from OpenLP 2)
//! become Opal themes.
//!
//! A theme is a flat set of settings: a background (a colour, a gradient,
//! a picture or a video), a main text area and a footer area, each with a
//! font, and a transition. JSON themes group them in objects
//! (`{"font": {"main": {"size": 40}}}`) or write them flat
//! (`font_main_size`); XML themes put them in elements and attributes.
//! All three are read into the same flat names first.
//!
//! Sizes in a theme are in points and pixels on the screen it was made on,
//! so they are turned into fractions of that screen: its size when the
//! theme says (`display_size_width`, `display_size_height`), else worked
//! out from the default text areas (OpenLP puts the main area 2% in from
//! each edge, 86% high, and the footer at 90% down, 8% high), else a
//! 1920 × 1080 screen.

use std::collections::BTreeMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use serde_json::{Value, json};

use crate::notice::{ImportWarning, Message, Notice, SkipReason, Skipped};
use crate::{Format, ImportAsset, ImportOutput, ImportedItem, Importer, meta};
use opal_model::validate::validate_item;
use opal_model::{Item, ItemId};

/// A theme's settings by their flat names, such as `font_main_size`.
type Settings = BTreeMap<String, Value>;

/// The fonts Opal bundles, which need no file.
const BUNDLED_FONTS: [&str; 3] = ["Inter", "Noto Sans", "Source Serif 4"];

/// Imports every theme in `data/themes`. Returns the themes made, by the
/// theme's name.
pub(crate) fn import_themes(
    importer: &mut Importer,
    data: &Path,
    format: Format,
    out: &mut ImportOutput,
) -> BTreeMap<String, ItemId> {
    let mut themes = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(data.join("themes")) else {
        return themes;
    };
    let mut folders: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .filter(|path| {
            path.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| !n.starts_with('.') && n != "thumbnails")
        })
        .collect();
    folders.sort();
    for folder in folders {
        let name = folder
            .file_name()
            .map_or_default(|n| n.to_string_lossy().into_owned());
        let json_file = folder.join(format!("{name}.json"));
        let xml_file = folder.join(format!("{name}.xml"));
        let (file, read) = if json_file.is_file() {
            (json_file.clone(), read_json(&json_file))
        } else if xml_file.is_file() {
            (xml_file.clone(), read_xml(&xml_file))
        } else {
            out.skipped.push(Skipped {
                source: folder.display().to_string(),
                item: Some(name),
                reason: SkipReason::UnknownFormat {},
            });
            continue;
        };
        let source = file.display().to_string();
        let settings = match read {
            Ok(settings) => settings,
            Err(problem) => {
                out.skipped.push(Skipped {
                    source,
                    item: Some(name),
                    reason: SkipReason::Unreadable { problem },
                });
                continue;
            }
        };
        let title = text(&settings, "theme_name").unwrap_or_else(|| name.clone());
        match opal_theme(importer, &settings, &folder, &title, format, &source, out) {
            Ok(id) => {
                themes.insert(title, id);
            }
            Err(reason) => out.skipped.push(Skipped {
                source,
                item: Some(title),
                reason,
            }),
        }
    }
    themes
}

/// Whether a file is an OpenLP theme file: a zip named `.otz`.
pub(crate) fn detect(extension: &str, head: &[u8]) -> bool {
    extension == "otz" && head.starts_with(b"PK\x03\x04")
}

/// The most a theme file may hold once unpacked.
const MAX_THEME: u64 = 512 << 20;

/// Imports an OpenLP theme file (`.otz`): a zip holding a theme's folder,
/// `<name>/<name>.json` or `.xml` with its background picture. It is
/// unpacked into a folder of its own in the computer's temporary folder,
/// read as a data folder's theme is, and the folder removed.
pub(crate) fn import_file(importer: &mut Importer, bytes: &[u8], source: &str) -> ImportOutput {
    let mut out = ImportOutput::default();
    let skip = |out: &mut ImportOutput, problem: String| {
        out.skipped.push(Skipped {
            source: source.to_owned(),
            item: None,
            reason: SkipReason::Unreadable { problem },
        });
    };
    let folder = std::env::temp_dir().join(format!("opal-theme-{}", importer.next_id()));
    let themes = folder.join("themes");
    if let Err(problem) = unpack(bytes, &themes) {
        let _ = std::fs::remove_dir_all(&folder);
        skip(&mut out, problem);
        return out;
    }
    let themes = import_themes(
        importer,
        &folder,
        Format::File(crate::TextFormat::OpenLpTheme),
        &mut out,
    );
    // Assets read from the folder are in memory by now.
    let _ = std::fs::remove_dir_all(&folder);
    for skipped in &mut out.skipped {
        source.clone_into(&mut skipped.source);
    }
    if themes.is_empty() && out.skipped.is_empty() {
        skip(&mut out, "the file holds no theme".to_owned());
    }
    out
}

/// Unpacks a theme file into `into`, keeping each file inside it.
fn unpack(bytes: &[u8], into: &Path) -> Result<(), String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let mut total = 0u64;
    for index in 0..zip.len() {
        let mut file = zip.by_index(index).map_err(|e| e.to_string())?;
        if file.is_dir() {
            continue;
        }
        // Names that would leave the folder are skipped.
        let Some(name) = file.enclosed_name() else {
            continue;
        };
        total = total.saturating_add(file.size());
        if total > MAX_THEME {
            return Err("the theme file is too large".to_owned());
        }
        let path = into.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut target = std::fs::File::create(&path).map_err(|e| e.to_string())?;
        std::io::copy(&mut (&mut file).take(MAX_THEME), &mut target).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// A JSON theme's settings.
fn read_json(path: &Path) -> Result<Settings, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let Value::Object(object) = value else {
        return Err("a theme is a JSON object".to_owned());
    };
    let mut settings = Settings::new();
    flatten("", &object, &mut settings);
    Ok(settings)
}

/// Nested objects become `outer_inner` names. OpenLP's stored paths
/// (`{"__Path__": [...]}` or `{"parts": [...]}`) are values, not groups.
fn flatten(prefix: &str, object: &serde_json::Map<String, Value>, settings: &mut Settings) {
    for (key, value) in object {
        let name = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}_{key}")
        };
        match value {
            Value::Object(inner) if !is_stored_path(inner) => {
                flatten(&name, inner, settings);
            }
            _ => {
                settings.insert(name, value.clone());
            }
        }
    }
}

/// Whether an object is one of OpenLP's stored paths, not a group of settings.
fn is_stored_path(object: &serde_json::Map<String, Value>) -> bool {
    object.contains_key("__Path__") || object.get("parts").is_some_and(Value::is_array)
}

/// `shadowColor` → `shadow_color`.
fn snake(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            out.push('_');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// An XML theme's settings, under the same names as JSON themes use.
fn read_xml(path: &Path) -> Result<Settings, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let text = crate::decode::decode(&bytes).text;
    let doc = roxmltree::Document::parse(&text).map_err(|e| e.to_string())?;
    let mut settings = Settings::new();
    let set = |settings: &mut Settings, name: String, value: &str| {
        settings.insert(name, Value::String(value.trim().to_owned()));
    };
    for element in doc
        .root_element()
        .children()
        .filter(roxmltree::Node::is_element)
    {
        let tag = element.tag_name().name();
        let group = match tag {
            "name" => {
                set(
                    &mut settings,
                    "theme_name".to_owned(),
                    element.text().unwrap_or(""),
                );
                continue;
            }
            "background" => {
                for attribute in element.attributes() {
                    set(
                        &mut settings,
                        format!("background_{}", snake(attribute.name())),
                        attribute.value(),
                    );
                }
                "background".to_owned()
            }
            "font" => format!("font_{}", element.attribute("type").unwrap_or("main")),
            "display" => "display".to_owned(),
            _ => continue,
        };
        for child in element.children().filter(roxmltree::Node::is_element) {
            let child_tag = snake(child.tag_name().name());
            // Old themes kept the main font's shadow and outline under
            // `display`.
            let group = if group == "display"
                && (child_tag.starts_with("shadow") || child_tag.starts_with("outline"))
            {
                "font_main"
            } else {
                group.as_str()
            };
            let (name, value) = match child_tag.as_str() {
                // Old themes: `<weight>Bold</weight>` and `<proportion>`.
                "weight" => (
                    "bold".to_owned(),
                    if child.text().unwrap_or("").trim() == "Normal" {
                        "False"
                    } else {
                        "True"
                    },
                ),
                "proportion" => ("size".to_owned(), child.text().unwrap_or("")),
                // The text area: its attributes are the settings.
                "location" => {
                    for attribute in child.attributes() {
                        set(
                            &mut settings,
                            format!("{group}_{}", snake(attribute.name())),
                            attribute.value(),
                        );
                    }
                    continue;
                }
                other => (other.to_owned(), child.text().unwrap_or("")),
            };
            set(&mut settings, format!("{group}_{name}"), value);
            for attribute in child.attributes() {
                let mut attribute_name = snake(attribute.name());
                if !attribute_name.starts_with(&child_tag) {
                    attribute_name = format!("{child_tag}_{attribute_name}");
                }
                set(
                    &mut settings,
                    format!("{group}_{attribute_name}"),
                    attribute.value(),
                );
            }
        }
    }
    Ok(settings)
}

fn text(settings: &Settings, name: &str) -> Option<String> {
    match settings.get(name)? {
        Value::String(text) => {
            Some(text.trim().to_owned()).filter(|t| !t.is_empty() && t != "None")
        }
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn number(settings: &Settings, name: &str) -> Option<f64> {
    let n = match settings.get(name)? {
        Value::Number(n) => n.as_f64()?,
        Value::String(text) => text.trim().parse().ok()?,
        Value::Bool(b) => f64::from(u8::from(*b)),
        _ => return None,
    };
    n.is_finite().then_some(n)
}

fn flag(settings: &Settings, name: &str) -> Option<bool> {
    match settings.get(name)? {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => Some(n.as_f64().is_some_and(|n| n != 0.0)),
        Value::String(text) => match text.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => Some(true),
            "false" | "0" | "no" | "" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// `#RRGGBB` in capitals, from `#rrggbb` or `#rgb`.
fn colour(settings: &Settings, name: &str) -> Option<String> {
    let raw = text(settings, name)?;
    let hex = raw.strip_prefix('#')?;
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        6 | 8 => Some(format!("#{}", hex.to_ascii_uppercase())),
        3 => Some(format!(
            "#{}",
            hex.chars()
                .flat_map(|c| [c, c])
                .collect::<String>()
                .to_ascii_uppercase()
        )),
        _ => None,
    }
}

/// A fraction, rounded so files stay readable.
fn round(n: f64) -> f64 {
    (n * 10_000.0).round() / 10_000.0
}

/// The screen the theme's sizes are for, and whether it was guessed.
fn screen(settings: &Settings) -> (f64, f64, bool) {
    let given = |name: &str| number(settings, name).filter(|n| *n > 0.0);
    if let (Some(w), Some(h)) = (given("display_size_width"), given("display_size_height")) {
        return (w, h, false);
    }
    for (area, width_share, top_share, height_share) in
        [("footer", 0.96, 0.9, 0.08), ("main", 0.96, 0.02, 0.86)]
    {
        if flag(settings, &format!("font_{area}_override")) == Some(true) {
            continue;
        }
        let width = given(&format!("font_{area}_width"));
        let height = given(&format!("font_{area}_height"));
        let top = given(&format!("font_{area}_y"));
        if let (Some(width), Some(height)) = (width, height) {
            let h = if area == "footer" {
                top.map_or(height / height_share, |top| top / top_share)
            } else {
                height / height_share
            };
            return (width / width_share, h, false);
        }
    }
    (1920.0, 1080.0, true)
}

/// The text layer for the main area (`main`) or the footer (`footer`).
fn text_layer(settings: &Settings, area: &str, w: f64, h: f64) -> (Value, Option<String>) {
    let get = |name: &str| format!("font_{area}_{name}");
    let main = area == "main";
    // Where it is: its own rectangle, or OpenLP's default.
    let overridden = flag(settings, &get("override")) == Some(true);
    let stored = [
        number(settings, &get("x")),
        number(settings, &get("y")),
        number(settings, &get("width")),
        number(settings, &get("height")),
    ];
    let (x, y, width, height) = match stored {
        [Some(x), Some(y), Some(width), Some(height)]
            if overridden && width > 0.0 && height > 0.0 =>
        {
            (x / w, y / h, width / w, height / h)
        }
        _ if main => (0.02, 0.02, 0.96, 0.86),
        _ => (0.02, 0.9, 0.96, 0.08),
    };
    let frame = json!({
        "x": {"anchor": "start", "start": round(x.clamp(-1.0, 1.0)), "size": round(width.clamp(0.0, 2.0))},
        "y": {"anchor": "start", "start": round(y.clamp(-1.0, 1.0)), "size": round(height.clamp(0.0, 2.0))},
    });

    let mut format = serde_json::Map::new();
    let font = text(settings, &get("name"));
    if let Some(font) = &font {
        format.insert("font".into(), json!(font));
    }
    let bold = flag(settings, &get("bold")).unwrap_or(false);
    let weight = number(settings, &get("weight"))
        .filter(|w| (1.0..=1000.0).contains(w))
        .unwrap_or(if bold { 700.0 } else { 400.0 });
    format.insert("weight".into(), json!(weight.round()));
    if flag(settings, &get("italics")) == Some(true) {
        format.insert("italic".into(), json!(true));
    }
    // Points on the screen, as CSS draws them (96 to the inch).
    let points = number(settings, &get("size")).filter(|s| *s > 0.0);
    let pixels = points.map(|p| p * 4.0 / 3.0);
    if let Some(pixels) = pixels {
        format.insert("size".into(), json!(round(pixels / h)));
    }
    if let Some(color) = colour(settings, &get("color")) {
        format.insert("color".into(), json!(color));
    }
    let adjustment = number(settings, &get("line_adjustment")).unwrap_or(0.0);
    let line_height = 1.0 + adjustment / 100.0;
    if adjustment != 0.0 && line_height > 0.0 {
        format.insert("lineHeight".into(), json!(round(line_height)));
    }
    if let (Some(letters), Some(pixels)) = (number(settings, &get("letter_adjustment")), pixels)
        && letters != 0.0
    {
        format.insert("letterSpacing".into(), json!(round(letters / pixels)));
    }
    align_and_effects(settings, area, points, &mut format);
    let (id, placeholder) = if main {
        ("lyrics", "lyrics")
    } else {
        ("copyright", "copyright")
    };
    (
        json!({
            "id": id,
            "type": "text",
            "frame": frame,
            "placeholder": placeholder,
            "format": Value::Object(format),
        }),
        font,
    )
}

/// A text area's alignment, outline and shadow.
fn align_and_effects(
    settings: &Settings,
    area: &str,
    points: Option<f64>,
    format: &mut serde_json::Map<String, Value>,
) {
    let get = |name: &str| format!("font_{area}_{name}");
    let main = area == "main";
    let (horizontal, vertical) = if main {
        ("display_horizontal_align", "display_vertical_align")
    } else {
        (
            "display_horizontal_align_footer",
            "display_vertical_align_footer",
        )
    };
    let align = match number(settings, horizontal).map(f64::round) {
        Some(1.0) => "end",
        Some(2.0) => "centre",
        Some(3.0) => "justify",
        _ => "start",
    };
    format.insert("align".into(), json!(align));
    let vertical_align = match number(settings, vertical).map(f64::round) {
        Some(1.0) => "centre",
        Some(2.0) => "end",
        _ => "start",
    };
    format.insert("verticalAlign".into(), json!(vertical_align));
    if let Some(points) = points {
        if flag(settings, &get("outline")) == Some(true) {
            let width = number(settings, &get("outline_size"))
                .unwrap_or(0.0)
                .max(0.0);
            // OpenLP's size is how far the outline reaches past the
            // letters; Opal's stroke is centred on their edges.
            format.insert(
                "outline".into(),
                json!({
                    "width": round(2.0 * width / points),
                    "color": colour(settings, &get("outline_color")).unwrap_or_else(|| "#000000".into()),
                }),
            );
        }
        if flag(settings, &get("shadow")) == Some(true) {
            let offset = number(settings, &get("shadow_size")).unwrap_or(0.0);
            let blur = number(settings, &get("shadow_blur"))
                .unwrap_or(0.0)
                .max(0.0);
            format.insert(
                "shadow".into(),
                json!({
                    "color": colour(settings, &get("shadow_color")).unwrap_or_else(|| "#000000".into()),
                    "x": round(offset / points),
                    "y": round(offset / points),
                    "blur": round(blur / points),
                }),
            );
        }
    }
}

/// The transition into each slide.
fn transition(settings: &Settings, warn: &mut Vec<Notice>) -> Value {
    if flag(settings, "display_slide_transition") != Some(true) {
        return json!({"type": "cut"});
    }
    let kind = match settings.get("display_slide_transition_type") {
        Some(Value::String(s)) if s.parse::<f64>().is_err() => s.to_ascii_lowercase(),
        _ => match number(settings, "display_slide_transition_type").map(f64::round) {
            Some(1.0) => "slide".to_owned(),
            Some(2.0) => "convex".to_owned(),
            Some(3.0) => "concave".to_owned(),
            Some(4.0) => "zoom".to_owned(),
            _ => "fade".to_owned(),
        },
    };
    let speed = match settings.get("display_slide_transition_speed") {
        Some(Value::String(s)) if s.parse::<f64>().is_err() => match s.as_str() {
            "fast" => 0.4,
            "slow" => 1.2,
            _ => 0.8,
        },
        _ => match number(settings, "display_slide_transition_speed").map(f64::round) {
            Some(1.0) => 0.4,
            Some(2.0) => 1.2,
            _ => 0.8,
        },
    };
    let vertical = match settings.get("display_slide_transition_direction") {
        Some(Value::String(s)) if s.parse::<f64>().is_err() => s == "vertical",
        _ => number(settings, "display_slide_transition_direction") == Some(1.0),
    };
    let reverse = flag(settings, "display_slide_transition_reverse") == Some(true);
    let direction = match (vertical, reverse) {
        (false, false) => "left",
        (false, true) => "right",
        (true, false) => "up",
        (true, true) => "down",
    };
    match kind.as_str() {
        "slide" => json!({"type": "slide", "duration": speed, "direction": direction}),
        "convex" | "concave" => {
            warn.push(Notice::ThemePartNotImported {
                part: "transition".into(),
            });
            json!({"type": "slide", "duration": speed, "direction": direction})
        }
        "zoom" => json!({"type": "zoom", "duration": speed, "direction": "in"}),
        _ => json!({"type": "fade", "duration": speed}),
    }
}

/// The background picture or video: a stored path, a path relative to the
/// theme's folder, or (in some themes) the picture itself as a data URL.
fn background_file(settings: &Settings, folder: &Path) -> Option<ImportAsset> {
    let value = settings.get("background_filename")?;
    if let Value::String(text) = value
        && let Some(rest) = text.strip_prefix("data:")
    {
        let (mime, data) = rest.split_once(";base64,")?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(data.trim())
            .ok()?;
        let label = text_label(settings);
        let extension = match mime {
            "image/jpeg" => "jpg".to_owned(),
            "image/png" => "png".to_owned(),
            "image/gif" => "gif".to_owned(),
            "image/webp" => "webp".to_owned(),
            "image/bmp" => "bmp".to_owned(),
            "video/mp4" => "mp4".to_owned(),
            _ => label
                .as_deref()
                .and_then(|l| Path::new(l).extension())
                .map_or_default(|e| e.to_string_lossy().to_ascii_lowercase()),
        };
        let name = label.unwrap_or_else(|| format!("background.{extension}"));
        return Some(ImportAsset::from_bytes(bytes, &extension, name));
    }
    let stored = match value {
        Value::String(text) => crate::openlp::stored_path(text),
        Value::Object(_) => crate::openlp::stored_path(&value.to_string()),
        _ => return None,
    };
    if stored.as_os_str().is_empty() {
        return None;
    }
    let text = stored.to_string_lossy();
    let name = crate::openlp_files::last_part(&text).to_owned();
    if name.is_empty() {
        return None;
    }
    [
        stored.clone(),
        folder.join(&stored),
        // OpenLP 3 stores the path from the themes folder.
        folder
            .parent()
            .map_or_else(PathBuf::new, |p| p.join(&stored)),
        folder.join(&name),
    ]
    .into_iter()
    .find(|p| p.is_file())
    .and_then(|p| ImportAsset::from_file(&p, name.clone()).ok())
}

fn text_label(settings: &Settings) -> Option<String> {
    text(settings, "background_label")
}

/// The background colour, and the layer drawn over it.
fn background(
    settings: &Settings,
    folder: &Path,
    warn: &mut Vec<Notice>,
    out: &mut ImportOutput,
) -> (String, Option<Value>, Option<String>) {
    let colour_of = |name: &str| colour(settings, name).unwrap_or_else(|| "#000000".into());
    let border = colour_of("background_border_color");
    match text(settings, "background_type")
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "gradient" => {
            let start = colour_of("background_start_color");
            let end = colour_of("background_end_color");
            let stops = json!([{"at": 0, "color": start}, {"at": 1, "color": end}]);
            let direction = text(settings, "background_direction").unwrap_or_default();
            let fill = match direction.as_str() {
                "horizontal" => json!({"type": "linear", "angle": 90, "stops": stops}),
                "leftTop" => json!({"type": "linear", "angle": 135, "stops": stops}),
                "leftBottom" => json!({"type": "linear", "angle": 45, "stops": stops}),
                "circular" => json!({"type": "radial", "stops": stops}),
                _ => json!({"type": "linear", "angle": 180, "stops": stops}),
            };
            (
                start,
                Some(
                    json!({"id": "background", "type": "shape", "shape": "rectangle", "fill": fill}),
                ),
                None,
            )
        }
        "transparent" => ("#00000000".to_owned(), None, None),
        kind @ ("image" | "video") => {
            let Some(asset) = background_file(settings, folder) else {
                warn.push(Notice::ThemePartNotImported {
                    part: format!("{kind}-background"),
                });
                return (border, None, None);
            };
            let reference = asset.asset_ref().as_str().to_owned();
            out.add_asset(asset);
            let layer = if kind == "image" {
                let fit = match text(settings, "background_fit").as_deref() {
                    Some("cover") => "cover",
                    Some("stretch" | "fill") => "stretch",
                    _ => "contain",
                };
                json!({"id": "background", "type": "image", "asset": reference, "fit": fit})
            } else {
                json!({"id": "background", "type": "video", "asset": reference})
            };
            (border, Some(layer), Some(reference))
        }
        "stream" => {
            warn.push(Notice::ThemePartNotImported {
                part: "stream-background".into(),
            });
            (border, None, None)
        }
        _ => (colour_of("background_color"), None, None),
    }
}

/// Makes the Opal theme for one OpenLP theme.
fn opal_theme(
    importer: &mut Importer,
    settings: &Settings,
    folder: &Path,
    title: &str,
    format: Format,
    source: &str,
    out: &mut ImportOutput,
) -> Result<ItemId, SkipReason> {
    let mut notices = Vec::new();
    let (w, h, guessed) = screen(settings);
    let any_override = ["main", "footer"]
        .iter()
        .any(|area| flag(settings, &format!("font_{area}_override")) == Some(true));
    if guessed && any_override {
        notices.push(Notice::ThemePartNotImported {
            part: "positions".into(),
        });
    }
    let (background_colour, background_layer, asset) =
        background(settings, folder, &mut notices, out);
    let (main, main_font) = text_layer(settings, "main", w, h);
    let (footer, footer_font) = text_layer(settings, "footer", w, h);
    let mut fonts: Vec<String> = Vec::new();
    for font in [main_font, footer_font].into_iter().flatten() {
        if !BUNDLED_FONTS.iter().any(|b| b.eq_ignore_ascii_case(&font))
            && !fonts.iter().any(|f| f.eq_ignore_ascii_case(&font))
        {
            fonts.push(font);
        }
    }
    for font in fonts {
        notices.push(Notice::ThemeFontNotIncluded { font });
    }
    let content = json!({
        "background": background_colour,
        "transition": transition(settings, &mut notices),
        "layers": background_layer.into_iter().collect::<Vec<_>>(),
        "masters": [{
            "id": "lyrics",
            "name": "Lyrics",
            "for": ["song", "slides"],
            "layers": [main, footer],
        }],
    });
    let id = importer.next_id();
    let item = json!({
        "format": opal_model::ITEM_FORMAT,
        "version": opal_model::ITEM_VERSION,
        "id": id.to_string(),
        "kind": "theme",
        "title": title,
        "metadata": {
            meta::SOURCE: format.name(),
            meta::SOURCE_ID: title,
        },
        "content": content,
        // The library fills in each file's path when it places it.
        "assets": asset
            .iter()
            .map(|a| json!({"blake3": a.trim_start_matches("blake3:")}))
            .collect::<Vec<_>>(),
    });
    let item = item_from(&item).map_err(|problem| SkipReason::InvalidItem { problem })?;
    finish(item, source, notices, out)?;
    Ok(id)
}

/// An item from its JSON.
pub(crate) fn item_from(json: &Value) -> Result<Item, String> {
    let bytes = serde_json::to_vec(json).map_err(|e| e.to_string())?;
    Item::from_slice(&bytes)
        .map(|loaded| loaded.item)
        .map_err(|e| e.to_string())
}

/// Validates `item` and adds it to `out` with `notices` as warnings, or
/// says why it can't be.
pub(crate) fn finish(
    item: Item,
    source: &str,
    notices: Vec<Notice>,
    out: &mut ImportOutput,
) -> Result<(), SkipReason> {
    let issues = validate_item(&item);
    if let Some(error) = issues.iter().find(|issue| issue.is_error()) {
        return Err(SkipReason::InvalidItem {
            problem: error.to_string(),
        });
    }
    let title = Some(item.title.clone());
    for notice in notices {
        out.warnings.push(ImportWarning {
            source: source.to_owned(),
            item: title.clone(),
            field: None,
            message: Message::Import(notice),
        });
    }
    for issue in issues {
        out.warnings.push(ImportWarning {
            source: source.to_owned(),
            item: title.clone(),
            field: Some(issue.path),
            message: Message::Item(issue.problem),
        });
    }
    out.items.push(ImportedItem {
        item,
        source: source.to_owned(),
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_screens() {
        assert_eq!(snake("shadowColor"), "shadow_color");
        let mut settings = Settings::new();
        settings.insert("font_footer_width".into(), json!(1843.2));
        settings.insert("font_footer_height".into(), json!(86.4));
        settings.insert("font_footer_y".into(), json!(972));
        let (w, h, guessed) = screen(&settings);
        assert!(!guessed);
        assert!((w - 1920.0).abs() < 0.01 && (h - 1080.0).abs() < 0.01);
    }

    /// OpenLP draws an outline `outline_size` points out from the letters,
    /// and a shadow `shadow_size` points down and across. Opal's outline
    /// is a stroke centred on the letters' edges, so half of it shows: its
    /// width is twice OpenLP's size.
    #[test]
    fn outlines_and_shadows_match_what_openlp_draws() {
        let mut settings = Settings::new();
        for (key, value) in [
            ("font_main_outline", json!(true)),
            ("font_main_outline_size", json!(2)),
            ("font_main_shadow", json!(true)),
            ("font_main_shadow_size", json!(5)),
        ] {
            settings.insert(key.into(), value);
        }
        let mut format = serde_json::Map::new();
        align_and_effects(&settings, "main", Some(40.0), &mut format);
        assert_eq!(format["outline"]["width"], json!(0.1));
        assert_eq!(format["shadow"]["x"], json!(0.125));
        assert_eq!(format["shadow"]["y"], json!(0.125));
    }
}
