//! Graphs: the kinds that are drawn, with their data as the file keeps
//! it beside the workbook it came from.

use roxmltree::Node;

use crate::colour::{Palette, Rgba};
use crate::drawing::{child, path};

/// A graph.
#[derive(Debug, Clone, PartialEq)]
pub struct Chart {
    /// The heading above it, if it has one.
    pub title: Option<String>,
    /// What it plots, each kind over the one before: bars with a line
    /// across them are two.
    pub groups: Vec<ChartGroup>,
    /// Where its key is, if it has one.
    pub legend: Option<LegendSide>,
    /// The colour of its words and numbers.
    pub text: Rgba,
    /// The font of its words and numbers, when the file's theme names one.
    pub font: Option<String>,
}

/// One kind of plot in a graph, and the series plotted that way.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartGroup {
    /// The kind.
    pub kind: ChartKind,
    /// Its series, in the file's order.
    pub series: Vec<Series>,
    /// Whether each value is written beside its bar, point or slice.
    pub labels: bool,
    /// Whether what is written is the value's share of the whole.
    pub percent: bool,
    /// For a pie with some of its slices drawn again beside it: which.
    pub beside: Option<Beside>,
    /// For a surface: the colour of each band of values, from the
    /// lowest, used again in turn when there are more bands.
    pub bands: Vec<Rgba>,
}

/// The slices a pie draws again beside itself, as a smaller pie or a bar.
/// In the pie they are one slice together.
#[derive(Debug, Clone, PartialEq)]
pub struct Beside {
    /// Whether they are a bar, not a pie.
    pub bar: bool,
    /// The slices' places among the series' values, in order.
    pub slices: Vec<usize>,
    /// How big the second one is, as a share of the pie's size.
    pub size: f64,
}

/// Which of `values` an `ofPieChart` draws beside its pie. `None` when
/// that leaves either side with nothing.
fn beside(node: Node<'_, '_>, values: &[Option<f64>]) -> Option<Beside> {
    let count = values.len();
    let size = |at: usize| values[at].unwrap_or(0.0).abs();
    let at = val(node, "splitPos").and_then(crate::drawing::sound);
    let last = |many: usize| (count.saturating_sub(many)..count).collect::<Vec<_>>();
    let slices: Vec<usize> = match (val(node, "splitType"), at) {
        (Some("pos"), Some(many)) if many >= 1.0 =>
        {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a count of slices, clamped"
            )]
            last(many.min(1000.0) as usize)
        }
        (Some("val"), Some(below)) => (0..count).filter(|at| size(*at) < below).collect(),
        (Some("percent"), Some(share)) => {
            let whole: f64 = (0..count).map(size).sum();
            (0..count)
                .filter(|at| size(*at) * 100.0 < share * whole)
                .collect()
        }
        (Some("cust"), _) => {
            let mut chosen: Vec<usize> = child(node, "custSplit")
                .into_iter()
                .flat_map(|split| split.children())
                .filter(|point| point.has_tag_name("secondPiePt"))
                .filter_map(|point| point.attribute("val")?.parse().ok())
                .filter(|at| *at < count)
                .collect();
            chosen.sort_unstable();
            chosen.dedup();
            chosen
        }
        // Left to PowerPoint, the last third go beside it.
        _ => last(count.div_ceil(3)),
    };
    (!slices.is_empty() && slices.len() < count).then(|| Beside {
        bar: val(node, "ofPieType") == Some("bar"),
        slices,
        size: val(node, "secondPieSize")
            .and_then(crate::drawing::sound)
            .map_or(0.75, |size| (size / 100.0).clamp(0.05, 2.0)),
    })
}

