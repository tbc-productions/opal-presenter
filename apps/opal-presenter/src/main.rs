//! The Opal Presenter desktop application.
//!
//! Starts the core, the outputs and the operator window, and connects them:
//!
//! - the core (`opal-core`) owns all state and runs on a tokio runtime;
//! - the outputs follow the core's events and serve its output port;
//! - the operator window dispatches commands and shows what the core
//!   announces.
//!
//! `--headless` runs the core with a windowless main output instead, for
//! scripted checks.

// No console window on Windows: Opal is a windowed app. Output still
// reaches a pipe or file when one is given (as scripted checks do).
#![cfg_attr(windows, windows_subsystem = "windows")]
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "window sizes convert between integers and floats"
)]

mod args;
mod instance;

use std::cell::RefCell;
use std::error::Error;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use opal_api::{LoadSlides, OpenEditor, OpenLibrary, OutputId as ApiOutputId, SetOutputMonitor};
use opal_core::{CoreBuilder, CoreHandle};
use opal_output::{HeadlessOutputs, LinkConfig, OutputEvent, OutputKey, OutputLink, OutputSystem};
use opal_render::Gpu;
use opal_ui::layouts::SavedLayouts;
use opal_ui::operator::Operator;
use opal_ui::wgpu_bridge::{self, WgpuContext};
use opal_ui::{Palette, text};
use slint::ComponentHandle;

use crate::args::{Args, MonitorChoice};

/// How wide the live picture in the operator window is drawn, in pixels.
const PREVIEW_WIDTH: u32 = 960;

fn main() -> ExitCode {
    let args = match Args::parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(problem) => {
            eprintln!("{problem}\n\n{}", args::HELP);
            return ExitCode::FAILURE;
        }
    };
    if args.help {
        print!("{}", args::HELP);
        return ExitCode::SUCCESS;
    }
    // Windows: web pages (the user guide, web slides) keep their browser
    // data with Opal's cache. By default it goes beside Opal's program,
    // which can't be written when Opal is installed for everyone, and
    // then pages never load.
    #[cfg(windows)]
    if std::env::var_os("WEBVIEW2_USER_DATA_FOLDER").is_none()
        && let Some(cache) = opal_dirs::cache_dir()
    {
        #[allow(unsafe_code, reason = "set before any other thread starts")]
        // SAFETY: nothing else runs yet, so nothing reads the environment
        // meanwhile.
        unsafe {
            std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", cache.join("WebView2"));
        }
    }
    // Windows: Opal draws its own menu bar and context menus, in the same
    // Fluent style as the rest of the window. Windows' classic menus have
    // small 9 point text, 16 pixel icons whatever the scale, and no dark
    // mode of their own. macOS keeps its real menu bar.
    #[cfg(windows)]
    #[allow(unsafe_code, reason = "set before any other thread starts")]
    // SAFETY: nothing else runs yet, so nothing reads the environment
    // meanwhile.
    unsafe {
        std::env::set_var("SLINT_NO_MUDA", "1");
    }
    // An NDI runtime installed somewhere GStreamer's NDI plugin doesn't
    // look by itself (such as the SDK's folder on macOS) is named for it
    // before GStreamer starts.
    if let Some(folder) = opal_output::media::ndi_runtime_folder() {
        #[allow(unsafe_code, reason = "set before any other thread starts")]
        // SAFETY: nothing else runs yet, so nothing reads the environment
        // meanwhile.
        unsafe {
            std::env::set_var("NDI_RUNTIME_DIR_V6", folder);
        }
    }
    // A bug writes a crash report, and one caught in the interface is
    // shown there while Opal keeps running.
    opal_crash::install(crash_dir(&args), env!("CARGO_PKG_VERSION"));
    // Early builds kept settings in another folder; move ours out.
    let migration = opal_dirs::migrate_settings();
    if !migration.moved.is_empty() {
        eprintln!(
            "opal-presenter: moved {} to {}",
            migration.moved.join(", "),
            opal_dirs::config_dir().unwrap_or_default().display()
        );
    }
    // Files opened while Opal is running go to the running Opal.
    let opens_files = !args.files.is_empty() && !args.headless && args.shot.is_none();
    if opens_files
        && let Some(dir) = opal_dirs::config_dir()
        && instance::hand_over(&dir, &args.files)
    {
        return ExitCode::SUCCESS;
    }
    let result = if args.headless {
        run_headless(&args)
    } else {
        run(&args)
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("opal-presenter: {error}");
            ExitCode::FAILURE
        }
    }
}

