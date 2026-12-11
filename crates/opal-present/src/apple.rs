//! Keynote and `PowerPoint` on macOS, through `AppleScript`.
//!
//! Each command is a short script run with `osascript`. The scripts are
//! built on every platform so they can be tested anywhere; only running
//! them needs macOS. The first time, macOS asks the user whether Opal may
//! control the app (Privacy & Security, then Automation); until they agree,
//! every script fails with error -1743.

use std::fmt::Write as _;

use opal_core::ports::{ShowPlace, ShowStep};

use crate::{App, ShowError};

/// Keynote's bundle ids: the current one first, then the one used up to
/// Keynote 13.
pub const KEYNOTE_IDS: [&str; 2] = ["com.apple.Keynote", "com.apple.iWork.Keynote"];
/// `PowerPoint`'s bundle id.
pub const POWERPOINT_ID: &str = "com.microsoft.Powerpoint";

/// `text` as an `AppleScript` string literal.
#[must_use]
pub fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The scripts for one app, by bundle id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scripts {
    app: App,
    id: String,
}

/// The lines that end every script that reports a place: the slide
/// showing, then the number of slides.
const KEYNOTE_PLACE: &str = "\treturn ((slide number of current slide of d) as text) & linefeed & ((count of slides of d) as text)\n";
const POWERPOINT_PLACE: &str = "\treturn ((current show position of v) as text) & linefeed & ((count of slides of p) as text)\n";

/// Takes the slide show `v` of the presentation `p` to slide `slideWanted`.
/// `PowerPoint` has no way to ask a running slide show for a slide by its
/// number, so this starts from the nearest of where it is, the first slide
/// and the last, and steps from there. A slide's animations each take a
/// step, so it steps until it arrives, with a limit in case it never does.
const POWERPOINT_GO_TO: &str = "\tset slideTotal to count of slides of p\n\
     \tset slideNow to current show position of v\n\
     \tset slideGap to slideWanted - slideNow\n\
     \tif slideGap < 0 then set slideGap to -slideGap\n\
     \tif slideWanted is not slideNow and (slideWanted - 1) < slideGap and (slideWanted - 1) ≤ (slideTotal - slideWanted) then\n\
     \t\tgo to first slide v\n\
     \telse if slideWanted is not slideNow and (slideTotal - slideWanted) < slideGap then\n\
     \t\tgo to last slide v\n\
     \tend if\n\
     \trepeat 500 times\n\
     \t\tset slideNow to current show position of v\n\
     \t\tif slideNow is slideWanted then exit repeat\n\
     \t\tif slideNow < slideWanted then\n\
     \t\t\tgo to next slide v\n\
     \t\telse\n\
     \t\t\tgo to previous slide v\n\
     \t\tend if\n\
     \tend repeat\n";

/// Sets `apart` to whether this computer has more than one display. It
/// goes first in a script, as `use` lines must.
const DISPLAYS_APART: &str = "use framework \"AppKit\"\n\
     use scripting additions\n\
     set apart to ((current application's NSScreen's screens()'s |count|()) > 1)\n";

impl Scripts {
    /// The scripts for `app`, installed with bundle id `id`.
    #[must_use]
    pub fn new(app: App, id: &str) -> Self {
        Self {
            app,
            id: id.to_owned(),
        }
    }

    fn tell(&self) -> String {
        format!("tell application id {}\n", quote(&self.id))
    }

    /// As [`Self::tell`], for a show that is under way: when the app has
    /// quit, the script answers that the show has ended instead of asking
    /// the app, which would start it again.
    fn tell_running(&self) -> String {
        format!(
            "if application id {} is not running then return \"ended\"\n{}",
            quote(&self.id),
            self.tell()
        )
    }

    /// Waits for the presentation called `name` to open (it was opened
    /// through Launch Services, which lets a sandboxed `PowerPoint` read
    /// it), saves it as a PDF at `out` (which must be there, empty, in a
    /// folder the app may write to), then closes it.
    #[must_use]
    pub fn export_opened_pdf(&self, name: &str, out: &str) -> String {
        format!(
            "set wanted to {name}\n{tell}\tset found to 0\n\trepeat 240 times\n\t\tset names to name of every presentation\n\t\trepeat with i from 1 to count of names\n\t\t\tif item i of names is wanted then set found to i\n\t\tend repeat\n\t\tif found > 0 then exit repeat\n\t\tdelay 0.5\n\tend repeat\n\tif found = 0 then error \"the presentation did not open\"\n\tset p to presentation found\n\twith timeout of 1200 seconds\n\t\tsave p in (POSIX file {out} as text) as save as PDF\n\tend timeout\n\tclose p saving no\nend tell\n",
            name = quote(name),
            tell = self.tell(),
            out = quote(out),
        )
    }

