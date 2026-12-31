//! Opens one or two outputs and drives them from the keyboard.
//!
//! ```text
//! cargo run --release -p opal-output --example two-outputs -- --help
//! ```
//!
//! This is a developer tool for the manual output tests in
//! `docs/testing/outputs.md`, so its text is not translated.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::too_many_lines,
    missing_docs,
    reason = "example code"
)]

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use opal_output::{
    OutputConfig, OutputEvent, OutputId, OutputKey, OutputStatus, OutputSystem, Placement,
    SCREENSHOT_TIMEOUT,
};
use opal_render::{Gpu, Slide, Transition, TransitionKind, VideoFrames};
use opal_ui::wgpu_bridge::{self, WgpuContext};
use slint::ComponentHandle;

const HELP: &str = "\
two-outputs: open outputs and drive them from the keyboard

Usage:
  cargo run --release -p opal-output --example two-outputs -- [options]

Options:
  --list              print the monitors and quit
  --monitor N         put an output on monitor N, covering it (give twice for
                      two outputs); without this, two ordinary windows open
  --one               open only one output
  --fade MS           cross-fade and blank duration (default 500)
  --transition NAME   how slides change: cut, fade, blur-in, drop-in, rise,
                      film-dissolve, fade-and-scale, split-out, split-in,
                      slide-left (-right, -up, -down), cover- or uncover-
                      with a direction, or another kind and its way (such as
                      clock, circle-out or blinds-vertical)
                      (default fade)
  --no-video          no background video (default: a moving test pattern)
  --video PATH        loop this video file instead (needs --features video)
  --auto-advance S    step to the next slide every S seconds
  --seconds N         quit after N seconds
  --shots DIR         where screenshots go (default: the current folder)
  --shoot-at S        take screenshots S seconds after starting (repeatable)
  --blank-at S        toggle blank S seconds after starting (repeatable)
  --freeze-at S       freeze the interface thread for 5 s, S seconds after
                      starting (repeatable)

Keys (in an output window):
  Right, Space, Page Down   next slide
  Left, Page Up             previous slide
  B                         blank to black, and back
  S                         screenshot every output to PNG
  F                         freeze this (interface) thread for 5 s, to show
                            that outputs keep running
  T                         print frame timing so far
  Esc, Q                    quit (prints frame timing)
";

/// Public-domain hymn verses, plus one long slide to show shrinking to fit.
const SLIDES: &[&str] = &[
    "Amazing grace, how sweet the sound\nThat saved a wretch like me\nI once was lost, but now am found\nWas blind, but now I see",
    "'Twas grace that taught my heart to fear\nAnd grace my fears relieved\nHow precious did that grace appear\nThe hour I first believed",
    "Holy, holy, holy! Lord God Almighty!\nEarly in the morning our song shall rise to thee\nHoly, holy, holy! merciful and mighty!\nGod in three persons, blessed Trinity!",
    "Through many dangers, toils and snares\nI have already come\n'Tis grace hath brought me safe thus far\nAnd grace will lead me home\nThe Lord has promised good to me\nHis word my hope secures\nHe will my shield and portion be\nAs long as life endures",
];

slint::slint! {
    #[edition = "1.19"]
    import { Button, VerticalBox, HorizontalBox } from "std-widgets.slint";
    export component ControlWindow inherits Window {
        title: "Opal outputs";
        preferred-width: 560px;
        in property <string> status;
        in property <string> timing;
        callback previous();
        callback next();
        callback blank();
        callback screenshot();
        callback freeze();
        VerticalBox {
            Text { text: root.status; wrap: word-wrap; }
            HorizontalBox {
                Button { text: "Previous"; clicked => { root.previous(); } }
                Button { text: "Next"; clicked => { root.next(); } }
                Button { text: "Blank"; clicked => { root.blank(); } }
                Button { text: "Screenshot"; clicked => { root.screenshot(); } }
                Button { text: "Freeze 5 s"; clicked => { root.freeze(); } }
            }
            Text { text: root.timing; font-family: "Menlo"; font-size: 11px; wrap: word-wrap; }
            Text { text: "Keys in an output window: arrows step, B blanks, S screenshots, F freezes, T prints timing, Esc quits."; wrap: word-wrap; color: #888; }
        }
    }
}

#[derive(Default)]
struct Args {
    list: bool,
    monitors: Vec<usize>,
    one: bool,
    fade: Option<u64>,
    transition: Option<TransitionKind>,
    no_video: bool,
    video: Option<String>,
    auto_advance: Option<f64>,
    seconds: Option<f64>,
    shots: Option<PathBuf>,
    shoot_at: Vec<f64>,
    freeze_at: Vec<f64>,
    blank_at: Vec<f64>,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--list" => args.list = true,
            "--monitor" => args
                .monitors
                .push(value()?.parse().map_err(|_| "bad --monitor")?),
            "--one" => args.one = true,
            "--fade" => args.fade = Some(value()?.parse().map_err(|_| "bad --fade")?),
            "--transition" => {
                args.transition =
                    Some(TransitionKind::from_name(&value()?).ok_or("bad --transition")?);
            }
            "--no-video" => args.no_video = true,
            "--video" => args.video = Some(value()?),
            "--auto-advance" => {
                args.auto_advance = Some(value()?.parse().map_err(|_| "bad --auto-advance")?);
            }
            "--seconds" => args.seconds = Some(value()?.parse().map_err(|_| "bad --seconds")?),
            "--shots" => args.shots = Some(PathBuf::from(value()?)),
            "--shoot-at" => args
                .shoot_at
                .push(value()?.parse().map_err(|_| "bad --shoot-at")?),
            "--blank-at" => args
                .blank_at
                .push(value()?.parse().map_err(|_| "bad --blank-at")?),
            "--freeze-at" => args
                .freeze_at
                .push(value()?.parse().map_err(|_| "bad --freeze-at")?),
            "--help" | "-h" => {
                print!("{HELP}");
                std::process::exit(0);
            }
            other => return Err(format!("unknown option {other}\n\n{HELP}")),
        }
    }
    Ok(args)
}

