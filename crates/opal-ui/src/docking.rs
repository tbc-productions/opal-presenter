//! Draws an [`opal_docking`] layout with Slint and turns input into layout
//! operations.
//!
//! The pieces, and where the command bus will slot in:
//!
//! - [`DockView`] is the view. It shows whatever [`Layout`] it is given
//!   ([`DockView::show_layout`]), solves it for the window size, and keeps the
//!   Slint models in step. Input never changes the layout directly: every
//!   change is sent out as a [`LayoutOp`] through [`DockView::on_layout_op`].
//!   While a splitter is being dragged it shows the result locally and sends
//!   one operation when the mouse button is let go, so a drag is a single undo
//!   step.
//! - `opal-core` owns the layout. The operator window turns each operation
//!   into a `layout.*` command, and shows the layout the core announces in
//!   `layout_changed` events. [`crate::layouts::SavedLayouts`] saves it per
//!   screen arrangement.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use opal_docking::store::{Screen, ScreenArrangement};
use opal_docking::{
    DropHit, DropTarget, Edge, Layout, LayoutOp, Metrics, PanelId, Point, Size, SolvedLayout,
    SolvedSplitter, hit_test, solve, solve_with_tabs,
};
use opal_i18n::Localiser;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::wgpu_bridge;
use crate::{DockDrag, DockGroup, DockHidden, DockModel, DockPanelItem, DockSplitter, DockTab};

/// The docking text in Australian English.
pub const FLUENT_EN_AU: &str = include_str!("../../../i18n/en-AU/docking.ftl");

/// A panel's title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanelText {
    /// Shown on the tab.
    pub title: String,
}

/// All the text the docked panels show, looked up once.
#[derive(Debug)]
pub struct DockTexts {
    localiser: Rc<Localiser>,
    panels: HashMap<PanelId, PanelText>,
}

impl DockTexts {
    /// Looks up text for `panels` from `localiser`. Panel `x` uses the
    /// the message `docking-panel-x`.
    #[must_use]
    pub fn new(localiser: Rc<Localiser>, panels: &[PanelId]) -> Self {
        let panels = panels
            .iter()
            .map(|panel| {
                let text = PanelText {
                    title: localiser.text(&format!("docking-panel-{panel}")),
                };
                (panel.clone(), text)
            })
            .collect();
        Self { localiser, panels }
    }

    /// Changes a panel's title, for example to try very long titles.
    pub fn set_title(&mut self, panel: &PanelId, title: String) {
        if let Some(text) = self.panels.get_mut(panel) {
            text.title = title;
        }
    }

    /// The localiser the text came from.
    #[must_use]
    pub fn localiser(&self) -> &Localiser {
        &self.localiser
    }

    /// A panel's title, for example in the palette's list of panels.
    #[must_use]
    pub fn title(&self, panel: &PanelId) -> String {
        self.panel(panel).title
    }

    fn panel(&self, panel: &PanelId) -> PanelText {
        self.panels
            .get(panel)
            .cloned()
            .unwrap_or_else(|| PanelText {
                title: panel.to_string(),
            })
    }

    fn close_label(&self, panel: &PanelId) -> String {
        self.localiser.text_with(
            "docking-close-panel",
            &[("panel", &self.panel(panel).title)],
        )
    }
}

