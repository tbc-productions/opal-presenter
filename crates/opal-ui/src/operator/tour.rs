//! Tours: the window dimmed but for one part of it at a time, with a card
//! saying what that part is (`ui/tour.slint`). `app.start_tour` asks for
//! one (from Help › Tours, the setup's last step or the palette), and
//! `app.end_tour` closes it, recording it once it is taken to the end.
//! Stops for panels that are closed are left out, and a stop in a panel
//! brings that panel's tab forward first; the tabs that were showing come
//! back when the tour ends. The main window's tour shows a sample service,
//! with its first song in Preview, until it ends.

use opal_api::{EndTour, GetServiceState, PreviewEntry, ShowPanel, Tour};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{Operator, spawn};

thread_local! {
    /// The stop a screenshot asked for, taken when the tour starts.
    static DEV_STOP: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}
use crate::{MainMenu, TourEntry, TourModel};

/// One stop: the anchor it points at (`TourAnchor` names in the `.slint`
/// files), the panels it needs (the first open one is used, when the
/// anchor is a panel), and its Fluent messages.
struct Stop {
    anchor: &'static [&'static str],
    /// Whether the anchor is in one of the panels named; empty when it is
    /// always there (the rail).
    within: &'static [&'static str],
    title: &'static str,
    body: &'static str,
}

const LIBRARY: &[&str] = &["songs", "presentations", "loops", "media", "themes"];

const MAIN_WINDOW: &[Stop] = &[
    Stop {
        anchor: &["search"],
        within: &[],
        title: "tour-search",
        body: "tour-search-body",
    },
    Stop {
        anchor: &["presets"],
        within: &[],
        title: "tour-presets",
        body: "tour-presets-body",
    },
    Stop {
        anchor: LIBRARY,
        within: LIBRARY,
        title: "tour-library",
        body: "tour-library-body",
    },
    Stop {
        anchor: &["service"],
        within: &["service"],
        title: "tour-service",
        body: "tour-service-body",
    },
    Stop {
        anchor: &["preview"],
        within: &["preview"],
        title: "tour-preview",
        body: "tour-preview-body",
    },
    Stop {
        anchor: &["go-live"],
        within: &["preview"],
        title: "tour-go-live",
        body: "tour-go-live-body",
    },
    Stop {
        anchor: &["live"],
        within: &["live"],
        title: "tour-live",
        body: "tour-live-body",
    },
    Stop {
        anchor: &["blank"],
        within: &["live"],
        title: "tour-blank",
        body: "tour-blank-body",
    },
    Stop {
        anchor: &["settings"],
        within: &[],
        title: "tour-settings",
        body: "tour-settings-body",
    },
    Stop {
        anchor: &["help"],
        within: &[],
        title: "tour-help",
        body: "tour-help-body",
    },
];

const BIBLES: &[Stop] = &[
    Stop {
        anchor: &["bible"],
        within: &["bible"],
        title: "tour-bible",
        body: "tour-bible-body",
    },
    Stop {
        anchor: &["bible-reference"],
        within: &["bible"],
        title: "tour-bible-reference",
        body: "tour-bible-reference-body",
    },
    Stop {
        anchor: &["service"],
        within: &["service"],
        title: "tour-bible-service",
        body: "tour-bible-service-body",
    },
];

fn stops(tour: Tour) -> &'static [Stop] {
    match tour {
        Tour::MainWindow => MAIN_WINDOW,
        Tour::Bibles => BIBLES,
    }
}

/// The Fluent message naming a tour in Help › Tours.
fn title_id(tour: Tour) -> &'static str {
    match tour {
        Tour::MainWindow => "tour-title-main-window",
        Tour::Bibles => "tour-title-bibles",
    }
}

/// One stop that can be shown: the anchor it points at, and the panel
/// whose tab it brings forward (none for the rail).
struct Shown {
    stop: &'static Stop,
    anchor: &'static str,
    panel: Option<&'static str>,
}

/// The tour being shown: its stops that can be shown, the one shown now,
/// and the tab each group was showing when it began.
pub(super) struct TourRun {
    tour: Tour,
    stops: Vec<Shown>,
    index: usize,
    showing: Vec<String>,
}