struct State {
    system: OutputSystem,
    outputs: Vec<(OutputId, String)>,
    slide: usize,
    blanked: bool,
    shots: PathBuf,
    started: Instant,
    ui: Option<slint::Weak<ControlWindow>>,
}

impl State {
    fn show(&mut self, index: usize) {
        self.slide = index % SLIDES.len();
        let slide = Arc::new(Slide::from_text(SLIDES[self.slide]));
        for (id, _) in &self.outputs {
            let _ = self.system.show_shared_slide(*id, Some(slide.clone()));
        }
        self.refresh_status();
    }

    fn step(&mut self, forward: bool) {
        let next = if forward {
            self.slide + 1
        } else {
            self.slide + SLIDES.len() - 1
        };
        self.show(next);
    }

    fn toggle_blank(&mut self) {
        self.blanked = !self.blanked;
        for (id, _) in &self.outputs {
            let _ = self.system.blank(*id, self.blanked);
        }
        self.refresh_status();
    }

    fn screenshot(&self) {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        for (id, name) in self.outputs.clone() {
            let system = self.system.clone();
            let path = self.shots.join(format!("opal-{name}-{stamp}.png"));
            // Off the interface thread: the screenshot waits for the render
            // thread's next frame.
            std::thread::spawn(
                move || match system.screenshot_png(id, SCREENSHOT_TIMEOUT) {
                    Ok(png) => match std::fs::write(&path, png) {
                        Ok(()) => println!("[{name}] screenshot written to {}", path.display()),
                        Err(error) => eprintln!("[{name}] {}: {error}", path.display()),
                    },
                    Err(error) => eprintln!("[{name}] screenshot failed: {error}"),
                },
            );
        }
    }

    /// Blocks this thread, which runs the event loop and the interface, to
    /// show that outputs keep presenting without it.
    fn freeze(&self) {
        let before: Vec<u64> = self
            .outputs
            .iter()
            .map(|(id, _)| self.system.stats(*id).map_or(0, |s| s.frames))
            .collect();
        println!("Freezing the interface thread for 5 s...");
        let start = Instant::now();
        std::thread::sleep(Duration::from_secs(5));
        let elapsed = start.elapsed().as_secs_f64();
        for ((id, name), before) in self.outputs.iter().zip(before) {
            let Some(stats) = self.system.stats(*id) else {
                continue;
            };
            let frames = stats.frames - before;
            println!(
                "[{name}] presented {frames} frames while the interface was frozen ({:.1} fps; the display runs at {:.0} Hz)",
                frames as f64 / elapsed,
                stats.refresh_hz
            );
        }
    }