fn runtime() -> std::io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("opal-core")
        .thread_stack_size(opal_core::STACK_SIZE)
        .enable_all()
        .build()
}

/// The core, the outputs and the operator window.
#[allow(
    clippy::too_many_lines,
    reason = "start-up reads best in order, in one place"
)]
fn run(args: &Args) -> Result<(), Box<dyn Error>> {
    let runtime = runtime()?;
    let text = text::localiser();

    let gpu = Gpu::new()?;
    let system = OutputSystem::new(gpu.clone())?;
    let main_name = text.text("output-name-main");
    let title = text.text_with("output-window-title", &[("name", &main_name)]);
    let link = OutputLink::new(
        system.clone(),
        LinkConfig {
            title: Arc::new(move |_| title.clone()),
            window_size: args.output_window_size,
        },
    );

    // Output events arrive on the event loop's thread; the operator window
    // exists by the time any do.
    let operator: Rc<RefCell<Option<Rc<Operator>>>> = Rc::default();
    let hooks = {
        let operator = operator.clone();
        let link = link.clone();
        let gpu = gpu.clone();
        system.bridge_hooks(move |id, event| {
            opal_crash::guard(|| {
                let Some(operator) = operator.borrow().clone() else {
                    return;
                };
                on_output_event(&operator, &link, &gpu, id, &event);
            });
        })
    };
    wgpu_bridge::install_backend(
        &WgpuContext {
            instance: gpu.instance.clone(),
            adapter: gpu.adapter.clone(),
            device: gpu.device.clone(),
            queue: gpu.queue.clone(),
        },
        hooks,
    )?;

    let store = if args.no_save {
        None
    } else {
        SavedLayouts::open_default_store()
    };
    let layout = SavedLayouts::starting_layout(store.as_ref());
    let obs = Arc::new(opal_integrations::Obs::new());
    let access = open_access();
    // The computer's spell checker, shared by the core (for MCP) and the
    // text fields; OPAL_FAKE_SPELL gives a pretend one for screenshots.
    let spelling = opal_spell::Checker::from_environment();
    let shows = Arc::new(opal_present::AppShows::new());
    let core = with_access(with_settings(CoreBuilder::new(), args), access.as_ref())
        .output_port(Arc::new(link.clone()))
        .media_probe(Arc::new(opal_output::MediaFiles))
        .thumbnail_port(Arc::new(opal_output::MediaThumbnails {
            pdf: Some(opal_present::pictures::pdf_page),
            pdf_text: Some(opal_present::pictures::pdf_text),
            cache: opal_dirs::cache_dir(),
        }))
        .print_port(Arc::new(opal_output::OrderPrinter))
        .slides_port(Arc::new(opal_output::SlidesWriter))
        .draw_port(Arc::new(opal_output::SlideDrawer {
            cache: opal_dirs::cache_dir(),
        }))
        .text_fit(Arc::new(opal_output::VerseFit::with_sizes({
            let link = link.clone();
            Arc::new(move || link.open_sizes())
        })))
        .files_port(Arc::new(opal_ui::pickers::SystemFiles))
        .spell_port(Arc::new(opal_ui::spelling::SpellPort(spelling.clone())))
        .show_port(shows.clone())
        .obs_port(obs.clone())
        .layout(layout.clone())
        .outputs(vec![(ApiOutputId::main(), None)]);
    let (core, plugins) = with_plugins(core, &runtime);
    let core = core.spawn_on(runtime.handle());
    if let Some(plugins) = &plugins {
        plugins.attach(core.clone());
    }
    runtime.spawn(opal_integrations::follow(core.clone(), obs));
    open_library(&runtime, &core, args);

    let window = Operator::new(core.clone(), layout, store)?;
    window.set_spell_checker(spelling);
    window.set_deck_builder(std::rc::Rc::new(|item: &opal_core::items::ItemSlides| {
        opal_output::main_output_deck(item)
    }));
    window.set_preview_picture(link.preview_picture());
    {
        // Opening a device can take seconds: off the interface's thread.
        let link = link.clone();
        window.set_feed_previewer(std::rc::Rc::new(move |picture, feed| {
            let (link, picture) = (link.clone(), picture.clone());
            let _ = std::thread::Builder::new()
                .name("opal feed preview".into())
                .spawn(move || link.preview_feed(&picture, feed));
        }));
    }
    window.set_output_windows(output_windows(&link));
    // A computer that hasn't been set up is offered the setup, unless a
    // library was named on the command line or a dialog was asked for.
    if args.library.is_none() && args.dialog.is_none() {
        window.offer_setup();
    }
    // In the appearance chosen in Settings from the first frame, not the
    // computer's first.
    if args.theme.is_none()
        && let Ok(settings) = runtime.block_on(core.ask(opal_api::GetSettings {}))
    {
        window.show_appearance(settings.appearance);
    }
    match args.theme.as_deref() {
        Some("dark") => window
            .window()
            .global::<Palette<'_>>()
            .set_color_scheme(slint::language::ColorScheme::Dark),
        Some("light") => window
            .window()
            .global::<Palette<'_>>()
            .set_color_scheme(slint::language::ColorScheme::Light),
        _ => {}
    }
    if let Some((width, height)) = args.size {
        window
            .window()
            .window()
            .set_size(slint::LogicalSize::new(width, height));
        window.set_editor_size(slint::LogicalSize::new(width, height));
    }
    *operator.borrow_mut() = Some(window.clone());
    // Every window stays hidden until the operator window has read what it
    // shows, so none opens empty and fills in.
    wgpu_bridge::hold_windows();
    window.show()?;
    // What stopped Opal last time, if nobody has seen it.
    window.show_unread_crash_reports();

    if args.sample {
        let core = core.clone();
        let slides = text::sample_slides(&text);
        runtime.spawn(async move {
            let _ = core.dispatch(LoadSlides { slides }).await;
        });
    }

    // Once the event loop has listed the monitors, put the main output where
    // it belongs and start the outputs following the core.
    let start = slint::Timer::default();
    {
        let core = core.clone();
        let link = link.clone();
        let handle = runtime.handle().clone();
        let choice = args.monitor;
        let started = std::cell::Cell::new(false);
        let waited = std::cell::Cell::new(0u32);
        start.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(20),
            move || {
                opal_crash::guard(|| {
                    if started.get() {
                        return;
                    }
                    let monitors = link.system().monitors();
                    waited.set(waited.get() + 1);
                    // Give the event loop up to a second to list the monitors.
                    if monitors.is_empty() && waited.get() < 50 {
                        return;
                    }
                    started.set(true);
                    let monitor = choose_monitor(choice, &monitors);
                    let core = core.clone();
                    let link = link.clone();
                    handle.spawn(async move {
                        if monitor.is_some() {
                            let placed = core
                                .dispatch(SetOutputMonitor {
                                    output: None,
                                    monitor,
                                })
                                .await;
                            if let Err(error) = placed {
                                eprintln!("opal-presenter: the output stays in a window: {error}");
                            }
                        }
                        link.run(core).await;
                    });
                });
            },
        );
    }

    // The MCP server runs only while remote control is on (Settings ›
    // Remote access); off, Opal listens on no port.
    let remote_on = runtime
        .block_on(core.ask(opal_api::GetSettings {}))
        .is_ok_and(|settings| settings.remote_control);
    let mcp = Rc::new(RefCell::new(if remote_on {
        start_mcp(&runtime, &core, access.clone())
    } else {
        None
    }));
    let address = mcp.borrow().as_ref().map(mcp_address);
    window.set_remote_control(
        {
            let mcp = mcp.clone();
            let core = core.clone();
            let handle = runtime.handle().clone();
            Box::new(move |on| {
                let mut server = mcp.borrow_mut();
                if !on {
                    // Dropping the server stops it and closes its port.
                    *server = None;
                    return None;
                }
                if server.is_none() {
                    *server = start_mcp_on(&handle, &core, access.clone());
                }
                server.as_ref().map(mcp_address)
            })
        },
        address,
        remote_on,
    );
    // Keeps the pointer off screens that show an output full screen
    // (View › Keep pointer off output screens), where the platform allows.
    let pointer_guard = if opal_output::pointer_guard::supported() {
        let screens = link.system().clone();
        opal_output::pointer_guard::PointerGuard::start(move || screens.pointer_screens())
            .map(Rc::new)
    } else {
        None
    };
    if let Some(guard) = &pointer_guard {
        if let Ok(settings) = runtime.block_on(core.ask(opal_api::GetSettings {})) {
            guard.set_on(!settings.pointer_free);
        }
        let guard = guard.clone();
        window.set_keep_pointer_off(Box::new(move |on| guard.set_on(on)));
    }
    // Opal files from outside: given at start, sent by a later launch,
    // or (on macOS) from the Finder.
    let inbox = opal_ui::open_documents::Inbox::default();
    inbox.push(args.files.iter().cloned());
    inbox.listen_for_apple_events();
    let _listening = args
        .shot
        .is_none()
        .then(opal_dirs::config_dir)
        .flatten()
        .and_then(|dir| instance::listen(&dir, inbox.clone()));
    let _delivering = inbox.deliver({
        let window = window.clone();
        move |file| window.open_document(&file)
    });
    // Screenshots never catch something mid-move.
    window.set_reduce_motion(args.shot.is_some() || opal_ui::motion::system_reduces_motion());
    let _shot = args
        .shot
        .clone()
        .map(|shot| dev::schedule(&window, shot, args.clone()));

    slint::run_event_loop()?;
    window.save_layouts();
    // Everything is saved now. Closing down must never keep Opal on screen
    // as a frozen window: if it hasn't finished in a few seconds (a video
    // player or a slide show that won't stop), Opal ends anyway.
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(6));
        eprintln!("Opal took too long to close down, so it ended without waiting");
        std::process::exit(0);
    });
    end_show(&runtime, shows.as_ref());
    drop(start);
    drop(mcp);
    drop(pointer_guard);
    if !system.shutdown() {
        eprintln!("an output was still drawing as Opal closed, so it was left to end with Opal");
    }
    runtime.shutdown_timeout(Duration::from_secs(1));
    Ok(())
}

