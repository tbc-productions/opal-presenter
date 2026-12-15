//! The connected screens as cards in their arrangement, for Settings ›
//! Screens and the Screens step of first-time setup: each card's place and
//! size, its number, name and size in pixels, and its role (audience, stage
//! or nothing), set with `output.set_screen_role`.

use opal_api::{OutputId, OutputList, ScreenRole, SetScreenRole};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{Operator, strings};
use crate::{ScreenCard, ScreensModel};

impl Operator {
    /// Shows the screens as they are now. The chosen card stays chosen
    /// while its screen is connected.
    pub(super) fn show_screens(&self, outputs: &OutputList) {
        let text = &self.text;
        let model = self.window.global::<ScreensModel<'_>>();
        let chosen_before = self
            .view
            .borrow()
            .screen_cards
            .get(usize::try_from(model.get_selected()).unwrap_or(0))
            .copied();
        // An output on the main window's screen opens in a window there
        // rather than covering it, so that screen is marked.
        let here = crate::wgpu_bridge::current_screen(self.window.window());
        let (cards, order, aspect) = cards(outputs, |monitor| {
            let name = monitor.name.clone().unwrap_or_else(|| {
                text.text_with(
                    "setup-screen-number",
                    &[("number", &(monitor.index + 1).to_string())],
                )
            });
            (
                if here.as_ref().is_some_and(|here| is_screen(monitor, here)) {
                    text.text_with("screen-this-window", &[("name", &name)])
                } else {
                    name
                },
                text.text_with(
                    "settings-screen-size",
                    &[
                        ("width", &monitor.width.to_string()),
                        ("height", &monitor.height.to_string()),
                    ],
                ),
            )
        });
        // Start on the audience's screen, else the first.
        let selected = chosen_before
            .and_then(|index| order.iter().position(|i| *i == index))
            .or_else(|| cards.iter().position(|card| card.role == 1))
            .unwrap_or(0);
        model.set_cards(ModelRc::new(VecModel::from(cards)));
        model.set_aspect(aspect);
        model.set_selected(i32::try_from(selected).unwrap_or(0));
        self.view.borrow_mut().screen_cards = order;
    }

    pub(super) fn connect_screens(&self) {
        let text = &self.text;
        let model = self.window.global::<ScreensModel<'_>>();
        model.set_label(SharedString::from(text.text("settings-screens-label")));
        model.set_role_label(SharedString::from(text.text("settings-screen-role")));
        model.set_none_text(SharedString::from(text.text("settings-screens-none")));
        model.set_mirrored_text(SharedString::from(text.text("settings-screen-mirrored")));
        model.set_roles(strings(vec![
            text.text("settings-screen-role-none"),
            text.text("settings-screen-role-audience"),
            text.text("settings-screen-role-stage"),
        ]));
        let weak = self.this.clone();
        model.on_select(move |position| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    let model = operator.window.global::<ScreensModel<'_>>();
                    let count =
                        i32::try_from(slint::Model::row_count(&model.get_cards())).unwrap_or(0);
                    model.set_selected(position.clamp(0, (count - 1).max(0)));
                }
            });
        });
        let weak = self.this.clone();
        model.on_set_role(move |position, role| {
            opal_crash::guard(|| {
                let Some(operator) = weak.upgrade() else {
                    return;
                };
                let monitor = usize::try_from(position)
                    .ok()
                    .and_then(|p| operator.view.borrow().screen_cards.get(p).copied());
                let role = match role {
                    1 => ScreenRole::Audience,
                    2 => ScreenRole::Stage,
                    _ => ScreenRole::None,
                };
                if let Some(monitor) = monitor {
                    operator.dispatch(SetScreenRole { monitor, role }.into());
                }
            });
        });
    }
}

/// Whether `monitor` is the screen `screen` the system reported: the same
/// place and size on the desktop.
fn is_screen(monitor: &opal_api::Monitor, screen: &crate::wgpu_bridge::MonitorInfo) -> bool {
    (monitor.x, monitor.y, monitor.width, monitor.height)
        == (screen.x, screen.y, screen.width, screen.height)
}

