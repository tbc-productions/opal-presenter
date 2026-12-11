//! Try the docked panels:
//!
//! ```text
//! cargo run -p opal-ui --example docking
//! ```
//!
//! Options:
//!
//! - `--theme light|dark`: force a colour scheme (default: follow the system).
//! - `--long-titles`: give every panel a very long title.
//! - `--size WIDTHxHEIGHT`: starting window size in logical pixels.
//! - `--no-save`: neither read nor write saved layouts.
//! - `--scenario NAME`: set up a situation by sending real pointer and key
//!   events: `default`, `rearranged`, `dragging`, `dropped`, `tab-insert`,
//!   `resize`, `keyboard` or `closed`.
//! - `--shot FILE.png`: after the scenario, save a screenshot and quit.
//!
//! Layouts are saved in the usual configuration directory, or in the
//! directory named by `OPAL_CONFIG_DIR`.
//!
//! Like the app, the example keeps the layout in `opal-core`: every change
//! is a `layout.*` command, and the view shows what the core answers.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::error::Error;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use opal_api::RestoreLayout;
use opal_core::{CoreBuilder, CoreHandle};
use opal_docking::{DropTarget, Edge, Layout, LayoutOp, PanelId, Rect, panels};
use opal_i18n::{DEFAULT_LOCALE, Localiser};
use opal_ui::docking::{DockTexts, DockView, FLUENT_EN_AU, screen_arrangement};
use opal_ui::layouts::SavedLayouts;
use opal_ui::operator::layout_command;
use opal_ui::{DockWindow, Palette};
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, LogicalSize, Timer, TimerMode};

/// Height of the toolbar above the dock area, in `docking.slint`.
const TOOLBAR_HEIGHT: f32 = 44.0;
/// The dock area's margin, in `docking.slint`.
const DOCK_MARGIN: f32 = 4.0;

#[derive(Default)]
struct Args {
    theme: Option<String>,
    long_titles: bool,
    size: Option<(f32, f32)>,
    no_save: bool,
    scenario: Option<String>,
    shot: Option<PathBuf>,
}

impl Args {
    fn parse() -> Result<Self, String> {
        let mut args = Self::default();
        let mut iter = std::env::args().skip(1);
        while let Some(arg) = iter.next() {
            let mut value = || iter.next().ok_or(format!("{arg} needs a value"));
            match arg.as_str() {
                "--theme" => args.theme = Some(value()?),
                "--long-titles" => args.long_titles = true,
                "--no-save" => args.no_save = true,
                "--scenario" => args.scenario = Some(value()?),
                "--shot" => args.shot = Some(PathBuf::from(value()?)),
                "--size" => {
                    let size = value()?;
                    let (width, height) = size
                        .split_once('x')
                        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
                        .ok_or(format!("--size wants WIDTHxHEIGHT, not {size}"))?;
                    args.size = Some((width, height));
                }
                other => return Err(format!("unknown option {other}")),
            }
        }
        Ok(args)
    }
}

/// Sends layout changes to the core and shows the layout it answers with.
struct LocalLayouts {
    runtime: tokio::runtime::Runtime,
    core: CoreHandle,
    view: DockView,
    saved: Rc<RefCell<SavedLayouts>>,
}

impl LocalLayouts {
    fn apply(&self, op: &LayoutOp) {
        if let Err(error) = self
            .runtime
            .block_on(self.core.dispatch(layout_command(op.clone())))
        {
            eprintln!("layout change refused: {error}");
        }
        self.show_current();
    }

    fn show_current(&self) {
        let Ok(state) = self.runtime.block_on(self.core.layout_state()) else {
            return;
        };
        if let Ok(layout) = serde_json::from_value::<Layout>(state.tree) {
            self.saved.borrow_mut().changed(layout.clone());
            self.view.show_layout(layout);
        }
    }

    fn layout(&self) -> Layout {
        self.view.layout()
    }

    fn set_screens(&self, screens: Option<opal_docking::store::ScreenArrangement>) {
        let restore = self.saved.borrow_mut().set_screens(screens);
        if let Some(layout) = restore
            && let Ok(tree) = serde_json::to_value(&layout)
        {
            let _ = self
                .runtime
                .block_on(self.core.dispatch(RestoreLayout { tree }));
            self.show_current();
        }
    }