    /// Exports every slide of the file at `path` as a PNG into the folder
    /// `out` (perhaps in a folder of its own there), then closes it.
    #[must_use]
    pub fn export_pictures(&self, path: &str, out: &str) -> String {
        let mut script = format!("set f to POSIX file {}\n{}", quote(path), self.tell());
        match self.app {
            App::Keynote => {
                let _ = write!(
                    script,
                    "\tset d to open f\n\texport d to POSIX file {} as slide images with properties {{image format:PNG, skipped slides:false}}\n\tclose d saving no\n",
                    quote(out)
                );
            }
            App::PowerPoint => {
                let _ = write!(
                    script,
                    "\topen f\n\tset p to active presentation\n\tsave p in (POSIX file {} as text) as save as PNG\n\tclose p saving no\n",
                    quote(&format!("{out}/slides"))
                );
            }
        }
        script.push_str("end tell\n");
        script
    }

    /// Exports the file at `path` as a PDF at `out`, then closes it.
    /// `PowerPoint` saves only over a file that is there already, so `out`
    /// must exist (empty) first.
    #[must_use]
    pub fn export_pdf(&self, path: &str, out: &str) -> String {
        let mut script = format!("set f to POSIX file {}\n{}", quote(path), self.tell());
        match self.app {
            App::Keynote => {
                let _ = write!(
                    script,
                    "\tset d to open f\n\texport d to POSIX file {} as PDF\n\tclose d saving no\n",
                    quote(out)
                );
            }
            App::PowerPoint => {
                let _ = write!(
                    script,
                    "\topen f\n\tset p to active presentation\n\tsave p in (POSIX file {} as text) as save as PDF\n\tclose p saving no\n",
                    quote(out)
                );
            }
        }
        script.push_str("end tell\n");
        script
    }

    /// Opens the file in `PowerPoint` and chooses Slide Show › Set Up Show
    /// from its menus, through System Events (which needs the Accessibility
    /// permission). Keynote has no such window, so its script does nothing.
    #[must_use]
    pub fn set_up_show(&self, path: &str) -> String {
        if self.app == App::Keynote {
            return String::new();
        }
        format!(
            "set f to POSIX file {path}\n\
             {tell}\tactivate\n\topen f\nend tell\n\
             tell application \"System Events\"\n\
             \tset ppt to first process whose bundle identifier is {id}\n\
             \tset frontmost of ppt to true\n\
             \trepeat 50 times\n\
             \t\trepeat with label in {{\"Set Up Show…\", \"Set Up Show...\"}}\n\
             \t\t\ttry\n\
             \t\t\t\tclick menu item (label as text) of menu 1 of menu bar item \"Slide Show\" of menu bar 1 of ppt\n\
             \t\t\t\treturn \"ok\"\n\
             \t\t\tend try\n\
             \t\tend repeat\n\
             \t\tdelay 0.2\n\
             \tend repeat\n\
             end tell\n\
             error \"PowerPoint’s Slide Show menu has no Set Up Show\"\n",
            path = quote(path),
            tell = self.tell(),
            id = quote(&self.id),
        )
    }