/// Where the main output goes at start.
fn choose_monitor(choice: MonitorChoice, monitors: &[opal_output::MonitorInfo]) -> Option<usize> {
    match choice {
        MonitorChoice::Window => None,
        MonitorChoice::Monitor(index) => Some(index),
        // With more than one screen, the first that is not the main display;
        // with one, an ordinary window so the operator window stays usable.
        MonitorChoice::Auto => (monitors.len() > 1)
            .then(|| monitors.iter().find(|m| !m.is_primary).map(|m| m.index))
            .flatten(),
    }
}

fn on_output_event(
    operator: &Rc<Operator>,
    link: &OutputLink,
    gpu: &Gpu,
    id: opal_output::OutputId,
    event: &OutputEvent,
) {
    let is_main = link
        .output_of(id)
        .is_some_and(|output| output.0 == ApiOutputId::MAIN);
    if operator_stays_in_front(event, link.system().covers_screen(id)) {
        keep_operator_in_front(operator);
    }
    // Words flow onto as many slides as every output's shape needs.
    if matches!(
        event,
        OutputEvent::Opened { .. } | OutputEvent::Resized { .. } | OutputEvent::Closed
    ) {
        operator.outputs_changed();
    }
    match event {
        OutputEvent::Opened { size } | OutputEvent::Resized { size } if is_main => {
            // The live picture keeps the output's shape.
            let texture = opal_output::preview_texture(gpu, PREVIEW_WIDTH, *size);
            let frames = opal_output::PreviewFrames::new();
            if link
                .system()
                .set_preview(id, Some((texture.clone(), frames.clone())))
                .is_ok()
            {
                operator.set_live_picture(Some((texture, Rc::new(move || frames.count()))));
            }
        }
        OutputEvent::Closed if is_main => operator.set_live_picture(None),
        // An output in an ordinary window has no title bar: Escape steps
        // it aside, as View › Display output does (Ctrl+Space brings it
        // back).
        OutputEvent::Key(opal_output::OutputKey::Escape) if !link.system().covers_screen(id) => {
            operator.hide_outputs();
        }
        OutputEvent::Key(key) => {
            if let Some(notation) = key_notation(key) {
                operator.run_shortcut(&notation);
            }
        }
        // Outputs stay up during a service even if asked to close; choose
        // "In a window" or another screen to move them instead.
        _ => {}
    }
}