type Sink = Rc<dyn Fn(LayoutOp)>;
type WithModel = Rc<dyn Fn(&dyn Fn(&DockModel<'_>))>;

struct TabDrag {
    panel: PanelId,
    title: String,
    pointer: Point,
    hit: Option<DropHit>,
}

struct SplitterDrag {
    splitter: SolvedSplitter,
    origin: Layout,
    start: f32,
    position: Option<f32>,
}

struct ViewState {
    layout: Layout,
    metrics: Metrics,
    viewport: Size,
    solved: SolvedLayout,
    texts: DockTexts,
    menu_order: Vec<PanelId>,
    tab_drag: Option<TabDrag>,
    splitter_drag: Option<SplitterDrag>,
    groups: Rc<VecModel<DockGroup>>,
    tab_models: Vec<Rc<VecModel<DockTab>>>,
    splitters: Rc<VecModel<DockSplitter>>,
    panel_items: Rc<VecModel<DockPanelItem>>,
}

/// Shows a dock layout in a Slint component that contains a `DockArea`.
#[derive(Clone)]
pub struct DockView {
    state: Rc<RefCell<ViewState>>,
    sink: Rc<RefCell<Option<Sink>>>,
    with_model: WithModel,
}

impl DockView {
    /// Connects to the `DockModel` global of `component`. `menu_order` is the
    /// panels listed in the Panels menu.
    pub fn new<C>(component: &C, texts: DockTexts, menu_order: Vec<PanelId>) -> Self
    where
        C: ComponentHandle + 'static,
        for<'a> DockModel<'a>: slint::Global<'a, C>,
    {
        let weak = component.as_weak();
        let with_model: WithModel = Rc::new(move |f: &dyn Fn(&DockModel<'_>)| {
            if let Some(component) = weak.upgrade() {
                f(&component.global::<DockModel<'_>>());
            }
        });

        let metrics = Metrics::default();
        let state = ViewState {
            layout: Layout::default(),
            metrics,
            viewport: Size::default(),
            solved: solve(&Layout::default(), Size::default(), &metrics),
            texts,
            menu_order,
            tab_drag: None,
            splitter_drag: None,
            groups: Rc::new(VecModel::default()),
            tab_models: Vec::new(),
            splitters: Rc::new(VecModel::default()),
            panel_items: Rc::new(VecModel::default()),
        };

        let view = Self {
            state: Rc::new(RefCell::new(state)),
            sink: Rc::new(RefCell::new(None)),
            with_model,
        };
        view.connect(&component.global::<DockModel<'_>>());
        view
    }

    /// Sets where layout operations go. Until this is called they are
    /// dropped.
    pub fn on_layout_op(&self, sink: impl Fn(LayoutOp) + 'static) {
        *self.sink.borrow_mut() = Some(Rc::new(sink));
    }

    /// Shows `layout`. Call this whenever the layout changes, including in
    /// answer to an operation this view sent.
    pub fn show_layout(&self, layout: Layout) {
        let mut state = self.state.borrow_mut();
        state.layout = layout;
        // A layout that changed underneath a splitter drag ends it.
        state.splitter_drag = None;
        state.refresh();
        self.push_scalars(&state);
    }

    /// The layout being shown, including a splitter drag in progress.
    #[must_use]
    pub fn layout(&self) -> Layout {
        self.state.borrow().layout.clone()
    }

    /// The layout as last solved, in the dock area's coordinates.
    #[must_use]
    pub fn solved(&self) -> SolvedLayout {
        self.state.borrow().solved.clone()
    }

    /// Shows `status` in the toolbar (empty to clear it).
    pub fn set_status(&self, status: &str) {
        let status = SharedString::from(status);
        (self.with_model)(&|model| model.set_status(status.clone()));
    }

    fn emit(&self, op: Option<LayoutOp>) {
        let Some(op) = op else { return };
        let sink = self.sink.borrow().clone();
        if let Some(sink) = sink {
            sink(op);
        }
    }

    fn push_scalars(&self, state: &ViewState) {
        let drag = state.drag_data();
        let size = state.solved.size;
        (self.with_model)(&|model| {
            model.set_layout_width(size.width);
            model.set_layout_height(size.height);
            model.set_drag(drag.clone());
        });
    }

    /// Runs `f` on the state, pushes the result to Slint, then sends any
    /// operation `f` returned. The state is not borrowed while the operation
    /// is handled, so the handler may call [`Self::show_layout`].
    fn handle(&self, f: impl FnOnce(&mut ViewState) -> Option<LayoutOp>) {
        let op = {
            let mut state = self.state.borrow_mut();
            let op = f(&mut state);
            self.push_scalars(&state);
            op
        };
        self.emit(op);
    }

    #[allow(clippy::too_many_lines)]
    fn connect(&self, model: &DockModel<'_>) {
        {
            let state = self.state.borrow();
            model.set_groups(ModelRc::from(state.groups.clone()));
            model.set_splitters(ModelRc::from(state.splitters.clone()));
            model.set_panels(ModelRc::from(state.panel_items.clone()));
            let text = state.texts.localiser();
            model.set_panels_text(text.text("docking-panels-menu").into());
            model.set_reset_text(text.text("docking-reset-layout").into());
            model.set_close_text(text.text("docking-close").into());
            model.set_dock_to_text(text.text("docking-dock-to").into());
            model.set_dock_left_text(text.text("docking-dock-left").into());
            model.set_dock_right_text(text.text("docking-dock-right").into());
            model.set_dock_top_text(text.text("docking-dock-top").into());
            model.set_dock_bottom_text(text.text("docking-dock-bottom").into());
            model.set_empty_text(text.text("docking-all-closed").into());
            model.set_more_tabs_text(text.text("docking-more-tabs").into());
        }

        let view = self.clone();
        model.on_viewport_changed(move |width, height| {
            opal_crash::guard(|| {
                view.handle(|state| {
                    let viewport = Size::new(width, height);
                    if viewport != state.viewport {
                        state.viewport = viewport;
                        state.refresh();
                    }
                    None
                });
            });
        });

        let view = self.clone();
        model.on_tab_pressed(move |group, tab| {
            opal_crash::guard(|| {
                view.handle(|state| {
                    let panel = state.tab_panel(group, tab)?;
                    let showing = state.group_panel(group);
                    (showing.as_ref() != Some(&panel)).then_some(LayoutOp::ActivatePanel { panel })
                });
            });
        });

        let view = self.clone();
        model.on_tab_close(move |group| {
            opal_crash::guard(|| {
                view.handle(|state| {
                    let panel = state.group_panel(group)?;
                    Some(LayoutOp::ClosePanel { panel })
                });
            });
        });

        let view = self.clone();
        model.on_tab_dock(move |group, edge| {
            opal_crash::guard(|| {
                view.handle(|state| {
                    let panel = state.group_panel(group)?;
                    let edge = match edge.as_str() {
                        "left" => Edge::Left,
                        "right" => Edge::Right,
                        "top" => Edge::Top,
                        _ => Edge::Bottom,
                    };
                    Some(LayoutOp::MovePanel {
                        panel,
                        target: DropTarget::Window { edge },
                    })
                });
            });
        });

        let view = self.clone();
        model.on_tab_drag_started(move |group, tab| {
            opal_crash::guard(|| {
                view.handle(|state| {
                    let panel = state.tab_panel(group, tab)?;
                    let title = state.texts.panel(&panel).title;
                    state.tab_drag = Some(TabDrag {
                        panel,
                        title,
                        pointer: Point::default(),
                        hit: None,
                    });
                    None
                });
            });
        });

        let view = self.clone();
        model.on_pointer_moved(move |x, y| {
            opal_crash::guard(|| {
                view.handle(|state| {
                    let solved = &state.solved;
                    if let Some(drag) = &mut state.tab_drag {
                        drag.pointer = Point::new(x, y);
                        drag.hit = hit_test(solved, &drag.panel, drag.pointer);
                    }
                    None
                });
            });
        });

        let view = self.clone();
        model.on_pointer_released(move |x, y| {
            opal_crash::guard(|| {
                view.handle(|state| {
                    let drag = state.tab_drag.take()?;
                    let hit = hit_test(&state.solved, &drag.panel, Point::new(x, y))?;
                    Some(LayoutOp::MovePanel {
                        panel: drag.panel,
                        target: hit.target,
                    })
                });
            });
        });

        let view = self.clone();
        model.on_drag_cancelled(move || {
            opal_crash::guard(|| {
                view.handle(|state| {
                    state.tab_drag = None;
                    None
                });
            });
        });

        let view = self.clone();
        model.on_splitter_pressed(move |index, x, y| {
            opal_crash::guard(|| {
                view.handle(|state| {
                    let splitter = state
                        .solved
                        .splitters
                        .get(usize::try_from(index).ok()?)?
                        .clone();
                    let start = along(&splitter, x, y);
                    state.splitter_drag = Some(SplitterDrag {
                        splitter,
                        origin: state.layout.clone(),
                        start,
                        position: None,
                    });
                    None
                });
            });
        });

        let view = self.clone();
        model.on_splitter_moved(move |x, y| {
            opal_crash::guard(|| {
                view.handle(|state| {
                    let drag = state.splitter_drag.as_mut()?;
                    let delta = along(&drag.splitter, x, y) - drag.start;
                    let position = drag.splitter.position_for_drag(delta);
                    drag.position = Some(position);
                    // Show the result straight away; the operation is sent on
                    // release.
                    if let Ok(preview) = drag.origin.resize_splitter(
                        drag.splitter.split,
                        drag.splitter.handle,
                        position,
                    ) {
                        state.layout = preview;
                        state.refresh();
                    }
                    None
                });
            });
        });

        let view = self.clone();
        model.on_splitter_released(move || {
            opal_crash::guard(|| {
                view.handle(|state| {
                    let drag = state.splitter_drag.take()?;
                    Some(LayoutOp::ResizeSplitter {
                        split: drag.splitter.split,
                        handle: drag.splitter.handle,
                        position: drag.position?,
                    })
                });
            });
        });

        let view = self.clone();
        model.on_toggle_panel(move |index| {
            opal_crash::guard(|| {
                view.handle(|state| {
                    let panel = state.menu_order.get(usize::try_from(index).ok()?)?.clone();
                    Some(if state.layout.is_open(&panel) {
                        LayoutOp::ClosePanel { panel }
                    } else {
                        LayoutOp::ReopenPanel { panel }
                    })
                });
            });
        });

        let view = self.clone();
        model.on_reset_layout(move || opal_crash::guard(|| view.handle(|_| Some(LayoutOp::Reset))));
    }
}

/// The pointer's position along the splitter's drag direction.
fn along(splitter: &SolvedSplitter, x: f32, y: f32) -> f32 {
    match splitter.axis {
        opal_docking::Axis::Horizontal => x,
        opal_docking::Axis::Vertical => y,
    }
}

impl ViewState {
    fn refresh(&mut self) {
        let texts = &self.texts;
        self.solved = solve_with_tabs(
            &self.layout,
            self.viewport,
            &self.metrics,
            &|panel, active| tab_width(&texts.panel(panel).title, active),
        );
        self.sync_models();
    }

    fn tab_panel(&self, group: i32, tab: i32) -> Option<PanelId> {
        let group = self.solved.groups.get(usize::try_from(group).ok()?)?;
        Some(group.tabs.get(usize::try_from(tab).ok()?)?.panel.clone())
    }

    fn group_panel(&self, group: i32) -> Option<PanelId> {
        let group = self.solved.groups.get(usize::try_from(group).ok()?)?;
        Some(group.tabs.get(group.active)?.panel.clone())
    }

    fn drag_data(&self) -> DockDrag {
        let Some(drag) = &self.tab_drag else {
            return DockDrag::default();
        };
        let mut data = DockDrag {
            active: true,
            title: drag.title.as_str().into(),
            x: drag.pointer.x,
            y: drag.pointer.y,
            ..DockDrag::default()
        };
        if let Some(hit) = &drag.hit {
            data.preview_visible = true;
            data.preview_x = hit.preview.x;
            data.preview_y = hit.preview.y;
            data.preview_width = hit.preview.width;
            data.preview_height = hit.preview.height;
            data.preview_marker = hit.marker;
        }
        data
    }

    /// Updates the Slint models in place, so elements under the pointer (a
    /// pressed tab or splitter) survive the update and keep their grab.
    fn sync_models(&mut self) {
        let mut rows = Vec::with_capacity(self.solved.groups.len());
        for (index, group) in self.solved.groups.iter().enumerate() {
            if self.tab_models.len() <= index {
                self.tab_models.push(Rc::new(VecModel::default()));
            }
            let tabs: Vec<DockTab> = group
                .tabs
                .iter()
                .enumerate()
                .map(|(tab_index, tab)| DockTab {
                    title: self.texts.panel(&tab.panel).title.into(),
                    panel: tab.panel.as_str().into(),
                    x: tab.rect.x - group.rect.x,
                    width: tab.rect.width,
                    active: tab_index == group.active,
                    hidden: tab.hidden,
                })
                .collect();
            sync(&self.tab_models[index], tabs);

            let showing = group
                .tabs
                .get(group.active)
                .map_or_default(|tab| tab.panel.clone());
            let text = self.texts.panel(&showing);
            rows.push(DockGroup {
                id: i32::try_from(group.id.raw()).unwrap_or(i32::MAX),
                x: group.rect.x,
                y: group.rect.y,
                width: group.rect.width,
                height: group.rect.height,
                strip_height: group.tab_strip.height,
                tabs: ModelRc::from(self.tab_models[index].clone()),
                active: i32::try_from(group.active).unwrap_or(0),
                panel: showing.as_str().into(),
                title: text.title.into(),
                close_label: self.texts.close_label(&showing).into(),
                overflow: group.tabs.iter().any(|tab| tab.hidden),
                hidden: ModelRc::new(VecModel::from(
                    group
                        .tabs
                        .iter()
                        .enumerate()
                        .filter(|(_, tab)| tab.hidden)
                        .map(|(tab_index, tab)| DockHidden {
                            title: self.texts.panel(&tab.panel).title.into(),
                            index: i32::try_from(tab_index).unwrap_or(0),
                        })
                        .collect::<Vec<_>>(),
                )),
            });
        }
        self.tab_models.truncate(rows.len());
        sync(&self.groups, rows);

        let splitters = self
            .solved
            .splitters
            .iter()
            .map(|splitter| DockSplitter {
                x: splitter.rect.x,
                y: splitter.rect.y,
                width: splitter.rect.width,
                height: splitter.rect.height,
                vertical: splitter.axis == opal_docking::Axis::Horizontal,
            })
            .collect();
        sync(&self.splitters, splitters);

        let items = self
            .menu_order
            .iter()
            .map(|panel| DockPanelItem {
                title: self.texts.panel(panel).title.into(),
                open: self.layout.is_open(panel),
            })
            .collect();
        sync(&self.panel_items, items);
    }
}

/// Makes `model` hold `rows`, touching only rows that changed, so a list
/// keeps its rows (their hover, scroll position and any motion) instead of
/// being built again.
pub(crate) fn sync<T: Clone + PartialEq + 'static>(model: &VecModel<T>, rows: Vec<T>) {
    let old = model.row_count();
    let new = rows.len();
    for (index, row) in rows.into_iter().enumerate() {
        if index < old {
            if model.row_data(index).as_ref() != Some(&row) {
                model.set_row_data(index, row);
            }
        } else {
            model.push(row);
        }
    }
    for index in (new..old).rev() {
        model.remove(index);
    }
}

/// The connected screens, as the key for saved layouts, or `None` until the
/// event loop has created `window`'s native window.
#[must_use]
pub fn screen_arrangement(window: &slint::Window) -> Option<ScreenArrangement> {
    let monitors = wgpu_bridge::monitors(window)?;
    Some(ScreenArrangement::new(
        monitors
            .into_iter()
            .map(|m| Screen::new(m.name, m.x, m.y, m.width, m.height, m.scale))
            .collect(),
    ))
}

/// About how wide a tab with `title` would like to be: its padding, icon and
/// words (13-pixel semibold text), and the slot its close button fades
/// into. Every tab keeps the slot and the weight, chosen or not, so tabs
/// don't shift as the pointer passes or another is chosen.
fn tab_width(title: &str, _active: bool) -> f32 {
    let words: f32 = title
        .chars()
        .map(|c| match c {
            'i' | 'l' | 'j' | 't' | 'f' | 'r' | 'I' | ' ' | '.' | ',' | '\'' | '’' => 3.8,
            'm' | 'w' | 'M' | 'W' => 10.8,
            c if c.is_uppercase() => 8.6,
            _ => 7.0,
        })
        .sum();
    // Padding 12 + 6, the icon 16 and two 7-pixel gaps, the slot 24.
    12.0 + 16.0 + 7.0 + words * 1.06 + 7.0 + 24.0 + 6.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_docking_message_exists() {
        let localiser = Localiser::new(opal_i18n::DEFAULT_LOCALE, &[FLUENT_EN_AU]).unwrap();
        let mut ids: Vec<String> = [
            "docking-panels-menu",
            "docking-reset-layout",
            "docking-close-panel",
            "docking-close",
            "docking-dock-to",
            "docking-dock-left",
            "docking-dock-right",
            "docking-dock-top",
            "docking-dock-bottom",
            "docking-all-closed",
            "docking-save-failed",
            "docking-example-title",
            "docking-example-hint",
            "docking-example-long-title",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        for panel in opal_docking::panels::operator_panels() {
            ids.push(format!("docking-panel-{panel}"));
        }
        for id in ids {
            assert!(localiser.has(&id), "{id} is missing from docking.ftl");
        }
        assert_eq!(
            localiser.text_with("docking-close-panel", &[("panel", "Live")]),
            "Close Live"
        );
    }

    #[test]
    fn sync_touches_only_changed_rows() {
        let model = VecModel::from(vec![1, 2, 3]);
        sync(&model, vec![1, 5, 3, 4]);
        assert_eq!(model.iter().collect::<Vec<_>>(), [1, 5, 3, 4]);
        sync(&model, vec![1]);
        assert_eq!(model.iter().collect::<Vec<_>>(), [1]);
    }
}