    /// Opens the file and starts its slide show. Answers with the
    /// presentation's name, then its place. `PowerPoint` runs it with the
    /// slides' own timings as `settings` say.
    ///
    /// `PowerPoint` comes forward, and with one display its slide show
    /// covers that display. With more, a show without Presenter View would
    /// cover the main display (where Opal is) rather than the audience's, so
    /// it always runs with Presenter View, which puts the slides on the
    /// other display. Unless `settings` ask for Presenter View, Opal then
    /// comes back in front of it (see [`come_forward`]).
    #[must_use]
    pub fn open(&self, path: &str, settings: &opal_api::PresentationSettings) -> String {
        let mut script = format!("set f to POSIX file {}\n{}", quote(path), self.tell());
        match self.app {
            App::Keynote => {
                script.push_str(
                    "\tactivate\n\
                     \tset d to open f\n\
                     \tstart d from first slide of d\n\
                     \tdelay 0.2\n\
                     \tset n to name of d\n",
                );
                script.push_str(&KEYNOTE_PLACE.replace("return (", "return n & linefeed & ("));
            }
            App::PowerPoint => {
                script.insert_str(0, DISPLAYS_APART);
                let _ = write!(
                    script,
                    "\tactivate\n\
                     \topen f\n\
                     \tset p to active presentation\n\
                     \tset s to slide show settings of p\n\
                     \tset show with presenter of s to ({forward} or apart)\n\
                     \tset advance mode of s to {}\n\
                     \trun slide show s\n",
                    if settings.slide_timings {
                        "slide show advance use slide timings"
                    } else {
                        "slide show advance manual advance"
                    },
                    forward = settings.presenter_view,
                );
                script.push_str(
                    "\tdelay 0.2\n\
                     \tset v to slideshow view of slide show window of p\n\
                     \tset n to name of p\n",
                );
                script.push_str(&POWERPOINT_PLACE.replace("return (", "return n & linefeed & ("));
            }
        }
        script.push_str("end tell\n");
        script
    }

    /// Makes `step` in the presentation called `name`, then answers with
    /// its place. `None` just answers.
    #[must_use]
    pub fn step(&self, name: &str, step: Option<ShowStep>) -> String {
        let mut script = self.tell_running();
        match self.app {
            App::Keynote => {
                let _ = write!(
                    script,
                    "\tset d to document {}\n\
                     \tif not playing then return \"ended\"\n",
                    quote(name)
                );
                script.push_str(match step {
                    Some(ShowStep::Next) => "\tshow next\n",
                    Some(ShowStep::Previous) => "\tshow previous\n",
                    _ => "",
                });
                if let Some(ShowStep::Slide(slide)) = step {
                    let _ = writeln!(script, "\tstart d from slide {slide} of d");
                }
                if step.is_some() {
                    script.push_str("\tdelay 0.1\n");
                }
                script.push_str(KEYNOTE_PLACE);
            }
            App::PowerPoint => {
                let _ = write!(
                    script,
                    "\tset p to presentation {}\n\
                     \tset v to slideshow view of slide show window of p\n",
                    quote(name)
                );
                let _ = match step {
                    Some(ShowStep::Next) => writeln!(script, "\tgo to next slide v"),
                    Some(ShowStep::Previous) => writeln!(script, "\tgo to previous slide v"),
                    Some(ShowStep::Slide(slide)) => {
                        write!(script, "\tset slideWanted to {slide}\n{POWERPOINT_GO_TO}")
                    }
                    None => Ok(()),
                };
                script.push_str(POWERPOINT_PLACE);
            }
        }
        script.push_str("end tell\n");
        script
    }

    /// Ends the slide show of the presentation called `name`, if it is
    /// still showing.
    #[must_use]
    pub fn stop(&self, name: &str) -> String {
        let body = match self.app {
            App::Keynote => format!("\ttry\n\t\tstop document {}\n\tend try\n", quote(name)),
            App::PowerPoint => format!(
                "\ttry\n\t\texit slide show (slideshow view of slide show window of presentation {})\n\tend try\n",
                quote(name)
            ),
        };
        format!("{}{body}end tell\n", self.tell_running())
    }
}

/// What a failed script's error message means. `osascript` ends each with
/// the error number in brackets, such as `(-1743)`.
#[must_use]
pub fn error_of(stderr: &str) -> ShowError {
    let message = stderr.trim();
    let number = message
        .rsplit_once('(')
        .and_then(|(_, number)| number.strip_suffix(')'))
        .and_then(|number| number.parse::<i32>().ok());
    match number {
        // Not authorised to send Apple events.
        Some(-1743) => ShowError::NotAllowed,
        // The document or slide show window is gone, or the app quit.
        Some(-1728 | -1719 | -600 | -609) => ShowError::Ended,
        _ => {
            // "0:120: execution error: Keynote got an error: … (-10000)"
            let text = message
                .split_once("execution error: ")
                .map_or(message, |(_, text)| text);
            let text = text.rsplit_once(" (").map_or(text, |(text, _)| text).trim();
            ShowError::Failed(if text.is_empty() {
                "the app did not say why".into()
            } else {
                text.to_owned()
            })
        }
    }
}

/// Reads a script's answer: the place, or that the show has ended.
pub fn answer(out: &str) -> Result<ShowPlace, ShowError> {
    if out.trim() == "ended" {
        return Err(ShowError::Ended);
    }
    crate::parse_place(out.lines())
        .ok_or_else(|| ShowError::Failed(format!("the app answered `{}`", out.trim())))
}