/// The output windows on screen, for the Window menu, and how to bring
/// one to the front. Screen-number windows (Identify) are left out: they
/// belong to no output.
fn output_windows(link: &OutputLink) -> opal_ui::operator::OutputWindows {
    let list = link.clone();
    let front = link.clone();
    opal_ui::operator::OutputWindows {
        list: Box::new(move || {
            list.system()
                .shown_windows()
                .into_iter()
                .filter_map(|(window, focused)| {
                    Some(opal_ui::operator::OutputWindow {
                        output: list.output_of(window)?,
                        key: window.0,
                        front: focused,
                    })
                })
                .collect()
        }),
        bring_to_front: Box::new(move |key| {
            front.system().bring_to_front(opal_output::OutputId(key));
        }),
    }
}

/// Whether `event` is an output window appearing in an ordinary window,
/// which the operator window must stay in front of. Outputs that cover a
/// screen are left alone: they own that screen.
fn operator_stays_in_front(event: &OutputEvent, covers_screen: bool) -> bool {
    !covers_screen
        && matches!(
            event,
            OutputEvent::Opened { .. }
                | OutputEvent::MonitorRestored
                | OutputEvent::CoversScreen(false)
        )
}

/// Raises the operator window and gives it the keyboard now, and again
/// shortly after: a new window may be put in front by the windowing system
/// a moment after it is created (X11 especially).
fn keep_operator_in_front(operator: &Rc<Operator>) {
    operator.bring_to_front();
    let operator = Rc::downgrade(operator);
    slint::Timer::single_shot(Duration::from_millis(150), move || {
        opal_crash::guard(|| {
            if let Some(operator) = operator.upgrade() {
                operator.bring_to_front();
            }
        });
    });
}

