//! Tables. Each cell becomes a box with its fill and its text, and each
//! border a line, so a table is drawn as any other shapes are.
//!
//! A cell's look comes from the cell itself, then the parts of the table's
//! style that take it in (the header row, the banded rows and so on), with
//! the whole table's last.

use roxmltree::Node;

use crate::drawing::{
    Context, Drawing, Fill, Frame, Line, Placement, Said, Shape, ShapeKind, Source, child, fill,
    flag, number, path,
};
use crate::geometry;
use crate::text::{self, Anchor, Chain, Look};

/// A border's width when the file gives none: a point.
const BORDER: f64 = 12_700.0;

/// A cell's sides, in the order their borders are kept: the name a style
/// gives the border on the edge of what it covers, the name it gives one
/// inside, and the cell's own name for it.
const SIDES: [(&str, &str, &str); 4] = [
    ("left", "insideV", "lnL"),
    ("top", "insideH", "lnT"),
    ("right", "insideV", "lnR"),
    ("bottom", "insideH", "lnB"),
];

/// Which rows and columns a table's style treats specially: the names
/// the table turns on, such as `firstRow` and `bandRow`.
struct Special(Vec<&'static str>);

/// The cells a part of a style covers: from a row to before another, and
/// from a column to before another.
type Region = [usize; 4];

/// One cell, which may take in more than one row or column.
struct Cell<'a> {
    node: Node<'a, 'a>,
    row: usize,
    column: usize,
    rows: usize,
    columns: usize,
}

impl Special {
    fn read(properties: Option<Node<'_, '_>>) -> Self {
        let names = [
            "firstRow", "lastRow", "firstCol", "lastCol", "bandRow", "bandCol",
        ];
        Self(
            names
                .into_iter()
                .filter(|name| properties.is_some_and(|properties| flag(properties, name)))
                .collect(),
        )
    }

    fn has(&self, name: &str) -> bool {
        self.0.contains(&name)
    }

    /// The parts of a style that take in `cell`, of a table `rows` by
    /// `columns`, the one that wins first.
    fn parts(&self, cell: &Cell<'_>, rows: usize, columns: usize) -> Vec<(&'static str, Region)> {
        let (row, column) = (cell.row, cell.column);
        let mut parts = Vec::new();
        if self.has("firstRow") && row == 0 {
            parts.push(("firstRow", [0, 1, 0, columns]));
        }
        if self.has("lastRow") && row + 1 == rows {
            parts.push(("lastRow", [row, rows, 0, columns]));
        }
        if self.has("firstCol") && column == 0 {
            parts.push(("firstCol", [0, rows, 0, 1]));
        }
        if self.has("lastCol") && column + 1 == columns {
            parts.push(("lastCol", [0, rows, column, columns]));
        }
        // Bands are counted from after a header, and leave out a total.
        let head = usize::from(self.has("firstRow"));
        let side = usize::from(self.has("firstCol"));
        if self.has("bandCol") && column >= side && !(self.has("lastCol") && column + 1 == columns)
        {
            let name = if (column - side) % 2 == 0 {
                "band1V"
            } else {
                "band2V"
            };
            parts.push((name, [0, rows, column, column + 1]));
        }
        if self.has("bandRow") && row >= head && !(self.has("lastRow") && row + 1 == rows) {
            let name = if (row - head) % 2 == 0 {
                "band1H"
            } else {
                "band2H"
            };
            parts.push((name, [row, row + 1, 0, columns]));
        }
        parts.push(("wholeTbl", [0, rows, 0, columns]));
        parts
    }
}

/// What is said of a border: that there is none, or its line.
enum Edge {
    None,
    Line(Line),
}

/// What a `ln` says, if it says anything.
fn line(outline: Node<'_, '_>, context: &Context<'_>) -> Option<Edge> {
    if child(outline, "noFill").is_some() {
        return Some(Edge::None);
    }
    let fill = child(outline, "solidFill")?;
    Some(context.palette.colour(fill).map_or(Edge::None, |colour| {
        Edge::Line(Line {
            colour,
            width: crate::drawing::line_width(outline).unwrap_or(BORDER),
            dash: crate::drawing::Dash::read(outline),
            ends: [None; 2],
        })
    }))
}

/// What a part of a style says of one border.
fn styled_line(border: Node<'_, '_>, context: &Context<'_>) -> Option<Edge> {
    if let Some(outline) = child(border, "ln") {
        return line(outline, context);
    }
    let colour = context.palette.colour(child(border, "lnRef")?)?;
    Some(Edge::Line(Line {
        colour,
        width: BORDER,
        dash: crate::drawing::Dash::Solid,
        ends: [None; 2],
    }))
}

/// What a part of a style says of its cells' text.
fn styled_look(part: Node<'_, '_>, context: &Context<'_>) -> Look {
    let Some(style) = child(part, "tcTxStyle") else {
        return Look::default();
    };
    let on = |name: &str| match style.attribute(name) {
        Some("on") => Some(true),
        Some("off") => Some(false),
        _ => None,
    };
    Look {
        bold: on("b"),
        italic: on("i"),
        colour: context.palette.colour(style),
        font: child(style, "fontRef")
            .and_then(|font| font.attribute("idx"))
            .and_then(|which| match which {
                "major" => context.palette.font("+mj-lt"),
                "minor" => context.palette.font("+mn-lt"),
                _ => None,
            }),
        ..Look::default()
    }
}

