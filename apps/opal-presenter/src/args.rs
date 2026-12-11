//! Command-line options.
//!
//! These are for developers, testers and scripted checks, so their text is
//! not translated.

use std::path::PathBuf;

pub const HELP: &str = "\
opal-presenter: the Opal Presenter desktop application

Usage:
  opal-presenter [options]

Options:
  --window             show the main output in an ordinary window, even with
                       more than one screen
  --monitor N          put the main output on monitor N (0 is the first);
                       without this, it goes on the first screen that is not
                       the main display, or in a window if there is only one
  --output-size WxH    the output window's size in logical pixels when it is
                       an ordinary window (default 960x540)
  --sample             load the sample slides at start
  --no-save            neither read nor write saved panel layouts, settings
                       or the autosaved service
  --library FOLDER     open the library in FOLDER at start
  --theme light|dark   force a colour scheme (default: follow the system)
  --size WxH           the operator window's starting size (and the
                       editor window's, with --edit)
  --headless           run without windows: the core, the MCP server and a
                       windowless main output (for scripted checks)
  --headless-size WxH  the windowless output's size (default 1920x1080)
  --shot FILE.png      save a screenshot of the operator window (or of the
                       editor window, with --edit, or of the user guide's
                       window while it is open) after a few seconds,
                       then quit
  --palette TEXT       with --shot: open the command palette with TEXT typed
                       (`>` presses Return, `|` opens the palette again)
  --edit ID[@ENTRY]    open the library item ID in the editor at start (with
                       @ENTRY, the open service entry's own words)
  --service FILE       open the service file FILE at start
  --tab N              with --shot: show the editor's tab N (0 is Details)
  --cursor N           with --shot: put the editor's cursor at byte N of the
                       words, to show what follows the cursor
  --loop STEPS         with --shot and --edit on a loop: steps in the loop
                       editor, split by ; (pick:N, toggle:N, extend:N,
                       all, defaults, peek:N, time:N, transition:N, add,
                       search:TEXT, focus)
  --slide-scope N      with --shot and --edit: the slide properties change
                       the slide (0), its section (1) or every slide (2)
  --theme-editor T[,S] with --shot and --edit on a theme: show the
                       theme editor's ribbon tab T (0 Home, 1 Insert,
                       2 Design, 3 Transitions, 4 Layout, 5 Bible,
                       6 Song) with the screen
                       shapes S beside 16:9 (such as 4:3+9:16), the last
                       shown large
  --dialog NAME        with --shot: open a dialog (conflicts, pack, print…), or
                       bible-name:FILE to name a Bible file, pack:FILE to
                       look in a pack, pack-import:FILE to import it or
                       settings:N for Settings on page N, properties:N
                       for service row N's properties, service-details for
                       Service properties, new-loop for the Service panel's
                       + › Loop, or new:KIND for a
                       new library item as the New menu makes it (such as
                       new:countdown), or status-menu:PART for a status
                       bar part's menu (such as status-menu:library)
  --bible REFERENCE    with --shot: type REFERENCE in the Bible panel
  --panel NAME         with --shot: bring panel NAME (such as themes) forward
  --live FILE          with --shot: put the item in FILE live
  --preview FILE       with --shot: put the item in FILE in Preview
  --import FILES       with --shot: add presentation files (separated by ;)
                       to the library, showing their progress
  --expand N           with --shot: show the slides of service row N
  --select N           with --shot: choose service row N and show its details
  --type TEXT          with --shot: after any drags, type TEXT into whatever
                       has the keyboard (`\n` presses Return)
  --menu N             with --shot: open the item menu of library row N (in
                       the library tab named by --panel, or Songs)
  --choose N           with --menu: choose N rows, from its row on, as Shift-click
                       does; 0 renames the row in place instead of opening
                       its menu
  --drag X,Y>X,Y…      with --shot: press the mouse at the first point and drag
                       through the others (window coordinates, logical
                       pixels), holding it there for the shot; end with !
                       to drop; several, separated by ;, run in turn (a
                       drag of a pixel that drops is a click; R before a
                       single point right-clicks there, H before one
                       only moves the pointer there, and T before text
                       types it in turn)
  --wait SECONDS       with --shot: wait this much longer before the
                       screenshot (for thumbnails and conversions)
  --help               show this message