/// An output window's key in the registry's shortcut notation.
fn key_notation(key: &OutputKey) -> Option<String> {
    Some(match key {
        OutputKey::ArrowLeft => "Left".into(),
        OutputKey::ArrowRight => "Right".into(),
        OutputKey::ArrowUp => "Up".into(),
        OutputKey::ArrowDown => "Down".into(),
        OutputKey::PageUp => "PageUp".into(),
        OutputKey::PageDown => "PageDown".into(),
        OutputKey::Space => "Space".into(),
        OutputKey::Enter => "Enter".into(),
        OutputKey::Escape => "Escape".into(),
        OutputKey::Character(text) => {
            let mut chars = text.chars();
            let c = chars.next()?;
            if chars.next().is_some() {
                return None;
            }
            match c {
                '.' => "Period".into(),
                ',' => "Comma".into(),
                c if c.is_ascii_alphanumeric() => c.to_ascii_uppercase().to_string(),
                _ => return None,
            }
        }
    })
}

/// The core with a windowless main output, until interrupted.
fn run_headless(args: &Args) -> Result<(), Box<dyn Error>> {
    let runtime = runtime()?;
    let outputs = HeadlessOutputs::new(args.headless_size);
    let obs = Arc::new(opal_integrations::Obs::new());
    let access = open_access();
    let shows = Arc::new(opal_present::AppShows::new());
    let core = with_access(with_settings(CoreBuilder::new(), args), access.as_ref())
        .output_port(Arc::new(outputs.clone()))
        .media_probe(Arc::new(opal_output::MediaFiles))
        .thumbnail_port(Arc::new(opal_output::MediaThumbnails {
            pdf: Some(opal_present::pictures::pdf_page),
            pdf_text: Some(opal_present::pictures::pdf_text),
            cache: opal_dirs::cache_dir(),
        }))
        .print_port(Arc::new(opal_output::OrderPrinter))
        .slides_port(Arc::new(opal_output::SlidesWriter))
        .draw_port(Arc::new(opal_output::SlideDrawer {
            cache: opal_dirs::cache_dir(),
        }))
        .text_fit(Arc::new(opal_output::VerseFit::with_sizes({
            let size = args.headless_size;
            Arc::new(move || vec![(ApiOutputId::main(), size)])
        })))
        .show_port(shows.clone())
        .obs_port(obs.clone());
    let (core, plugins) = with_plugins(core, &runtime);
    let core = core.spawn_on(runtime.handle());
    if let Some(plugins) = &plugins {
        plugins.attach(core.clone());
    }
    runtime.spawn(opal_integrations::follow(core.clone(), obs));
    runtime.spawn(outputs.run(core.clone()));
    open_library(&runtime, &core, args);
    if args.sample {
        let slides = text::sample_slides(&text::localiser());
        runtime.block_on(core.dispatch(LoadSlides { slides }))?;
    }
    let mcp = start_mcp(&runtime, &core, access);
    println!("Opal Presenter is running without windows. Press Ctrl+C to stop.");
    runtime.block_on(async {
        let _ = tokio::signal::ctrl_c().await;
    });
    end_show(&runtime, shows.as_ref());
    drop(mcp);
    Ok(())
}

