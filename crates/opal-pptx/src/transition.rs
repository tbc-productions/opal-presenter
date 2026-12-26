//! How a slide comes in during a show, and when it moves on by itself:
//! its `transition` element.

/// The way a slide comes in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TransitionKind {
    /// At once.
    Cut,
    /// It fades in over the slide before.
    #[default]
    Fade,
    /// The slide before fades to black first.
    ThroughBlack,
    /// It pushes the slide before out.
    Push,
    /// It moves in over the slide before.
    Cover,
    /// The slide before moves away from over it.
    Uncover,
    /// An edge sweeps across, uncovering it.
    Wipe,
    /// Two edges sweep from or to the middle.
    Split,
    /// It grows or shrinks into place.
    Zoom,
    /// Any other: named in the file by this element.
    Other,
}

/// Which way a transition moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Towards {
    /// Towards the left.
    Left,
    /// Towards the right.
    Right,
    /// Upwards.
    Up,
    /// Downwards.
    Down,
    /// Inwards.
    In,
    /// Outwards.
    Out,
}

/// A slide's transition: how it comes in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlideTransition {
    /// Which transition.
    pub kind: TransitionKind,
    /// Which way it moves, for those that move.
    pub towards: Option<Towards>,
    /// How long it takes, in seconds.
    pub seconds: f64,
}

/// What a slide's `transition` element says.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Timing {
    /// How the slide comes in; `None` when it has no transition.
    pub transition: Option<SlideTransition>,
    /// The seconds after which the show moves on from it by itself;
    /// `None` when it waits for a click.
    pub advance_after: Option<f64>,
}

/// The timing of the slide whose XML is `slide`.
pub(crate) fn read(slide: &roxmltree::Document<'_>) -> Timing {
    // A newer transition comes as a choice with an older one to fall back
    // on: the first is the one meant.
    let Some(element) = slide
        .descendants()
        .find(|node| node.has_tag_name("transition"))
    else {
        return Timing::default();
    };
    let advance_after = element
        .attribute("advTm")
        .and_then(|ms| ms.parse::<f64>().ok())
        .filter(|ms| ms.is_finite() && *ms >= 0.0)
        .map(|ms| ms / 1000.0);
    // Its length in milliseconds where the file gives one, else by its
    // named speed.
    let seconds = element
        .attributes()
        .find(|attribute| attribute.name() == "dur")
        .and_then(|dur| dur.value().parse::<f64>().ok())
        .filter(|ms| ms.is_finite() && *ms >= 0.0)
        .map_or_else(
            || match element.attribute("spd") {
                Some("slow") => 1.0,
                Some("med") => 0.75,
                _ => 0.5,
            },
            |ms| ms / 1000.0,
        );
    let transition = element
        .children()
        .find(roxmltree::Node::is_element)
        .map(|effect| {
            let towards = effect.attribute("dir").and_then(|dir| match dir {
                "l" => Some(Towards::Left),
                "r" => Some(Towards::Right),
                "u" => Some(Towards::Up),
                "d" => Some(Towards::Down),
                "in" => Some(Towards::In),
                "out" => Some(Towards::Out),
                _ => None,
            });
            let kind = match effect.tag_name().name() {
                "cut" => TransitionKind::Cut,
                // Reveal fades the slide before away as it drifts off.
                "fade" | "reveal" if matches!(effect.attribute("thruBlk"), Some("1" | "true")) => {
                    TransitionKind::ThroughBlack
                }
                "fade" | "dissolve" | "reveal" => TransitionKind::Fade,
                "push" | "pan" => TransitionKind::Push,
                "cover" => TransitionKind::Cover,
                "pull" => TransitionKind::Uncover,
                "wipe" => TransitionKind::Wipe,
                "split" => TransitionKind::Split,
                "zoom" | "warp" => TransitionKind::Zoom,
                _ => TransitionKind::Other,
            };
            SlideTransition {
                kind,
                towards,
                seconds: if kind == TransitionKind::Cut {
                    0.0
                } else {
                    seconds
                },
            }
        });
    Timing {
        transition,
        advance_after,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NS: &str = r#"xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006""#;

    fn timing(inner: &str) -> Timing {
        let xml = format!("<p:sld {NS}><p:cSld/>{inner}</p:sld>");
        read(&roxmltree::Document::parse(&xml).unwrap())
    }

    #[test]
    fn a_slide_without_a_transition_cuts_and_waits() {
        assert_eq!(timing(""), Timing::default());
    }

    #[test]
    fn reads_the_kind_the_way_and_the_length() {
        let push = timing(r#"<p:transition spd="slow"><p:push dir="u"/></p:transition>"#);
        assert_eq!(
            push.transition,
            Some(SlideTransition {
                kind: TransitionKind::Push,
                towards: Some(Towards::Up),
                seconds: 1.0,
            })
        );
        assert_eq!(push.advance_after, None);
        let black = timing(
            r#"<p:transition p14:dur="700" advTm="4500"><p:fade thruBlk="1"/></p:transition>"#,
        );
        assert_eq!(
            black.transition,
            Some(SlideTransition {
                kind: TransitionKind::ThroughBlack,
                towards: None,
                seconds: 0.7,
            })
        );
        assert_eq!(black.advance_after, Some(4.5));
        let cut = timing(r#"<p:transition spd="slow"><p:cut/></p:transition>"#);
        assert_eq!(cut.transition.unwrap().seconds, 0.0);
    }

    #[test]
    fn a_newer_transition_is_read_before_its_fallback() {
        let both = timing(
            r#"<mc:AlternateContent><mc:Choice Requires="p14"><p:transition spd="slow" p14:dur="2000"><p14:prism/></p:transition></mc:Choice><mc:Fallback><p:transition spd="slow"><p:fade/></p:transition></mc:Fallback></mc:AlternateContent>"#,
        );
        assert_eq!(
            both.transition,
            Some(SlideTransition {
                kind: TransitionKind::Other,
                towards: None,
                seconds: 2.0,
            })
        );
    }

    #[test]
    fn a_time_alone_moves_on_with_no_transition() {
        let timed = timing(r#"<p:transition advTm="0"/>"#);
        assert_eq!(timed.transition, None);
        assert_eq!(timed.advance_after, Some(0.0));
    }
}