/// Where the app is installed, by bundle id, if it is.
#[cfg(target_os = "macos")]
fn installed_id(app: App) -> Option<&'static str> {
    let ids: &[&'static str] = match app {
        App::Keynote => &KEYNOTE_IDS,
        App::PowerPoint => &[POWERPOINT_ID],
    };
    ids.iter().copied().find(|id| {
        // Spotlight knows every app; it says nothing if the app is missing.
        std::process::Command::new("mdfind")
            .arg(format!("kMDItemCFBundleIdentifier == '{id}'"))
            .output()
            .is_ok_and(|out| out.status.success() && !out.stdout.trim_ascii().is_empty())
    })
}

/// The scripts for `app` when it is installed.
#[cfg(target_os = "macos")]
#[must_use]
pub fn scripts_for(app: App) -> Option<Scripts> {
    installed_id(app).map(|id| Scripts::new(app, id))
}

/// Runs `script` with `osascript`, giving up after `limit`.
///
/// # Errors
///
/// When the script fails or takes too long.
#[cfg(target_os = "macos")]
pub fn run(script: &str, limit: std::time::Duration) -> Result<String, ShowError> {
    run_until(script, limit, &|| false)
}

/// Runs `script` as [`run`] does, ending it early once `stopped` says so.
///
/// # Errors
///
/// When the script fails, takes too long or is stopped.
#[cfg(target_os = "macos")]
pub fn run_until(
    script: &str,
    limit: std::time::Duration,
    stopped: &dyn Fn() -> bool,
) -> Result<String, ShowError> {
    use std::io::Read as _;
    let mut child = std::process::Command::new("osascript")
        .arg("-e")
        .arg(script)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| ShowError::Failed(format!("osascript did not run: {error}")))?;
    let started = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if stopped() => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(ShowError::Failed(crate::STOPPED.to_owned()));
            }
            Ok(None) if started.elapsed() < limit => {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            Ok(None) => {
                let _ = child.kill();
                return Err(ShowError::Failed("the app took too long".to_owned()));
            }
            Err(error) => return Err(ShowError::Failed(error.to_string())),
        }
    };
    let mut out = String::new();
    let mut err = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        let _ = stdout.read_to_string(&mut out);
    }
    if let Some(mut stderr) = child.stderr.take() {
        let _ = stderr.read_to_string(&mut err);
    }
    if status.success() {
        Ok(out)
    } else {
        Err(error_of(&err))
    }
}

/// Whether the app is installed.
#[cfg(target_os = "macos")]
#[must_use]
pub fn installed(app: App) -> bool {
    installed_id(app).is_some()
}

/// Drives Keynote or `PowerPoint` with `osascript`.
#[cfg(target_os = "macos")]
pub struct AppleDriver {
    app: App,
    scripts: Option<Scripts>,
    /// The open presentation's name, which later scripts use to find it.
    name: Option<String>,
}

#[cfg(target_os = "macos")]
impl AppleDriver {
    /// A driver for `app`. Nothing runs until a presentation is opened.
    #[must_use]
    pub fn new(app: App) -> Self {
        Self {
            app,
            scripts: None,
            name: None,
        }
    }

    fn run(script: &str) -> Result<String, ShowError> {
        let out = std::process::Command::new("osascript")
            .arg("-e")
            .arg(script)
            .output()
            .map_err(|error| ShowError::Failed(format!("osascript did not run: {error}")))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            Err(error_of(&String::from_utf8_lossy(&out.stderr)))
        }
    }

    fn scripted(&mut self, step: Option<ShowStep>) -> Result<ShowPlace, ShowError> {
        let (Some(scripts), Some(name)) = (&self.scripts, &self.name) else {
            return Err(ShowError::Ended);
        };
        answer(&Self::run(&scripts.step(name, step))?)
    }
}