";

/// Where the main output goes at start.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MonitorChoice {
    /// A screen other than the main display if there is one, else a window.
    #[default]
    Auto,
    /// An ordinary window.
    Window,
    /// This monitor.
    Monitor(usize),
}

#[allow(clippy::struct_excessive_bools, reason = "one per command-line switch")]
#[derive(Debug, Clone, PartialEq)]
pub struct Args {
    pub help: bool,
    pub monitor: MonitorChoice,
    pub output_window_size: (f64, f64),
    pub sample: bool,
    pub no_save: bool,
    pub theme: Option<String>,
    pub size: Option<(f32, f32)>,
    pub headless: bool,
    pub headless_size: (u32, u32),
    pub shot: Option<PathBuf>,
    pub palette: Option<String>,
    pub library: Option<PathBuf>,
    pub edit: Option<String>,
    pub service: Option<String>,
    /// Opal files to open (services, packs and items), given without an
    /// option: what the file manager passes on Windows and Linux.
    pub files: Vec<PathBuf>,
    pub tab: Option<i32>,
    pub dialog: Option<String>,
    pub cursor: Option<i32>,
    /// With --shot: what the slide properties change (0 the slide, 1 its
    /// section, 2 every slide).
    pub slide_scope: Option<i32>,
    /// With --shot and --edit on a loop: steps in the loop editor.
    pub loop_steps: Option<String>,
    pub theme_editor: Option<(i32, Vec<String>)>,
    pub bible: Option<String>,
    pub panel: Option<String>,
    pub live: Option<String>,
    pub preview: Option<String>,
    pub import: Option<String>,
    pub expand: Option<i32>,
    pub select: Option<i32>,
    pub menu: Option<i32>,
    /// With `--menu` on a library tab: how many rows to choose, from it.
    pub choose: Option<i32>,
    pub typed: Option<String>,
    /// With `--shot`: seconds more to wait before the screenshot.
    pub wait: u32,
    pub drag: Vec<DragPath>,
}

/// A drag for `--drag`: the points the pointer goes through, and whether
/// it lets go at the last.
#[derive(Debug, Clone, PartialEq)]
pub struct DragPath {
    pub points: Vec<(f32, f32)>,
    pub drop: bool,
    /// A right-click at the one point (`R` before it) rather than a drag.
    pub right: bool,
    /// The pointer only moves to the one point (`H` before it), as for a
    /// tooltip.
    pub hover: bool,
    /// Not a drag: this text is typed in turn (`T` before it; `\\n`
    /// presses Return), so a click can follow typing.
    pub typed: Option<String>,
}

impl DragPath {
    fn parse(text: &str) -> Result<Self, String> {
        let problem = || format!("--drag wants X,Y>X,Y (and ! to drop), not {text}");
        if let Some(typed) = text.strip_prefix('T') {
            return Ok(Self {
                points: Vec::new(),
                drop: false,
                right: false,
                hover: false,
                typed: Some(typed.replace("\\n", "\n")),
            });
        }
        let (text, right) = text
            .strip_prefix('R')
            .map_or((text, false), |rest| (rest, true));
        let (text, hover) = text
            .strip_prefix('H')
            .map_or((text, false), |rest| (rest, true));
        let (path, drop) = text
            .strip_suffix('!')
            .map_or((text, false), |path| (path, true));
        let points = path
            .split('>')
            .map(|point| {
                point
                    .split_once(',')
                    .and_then(|(x, y)| Some((x.trim().parse().ok()?, y.trim().parse().ok()?)))
                    .ok_or_else(problem)
            })
            .collect::<Result<Vec<(f32, f32)>, String>>()?;
        if points.len() < 2 && !right && !hover {
            return Err(problem());
        }
        Ok(Self {
            points,
            drop,
            right,
            hover,
            typed: None,
        })
    }
}