/// How a group's series are plotted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ChartKind {
    /// Bars: columns standing up, or bars lying `across`.
    Bar {
        /// Lying across, their values along the bottom.
        across: bool,
        /// How the series share a category.
        stacking: Stacking,
    },
    /// Lines through each series' values.
    Line {
        /// How the series share a category.
        stacking: Stacking,
    },
    /// The same, filled down to the axis.
    Area {
        /// How the series share a category.
        stacking: Stacking,
    },
    /// A pie of the first series, with a hole `hole` of its radius wide
    /// (0 for none).
    Pie {
        /// The hole's share of the radius.
        hole: f64,
    },
    /// Points at an x and a y each.
    Scatter,
    /// The same, each a circle as large as its size.
    Bubble,
    /// A web: each category a spoke out from the middle, each series a
    /// line round them.
    Radar {
        /// Whether each series' shape is filled.
        filled: bool,
    },
    /// Prices: a line from each category's low to its high, with its
    /// close marked, and its open when there are four series.
    Stock,
    /// A surface: the height at each category of each series, shown
    /// from above in bands of colour.
    Surface,
}

/// How the series of a group share a category.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Stacking {
    /// Side by side, or each from the axis.
    #[default]
    None,
    /// One on top of the other.
    Stacked,
    /// One on top of the other, as shares of the whole.
    Percent,
}

/// Where a graph's key is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegendSide {
    /// To the right.
    Right,
    /// To the left.
    Left,
    /// Above.
    Top,
    /// Below.
    Bottom,
}

/// One series of a graph.
#[derive(Debug, Clone, PartialEq)]
pub struct Series {
    /// Its name.
    pub name: String,
    /// The name of each of its values.
    pub categories: Vec<String>,
    /// Its values; `None` where the file has none.
    pub values: Vec<Option<f64>>,
    /// Where each value is along the x axis, for points.
    pub xs: Vec<Option<f64>>,
    /// How large each value's circle is, for bubbles.
    pub sizes: Vec<Option<f64>>,
    /// Its colour.
    pub colour: Rgba,
    /// The values that have a colour of their own, such as a pie's
    /// slices, by their place.
    pub points: Vec<(usize, Rgba)>,
    /// Whether a line joins its values, where the kind has lines.
    pub joined: bool,
    /// Whether each value has a marker, where the kind has them.
    pub markers: bool,
}

impl Series {
    /// The colour of its value at `place`.
    #[must_use]
    pub fn colour_at(&self, place: usize) -> Rgba {
        self.points
            .iter()
            .find(|(at, _)| *at == place)
            .map_or(self.colour, |(_, colour)| *colour)
    }
}

/// The `val` of `node`'s child `name`.
fn val<'a>(node: Node<'a, 'a>, name: &str) -> Option<&'a str> {
    child(node, name)?.attribute("val")
}

/// The points a reference keeps a copy of: each one's place and text.
fn points(reference: Option<Node<'_, '_>>) -> Vec<Option<String>> {
    let Some(cache) = reference.and_then(|reference| {
        reference.descendants().find(|node| {
            matches!(
                node.tag_name().name(),
                "strCache" | "numCache" | "strLit" | "numLit" | "lvl"
            )
        })
    }) else {
        return Vec::new();
    };
    let found: Vec<(usize, String)> = cache
        .children()
        .filter(|point| point.has_tag_name("pt"))
        .filter_map(|point| {
            let place = point.attribute("idx")?.parse().ok()?;
            Some((
                place,
                child(point, "v")?.text().unwrap_or_default().to_owned(),
            ))
        })
        .collect();
    let count = val(cache, "ptCount")
        .and_then(|count| count.parse::<usize>().ok())
        .unwrap_or(0)
        .max(
            found
                .iter()
                .map(|(place, _)| place.saturating_add(1))
                .max()
                .unwrap_or(0),
        )
        // A file can claim any number: only so many are kept.
        .min(MOST_POINTS);
    let mut all = vec![None; count];
    for (place, text) in found {
        if let Some(slot) = all.get_mut(place) {
            *slot = Some(text);
        }
    }
    all
}