/// Whether a slide show that Opal stands in front of is running.
#[cfg(target_os = "macos")]
static FORWARD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether Opal is handing the menu bar back to `PowerPoint` (see
/// [`became_active`]).
#[cfg(target_os = "macos")]
static HANDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// How long `PowerPoint` is given to take the menu bar before Opal comes
/// back in front of it.
#[cfg(target_os = "macos")]
const HAND_BACK: std::time::Duration = std::time::Duration::from_millis(300);

/// How long coming forward is given before Opal checks that it did.
#[cfg(target_os = "macos")]
const SETTLE: std::time::Duration = std::time::Duration::from_millis(700);

/// With more than one display, brings Opal back in front of `PowerPoint`,
/// whose slide show has just started, without taking the menu bar from it.
///
/// While `PowerPoint` owns the menu bar, macOS keeps the menu bar hidden on
/// every display, as a slide show needs. An ordinary app that came forward
/// would take the menu bar and macOS would draw it over the slides. An
/// accessory app has no menu bar of its own, so `PowerPoint` keeps it: Opal
/// is one while it is in front of the show. Its windows and shortcuts work
/// as before; its menus are away meanwhile.
///
/// An accessory app has no Dock icon and is not among the apps to switch
/// to, so Opal is one only while it is in front: when another app comes
/// forward Opal is an ordinary app again ([`resigned_active`]), to be found
/// in the Dock and the app switcher, and coming back it gives the menu bar
/// to `PowerPoint` once more ([`became_active`]). When the show stops, so
/// does all this ([`stand_back`]).
#[cfg(target_os = "macos")]
fn come_forward() {
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSScreen};
    dispatch2::DispatchQueue::main().exec_async(|| {
        let Some(main) = objc2::MainThreadMarker::new() else {
            return;
        };
        if NSScreen::screens(main).count() < 2 {
            return;
        }
        let app = NSApplication::sharedApplication(main);
        watch_activation();
        FORWARD.store(true, std::sync::atomic::Ordering::Relaxed);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        activate(&app);
        settle_soon();
    });
}

/// A moment from now, makes sure Opal is not left an accessory app behind
/// another: coming forward is only asked of the system, which may leave
/// the other app in front, and then nothing would tell Opal it had stepped
/// back, and it would have no Dock icon to come back by.
#[cfg(target_os = "macos")]
fn settle_soon() {
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
    std::thread::spawn(|| {
        std::thread::sleep(SETTLE);
        dispatch2::DispatchQueue::main().exec_async(|| {
            let Some(main) = objc2::MainThreadMarker::new() else {
                return;
            };
            let app = NSApplication::sharedApplication(main);
            if !app.isActive()
                && !HANDING.load(std::sync::atomic::Ordering::Relaxed)
                && app.activationPolicy() == NSApplicationActivationPolicy::Accessory
            {
                app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
            }
        });
    });
}

/// Has [`resigned_active`] and [`became_active`] called as Opal steps back
/// and comes forward, from now on.
#[cfg(target_os = "macos")]
#[allow(unsafe_code, reason = "AppKit's notifications are watched with blocks")]
fn watch_activation() {
    use objc2_app_kit::{
        NSApplicationDidBecomeActiveNotification, NSApplicationDidResignActiveNotification,
    };
    use objc2_foundation::{NSNotification, NSNotificationCenter};
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let centre = NSNotificationCenter::defaultCenter();
        let resigned =
            block2::RcBlock::new(|_: std::ptr::NonNull<NSNotification>| resigned_active());
        let became = block2::RcBlock::new(|_: std::ptr::NonNull<NSNotification>| became_active());
        // SAFETY: the names are AppKit's own, and the blocks, which take
        // the notification they are given and keep nothing, are called on
        // the main thread, where AppKit posts these. The observers stay
        // for as long as Opal runs.
        unsafe {
            std::mem::forget(centre.addObserverForName_object_queue_usingBlock(
                Some(NSApplicationDidResignActiveNotification),
                None,
                None,
                &resigned,
            ));
            std::mem::forget(centre.addObserverForName_object_queue_usingBlock(
                Some(NSApplicationDidBecomeActiveNotification),
                None,
                None,
                &became,
            ));
        }
    });
}

/// Another app has come forward during the show: Opal is an ordinary app
/// again, with its Dock icon and its place among the apps to switch to.
/// The menu bar is the other app's now, whatever Opal is.
#[cfg(target_os = "macos")]
fn resigned_active() {
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
    use std::sync::atomic::Ordering::Relaxed;
    if !FORWARD.load(Relaxed) || HANDING.load(Relaxed) {
        return;
    }
    if let Some(main) = objc2::MainThreadMarker::new() {
        NSApplication::sharedApplication(main)
            .setActivationPolicy(NSApplicationActivationPolicy::Regular);
    }
}

