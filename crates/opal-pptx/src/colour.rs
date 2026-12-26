//! Colours: the theme's named colours, the master's map from the names
//! slides use to the theme's, and the changes a colour carries (lighter,
//! darker, see-through).

use std::collections::BTreeMap;

use roxmltree::Node;

use crate::drawing::{child, number, path};

/// A colour as red, green, blue and how solid it is, each 0 to 255.
pub type Rgba = [u8; 4];

/// The theme's fonts and colours, as one slide sees them.
#[derive(Debug, Default)]
pub(crate) struct Palette {
    /// The theme's colours by name: `dk1`, `lt1`, `accent1` and so on.
    scheme: BTreeMap<String, Rgba>,
    /// What the names slides use stand for: `bg1` to `lt1`, `tx1` to `dk1`.
    map: BTreeMap<String, String>,
    /// The theme's heading font.
    pub(crate) major: Option<String>,
    /// The theme's body font.
    pub(crate) minor: Option<String>,
}

fn hex(text: &str) -> Option<Rgba> {
    let value = u32::from_str_radix(text.get(..6)?, 16).ok()?;
    let [_, red, green, blue] = value.to_be_bytes();
    Some([red, green, blue, 255])
}

/// A colour element's own colour, before its changes.
fn plain(node: Node<'_, '_>) -> Option<Rgba> {
    match node.tag_name().name() {
        "srgbClr" => hex(node.attribute("val")?),
        "sysClr" => hex(node.attribute("lastClr")?),
        "prstClr" => Some(match node.attribute("val")? {
            "white" => [255, 255, 255, 255],
            "red" => [255, 0, 0, 255],
            "green" => [0, 128, 0, 255],
            "blue" => [0, 0, 255, 255],
            "yellow" => [255, 255, 0, 255],
            "gray" | "grey" => [128, 128, 128, 255],
            _ => [0, 0, 0, 255],
        }),
        _ => None,
    }
}

impl Palette {
    /// The palette of a slide with this theme and master.
    pub(crate) fn new(theme: Option<Node<'_, '_>>, master: Option<Node<'_, '_>>) -> Self {
        let mut palette = Self::default();
        let elements = theme.and_then(|theme| child(theme, "themeElements"));
        if let Some(scheme) = elements.and_then(|elements| child(elements, "clrScheme")) {
            for entry in scheme.children().filter(Node::is_element) {
                if let Some(colour) = entry.children().find_map(plain) {
                    palette
                        .scheme
                        .insert(entry.tag_name().name().to_owned(), colour);
                }
            }
        }
        if let Some(map) = master.and_then(|master| child(master, "clrMap")) {
            for attribute in map.attributes() {
                palette
                    .map
                    .insert(attribute.name().to_owned(), attribute.value().to_owned());
            }
        }
        let font = |which: &str| {
            let face = path(elements?, &["fontScheme", which, "latin"])?;
            Some(face.attribute("typeface")?.to_owned()).filter(|name| !name.is_empty())
        };
        palette.major = font("majorFont");
        palette.minor = font("minorFont");
        palette
    }

    /// A theme colour by the name a slide uses.
    fn named(&self, name: &str) -> Option<Rgba> {
        let name = match name {
            // Without a map, the usual one.
            "bg1" | "tx1" | "bg2" | "tx2" => self.map.get(name).map_or(
                match name {
                    "bg1" => "lt1",
                    "tx1" => "dk1",
                    "bg2" => "lt2",
                    _ => "dk2",
                },
                String::as_str,
            ),
            name => self.map.get(name).map_or(name, String::as_str),
        };
        self.scheme.get(name).copied()
    }

    /// The colour inside `node` (a fill, an outline's fill or a style
    /// reference), with its changes applied.
    pub(crate) fn colour(&self, node: Node<'_, '_>) -> Option<Rgba> {
        self.colours(node).next()
    }

    /// Every colour inside `node`, in the file's order, each with its
    /// changes applied.
    pub(crate) fn colours<'a>(&'a self, node: Node<'a, 'a>) -> impl Iterator<Item = Rgba> + 'a {
        node.children()
            .filter(Node::is_element)
            .filter_map(|colour| {
                let base = match colour.tag_name().name() {
                    "schemeClr" => self.named(colour.attribute("val")?),
                    _ => plain(colour),
                }?;
                Some(changed(base, colour))
            })
    }

    /// The theme's colour for the series or slice at `place` of a graph:
    /// its six accents in turn.
    pub(crate) fn accent(&self, place: usize) -> Rgba {
        const USUAL: [Rgba; 6] = [
            [0x44, 0x72, 0xC4, 255],
            [0xED, 0x7D, 0x31, 255],
            [0xA5, 0xA5, 0xA5, 255],
            [0xFF, 0xC0, 0x00, 255],
            [0x5B, 0x9B, 0xD5, 255],
            [0x70, 0xAD, 0x47, 255],
        ];
        self.named(&format!("accent{}", place % 6 + 1))
            .unwrap_or(USUAL[place % 6])
    }

    /// The theme's colour for text.
    pub(crate) fn text(&self) -> Option<Rgba> {
        self.named("tx1")
    }

    /// The font a name stands for: `+mj-lt` and `+mn-lt` are the theme's
    /// heading and body fonts.
    pub(crate) fn font(&self, name: &str) -> Option<String> {
        match name {
            "" => None,
            "+mj-lt" => self.major.clone(),
            "+mn-lt" => self.minor.clone(),
            name if name.starts_with('+') => None,
            name => Some(name.to_owned()),
        }
    }
}