/// Ends a slide show Opal started in PowerPoint or Keynote, so quitting
/// doesn't leave it on the audience screen. Shutting the runtime down
/// would drop the task that ends it before the app has been told; this
/// waits a few seconds at most.
fn end_show(runtime: &tokio::runtime::Runtime, shows: &dyn opal_core::ports::ShowPort) {
    runtime.block_on(async {
        let _ = tokio::time::timeout(Duration::from_secs(4), shows.stop()).await;
    });
}

/// Loads who may use the MCP server, before the core starts, so the core
/// and the server share it. `None` when there is no settings folder.
fn open_access() -> Option<Arc<opal_mcp::AccessStore>> {
    let dir = opal_mcp::config_dir()?;
    match opal_mcp::AccessStore::open(&dir) {
        Ok(store) => Some(store),
        Err(error) => {
            eprintln!("opal-presenter: the MCP tokens could not be read: {error}");
            None
        }
    }
}

/// Lets the core make and revoke MCP tokens.
fn with_access(builder: CoreBuilder, access: Option<&Arc<opal_mcp::AccessStore>>) -> CoreBuilder {
    match access {
        Some(store) => builder.access_port(store.clone()),
        None => builder,
    }
}

/// Plugs in what runs plugin code, keeping plugins' data and logs in the
/// data folder. Without a data folder, or if wasmtime can't start here,
/// plugin code doesn't run; everything plugins declare still works.
fn with_plugins(
    builder: CoreBuilder,
    runtime: &tokio::runtime::Runtime,
) -> (CoreBuilder, Option<opal_plugin_host::PluginHost>) {
    let Some(dir) = opal_dirs::data_dir() else {
        return (builder, None);
    };
    match opal_plugin_host::PluginHost::new(&dir, runtime.handle().clone()) {
        Ok(host) => (builder.plugin_code_port(host.port()), Some(host)),
        Err(problem) => {
            eprintln!("plugin code won't run: {problem}");
            (builder, None)
        }
    }
}

/// Starts the MCP server on 127.0.0.1 (and the network, when it is on).
/// Returns what keeps it running; Opal carries on without it if it cannot
/// start.
fn start_mcp(
    runtime: &tokio::runtime::Runtime,
    core: &CoreHandle,
    access: Option<Arc<opal_mcp::AccessStore>>,
) -> Option<opal_mcp::McpServer> {
    start_mcp_on(runtime.handle(), core, access)
}

/// [`start_mcp`] from a runtime's handle, for starting it again when
/// remote control is turned on.
fn start_mcp_on(
    runtime: &tokio::runtime::Handle,
    core: &CoreHandle,
    access: Option<Arc<opal_mcp::AccessStore>>,
) -> Option<opal_mcp::McpServer> {
    let store = access?;
    let options = opal_mcp::Options::default();
    match runtime.block_on(opal_mcp::start_with(core.clone(), options, store)) {
        Ok(server) => {
            println!("MCP server: {}", server.local.url);
            Some(server)
        }
        Err(error) => {
            eprintln!("opal-presenter: the MCP server could not start: {error}");
            None
        }
    }
}

/// Where the MCP server listens, as the status bar shows it.
fn mcp_address(server: &opal_mcp::McpServer) -> String {
    server
        .local
        .url
        .trim_start_matches("http://")
        .trim_end_matches("/mcp")
        .to_owned()
}

/// Developer options for checking the interface by screenshot.
mod dev {
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::time::Duration;

    use opal_ui::operator::Operator;
    use slint::ComponentHandle;