impl Default for Args {
    fn default() -> Self {
        Self {
            help: false,
            monitor: MonitorChoice::Auto,
            output_window_size: (960.0, 540.0),
            sample: false,
            no_save: false,
            theme: None,
            size: None,
            headless: false,
            headless_size: (1920, 1080),
            shot: None,
            palette: None,
            library: None,
            edit: None,
            service: None,
            files: Vec::new(),
            tab: None,
            dialog: None,
            cursor: None,
            slide_scope: None,
            loop_steps: None,
            theme_editor: None,
            bible: None,
            panel: None,
            live: None,
            preview: None,
            import: None,
            expand: None,
            select: None,
            menu: None,
            choose: None,
            typed: None,
            wait: 0,
            drag: Vec::new(),
        }
    }
}

fn size<T: std::str::FromStr>(option: &str, text: &str) -> Result<(T, T), String> {
    text.split_once('x')
        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        .ok_or(format!("{option} wants WIDTHxHEIGHT, not {text}"))
}

impl Args {
    #[allow(clippy::too_many_lines, reason = "one option a few lines")]
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut parsed = Self::default();
        let mut iter = args.into_iter();
        while let Some(arg) = iter.next() {
            let mut value = || iter.next().ok_or(format!("{arg} needs a value"));
            match arg.as_str() {
                "--help" | "-h" => parsed.help = true,
                "--window" => parsed.monitor = MonitorChoice::Window,
                "--monitor" => {
                    let text = value()?;
                    let index = text
                        .parse()
                        .map_err(|_| format!("--monitor wants a number, not {text}"))?;
                    parsed.monitor = MonitorChoice::Monitor(index);
                }
                "--output-size" => parsed.output_window_size = size("--output-size", &value()?)?,
                "--sample" => parsed.sample = true,
                "--no-save" => parsed.no_save = true,
                "--theme" => parsed.theme = Some(value()?),
                "--size" => parsed.size = Some(size("--size", &value()?)?),
                "--headless" => parsed.headless = true,
                "--headless-size" => parsed.headless_size = size("--headless-size", &value()?)?,
                "--shot" => parsed.shot = Some(PathBuf::from(value()?)),
                "--palette" => parsed.palette = Some(value()?),
                "--library" => parsed.library = Some(PathBuf::from(value()?)),
                "--edit" => parsed.edit = Some(value()?),
                "--service" => parsed.service = Some(value()?),
                "--dialog" => parsed.dialog = Some(value()?),
                "--bible" => parsed.bible = Some(value()?),
                "--panel" => parsed.panel = Some(value()?),
                "--live" => parsed.live = Some(value()?),
                "--preview" => parsed.preview = Some(value()?),
                "--import" => parsed.import = Some(value()?),
                "--drag" => {
                    parsed.drag = value()?
                        .split(';')
                        .map(DragPath::parse)
                        .collect::<Result<_, _>>()?;
                }
                "--select" => {
                    let text = value()?;
                    parsed.select = Some(
                        text.parse()
                            .map_err(|_| format!("--select wants a number, not {text}"))?,
                    );
                }
                "--choose" => {
                    let text = value()?;
                    parsed.choose = Some(
                        text.parse()
                            .map_err(|_| format!("--choose wants a number, not {text}"))?,
                    );
                }
                "--expand" => {
                    let text = value()?;
                    parsed.expand = Some(
                        text.parse()
                            .map_err(|_| format!("--expand wants a number, not {text}"))?,
                    );
                }
                "--cursor" => {
                    let text = value()?;
                    parsed.cursor = Some(
                        text.parse()
                            .map_err(|_| format!("--cursor wants a number, not {text}"))?,
                    );
                }
                "--loop" => parsed.loop_steps = Some(value()?),
                "--slide-scope" => {
                    let text = value()?;
                    parsed.slide_scope = Some(
                        text.parse()
                            .map_err(|_| format!("--slide-scope wants 0, 1 or 2, not {text}"))?,
                    );
                }
                "--theme-editor" => {
                    let text = value()?;
                    let problem = || format!("--theme-editor wants TAB[,SHAPES], not {text}");
                    let (page, shapes) = text.split_once(',').unwrap_or((&text, ""));
                    let shapes: Vec<String> = shapes
                        .split('+')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .collect();
                    if shapes.iter().any(|s| opal_api::parse_shape(s).is_none()) {
                        return Err(problem());
                    }
                    parsed.theme_editor =
                        Some((page.trim().parse().map_err(|_| problem())?, shapes));
                }
                "--type" => parsed.typed = Some(value()?.replace("\\n", "\n")),
                "--wait" => {
                    parsed.wait = value()?
                        .parse()
                        .map_err(|_| "--wait takes whole seconds".to_owned())?;
                }
                "--menu" => {
                    let text = value()?;
                    parsed.menu = Some(
                        text.parse()
                            .map_err(|_| format!("--menu wants a number, not {text}"))?,
                    );
                }
                "--tab" => {
                    let text = value()?;
                    let tab = text
                        .parse()
                        .map_err(|_| format!("--tab wants a number, not {text}"))?;
                    parsed.tab = Some(tab);
                }
                // macOS adds a process serial number to apps started
                // from the Finder on older versions.
                other if other.starts_with("-psn_") => {}
                other if !other.starts_with('-') => parsed.files.push(PathBuf::from(other)),
                other => return Err(format!("unknown option {other}")),
            }
        }
        Ok(parsed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Args, String> {
        Args::parse(args.iter().map(ToString::to_string))
    }

    #[test]
    fn parses_options() {
        let args = parse(&["--window", "--sample", "--output-size", "1024x768"]).unwrap();
        assert_eq!(args.monitor, MonitorChoice::Window);
        assert!(args.sample);
        assert_eq!(args.output_window_size, (1024.0, 768.0));
        assert_eq!(
            parse(&["--monitor", "1"]).unwrap().monitor,
            MonitorChoice::Monitor(1)
        );
        assert!(parse(&["--monitor"]).is_err());
        assert!(parse(&["--size", "big"]).is_err());
        assert!(parse(&["--frobnicate"]).is_err());
        assert_eq!(
            parse(&["--library", "/songs"]).unwrap().library,
            Some(PathBuf::from("/songs"))
        );
        assert_eq!(
            parse(&["--drag", "10,20>30.5,40!"]).unwrap().drag,
            [DragPath {
                points: vec![(10.0, 20.0), (30.5, 40.0)],
                drop: true,
                right: false,
                hover: false,
                typed: None,
            }]
        );
        assert!(parse(&["--drag", "R10,20"]).unwrap().drag[0].right);
        assert!(parse(&["--drag", "H10,20"]).unwrap().drag[0].hover);
        assert_eq!(
            parse(&["--drag", "1,2>3,4!;5,6>7,8!"]).unwrap().drag.len(),
            2
        );
        assert!(parse(&["--drag", "10,20"]).is_err());
        assert!(parse(&["--drag", "10,20>here"]).is_err());
    }

    /// The file manager passes the files to open as they are.
    #[test]
    fn files_to_open_come_without_an_option() {
        let args = parse(&[
            "/a/Sunday.opal-service",
            "-psn_0_12345",
            "C:\\b\\Hymns.opal-pack",
        ])
        .unwrap();
        assert_eq!(
            args.files,
            [
                PathBuf::from("/a/Sunday.opal-service"),
                PathBuf::from("C:\\b\\Hymns.opal-pack")
            ]
        );
    }
}