/// The most values of one series that are read.
const MOST_POINTS: usize = 4_096;

/// The words of a title or a series' name.
fn words(node: Node<'_, '_>) -> Option<String> {
    let text: String = node
        .descendants()
        .filter(|node| matches!(node.tag_name().name(), "t" | "v"))
        .filter_map(|node| node.text())
        .collect::<Vec<_>>()
        .join("");
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// A series' or a point's colour, from its own properties.
fn own_colour(node: Node<'_, '_>, palette: &Palette, lined: bool) -> Option<Rgba> {
    let properties = child(node, "spPr")?;
    let line = lined
        .then(|| path(properties, &["ln", "solidFill"]))
        .flatten();
    palette.colour(line.or_else(|| child(properties, "solidFill"))?)
}

fn series(node: Node<'_, '_>, place: usize, kind: ChartKind, palette: &Palette) -> Series {
    let lined = matches!(
        kind,
        ChartKind::Line { .. } | ChartKind::Scatter | ChartKind::Radar { filled: false }
    );
    let pie = matches!(kind, ChartKind::Pie { .. });
    let numbers = |name: &str| -> Vec<Option<f64>> {
        points(child(node, name))
            .into_iter()
            .map(|value| value.and_then(|value| crate::drawing::sound(&value)))
            .collect()
    };
    let scatter = matches!(kind, ChartKind::Scatter | ChartKind::Bubble);
    let values = numbers(if scatter { "yVal" } else { "val" });
    let categories: Vec<String> = points(child(node, "cat"))
        .into_iter()
        .map(Option::unwrap_or_default)
        .collect();
    let mut own: Vec<(usize, Rgba)> = node
        .children()
        .filter(|point| point.has_tag_name("dPt"))
        .filter_map(|point| {
            let at = val(point, "idx")?.parse().ok()?;
            Some((at, own_colour(point, palette, false)?))
        })
        .collect();
    if pie {
        // A pie's slices take the theme's colours in turn, and so does
        // the one slice that stands for those drawn beside it.
        for at in 0..=values.len() {
            if !own.iter().any(|(found, _)| *found == at) {
                own.push((at, palette.accent(at)));
            }
        }
    }
    let marker = path(node, &["marker", "symbol"]).and_then(|symbol| symbol.attribute("val"));
    Series {
        name: child(node, "tx")
            .and_then(words)
            .unwrap_or_else(|| format!("Series {}", place + 1)),
        categories,
        xs: if scatter { numbers("xVal") } else { Vec::new() },
        sizes: if kind == ChartKind::Bubble {
            numbers("bubbleSize")
        } else {
            Vec::new()
        },
        values,
        colour: own_colour(node, palette, lined).unwrap_or_else(|| palette.accent(place)),
        points: own,
        joined: path(node, &["spPr", "ln", "noFill"]).is_none(),
        markers: match marker {
            Some(symbol) => symbol != "none",
            None => kind == ChartKind::Scatter,
        },
    }
}

/// How the group in `node` stacks its series.
fn stacking(node: Node<'_, '_>) -> Stacking {
    match val(node, "grouping") {
        Some("stacked") => Stacking::Stacked,
        Some("percentStacked") => Stacking::Percent,
        _ => Stacking::None,
    }
}

/// The colours of a surface's bands of values, from the lowest: the
/// theme's six, each with the file's own where it gives one.
fn bands(node: Node<'_, '_>, palette: &Palette) -> Vec<Rgba> {
    let mut bands: Vec<Rgba> = (0..6).map(|place| palette.accent(place)).collect();
    let own = child(node, "bandFmts")
        .into_iter()
        .flat_map(|all| all.children().filter(|band| band.has_tag_name("bandFmt")));
    for band in own {
        let place = val(band, "idx").and_then(crate::drawing::sound);
        let colour = child(band, "spPr")
            .and_then(|look| child(look, "solidFill"))
            .and_then(|fill| palette.colour(fill));
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a band's place, checked"
        )]
        if let (Some(place), Some(colour)) = (place.filter(|at| (0.0..64.0).contains(at)), colour) {
            let place = place as usize;
            while bands.len() <= place {
                bands.push(palette.accent(bands.len()));
            }
            bands[place] = colour;
        }
    }
    bands
}