    fn timing_lines(&self) -> String {
        self.outputs
            .iter()
            .filter_map(|(id, name)| {
                self.system
                    .stats(*id)
                    .map(|stats| format!("{name}: {}", stats.short_line(240)))
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn print_report(&self) {
        println!(
            "== opal-output frame timing after {:.1} s ==",
            self.started.elapsed().as_secs_f64()
        );
        for (id, name) in &self.outputs {
            if let Some(stats) = self.system.stats(*id) {
                print!("{}", stats.report(name));
            }
        }
    }

    fn refresh_status(&self) {
        let Some(ui) = self.ui.as_ref().and_then(slint::Weak::upgrade) else {
            return;
        };
        let outputs: Vec<String> = self
            .outputs
            .iter()
            .map(|(id, name)| match self.system.status(*id) {
                Some(OutputStatus::Open { size }) => format!("{name} {}×{}", size.0, size.1),
                Some(OutputStatus::Failed(error)) => format!("{name} failed: {error}"),
                Some(other) => format!("{name} {other:?}"),
                None => format!("{name} closed"),
            })
            .collect();
        ui.set_status(
            format!(
                "Slide {} of {}{} | {}",
                self.slide + 1,
                SLIDES.len(),
                if self.blanked { " (blanked)" } else { "" },
                outputs.join(", ")
            )
            .into(),
        );
    }
}

fn main() {
    let args = match parse_args() {
        Ok(args) => args,
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(2);
        }
    };
    if let Err(error) = run(&args) {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}

fn run(args: &Args) -> Result<(), String> {
    let gpu = Gpu::new().map_err(|e| e.to_string())?;
    println!("GPU: {}", gpu.describe());
    let system = OutputSystem::new(gpu.clone()).map_err(|e| e.to_string())?;
    let state = Rc::new(RefCell::new(State {
        system: system.clone(),
        outputs: Vec::new(),
        slide: 0,
        blanked: false,
        shots: args.shots.clone().unwrap_or_else(|| PathBuf::from(".")),
        started: Instant::now(),
        ui: None,
    }));

    let hooks = {
        let state = state.clone();
        system.bridge_hooks(move |id, event| {
            let name = state
                .borrow()
                .outputs
                .iter()
                .find(|(i, _)| *i == id)
                .map_or_else(|| id.to_string(), |(_, n)| n.clone());
            match event {
                OutputEvent::Opened { size } => {
                    println!("[{name}] open at {}×{}", size.0, size.1);
                    state.borrow().refresh_status();
                }
                OutputEvent::Failed(error) => {
                    eprintln!("[{name}] could not open: {error}");
                    state.borrow().refresh_status();
                }
                OutputEvent::Resized { .. } | OutputEvent::Closed => {
                    state.borrow().refresh_status();
                }
                OutputEvent::MonitorLost => {
                    println!("[{name}] its monitor was disconnected; hidden until it returns");
                    state.borrow().refresh_status();
                }
                OutputEvent::MonitorRestored => {
                    println!("[{name}] its monitor is back");
                    state.borrow().refresh_status();
                }
                OutputEvent::CoversScreen(covers) => {
                    println!("[{name}] covers its screen: {covers}");
                    state.borrow().refresh_status();
                }
                OutputEvent::CloseRequested => {
                    let _ = slint::quit_event_loop();
                }
                OutputEvent::Key(key) => match key {
                    OutputKey::ArrowRight | OutputKey::Space | OutputKey::PageDown => {
                        state.borrow_mut().step(true);
                    }
                    OutputKey::ArrowLeft | OutputKey::PageUp => state.borrow_mut().step(false),
                    OutputKey::Escape => {
                        let _ = slint::quit_event_loop();
                    }
                    OutputKey::Character(c) => match c.as_str() {
                        "b" => state.borrow_mut().toggle_blank(),
                        "s" => state.borrow().screenshot(),
                        "f" => state.borrow().freeze(),
                        "t" => state.borrow().print_report(),
                        "q" => {
                            let _ = slint::quit_event_loop();
                        }
                        _ => {}
                    },
                    _ => {}
                },
            }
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
    )
    .map_err(|e| format!("Slint backend: {e}"))?;

    if args.list {
        let lister = system.clone();
        slint::Timer::single_shot(Duration::from_millis(50), move || {
            for monitor in lister.monitors() {
                println!(
                    "monitor {}: {} at ({}, {}), {}×{} pixels, scale {}, {}{}",
                    monitor.index,
                    monitor.name.as_deref().unwrap_or("(no name)"),
                    monitor.position.0,
                    monitor.position.1,
                    monitor.size.0,
                    monitor.size.1,
                    monitor.scale_factor,
                    monitor
                        .refresh_hz
                        .map_or_else(|| "refresh rate unknown".into(), |hz| format!("{hz:.2} Hz")),
                    if monitor.is_primary {
                        ", main display"
                    } else {
                        ""
                    }
                );
            }
            let _ = slint::quit_event_loop();
        });
        // The event loop needs a window to start on some platforms.
        let ui = ControlWindow::new().map_err(|e| e.to_string())?;
        ui.show().map_err(|e| e.to_string())?;
        slint::run_event_loop_until_quit().map_err(|e| e.to_string())?;
        let _ = system.shutdown();
        return Ok(());
    }

    // Outputs: on the chosen monitors, or a 16:9 and a 4:3 window.
    let count = if args.one { 1 } else { 2 };
    let placements: Vec<Placement> = if args.monitors.is_empty() {
        [
            ((960.0, 540.0), (40.0, 80.0)),
            ((720.0, 540.0), (1040.0, 80.0)),
        ]
        .into_iter()
        .take(count)
        .map(|(size, position)| Placement::Window {
            size,
            position: Some(position),
        })
        .collect()
    } else {
        args.monitors
            .iter()
            .take(count)
            .map(|&index| Placement::Monitor(index))
            .collect()
    };

    let video = Arc::new(VideoFrames::new(&gpu));
    let _video_source = start_video(args, &video)?;
    {
        let mut state = state.borrow_mut();
        for (i, placement) in placements.into_iter().enumerate() {
            let name = format!("output-{}", i + 1);
            let id = system.open(OutputConfig {
                title: format!("{name} – Opal Presenter"),
                placement,
            });
            let fade = Duration::from_millis(args.fade.unwrap_or(500));
            let kind = args.transition.unwrap_or_default();
            let _ = system.set_transition(id, Transition::new(kind, fade));
            if !args.no_video {
                let _ = system.set_video(id, Some(video.clone()));
            }
            state.outputs.push((id, name));
        }
        state.show(0);
    }

    let ui = ControlWindow::new().map_err(|e| e.to_string())?;
    state.borrow_mut().ui = Some(ui.as_weak());
    {
        let s = state.clone();
        ui.on_next(move || s.borrow_mut().step(true));
        let s = state.clone();
        ui.on_previous(move || s.borrow_mut().step(false));
        let s = state.clone();
        ui.on_blank(move || s.borrow_mut().toggle_blank());
        let s = state.clone();
        ui.on_screenshot(move || s.borrow().screenshot());
        let s = state.clone();
        ui.on_freeze(move || s.borrow().freeze());
    }
    let timing_timer = slint::Timer::default();
    {
        let state = state.clone();
        let weak = ui.as_weak();
        timing_timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(500),
            move || {
                if let Some(ui) = weak.upgrade() {
                    let text = state.borrow().timing_lines();
                    ui.set_timing(text.into());
                }
            },
        );
    }
    let advance_timer = slint::Timer::default();
    if let Some(seconds) = args.auto_advance {
        let state = state.clone();
        advance_timer.start(
            slint::TimerMode::Repeated,
            Duration::from_secs_f64(seconds),
            move || state.borrow_mut().step(true),
        );
    }
    for &at in &args.shoot_at {
        let state = state.clone();
        slint::Timer::single_shot(Duration::from_secs_f64(at), move || {
            state.borrow().screenshot();
        });
    }
    for &at in &args.blank_at {
        let state = state.clone();
        slint::Timer::single_shot(Duration::from_secs_f64(at), move || {
            state.borrow_mut().toggle_blank();
        });
    }
    for &at in &args.freeze_at {
        let state = state.clone();
        slint::Timer::single_shot(Duration::from_secs_f64(at), move || {
            state.borrow().freeze();
        });
    }
    if let Some(seconds) = args.seconds {
        slint::Timer::single_shot(Duration::from_secs_f64(seconds), || {
            let _ = slint::quit_event_loop();
        });
    }

    ui.show().map_err(|e| e.to_string())?;
    state.borrow().refresh_status();
    slint::run_event_loop_until_quit().map_err(|e| e.to_string())?;
    drop(ui);
    state.borrow().print_report();
    println!(
        "video: {} frames uploaded, {:.3} ms CPU per upload",
        video.frames_uploaded(),
        video.mean_upload_ms()
    );
    let _ = system.shutdown();
    Ok(())
}

#[cfg(feature = "video")]
fn start_video(
    args: &Args,
    video: &Arc<VideoFrames>,
) -> Result<Option<opal_media::VideoSource>, String> {
    if args.no_video {
        return Ok(None);
    }
    if let Some(path) = &args.video {
        let uri = opal_media::gst::uri_for(path)?;
        println!("video: {uri}");
        return opal_media::gst::play_looping(video.clone(), &uri).map(Some);
    }
    opal_media::VideoSource::test_pattern(video.clone(), 1280, 720)
        .map(Some)
        .map_err(|e| e.to_string())
}

#[cfg(not(feature = "video"))]
fn start_video(
    args: &Args,
    video: &Arc<VideoFrames>,
) -> Result<Option<opal_media::VideoSource>, String> {
    if args.no_video {
        return Ok(None);
    }
    if args.video.is_some() {
        eprintln!("video: built without the `video` feature, so showing the test pattern");
    }
    opal_media::VideoSource::test_pattern(video.clone(), 1280, 720)
        .map(Some)
        .map_err(|e| e.to_string())
}