/// Opal has come forward again during the show, as an ordinary app, and
/// so has taken the menu bar, which macOS would draw over the slides. It
/// becomes an accessory app, lets `PowerPoint` come forward to take the
/// menu bar back, and then comes in front of it, as when the show began.
#[cfg(target_os = "macos")]
fn became_active() {
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationOptions, NSApplicationActivationPolicy,
        NSRunningApplication,
    };
    use std::sync::atomic::Ordering::Relaxed;
    if !FORWARD.load(Relaxed) || HANDING.load(Relaxed) {
        return;
    }
    let Some(main) = objc2::MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(main);
    if app.activationPolicy() != NSApplicationActivationPolicy::Regular {
        return;
    }
    let running = NSRunningApplication::runningApplicationsWithBundleIdentifier(
        &objc2_foundation::NSString::from_str(POWERPOINT_ID),
    );
    if running.count() == 0 {
        return;
    }
    HANDING.store(true, Relaxed);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    running
        .objectAtIndex(0)
        .activateWithOptions(NSApplicationActivationOptions::empty());
    std::thread::spawn(|| {
        std::thread::sleep(HAND_BACK);
        dispatch2::DispatchQueue::main().exec_async(|| {
            if FORWARD.load(Relaxed)
                && let Some(main) = objc2::MainThreadMarker::new()
            {
                activate(&NSApplication::sharedApplication(main));
            }
            HANDING.store(false, Relaxed);
            settle_soon();
        });
    });
}