impl Operator {
    /// Fills Help › Tours and the tour card's words, and connects them.
    pub(super) fn connect_tours(&self) {
        let t = |id: &str| SharedString::from(self.text.text(id));
        let menu = self.window.global::<MainMenu<'_>>();
        menu.set_tours(t("menu-tours"));
        menu.set_settings_button(t("rail-settings"));
        menu.set_help_button(t("rail-help"));
        let model = self.window.global::<TourModel<'_>>();
        model.set_label(t("tour-label"));
        model.set_back_text(t("tour-back"));
        model.set_next_text(t("tour-next"));
        model.set_done_text(t("tour-done"));
        model.set_end_text(t("tour-end"));
        let weak = self.this.clone();
        menu.on_tour_chosen(move |index| {
            opal_crash::guard(|| {
                let Some(operator) = weak.upgrade() else {
                    return;
                };
                if let Some(tour) = usize::try_from(index)
                    .ok()
                    .and_then(|i| Tour::ALL.get(i).copied())
                {
                    operator.dispatch(opal_api::StartTour { tour }.into());
                }
            });
        });
        let weak = self.this.clone();
        model.on_next(move || {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.tour_step(true);
                }
            });
        });
        let weak = self.this.clone();
        model.on_back(move || {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.tour_step(false);
                }
            });
        });
        let weak = self.this.clone();
        model.on_end(move || {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.close_tour(false);
                }
            });
        });
        self.refresh_tours();
    }

    /// Lists the tours in Help › Tours.
    fn refresh_tours(&self) {
        let entries: Vec<TourEntry> = Tour::ALL
            .iter()
            .map(|tour| TourEntry {
                title: self.text.text(title_id(*tour)).into(),
            })
            .collect();
        self.window
            .global::<MainMenu<'_>>()
            .set_tour_list(ModelRc::new(VecModel::from(entries)));
    }

    /// A tour ended.
    pub(super) fn tour_ended(&self) {
        self.end_tour();
    }

    /// Closes the tour that is showing and puts back the operator's own
    /// service.
    pub(super) fn close_tour(&self, finished: bool) {
        self.close_tour_then(finished, |_| {});
    }

    /// As [`Operator::close_tour`], then runs `then` once the service is
    /// back.
    pub(super) fn close_tour_then(&self, finished: bool, then: impl FnOnce(&Self) + 'static) {
        let tour = self.tour.borrow().as_ref().map(|run| run.tour);
        self.end_tour();
        let Some(tour) = tour else {
            then(self);
            return;
        };
        let operator = self.rc();
        spawn(async move {
            if let Err(error) = operator.core.dispatch(EndTour { tour, finished }).await {
                eprintln!("[opal-ui] the tour didn't end: {error}");
            }
            then(&operator);
        });
    }

    /// Whether a tour is showing.
    pub(super) fn touring(&self) -> bool {
        self.tour.borrow().is_some()
    }

    /// Shows `tour` from its first stop, leaving out the stops whose panels
    /// are closed.
    pub(super) fn start_tour(&self, tour: Tour) {
        let solved = self.dock.solved();
        let open: Vec<String> = solved
            .groups
            .iter()
            .flat_map(|group| group.tabs.iter().map(|tab| tab.panel.as_str().to_owned()))
            .collect();
        let is_open = |panel: &str| open.iter().any(|name| name == panel);
        let shown: Vec<Shown> = stops(tour)
            .iter()
            .filter_map(|stop| {
                if stop.within.is_empty() {
                    return Some(Shown {
                        stop,
                        anchor: stop.anchor[0],
                        panel: None,
                    });
                }
                // An anchor that is a panel is that panel; any other is in
                // the first of the stop's panels that is open.
                let panel = stop.within.iter().copied().find(|panel| is_open(panel))?;
                let anchor = if stop.anchor.contains(&panel) {
                    panel
                } else {
                    stop.anchor[0]
                };
                Some(Shown {
                    stop,
                    anchor,
                    panel: Some(panel),
                })
            })
            .collect();
        let showing = solved
            .groups
            .iter()
            .filter_map(|group| group.tabs.get(group.active))
            .map(|tab| tab.panel.as_str().to_owned())
            .collect();
        if shown.is_empty() {
            return;
        }
        let index = DEV_STOP.take().map_or(0, |stop| stop.min(shown.len() - 1));
        *self.tour.borrow_mut() = Some(TourRun {
            tour,
            stops: shown,
            index,
            showing,
        });
        self.show_tour_stop();
        self.window.global::<TourModel<'_>>().set_open(true);
        // The sample service's first song waits in Preview.
        if tour == Tour::MainWindow {
            let operator = self.rc();
            spawn(async move {
                let first = operator
                    .core
                    .ask(GetServiceState {})
                    .await
                    .ok()
                    .and_then(|state| state.service)
                    .and_then(|service| service.entries.first().map(|entry| entry.id.clone()));
                if let Some(entry) = first {
                    operator.dispatch(PreviewEntry { entry }.into());
                }
            });
        }
    }

    /// Shows the stop the tour is at.
    fn show_tour_stop(&self) {
        let run = self.tour.borrow();
        let Some(run) = run.as_ref() else {
            return;
        };
        let Some(Shown {
            stop,
            anchor,
            panel,
        }) = run.stops.get(run.index)
        else {
            return;
        };
        let model = self.window.global::<TourModel<'_>>();
        let count = run.stops.len();
        model.set_stop(i32::try_from(run.index).unwrap_or(0));
        model.set_stops(i32::try_from(count).unwrap_or(0));
        model.set_count(
            self.text
                .text_with(
                    "tour-count",
                    &[
                        ("stop", &(run.index + 1).to_string()),
                        ("stops", &count.to_string()),
                    ],
                )
                .into(),
        );
        model.set_title(self.text.text(stop.title).into());
        model.set_body(self.text.text(stop.body).into());
        // The anchor reports where it is once the target changes; until
        // then the card waits in the middle.
        model.set_found(false);
        model.set_target((*anchor).into());
        model.set_measure(model.get_measure() + 1);
        if let Some(panel) = *panel {
            self.show_tour_panel(panel);
        }
    }

    /// Brings `panel`'s tab forward, then has the stop's anchor, which may
    /// only now be drawn, say where it is.
    fn show_tour_panel(&self, panel: &str) {
        let showing = self.dock.solved().groups.iter().any(|group| {
            group
                .tabs
                .get(group.active)
                .is_some_and(|tab| tab.panel.as_str() == panel)
        });
        if showing {
            return;
        }
        let operator = self.rc();
        let panel = opal_api::PanelId::new(panel);
        spawn(async move {
            if operator.core.dispatch(ShowPanel { panel }).await.is_err() {
                return;
            }
            // The panel is drawn on the next frame or so.
            let weak = operator.this.clone();
            slint::Timer::single_shot(std::time::Duration::from_millis(60), move || {
                if let Some(operator) = weak.upgrade() {
                    let model = operator.window.global::<TourModel<'_>>();
                    model.set_measure(model.get_measure() + 1);
                }
            });
        });
    }

    /// Moves to the next stop (or, past the last, finishes the tour), or
    /// back to the one before.
    fn tour_step(&self, forward: bool) {
        let finished = {
            let mut run = self.tour.borrow_mut();
            let Some(run) = run.as_mut() else {
                return;
            };
            if forward {
                if run.index + 1 >= run.stops.len() {
                    Some(run.tour)
                } else {
                    run.index += 1;
                    None
                }
            } else {
                run.index = run.index.saturating_sub(1);
                None
            }
        };
        match finished {
            Some(_) => self.close_tour(true),
            None => self.show_tour_stop(),
        }
    }

    /// Shows stop `stop` of `tour` at once, for screenshots.
    pub(super) fn dev_tour(&self, tour: Tour, stop: usize) {
        DEV_STOP.set(Some(stop));
        self.dispatch(opal_api::StartTour { tour }.into());
    }

    /// Closes the tour, and brings back the tabs that were showing when it
    /// began.
    fn end_tour(&self) {
        if let Some(run) = self.tour.borrow_mut().take() {
            let now = self.dock.solved();
            for panel in run.showing {
                let showing = now.groups.iter().any(|group| {
                    group
                        .tabs
                        .get(group.active)
                        .is_some_and(|tab| tab.panel.as_str() == panel)
                });
                if !showing {
                    self.dispatch(
                        ShowPanel {
                            panel: opal_api::PanelId::new(&panel),
                        }
                        .into(),
                    );
                }
            }
        }
        let model = self.window.global::<TourModel<'_>>();
        model.set_open(false);
        model.set_target(SharedString::new());
        model.set_found(false);
    }
}