/// `colour` after the changes listed inside its element, in order.
fn changed(colour: Rgba, element: Node<'_, '_>) -> Rgba {
    let [mut red, mut green, mut blue] = [colour[0], colour[1], colour[2]].map(f64::from);
    let mut alpha = f64::from(colour[3]);
    for change in element.children().filter(Node::is_element) {
        let Some(amount) = number(change, "val").map(|value| value / 100_000.0) else {
            continue;
        };
        match change.tag_name().name() {
            "alpha" => alpha *= amount,
            // Towards white, and towards black.
            "tint" => {
                [red, green, blue] = [red, green, blue].map(|part| 255.0 - (255.0 - part) * amount);
            }
            "shade" => [red, green, blue] = [red, green, blue].map(|part| part * amount),
            "lumMod" | "lumOff" => {
                let (hue, saturation, mut light) = to_hsl(red, green, blue);
                if change.has_tag_name("lumMod") {
                    light *= amount;
                } else {
                    light += amount;
                }
                [red, green, blue] = from_hsl(hue, saturation, light.clamp(0.0, 1.0));
            }
            _ => {}
        }
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    [red, green, blue, alpha].map(|part| part.round().clamp(0.0, 255.0) as u8)
}

/// Hue (0 to 6), saturation and lightness (0 to 1) of a colour.
fn to_hsl(red: f64, green: f64, blue: f64) -> (f64, f64, f64) {
    let [red, green, blue] = [red, green, blue].map(|part| part / 255.0);
    let (most, least) = (red.max(green).max(blue), red.min(green).min(blue));
    let light = f64::midpoint(most, least);
    let spread = most - least;
    if spread <= f64::EPSILON {
        return (0.0, 0.0, light);
    }
    let saturation = spread / (1.0 - (2.0 * light - 1.0).abs());
    let hue = if (most - red).abs() <= f64::EPSILON {
        ((green - blue) / spread).rem_euclid(6.0)
    } else if (most - green).abs() <= f64::EPSILON {
        (blue - red) / spread + 2.0
    } else {
        (red - green) / spread + 4.0
    };
    (hue, saturation, light)
}

fn from_hsl(hue: f64, saturation: f64, light: f64) -> [f64; 3] {
    let chroma = (1.0 - (2.0 * light - 1.0).abs()) * saturation;
    let second = chroma * (1.0 - (hue.rem_euclid(2.0) - 1.0).abs());
    let (red, green, blue) = match hue {
        hue if hue < 1.0 => (chroma, second, 0.0),
        hue if hue < 2.0 => (second, chroma, 0.0),
        hue if hue < 3.0 => (0.0, chroma, second),
        hue if hue < 4.0 => (0.0, second, chroma),
        hue if hue < 5.0 => (second, 0.0, chroma),
        _ => (chroma, 0.0, second),
    };
    let lift = light - chroma / 2.0;
    [red, green, blue].map(|part| (part + lift) * 255.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_colours_are_found_by_the_names_slides_use_and_changed() {
        let theme = roxmltree::Document::parse(
            r#"<a:theme xmlns:a="a"><a:themeElements><a:clrScheme>
            <a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>
            <a:lt1><a:srgbClr val="FFFFFF"/></a:lt1>
            <a:accent1><a:srgbClr val="4472C4"/></a:accent1>
            </a:clrScheme><a:fontScheme><a:majorFont><a:latin typeface="Calibri Light"/></a:majorFont>
            <a:minorFont><a:latin typeface="Calibri"/></a:minorFont></a:fontScheme></a:themeElements></a:theme>"#,
        )
        .unwrap();
        let master = roxmltree::Document::parse(
            r#"<p:sldMaster xmlns:p="p"><p:clrMap bg1="dk1" tx1="lt1"/></p:sldMaster>"#,
        )
        .unwrap();
        let palette = Palette::new(Some(theme.root_element()), Some(master.root_element()));
        let fill = |xml: &str| {
            let fill = roxmltree::Document::parse(xml).unwrap();
            palette.colour(fill.root_element())
        };
        // The master's map swaps the background and the text.
        assert_eq!(
            fill(r#"<f><schemeClr val="bg1"/></f>"#),
            Some([0, 0, 0, 255])
        );
        assert_eq!(
            fill(r#"<f><schemeClr val="tx1"/></f>"#),
            Some([255, 255, 255, 255])
        );
        assert_eq!(
            fill(r#"<f><schemeClr val="accent1"/></f>"#),
            Some([0x44, 0x72, 0xC4, 255])
        );
        assert_eq!(
            fill(r#"<f><srgbClr val="FF0000"><alpha val="50000"/></srgbClr></f>"#),
            Some([255, 0, 0, 128])
        );
        // Half as light: a darker red.
        assert_eq!(
            fill(r#"<f><srgbClr val="FF0000"><lumMod val="50000"/></srgbClr></f>"#),
            Some([128, 0, 0, 255])
        );
        assert_eq!(fill(r#"<f><schemeClr val="accent9"/></f>"#), None);
        assert_eq!(palette.font("+mj-lt").as_deref(), Some("Calibri Light"));
        assert_eq!(palette.font("+mn-lt").as_deref(), Some("Calibri"));
        assert_eq!(palette.font("Arial").as_deref(), Some("Arial"));
    }
}