    fn screens_known(&self) -> bool {
        self.saved.borrow().screens_known()
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = Args::parse()?;
    let localiser = Rc::new(Localiser::new(DEFAULT_LOCALE, &[FLUENT_EN_AU])?);

    let ui = DockWindow::new()?;
    ui.set_window_title(localiser.text("docking-example-title").into());
    match args.theme.as_deref() {
        Some("dark") => ui
            .global::<Palette>()
            .set_color_scheme(slint::language::ColorScheme::Dark),
        Some("light") => ui
            .global::<Palette>()
            .set_color_scheme(slint::language::ColorScheme::Light),
        _ => {}
    }

    let panel_ids = panels::operator_panels();
    let mut texts = DockTexts::new(localiser.clone(), &panel_ids);
    if args.long_titles {
        for panel in &panel_ids {
            let title = localiser.text(&format!("docking-panel-{panel}"));
            let long = localiser.text_with("docking-example-long-title", &[("panel", &title)]);
            texts.set_title(panel, long);
        }
    }
    let view = DockView::new(&ui, texts, panel_ids);
    view.set_status(&localiser.text("docking-example-hint"));

    let store = if args.no_save {
        None
    } else {
        SavedLayouts::open_default_store()
    };
    let starting = SavedLayouts::starting_layout(store.as_ref());
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()?;
    let core = CoreBuilder::new()
        .layout(starting.clone())
        .spawn_on(runtime.handle());
    let status = view.clone();
    let saved = SavedLayouts::new(store, starting, move |failure| {
        status.set_status(&failure.unwrap_or_default());
    });
    let owner = Rc::new(RefCell::new(LocalLayouts {
        runtime,
        core,
        view: view.clone(),
        saved,
    }));
    {
        let owner = Rc::downgrade(&owner);
        view.on_layout_op(move |op| {
            if let Some(owner) = owner.upgrade() {
                owner.borrow().apply(&op);
            }
        });
    }
    owner.borrow().show_current();

    if let Some((width, height)) = args.size {
        ui.window().set_size(LogicalSize::new(width, height));
    }
    ui.show()?;

    // The screens can only be listed once the event loop has created the
    // native window. Check then, and every two seconds after, so layouts
    // swap when screens are plugged in or removed.
    let check_screens = {
        let ui = ui.as_weak();
        let owner = owner.clone();
        move || {
            if let Some(ui) = ui.upgrade() {
                owner.borrow().set_screens(screen_arrangement(ui.window()));
            }
        }
    };
    let screen_timer = Rc::new(Timer::default());
    {
        let timer = Rc::downgrade(&screen_timer);
        let owner = owner.clone();
        screen_timer.start(TimerMode::Repeated, Duration::from_millis(20), move || {
            check_screens();
            if owner.borrow().screens_known()
                && let Some(timer) = timer.upgrade()
            {
                // Known now: slow down to watching for changes.
                timer.set_interval(Duration::from_secs(2));
            }
        });
    }

    let _scenario = match &args.scenario {
        Some(name) => Some(run_scenario(name, &ui, &view, &owner, args.shot.clone())?),
        None => args
            .shot
            .clone()
            .map(|shot| run_scenario("default", &ui, &view, &owner, Some(shot)))
            .transpose()?,
    };

    slint::run_event_loop()?;
    owner.borrow().saved.borrow_mut().save_now();
    Ok(())
}

type Step = Box<dyn FnOnce()>;
type Point2 = (f32, f32);

/// Runs `name`'s steps a quarter of a second apart, then takes the
/// screenshot. Returns the timer driving it, which must be kept alive.
#[allow(clippy::too_many_lines)] // One arm per scenario reads best as a list.
fn run_scenario(
    name: &str,
    ui: &DockWindow,
    view: &DockView,
    owner: &Rc<RefCell<LocalLayouts>>,
    shot: Option<PathBuf>,
) -> Result<Timer, String> {
    let mut steps: VecDeque<Step> = VecDeque::new();
    // Let the first layout settle.
    steps.push_back(Box::new(|| {}));

    let weak = ui.as_weak();
    let send = move |event: WindowEvent| {
        if let Some(ui) = weak.upgrade() {
            ui.window().dispatch_event(event);
        }
    };
    let tab_rect = {
        let view = view.clone();
        move |panel: &str| -> Rect {
            let solved = view.solved();
            let group = solved
                .group_of(&PanelId::new(panel))
                .expect("panel is open");
            group
                .tabs
                .iter()
                .find(|tab| tab.panel.as_str() == panel)
                .expect("tab exists")
                .rect
        }
    };
    let content_rect = {
        let view = view.clone();
        move |panel: &str| -> Rect {
            let solved = view.solved();
            solved
                .group_of(&PanelId::new(panel))
                .expect("panel is open")
                .content
        }
    };

    match name {
        "default" => {}
        "rearranged" => {
            let owner = owner.clone();
            steps.push_back(Box::new(move || {
                let owner = owner.borrow();
                let live = PanelId::new(panels::LIVE);
                let group = |owner: &LocalLayouts, panel: &str| {
                    owner
                        .layout()
                        .group_of(&PanelId::new(panel))
                        .expect("panel is open")
                        .id()
                };
                owner.apply(&LayoutOp::MovePanel {
                    panel: PanelId::new(panels::MEDIA),
                    target: DropTarget::Window { edge: Edge::Bottom },
                });
                let preview_group = group(&owner, panels::PREVIEW);
                owner.apply(&LayoutOp::MovePanel {
                    panel: live,
                    target: DropTarget::Tabs {
                        group: preview_group,
                        index: 1,
                    },
                });
                let item_group = group(&owner, panels::PREVIEW);
                owner.apply(&LayoutOp::MovePanel {
                    panel: PanelId::new(panels::SONGS),
                    target: DropTarget::Split {
                        group: item_group,
                        edge: Edge::Right,
                    },
                });
            }));
        }
        "dragging" | "dropped" => {
            // Drag the Live tab onto the left edge of the Preview panel.
            let ends = move || {
                let from = tab_rect(panels::LIVE);
                let to = content_rect(panels::PREVIEW);
                (
                    (from.x + from.width / 2.0, from.y + from.height / 2.0),
                    (to.x + 40.0, to.y + to.height / 2.0),
                )
            };
            push_drag(&mut steps, &send, ends, name == "dropped");
        }
        "tab-insert" => {
            // Drag the Media tab into the Service tab strip.
            let ends = move || {
                let from = tab_rect(panels::MEDIA);
                let to = tab_rect(panels::SERVICE);
                (
                    (from.x + from.width / 2.0, from.y + from.height / 2.0),
                    (to.right() + 30.0, to.y + to.height / 2.0),
                )
            };
            push_drag(&mut steps, &send, ends, false);
        }
        "resize" => {
            // Drag the splitter right of the left column 150 pixels right.
            let view = view.clone();
            let ends = move || {
                let solved = view.solved();
                let splitter = solved
                    .splitters
                    .iter()
                    .find(|s| s.axis == opal_docking::Axis::Horizontal)
                    .expect("a vertical splitter");
                let x = splitter.rect.x + splitter.rect.width / 2.0;
                let y = splitter.rect.y + splitter.rect.height / 2.0;
                ((x, y), (x + 150.0, y))
            };
            push_drag(&mut steps, &send, ends, true);
        }
        "keyboard" => {
            // Panels, Reset layout, then the Service tabs, then the Library
            // tabs; the right arrow shows Media.
            for _ in 0..4 {
                let send = send.clone();
                steps.push_back(Box::new(move || press_key(&send, Key::Tab)));
            }
            let send = send.clone();
            steps.push_back(Box::new(move || press_key(&send, Key::RightArrow)));
        }
        "closed" => {
            let owner = owner.clone();
            steps.push_back(Box::new(move || {
                let owner = owner.borrow();
                for panel in panels::operator_panels() {
                    owner.apply(&LayoutOp::ClosePanel { panel });
                }
            }));
        }
        other => return Err(format!("unknown scenario {other}")),
    }

    if let Some(path) = shot {
        let weak = ui.as_weak();
        steps.push_back(Box::new(|| {}));
        steps.push_back(Box::new(move || {
            if let Some(ui) = weak.upgrade() {
                match save_snapshot(&ui, &path) {
                    Ok(()) => println!("saved {}", path.display()),
                    Err(error) => eprintln!("screenshot failed: {error}"),
                }
            }
            let _ = slint::quit_event_loop();
        }));
    }

    let timer = Timer::default();
    let steps = RefCell::new(steps);
    timer.start(TimerMode::Repeated, Duration::from_millis(250), move || {
        if let Some(step) = steps.borrow_mut().pop_front() {
            step();
        }
    });
    Ok(timer)
}

/// Queues a press, a drag in small moves, and optionally the release.
/// `ends` gives the start and end points once the layout has settled.
fn push_drag(
    steps: &mut VecDeque<Step>,
    send: &(impl Fn(WindowEvent) + Clone + 'static),
    ends: impl Fn() -> (Point2, Point2) + 'static,
    release: bool,
) {
    let at =
        |(x, y): Point2| LogicalPosition::new(x + DOCK_MARGIN, y + TOOLBAR_HEIGHT + DOCK_MARGIN);
    let points = Rc::new(std::cell::Cell::new(((0.0, 0.0), (0.0, 0.0))));
    {
        let send = send.clone();
        let points = points.clone();
        steps.push_back(Box::new(move || {
            let (start, end) = ends();
            points.set((start, end));
            send(WindowEvent::PointerMoved {
                position: at(start),
            });
            send(WindowEvent::PointerPressed {
                position: at(start),
                button: PointerEventButton::Left,
            });
        }));
    }
    for step in 1..=8u8 {
        let send = send.clone();
        let points = points.clone();
        let t = f32::from(step) / 8.0;
        steps.push_back(Box::new(move || {
            let (start, end) = points.get();
            let point = (
                start.0 + (end.0 - start.0) * t,
                start.1 + (end.1 - start.1) * t,
            );
            send(WindowEvent::PointerMoved {
                position: at(point),
            });
        }));
    }
    if release {
        let send = send.clone();
        steps.push_back(Box::new(move || {
            let (_, end) = points.get();
            send(WindowEvent::PointerReleased {
                position: at(end),
                button: PointerEventButton::Left,
            });
        }));
    }
}

fn press_key(send: &impl Fn(WindowEvent), key: Key) {
    send(WindowEvent::KeyPressed { text: key.into() });
    send(WindowEvent::KeyReleased { text: key.into() });
}

fn save_snapshot(ui: &DockWindow, path: &PathBuf) -> Result<(), Box<dyn Error>> {
    let pixels = ui.window().take_snapshot()?;
    let file = std::fs::File::create(path)?;
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(file),
        pixels.width(),
        pixels.height(),
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(pixels.as_bytes())?;
    Ok(())
}