/// Reads the graph in a chart part. `None` when it has a kind that isn't
/// drawn, or nothing to plot.
pub(crate) fn chart(space: Node<'_, '_>, palette: &Palette) -> Option<Chart> {
    let chart = child(space, "chart")?;
    let plot = child(chart, "plotArea")?;
    let mut groups = Vec::new();
    for node in plot.children().filter(Node::is_element) {
        let kind = match node.tag_name().name() {
            "barChart" | "bar3DChart" => ChartKind::Bar {
                across: val(node, "barDir") == Some("bar"),
                stacking: stacking(node),
            },
            "lineChart" | "line3DChart" => ChartKind::Line {
                stacking: stacking(node),
            },
            "areaChart" | "area3DChart" => ChartKind::Area {
                stacking: stacking(node),
            },
            "pieChart" | "pie3DChart" | "ofPieChart" => ChartKind::Pie { hole: 0.0 },
            "doughnutChart" => ChartKind::Pie {
                hole: val(node, "holeSize")
                    .and_then(crate::drawing::sound)
                    .map_or(0.5, |size| (size / 100.0).clamp(0.1, 0.9)),
            },
            "scatterChart" => ChartKind::Scatter,
            "bubbleChart" => ChartKind::Bubble,
            "radarChart" => ChartKind::Radar {
                filled: val(node, "radarStyle") == Some("filled"),
            },
            "stockChart" => ChartKind::Stock,
            "surfaceChart" | "surface3DChart" => ChartKind::Surface,
            // The axes, the plot's own look and the like.
            name if !name.ends_with("Chart") => continue,
            _ => return None,
        };
        let all: Vec<Series> = node
            .children()
            .filter(|series| series.has_tag_name("ser"))
            .enumerate()
            .map(|(place, node)| series(node, place, kind, palette))
            .filter(|series| !series.values.is_empty())
            .collect();
        if all.is_empty() {
            continue;
        }
        // What the group's labels show, or any of its series' own.
        let shown = |name: &str| {
            std::iter::once(node)
                .chain(node.children().filter(|series| series.has_tag_name("ser")))
                .filter_map(|of| child(of, "dLbls"))
                .any(|labels| matches!(val(labels, name), Some("1" | "true")))
        };
        let (values, shares) = (shown("showVal"), shown("showPercent"));
        let beside = Some(node)
            .filter(|node| node.has_tag_name("ofPieChart"))
            .and_then(|node| beside(node, &all[0].values));
        groups.push(ChartGroup {
            kind,
            beside,
            bands: if kind == ChartKind::Surface {
                bands(node, palette)
            } else {
                Vec::new()
            },
            series: all,
            labels: values || shares,
            percent: shares && !values,
        });
    }
    if groups.is_empty() {
        return None;
    }
    // A pie is drawn alone, and so are a web and a surface.
    let alone = |kind| {
        matches!(
            kind,
            ChartKind::Pie { .. } | ChartKind::Radar { .. } | ChartKind::Surface
        )
    };
    if let Some(pie) = groups.iter().position(|group| alone(group.kind)) {
        groups = vec![groups.swap_remove(pie)];
    }
    // A heading with no words of its own is the only series' name.
    let lone = groups
        .first()
        .filter(|group| groups.len() == 1 && group.series.len() == 1)
        .map(|group| group.series[0].name.clone());
    let title = child(chart, "title").and_then(|title| words(title).or(lone));
    let legend = child(chart, "legend").map(|legend| match val(legend, "legendPos") {
        Some("l") => LegendSide::Left,
        Some("t") => LegendSide::Top,
        Some("b") => LegendSide::Bottom,
        _ => LegendSide::Right,
    });
    let text = path(space, &["txPr", "p", "pPr", "defRPr", "solidFill"])
        .and_then(|fill| palette.colour(fill))
        .or_else(|| palette.text())
        .unwrap_or([0, 0, 0, 255]);
    Some(Chart {
        title,
        groups,
        legend,
        text,
        font: palette.minor.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPACE: &str = r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
<c:chart><c:title/><c:plotArea>
<c:barChart><c:barDir val="col"/><c:grouping val="stacked"/>
<c:ser><c:idx val="0"/><c:tx><c:strRef><c:f>Sheet1!$B$1</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Morning</c:v></c:pt></c:strCache></c:strRef></c:tx>
<c:spPr><a:solidFill><a:srgbClr val="336699"/></a:solidFill></c:spPr>
<c:cat><c:strRef><c:strCache><c:ptCount val="3"/><c:pt idx="0"><c:v>Jan</c:v></c:pt><c:pt idx="1"><c:v>Feb</c:v></c:pt><c:pt idx="2"><c:v>Mar</c:v></c:pt></c:strCache></c:strRef></c:cat>
<c:val><c:numRef><c:numCache><c:ptCount val="3"/><c:pt idx="0"><c:v>120</c:v></c:pt><c:pt idx="2"><c:v>95.5</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser>
<c:dLbls><c:showVal val="1"/></c:dLbls></c:barChart>
<c:catAx/><c:valAx/></c:plotArea><c:legend><c:legendPos val="b"/></c:legend></c:chart></c:chartSpace>"#;

    #[test]
    fn a_graphs_series_come_with_their_names_values_and_colours() {
        let xml = roxmltree::Document::parse(SPACE).unwrap();
        let chart = chart(xml.root_element(), &Palette::default()).unwrap();
        assert_eq!(chart.legend, Some(LegendSide::Bottom));
        // The heading has no words, so it is the only series' name.
        assert_eq!(chart.title.as_deref(), Some("Morning"));
        let [group] = &chart.groups[..] else {
            panic!("one kind of plot")
        };
        assert!(group.labels);
        assert_eq!(
            group.kind,
            ChartKind::Bar {
                across: false,
                stacking: Stacking::Stacked
            }
        );
        let series = &group.series[0];
        assert_eq!(series.categories, ["Jan", "Feb", "Mar"]);
        // A value the file leaves out stays a gap.
        assert_eq!(series.values, [Some(120.0), None, Some(95.5)]);
        assert_eq!(series.colour, [0x33, 0x66, 0x99, 255]);
    }

    #[test]
    fn a_pie_says_which_slices_it_draws_again_beside_it() {
        let read = |about: &str| {
            let pie = SPACE
                .replace("barChart", "ofPieChart")
                .replace(r#"<c:barDir val="col"/>"#, about)
                .replace(
                    r#"<c:pt idx="2"><c:v>95.5</c:v>"#,
                    r#"<c:pt idx="1"><c:v>30</c:v></c:pt><c:pt idx="2"><c:v>50</c:v>"#,
                );
            let xml = roxmltree::Document::parse(&pie).unwrap();
            let chart = chart(xml.root_element(), &Palette::default()).unwrap();
            assert_eq!(chart.groups[0].kind, ChartKind::Pie { hole: 0.0 });
            chart.groups[0].beside.clone()
        };
        // Left to PowerPoint: the last third, as a pie three quarters the size.
        let plain = read("").unwrap();
        assert_eq!(
            (plain.bar, &plain.slices[..], plain.size),
            (false, &[2][..], 0.75)
        );
        let bar = read(r#"<c:ofPieType val="bar"/><c:splitType val="pos"/><c:splitPos val="2"/><c:secondPieSize val="50"/>"#).unwrap();
        assert_eq!(
            (bar.bar, &bar.slices[..], bar.size),
            (true, &[1, 2][..], 0.5)
        );
        let small = |kind: &str, at: u32| {
            read(&format!(
                r#"<c:splitType val="{kind}"/><c:splitPos val="{at}"/>"#
            ))
            .map(|beside| beside.slices)
        };
        assert_eq!(small("val", 40), Some(vec![1]));
        assert_eq!(small("percent", 26), Some(vec![1, 2]));
        // With everything on one side, it is a pie alone.
        assert_eq!(small("val", 500), None);
        assert_eq!(small("val", 1), None);
        let chosen = read(
            r#"<c:splitType val="cust"/><c:custSplit><c:secondPiePt val="0"/><c:secondPiePt val="9"/></c:custSplit>"#,
        );
        assert_eq!(chosen.map(|beside| beside.slices), Some(vec![0]));
    }

    #[test]
    fn a_graph_of_a_kind_that_is_not_drawn_is_not_read() {
        let odd = SPACE.replace("barChart", "treemapChart");
        let xml = roxmltree::Document::parse(&odd).unwrap();
        assert_eq!(chart(xml.root_element(), &Palette::default()), None);
    }

    #[test]
    fn a_surface_is_read_with_the_colours_of_its_bands() {
        let surface = SPACE.replace("barChart", "surface3DChart").replace(
            "</c:surface3DChart>",
            r#"<c:bandFmts><c:bandFmt><c:idx val="1"/><c:spPr><a:solidFill><a:srgbClr val="102030"/></a:solidFill></c:spPr></c:bandFmt></c:bandFmts></c:surface3DChart>"#,
        );
        let xml = roxmltree::Document::parse(&surface).unwrap();
        let chart = chart(xml.root_element(), &Palette::default()).unwrap();
        let group = &chart.groups[0];
        assert_eq!(group.kind, ChartKind::Surface);
        assert_eq!(group.bands.len(), 6);
        assert_eq!(group.bands[1], [0x10, 0x20, 0x30, 255]);
        assert_eq!(group.bands[0], Palette::default().accent(0));
    }

    #[test]
    fn webs_bubbles_and_prices_are_read_as_their_kinds() {
        let kind = |xml: &str| {
            let xml = roxmltree::Document::parse(xml).unwrap();
            let chart = chart(xml.root_element(), &Palette::default()).unwrap();
            (chart.groups[0].kind, chart.groups[0].series[0].clone())
        };
        let web = SPACE.replace("barChart", "radarChart").replace(
            r#"<c:barDir val="col"/>"#,
            r#"<c:radarStyle val="filled"/>"#,
        );
        assert_eq!(kind(&web).0, ChartKind::Radar { filled: true });
        assert_eq!(
            kind(&SPACE.replace("barChart", "stockChart")).0,
            ChartKind::Stock
        );
        // A bubble has an x, a y and a size.
        let numbers = |name: &str, value: &str| {
            format!(
                r#"<c:{name}><c:numRef><c:numCache><c:pt idx="0"><c:v>{value}</c:v></c:pt></c:numCache></c:numRef></c:{name}>"#
            )
        };
        let bubbles = format!(
            r#"<c:chartSpace xmlns:c="c"><c:chart><c:plotArea><c:bubbleChart><c:ser>{}{}{}</c:ser></c:bubbleChart></c:plotArea></c:chart></c:chartSpace>"#,
            numbers("xVal", "3"),
            numbers("yVal", "40"),
            numbers("bubbleSize", "9")
        );
        let (bubble, series) = kind(&bubbles);
        assert_eq!(bubble, ChartKind::Bubble);
        assert_eq!(
            (&series.xs[..], &series.values[..], &series.sizes[..]),
            (&[Some(3.0)][..], &[Some(40.0)][..], &[Some(9.0)][..])
        );
    }
}