/// Makes Opal an ordinary app again, with its menu bar and Dock icon, once
/// the slide show it came in front of has stopped. It stays in front if it
/// was.
#[cfg(target_os = "macos")]
fn stand_back() {
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
    if !FORWARD.swap(false, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    dispatch2::DispatchQueue::main().exec_async(|| {
        let Some(main) = objc2::MainThreadMarker::new() else {
            return;
        };
        let app = NSApplication::sharedApplication(main);
        if app.activationPolicy() == NSApplicationActivationPolicy::Accessory {
            app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
            activate(&app);
        }
    });
}

/// Brings Opal and its front window forward, for the keyboard to go to.
#[cfg(target_os = "macos")]
fn activate(app: &objc2_app_kit::NSApplication) {
    // The newer `activate` only asks, and the app in front may say no.
    #[allow(deprecated, reason = "the one call that always comes forward")]
    app.activateIgnoringOtherApps(true);
    // The window the operator last used, else any that can take the keys
    // (outputs, which have no title bar, can't).
    let window = app.mainWindow().or_else(|| {
        let windows = app.windows();
        (0..windows.count())
            .map(|at| windows.objectAtIndex(at))
            .find(|window| window.isVisible() && window.canBecomeMainWindow())
    });
    if let Some(window) = window {
        window.makeKeyAndOrderFront(None);
    }
}

/// However the show ends (stopped from Opal, closed in the app, or the app
/// quit), Opal gets its menu bar and Dock icon back.
#[cfg(target_os = "macos")]
impl Drop for AppleDriver {
    fn drop(&mut self) {
        stand_back();
    }
}

#[cfg(target_os = "macos")]
impl crate::Driver for AppleDriver {
    fn steps_to_slides(&self) -> bool {
        self.app == App::PowerPoint
    }

    fn open(
        &mut self,
        path: &std::path::Path,
        options: &opal_core::ports::ShowOptions,
    ) -> Result<ShowPlace, ShowError> {
        let id = installed_id(self.app)
            .ok_or_else(|| ShowError::Failed(format!("{} is not installed", self.app.name())))?;
        let scripts = Scripts::new(self.app, id);
        let out = Self::run(&scripts.open(&path.to_string_lossy(), &options.settings))?;
        let (name, rest) = out
            .split_once('\n')
            .ok_or_else(|| ShowError::Failed(format!("the app answered `{}`", out.trim())))?;
        let place = answer(rest)?;
        self.name = Some(name.to_owned());
        self.scripts = Some(scripts);
        if self.app == App::PowerPoint && !options.settings.presenter_view {
            come_forward();
        }
        Ok(place)
    }

    fn step(&mut self, step: ShowStep) -> Result<ShowPlace, ShowError> {
        self.scripted(Some(step))
    }

    fn place(&mut self) -> Result<ShowPlace, ShowError> {
        self.scripted(None)
    }

    fn stop(&mut self) {
        if let (Some(scripts), Some(name)) = (&self.scripts, self.name.take()) {
            let _ = Self::run(&scripts.stop(&name));
        }
        stand_back();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shows a real presentation in `PowerPoint` for a moment and says
    /// which app is in front while it shows:
    /// `OPAL_TEST_PRESENTATION=/path/to/talk.pptx cargo test -p
    /// opal-present -- --ignored --nocapture shows_a_real_presentation`.
    /// With two displays that is the app the test was run from, not
    /// `PowerPoint`, whose slides are on the other display.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "starts a PowerPoint slide show"]
    fn shows_a_real_presentation() {
        use crate::Driver;
        let Some(file) = std::env::var_os("OPAL_TEST_PRESENTATION") else {
            eprintln!("SKIPPED: OPAL_TEST_PRESENTATION is not set");
            return;
        };
        let mut driver = AppleDriver::new(App::PowerPoint);
        let place = driver
            .open(
                std::path::Path::new(&file),
                &opal_core::ports::ShowOptions::default(),
            )
            .unwrap();
        std::thread::sleep(std::time::Duration::from_secs(2));
        let front = std::process::Command::new("sh")
            .args(["-c", "lsappinfo info -only name $(lsappinfo front)"])
            .output()
            .unwrap();
        let last = driver.step(ShowStep::Slide(place.count)).unwrap();
        assert_eq!(last.slide, place.count);
        let second = driver.step(ShowStep::Slide(2.min(place.count))).unwrap();
        assert_eq!(second.slide, 2.min(place.count));
        let next = driver.step(ShowStep::Next);
        driver.stop();
        eprintln!(
            "opened at {place:?}; next {next:?}; in front: {}",
            String::from_utf8_lossy(&front.stdout)
                .lines()
                .next()
                .unwrap_or_default()
        );
    }

    #[test]
    fn quotes_strings() {
        assert_eq!(quote("plain"), "\"plain\"");
        assert_eq!(
            quote(r#"/Talks/"Easter" \ 2026.key"#),
            r#""/Talks/\"Easter\" \\ 2026.key""#
        );
    }

    #[test]
    fn keynote_scripts() {
        let keynote = Scripts::new(App::Keynote, KEYNOTE_IDS[0]);
        assert_eq!(
            keynote.open(
                "/Talks/Easter.key",
                &opal_api::PresentationSettings::default()
            ),
            "set f to POSIX file \"/Talks/Easter.key\"\n\
             tell application id \"com.apple.Keynote\"\n\
             \tactivate\n\
             \tset d to open f\n\
             \tstart d from first slide of d\n\
             \tdelay 0.2\n\
             \tset n to name of d\n\
             \treturn n & linefeed & ((slide number of current slide of d) as text) & linefeed & ((count of slides of d) as text)\n\
             end tell\n"
        );
        let next = keynote.step("Easter", Some(ShowStep::Next));
        assert!(next.contains("set d to document \"Easter\"\n"));
        assert!(next.contains("\tif not playing then return \"ended\"\n\tshow next\n"));
        assert!(
            keynote
                .step("Easter", Some(ShowStep::Slide(4)))
                .contains("\tstart d from slide 4 of d\n")
        );
        let look = keynote.step("Easter", None);
        assert!(!look.contains("show next") && !look.contains("delay"));
        assert_eq!(
            keynote.stop("Easter"),
            "if application id \"com.apple.Keynote\" is not running then return \"ended\"\n\
             tell application id \"com.apple.Keynote\"\n\ttry\n\t\tstop document \"Easter\"\n\tend try\nend tell\n"
        );
        // A show whose app has quit has ended: asking the app would start
        // it again.
        assert!(look.starts_with(
            "if application id \"com.apple.Keynote\" is not running then return \"ended\"\n"
        ));
    }

    #[test]
    fn powerpoint_scripts() {
        let powerpoint = Scripts::new(App::PowerPoint, POWERPOINT_ID);
        let open = powerpoint.open(
            "/Talks/Easter.pptx",
            &opal_api::PresentationSettings::default(),
        );
        assert!(open.contains("tell application id \"com.microsoft.Powerpoint\"\n"));
        // The slides go on the other display when there is one.
        assert!(open.starts_with("use framework \"AppKit\"\n"));
        assert!(open.contains("\tset show with presenter of s to (false or apart)\n"));
        assert!(open.contains("\tset advance mode of s to slide show advance manual advance\n"));
        assert!(open.contains("\trun slide show s\n"));
        let timed = powerpoint.open(
            "/Talks/Easter.pptx",
            &opal_api::PresentationSettings {
                slide_timings: true,
                presenter_view: true,
                ..Default::default()
            },
        );
        assert!(timed.contains("\tset show with presenter of s to (true or apart)\n"));
        assert!(
            timed.contains("\tset advance mode of s to slide show advance use slide timings\n")
        );
        assert!(
            powerpoint
                .export_pdf("/Talks/Easter.pptx", "/tmp/out.pdf")
                .contains("\tsave p in (POSIX file \"/tmp/out.pdf\" as text) as save as PDF\n")
        );
        let setup = powerpoint.set_up_show("/Talks/Easter.pptx");
        assert!(
            setup.contains("first process whose bundle identifier is \"com.microsoft.Powerpoint\"")
        );
        assert!(setup.contains("menu bar item \"Slide Show\""));
        assert!(open.contains("\treturn n & linefeed & ((current show position of v) as text)"));
        let step = |step| powerpoint.step("Easter.pptx", Some(step));
        assert!(step(ShowStep::Next).contains("\tgo to next slide v\n"));
        assert!(step(ShowStep::Previous).contains("\tgo to previous slide v\n"));
        // PowerPoint can't be asked for a slide by number, so it steps there.
        let jump = step(ShowStep::Slide(7));
        assert!(jump.contains("\tset slideWanted to 7\n"));
        assert!(jump.contains("\t\tif slideNow is slideWanted then exit repeat\n"));
        assert!(!jump.contains("go to slide v number"));
        assert!(
            powerpoint
                .step("Easter.pptx", None)
                .contains("set p to presentation \"Easter.pptx\"")
        );
        assert!(powerpoint.stop("Easter.pptx").contains("exit slide show"));
    }

    #[test]
    fn reads_errors() {
        assert_eq!(
            error_of(
                "0:52: execution error: Not authorized to send Apple events to Keynote. (-1743)\n"
            ),
            ShowError::NotAllowed
        );
        assert_eq!(
            error_of(
                "120:160: execution error: Microsoft PowerPoint got an error: Can’t get slide show window of presentation \"Easter.pptx\". (-1728)"
            ),
            ShowError::Ended
        );
        assert_eq!(
            error_of(
                "0:80: execution error: Keynote got an error: The document “x.key” could not be opened. (-10000)"
            ),
            ShowError::Failed(
                "Keynote got an error: The document “x.key” could not be opened.".into()
            )
        );
        assert_eq!(
            error_of(""),
            ShowError::Failed("the app did not say why".into())
        );
    }

    /// Writes every script to `OPAL_SCRIPTS_DIR`, so they can be checked
    /// with `osacompile` against the installed apps' dictionaries.
    #[test]
    #[ignore = "writes files for a manual check"]
    fn write_scripts() {
        let dir = std::path::PathBuf::from(std::env::var("OPAL_SCRIPTS_DIR").unwrap());
        for (app, id, name) in [
            (App::Keynote, KEYNOTE_IDS[0], "keynote"),
            (App::PowerPoint, POWERPOINT_ID, "powerpoint"),
        ] {
            let scripts = Scripts::new(app, id);
            let all = [
                (
                    "open",
                    scripts.open(
                        "/tmp/a \"b\".key",
                        &opal_api::PresentationSettings::default(),
                    ),
                ),
                ("next", scripts.step("a", Some(ShowStep::Next))),
                ("previous", scripts.step("a", Some(ShowStep::Previous))),
                ("slide", scripts.step("a", Some(ShowStep::Slide(3)))),
                ("place", scripts.step("a", None)),
                ("stop", scripts.stop("a")),
                (
                    "export",
                    scripts.export_pictures("/tmp/a \"b\".key", "/tmp/out"),
                ),
                ("pdf", scripts.export_pdf("/tmp/a.key", "/tmp/out.pdf")),
                ("setup", scripts.set_up_show("/tmp/a.pptx")),
            ];
            for (step, script) in all {
                std::fs::write(dir.join(format!("{name}-{step}.applescript")), script).unwrap();
            }
        }
    }

    #[test]
    fn reads_answers() {
        assert_eq!(answer("2\n9\n"), Ok(ShowPlace { slide: 2, count: 9 }));
        assert_eq!(answer("ended\n"), Err(ShowError::Ended));
        assert!(matches!(answer("what"), Err(ShowError::Failed(_))));
    }
}