/// The cards for `outputs`' monitors, left to right (then top to bottom),
/// with each card's monitor number, and the width over the height of the
/// box around them all. `describe` gives a monitor's name and size.
fn cards(
    outputs: &OutputList,
    describe: impl Fn(&opal_api::Monitor) -> (String, String),
) -> (Vec<ScreenCard>, Vec<usize>, f32) {
    let mut monitors: Vec<&opal_api::Monitor> = outputs.monitors.iter().collect();
    // As the system arranges them (points on macOS), so a Retina screen's
    // pixels don't reach into its neighbour.
    let area = |m: &opal_api::Monitor| m.area();
    monitors.sort_by(|a, b| {
        let (a_area, b_area) = (area(a), area(b));
        a_area
            .x
            .total_cmp(&b_area.x)
            .then(a_area.y.total_cmp(&b_area.y))
            .then(a.index.cmp(&b.index))
    });
    let left = monitors
        .iter()
        .map(|m| area(m).x)
        .fold(f64::INFINITY, f64::min);
    let top = monitors
        .iter()
        .map(|m| area(m).y)
        .fold(f64::INFINITY, f64::min);
    let right = monitors
        .iter()
        .map(|m| area(m).x + area(m).width)
        .fold(f64::NEG_INFINITY, f64::max);
    let bottom = monitors
        .iter()
        .map(|m| area(m).y + area(m).height)
        .fold(f64::NEG_INFINITY, f64::max);
    let (left, top) = if monitors.is_empty() {
        (0.0, 0.0)
    } else {
        (left, top)
    };
    let width = if monitors.is_empty() {
        1.0
    } else {
        (right - left).max(1.0)
    };
    let height = if monitors.is_empty() {
        1.0
    } else {
        (bottom - top).max(1.0)
    };
    let role_of = |index: usize| {
        let on = |id: &str| {
            outputs
                .outputs
                .iter()
                .any(|output| output.id == OutputId::new(id) && output.monitor == Some(index))
        };
        if on(OutputId::MAIN) {
            1
        } else if on(OutputId::STAGE) {
            2
        } else {
            0
        }
    };
    #[allow(
        clippy::cast_possible_truncation,
        reason = "fractions of the desktop for drawing"
    )]
    let cards = monitors
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let (name, resolution) = describe(m);
            let place = area(m);
            // A screen showing what an earlier one does sits on it.
            let mirrored = monitors[..i].iter().any(|other| area(other) == place);
            ScreenCard {
                x: ((place.x - left) / width) as f32,
                y: ((place.y - top) / height) as f32,
                width: (place.width / width) as f32,
                height: (place.height / height) as f32,
                number: (m.index + 1).to_string().into(),
                name: name.into(),
                resolution: resolution.into(),
                role: role_of(m.index),
                mirrored,
            }
        })
        .collect();
    let order = monitors.iter().map(|m| m.index).collect();
    #[allow(clippy::cast_possible_truncation, reason = "a shape to draw")]
    (cards, order, (width / height) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use opal_api::{Monitor, OutputInfo, OutputState};

    fn monitor(index: usize, x: i32, y: i32, width: u32, height: u32) -> Monitor {
        Monitor {
            index,
            name: None,
            width,
            height,
            x,
            y,
            refresh_hz: None,
            primary: index == 0,
            arranged: None,
        }
    }

    #[test]
    fn screens_left_of_and_above_the_main_one_fit_the_box() {
        let outputs = OutputList {
            outputs: vec![
                OutputInfo {
                    id: OutputId::main(),
                    monitor: Some(1),
                    state: OutputState::Closed,
                },
                OutputInfo {
                    id: OutputId::stage(),
                    monitor: Some(0),
                    state: OutputState::Closed,
                },
            ],
            monitors: vec![
                monitor(0, 0, 0, 1920, 1080),
                monitor(1, -1080, -840, 1080, 1920),
            ],
            sound_outputs: Vec::new(),
            cameras: Vec::new(),
            ndi_sources: Vec::new(),
        };
        let (cards, order, aspect) = cards(&outputs, |_| (String::new(), String::new()));
        // Left to right: the portrait screen first.
        assert_eq!(order, [1, 0]);
        assert_eq!((cards[0].x, cards[0].y), (0.0, 0.0));
        assert!((cards[1].x - 1080.0 / 3000.0).abs() < 1e-6);
        assert!((cards[1].y - 840.0 / 1920.0).abs() < 1e-6);
        assert!((aspect - 3000.0 / 1920.0).abs() < 1e-6);
        assert_eq!((cards[0].role, cards[1].role), (1, 2));
        assert!(cards.iter().all(|c| c.x + c.width <= 1.0 + 1e-6));
    }

    /// A screen whose pixels are `scale` times its points, at a place
    /// in points, as macOS reports it.
    fn retina(index: usize, x: f64, y: f64, width: u32, height: u32, scale: f64) -> Monitor {
        #[allow(clippy::cast_possible_truncation, reason = "test places")]
        let place = ((x * scale) as i32, (y * scale) as i32);
        Monitor {
            arranged: Some(opal_api::ScreenArea {
                x,
                y,
                width: f64::from(width) / scale,
                height: f64::from(height) / scale,
            }),
            ..monitor(index, place.0, place.1, width, height)
        }
    }

    #[test]
    fn screens_are_drawn_as_arranged_and_mirrors_stack() {
        // The built-in Retina screen (3024 × 1964 pixels, 1512 × 982
        // points), an HD screen to its right, and a projector mirroring
        // the HD screen.
        let outputs = OutputList {
            outputs: Vec::new(),
            monitors: vec![
                retina(0, 0.0, 0.0, 3024, 1964, 2.0),
                retina(1, 1512.0, 0.0, 1920, 1080, 1.0),
                retina(2, 1512.0, 0.0, 1920, 1080, 1.0),
            ],
            sound_outputs: Vec::new(),
            cameras: Vec::new(),
            ndi_sources: Vec::new(),
        };
        let (cards, order, aspect) = cards(&outputs, |m| {
            (String::new(), format!("{} × {}", m.width, m.height))
        });
        assert_eq!(order, [0, 1, 2]);
        // Side by side, not on top of each other.
        assert!((cards[0].width - 1512.0 / 3432.0).abs() < 1e-6);
        assert!(cards[0].x + cards[0].width <= cards[1].x + 1e-6);
        assert!((aspect - 3432.0 / 1080.0).abs() < 1e-3);
        // Labelled in pixels.
        assert_eq!(cards[0].resolution, "3024 × 1964");
        // The mirror stacks on the screen it mirrors.
        assert!(!cards[0].mirrored && !cards[1].mirrored && cards[2].mirrored);
        assert_eq!((cards[1].x, cards[1].y), (cards[2].x, cards[2].y));
    }

    #[test]
    fn the_main_windows_screen_is_found_by_place_and_size() {
        let here = crate::wgpu_bridge::MonitorInfo {
            name: Some("Built-in".into()),
            x: -1080,
            y: -840,
            width: 1080,
            height: 1920,
            scale: 2.0,
        };
        assert!(is_screen(&monitor(1, -1080, -840, 1080, 1920), &here));
        assert!(!is_screen(&monitor(0, 0, 0, 1920, 1080), &here));
    }
}