    /// After a moment, optionally opens the palette with `palette` typed,
    /// saves a screenshot of the operator window to `path` (or of the
    /// editor window, when an item is open in it), and quits.
    #[allow(clippy::too_many_lines, reason = "one option a few lines")]
    pub fn schedule(window: &Rc<Operator>, path: PathBuf, args: crate::args::Args) -> slint::Timer {
        let crate::args::Args {
            palette,
            tab,
            dialog,
            cursor,
            slide_scope,
            loop_steps,
            theme_editor,
            bible,
            expand,
            select,
            panel,
            live,
            preview,
            import,
            menu,
            choose,
            drag,
            typed,
            wait,
            ..
        } = args;
        // The screenshot, half-second steps after start.
        let shot = 6 + wait * 2;
        let timer = slint::Timer::default();
        let weak = Rc::downgrade(window);
        let step = std::cell::Cell::new(0u32);
        timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(500),
            move || {
                opal_crash::guard(|| {
                    let Some(window) = weak.upgrade() else { return };
                    step.set(step.get() + 1);
                    match step.get() {
                        // Let the outputs open and the first frames arrive.
                        3 => {
                            if let Some(query) = &palette {
                                window.dev_palette(query);
                            }
                            if let Some(tab) = tab {
                                window.dev_editor_tab(tab);
                            }
                            if let Some(dialog) = &dialog {
                                window.dev_dialog(dialog);
                            }
                            if let Some(panel) = &panel {
                                window.dev_panel(panel);
                            }
                            if let Some(path) = &live {
                                window.dev_live(path);
                            }
                            if let Some(path) = &preview {
                                window.dev_preview(path);
                            }
                            if let Some(paths) = &import {
                                window.dev_import(paths);
                            }
                        }
                        4 => {
                            if let Some(cursor) = cursor {
                                window.dev_editor_cursor(cursor);
                            }
                            if let Some(scope) = slide_scope {
                                window.dev_slide_scope(scope);
                            }
                            if let Some(steps) = &loop_steps {
                                window.dev_loop(steps);
                            }
                            if let Some((page, shapes)) = &theme_editor {
                                window.dev_theme_editor(*page, shapes);
                            }
                            if let Some(reference) = &bible {
                                window.dev_bible(reference);
                            }
                            if let Some(row) = select {
                                window.dev_select(row);
                            }
                            if let Some(row) = expand {
                                window.dev_expand(row);
                            }
                        }
                        // After the library's tabs have searched. A window
                        // that isn't in front may not have drawn yet, and the
                        // library's table only exists once it has, so draw it
                        // first; then draw again for the menu that opens.
                        5 => {
                            if let Some(row) = menu {
                                let shown = window.window().window();
                                let _ = shown.take_snapshot();
                                window.dev_menu(panel.as_deref(), row, choose.unwrap_or(1));
                            }
                            for drag in &drag {
                                if let Some(text) = &drag.typed {
                                    window.dev_type(text);
                                } else if drag.hover {
                                    window.dev_hover(drag.points[0]);
                                } else {
                                    window.dev_drag(&drag.points, drag.drop, drag.right);
                                }
                            }
                            if let Some(text) = &typed {
                                window.dev_type(text);
                            }
                        }
                        // Waiting: drawn now and then meanwhile, as a window
                        // in front would be, so lists ask for their
                        // thumbnails and show them as they arrive.
                        n if n > 5 && n < shot && n % 2 == 0 => {
                            let import = window.import_song_window();
                            let guide = window.guide_window();
                            let _ = shown(&window, import.as_ref(), guide.as_ref()).take_snapshot();
                        }
                        n if n == shot && menu.is_some() => {
                            let _ = window.window().window().take_snapshot();
                        }
                        n if n == shot || n == shot + 1 => {
                            let import = window.import_song_window();
                            let guide = window.guide_window();
                            match save(shown(&window, import.as_ref(), guide.as_ref()), &path) {
                                Ok(()) => println!("saved {}", path.display()),
                                Err(error) => eprintln!("screenshot failed: {error}"),
                            }
                            let _ = slint::quit_event_loop();
                        }
                        _ => {}
                    }
                });
            },
        );
        timer
    }

    /// The window a screenshot is of: the Import song window, the user
    /// guide's or the editor window when one is open, or else the operator
    /// window.
    fn shown<'a>(
        window: &'a Operator,
        import: Option<&'a opal_ui::ImportSongWindow>,
        guide: Option<&'a opal_ui::GuideWindow>,
    ) -> &'a slint::Window {
        if let Some(import) = import {
            return import.window();
        }
        if let Some(guide) = guide {
            return guide.window();
        }
        window
            .editor_window()
            .map_or_else(|| window.window().window(), |e| e.window())
    }

    fn save(window: &slint::Window, path: &PathBuf) -> Result<(), Box<dyn std::error::Error>> {
        let pixels = window.take_snapshot()?;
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
}