/// Adds the table in `frame` (a `graphicFrame`) to `drawing`: its cells'
/// boxes, then its borders over them.
pub(crate) fn table(
    frame: Node<'_, '_>,
    table: Node<'_, '_>,
    source: &Source<'_>,
    context: &Context<'_>,
    placement: Placement,
    drawing: &mut Drawing,
) {
    let origin = path(frame, &["xfrm", "off"]).map_or((0.0, 0.0), |off| {
        (
            number(off, "x").unwrap_or(0.0),
            number(off, "y").unwrap_or(0.0),
        )
    });
    let sizes = |parent: Option<Node<'_, '_>>, name: &str, size: &str| -> Vec<f64> {
        parent
            .into_iter()
            .flat_map(|parent| parent.children())
            .filter(|node| node.has_tag_name(name))
            .map(|node| number(node, size).unwrap_or(0.0).max(0.0))
            .collect()
    };
    let widths = sizes(child(table, "tblGrid"), "gridCol", "w");
    let heights = sizes(Some(table), "tr", "h");
    let properties = child(table, "tblPr");
    let special = Special::read(properties);
    let named = properties
        .and_then(|properties| child(properties, "tableStyleId"))
        .and_then(|id| id.text());
    let style = named.and_then(|id| {
        context
            .tables?
            .children()
            .find(|style| style.attribute("styleId") == Some(id))
    });
    if named.is_some() && style.is_none() {
        drawing.unknown.insert("table style".to_owned());
    }
    let cells = cells(table, heights.len(), widths.len());
    let mut borders = Vec::new();
    for cell in &cells {
        let within = Frame {
            x: origin.0 + widths[..cell.column].iter().sum::<f64>(),
            y: origin.1 + heights[..cell.row].iter().sum::<f64>(),
            width: widths[cell.column..cell.column + cell.columns].iter().sum(),
            height: heights[cell.row..cell.row + cell.rows].iter().sum(),
            ..Frame::default()
        };
        let parts: Vec<(Node<'_, '_>, Region)> = special
            .parts(cell, heights.len(), widths.len())
            .into_iter()
            .filter_map(|(name, region)| Some((child(style?, name)?, region)))
            .collect();
        let filled = box_of(
            cell,
            placement.frame(within),
            &parts,
            source,
            context,
            drawing,
        );
        drawing.shapes.push(filled);
        for (side, found) in edges(cell, &parts, context).into_iter().enumerate() {
            let Some(line) = found else { continue };
            borders.push(border(side, within, line, placement));
        }
    }
    drawing.shapes.extend(borders);
}

/// The cells of `table`, which has `rows` rows and `columns` columns. A
/// cell merged into another is part of that one.
fn cells<'a>(table: Node<'a, 'a>, rows: usize, columns: usize) -> Vec<Cell<'a>> {
    let mut cells = Vec::new();
    let all = table.children().filter(|node| node.has_tag_name("tr"));
    for (row, cells_of) in all.take(rows).enumerate() {
        let all = cells_of.children().filter(|node| node.has_tag_name("tc"));
        for (column, node) in all.take(columns).enumerate() {
            if flag(node, "hMerge") || flag(node, "vMerge") {
                continue;
            }
            let span = |name: &str, most: usize| {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "at least 1, and held to the table's size"
                )]
                let span = number(node, name).unwrap_or(1.0).clamp(1.0, 10_000.0) as usize;
                span.min(most)
            };
            cells.push(Cell {
                node,
                row,
                column,
                rows: span("rowSpan", rows - row),
                columns: span("gridSpan", columns - column),
            });
        }
    }
    cells
}

/// The border `line` along one side (see [`SIDES`]) of the cell `within`.
fn border(side: usize, within: Frame, line: Line, placement: Placement) -> Shape {
    let Frame {
        x,
        y,
        width,
        height,
        ..
    } = within;
    let along = match side {
        0 => [x, y, 0.0, height],
        1 => [x, y, width, 0.0],
        2 => [x + width, y, 0.0, height],
        _ => [x, y + height, width, 0.0],
    };
    let frame = placement.frame(Frame {
        x: along[0],
        y: along[1],
        width: along[2],
        height: along[3],
        ..Frame::default()
    });
    Shape {
        frame,
        shadow: None,
        glow: None,
        inner: None,
        ids: Vec::new(),
        name: String::new(),
        soft: 0.0,
        blur: 0.0,
        reflection: None,
        solid: None,
        kind: ShapeKind::Geometry {
            outlines: geometry::preset("line", frame.width, frame.height, &[]).unwrap_or_default(),
            fill: None,
            line: Some(line),
            text: None,
        },
    }
}