/// Opens the library named on the command line, or else (unless this
/// computer's settings say to start empty) the last library and service.
/// A library that cannot be opened is reported, not fatal.
fn open_library(runtime: &tokio::runtime::Runtime, core: &CoreHandle, args: &Args) {
    if let Some(path) = &args.library {
        let path = path.to_string_lossy().into_owned();
        if let Err(error) = runtime.block_on(core.dispatch(OpenLibrary { path })) {
            eprintln!("opal-presenter: {error}");
        }
    } else if let Ok(settings) = runtime.block_on(core.ask(opal_api::GetSettings {}))
        && !settings.start_empty
        && let Some(path) = settings.last_library
    {
        // A library that has moved or been unplugged is simply not opened.
        let opened = runtime.block_on(core.dispatch(OpenLibrary { path }));
        if opened.is_ok()
            && args.service.is_none()
            && let Some(path) = settings.last_service
        {
            let _ = runtime.block_on(core.dispatch(opal_api::OpenService { path }));
        }
    }
    if let Some(path) = &args.service
        && let Err(error) =
            runtime.block_on(core.dispatch(opal_api::OpenService { path: path.clone() }))
    {
        eprintln!("opal-presenter: {error}");
    }
    // There is always a service: a new one when none was opened.
    let open = runtime
        .block_on(core.ask(opal_api::GetServiceState {}))
        .is_ok_and(|state| state.service.is_some());
    if !open {
        let _ = runtime.block_on(core.dispatch(opal_api::NewService {
            title: None,
            date: None,
        }));
    }
    // `ID@ENTRY` opens the words service entry ENTRY has of its own.
    if let Some(edit) = &args.edit {
        let (id, entry) = edit
            .split_once('@')
            .map_or((edit.clone(), None), |(id, entry)| {
                (id.to_owned(), Some(entry.to_owned()))
            });
        if let Err(error) = runtime.block_on(core.dispatch(OpenEditor { id, entry })) {
            eprintln!("opal-presenter: {error}");
        }
    }
}

/// Keeps this computer's settings (such as the CCLI licence number) in the
/// app's settings folder, the open service safe while it has unsaved
/// changes, and the CCLI usage log. `--no-save` keeps nothing, so a trial
/// run changes nothing for the next start.
fn with_settings(builder: CoreBuilder, args: &Args) -> CoreBuilder {
    if args.no_save {
        return builder;
    }
    let builder = match opal_dirs::config_dir() {
        Some(dir) => builder.settings_file(dir.join("settings.json")),
        None => builder,
    };
    // The open service is kept safe while it has unsaved changes, and
    // songs shown are logged for the CCLI report.
    let builder = match crash_dir(args) {
        Some(dir) => builder.crash_dir(dir),
        None => builder,
    };
    match opal_dirs::data_dir() {
        Some(dir) => builder
            .autosave_dir(dir.join("autosave"))
            .usage_log(dir.join("ccli-usage.jsonl"))
            .shared_looks_file(dir.join("shared-libraries.json")),
        None => builder,
    }
}

/// Where crash reports are kept: `crash-reports` in the data folder.
/// `--no-save` keeps none.
fn crash_dir(args: &Args) -> Option<std::path::PathBuf> {
    if args.no_save {
        return None;
    }
    opal_dirs::data_dir().map(|dir| dir.join("crash-reports"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operator_stays_in_front_of_windowed_outputs_only() {
        let opened = OutputEvent::Opened { size: (1, 1) };
        assert!(operator_stays_in_front(&opened, false));
        assert!(operator_stays_in_front(
            &OutputEvent::MonitorRestored,
            false
        ));
        // The main window moved onto the output's screen.
        assert!(operator_stays_in_front(
            &OutputEvent::CoversScreen(false),
            false
        ));
        assert!(!operator_stays_in_front(&opened, true));
        assert!(!operator_stays_in_front(&OutputEvent::Closed, false));
        assert!(!operator_stays_in_front(
            &OutputEvent::Resized { size: (1, 1) },
            false
        ));
    }
}