/// A cell's box: its fill and its text, in `frame`.
fn box_of(
    cell: &Cell<'_>,
    frame: Frame,
    parts: &[(Node<'_, '_>, Region)],
    source: &Source<'_>,
    context: &Context<'_>,
    drawing: &mut Drawing,
) -> Shape {
    let own = child(cell.node, "tcPr");
    let mut said = own.map_or(Said::Nothing, |own| {
        fill(own, context.palette, source.links, &mut drawing.unknown)
    });
    for (part, _) in parts {
        if !matches!(said, Said::Nothing) {
            break;
        }
        let Some(style) = child(*part, "tcStyle") else {
            continue;
        };
        said = match (child(style, "fill"), child(style, "fillRef")) {
            (Some(filled), _) => fill(filled, context.palette, source.links, &mut drawing.unknown),
            (None, Some(reference)) => context
                .palette
                .colour(reference)
                .map_or(Said::Nothing, |colour| Said::Fill(Fill::Solid(colour))),
            (None, None) => Said::Nothing,
        };
    }
    let look = parts
        .iter()
        .fold(Look::default(), |look, (part, _)| {
            look.or(styled_look(*part, context))
        })
        .or(Look {
            colour: context.palette.text(),
            ..Look::default()
        });
    let chain = Chain::new(cell.node, None, [None, None], context);
    let text = child(cell.node, "txBody")
        .map(|body| text::body_with(body, &chain, &look, context))
        .filter(|text| !text.paragraphs.is_empty())
        .map(|mut text| {
            let margin =
                |name: &str, usual: f64| own.and_then(|own| number(own, name)).unwrap_or(usual);
            text.anchor = match own.and_then(|own| own.attribute("anchor")) {
                Some("ctr") => Anchor::Middle,
                Some("b") => Anchor::Bottom,
                _ => Anchor::Top,
            };
            text.insets = [
                margin("marL", 91_440.0),
                margin("marT", 45_720.0),
                margin("marR", 91_440.0),
                margin("marB", 45_720.0),
            ];
            text.wrap = true;
            text
        });
    Shape {
        frame,
        shadow: None,
        glow: None,
        inner: None,
        ids: Vec::new(),
        name: String::new(),
        soft: 0.0,
        blur: 0.0,
        reflection: None,
        solid: None,
        kind: ShapeKind::Geometry {
            outlines: geometry::preset("rect", frame.width, frame.height, &[]).unwrap_or_default(),
            fill: match said {
                Said::Fill(fill) => Some(fill),
                Said::Unfilled | Said::Nothing | Said::Group => None,
            },
            line: None,
            text,
        },
    }
}

/// The border on each of a cell's sides (see [`SIDES`]): its own, else
/// from the first part of the style that sets one there.
fn edges(
    cell: &Cell<'_>,
    parts: &[(Node<'_, '_>, Region)],
    context: &Context<'_>,
) -> [Option<Line>; 4] {
    let own = child(cell.node, "tcPr");
    let mut edges = [None; 4];
    for (side, (outer, inner, name)) in SIDES.into_iter().enumerate() {
        let said = own
            .and_then(|own| child(own, name))
            .and_then(|outline| line(outline, context))
            .or_else(|| {
                parts.iter().find_map(|(part, region)| {
                    let at_edge = match side {
                        0 => cell.column == region[2],
                        1 => cell.row == region[0],
                        2 => cell.column + cell.columns == region[3],
                        _ => cell.row + cell.rows == region[1],
                    };
                    let border = if at_edge { outer } else { inner };
                    styled_line(path(*part, &["tcStyle", "tcBdr", border])?, context)
                })
            });
        if let Some(Edge::Line(line)) = said {
            edges[side] = Some(line);
        }
    }
    edges
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_takes_its_look_from_the_special_rows_before_the_bands_and_the_whole_table() {
        let xml = roxmltree::Document::parse(
            r#"<tblPr firstRow="1" lastRow="1" firstCol="1" bandRow="1"/>"#,
        )
        .unwrap();
        let special = Special::read(Some(xml.root_element()));
        let names = |row: usize, column: usize| -> Vec<&str> {
            let cell = Cell {
                node: xml.root_element(),
                row,
                column,
                rows: 1,
                columns: 1,
            };
            let parts = special.parts(&cell, 4, 3);
            parts.into_iter().map(|(name, _)| name).collect()
        };
        assert_eq!(names(0, 0), ["firstRow", "firstCol", "wholeTbl"]);
        // Bands are counted from after the header, and a total has none.
        assert_eq!(names(1, 1), ["band1H", "wholeTbl"]);
        assert_eq!(names(2, 0), ["firstCol", "band2H", "wholeTbl"]);
        assert_eq!(names(3, 2), ["lastRow", "wholeTbl"]);
        // A table that turns nothing on has only its whole-table look.
        let plain = Special::read(None);
        let cell = Cell {
            node: xml.root_element(),
            row: 1,
            column: 1,
            rows: 1,
            columns: 1,
        };
        assert_eq!(plain.parts(&cell, 4, 3), [("wholeTbl", [0, 4, 0, 3])]);
    }
}
