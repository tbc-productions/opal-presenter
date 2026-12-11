//! `PowerPoint` on Windows, through its COM automation.
//!
//! One PowerShell process runs [`HELPER`] for as long as a show is open. It
//! reads one command per line and answers each with one line:
//!
//! | Command | Does |
//! |---|---|
//! | `open PATH` | opens the file read-only and starts its slide show |
//! | `next`, `previous` | moves the show, builds included |
//! | `slide N` | goes to slide N |
//! | `place` | just answers |
//! | `stop` | ends the slide show and closes the file |
//!
//! Answers are `ok SLIDE COUNT`, `ended` (no slide show is running) or
//! `error MESSAGE`. Keeping one process avoids starting PowerShell, which
//! takes a moment, for every slide.

use std::fmt::Write as _;

use opal_core::ports::{ShowPlace, ShowStep};

use crate::ShowError;

/// The helper script. `Presentations.Open` takes the file, read-only
/// (`msoTrue` is -1), not untitled, and without an editing window.
///
/// `options TIMINGS PRESENTER BUILDS [X Y WIDTH HEIGHT [X Y WIDTH HEIGHT]]`
/// (each flag 1 or 0) says how the next slide show runs; it answers
/// `ok 0 0`. With a screen, the slide show goes full screen on the Windows
/// display holding that screen's middle: `PowerPoint` takes its slide show
/// display from `DisplayMonitor` in its options in the registry, which the
/// helper sets while the show starts and then puts back. With an area too
/// (the audience output is in a window), the show's window is then moved
/// over it. With BUILDS, `slide N` for
/// the slide already showing plays its next animation instead, if any are
/// left.
pub const HELPER: &str = r#"$ErrorActionPreference = 'Stop'
[Console]::InputEncoding = [Text.Encoding]::UTF8
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$app = $null
$p = $null
$opts = @('0', '0', '0')
$dpi = 0
# Screens and the show window in physical pixels, as Opal gives them, and
# the pixels in an inch, to turn them into the points PowerPoint takes.
function Use-Pixels {
  if ($script:dpi -ne 0) { return }
  $script:dpi = 96
  try {
    Add-Type -Namespace Opal -Name Screens -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
[DllImport("user32.dll")] public static extern IntPtr GetDC(IntPtr window);
[DllImport("user32.dll")] public static extern int ReleaseDC(IntPtr window, IntPtr dc);
[DllImport("gdi32.dll")] public static extern int GetDeviceCaps(IntPtr dc, int index);
'@
    [void][Opal.Screens]::SetProcessDPIAware()
    $dc = [Opal.Screens]::GetDC([IntPtr]::Zero)
    $script:dpi = [Opal.Screens]::GetDeviceCaps($dc, 88)
    [void][Opal.Screens]::ReleaseDC([IntPtr]::Zero, $dc)
  } catch {}
}
function Start-Show {
  $s = $p.SlideShowSettings
  $s.ShowType = 1
  $s.ShowPresenterView = $(if ($opts[1] -eq '1') { -1 } else { 0 })
  $s.AdvanceMode = $(if ($opts[0] -eq '1') { 2 } else { 1 })
  $key = $null
  $old = $null
  if ($opts.Count -ge 7) {
    try {
      Use-Pixels
      Add-Type -AssemblyName System.Windows.Forms
      $cx = [int]$opts[3] + [int]$opts[5] / 2
      $cy = [int]$opts[4] + [int]$opts[6] / 2
      $screen = [System.Windows.Forms.Screen]::AllScreens | Where-Object { $_.Bounds.Contains($cx, $cy) } | Select-Object -First 1
      if ($null -ne $screen) {
        $key = "HKCU:\Software\Microsoft\Office\$($app.Version)\PowerPoint\Options"
        if (-not (Test-Path $key)) { [void](New-Item -Path $key -Force) }
        $old = (Get-ItemProperty -Path $key -Name DisplayMonitor -ErrorAction SilentlyContinue).DisplayMonitor
        Set-ItemProperty -Path $key -Name DisplayMonitor -Value $screen.DeviceName
      }
    } catch { $key = $null }
  }
  try { $w = $s.Run() } finally {
    if ($null -ne $key) {
      try {
        if ($null -ne $old) { Set-ItemProperty -Path $key -Name DisplayMonitor -Value $old }
        else { Remove-ItemProperty -Path $key -Name DisplayMonitor -ErrorAction SilentlyContinue }
      } catch {}
    }
  }
  # The audience output is in a window: the show goes over it.
  if ($opts.Count -ge 11 -and $dpi -gt 0) {
    try {
      $k = 72 / $dpi
      $w.Left = [int]$opts[7] * $k
      $w.Top = [int]$opts[8] * $k
      $w.Width = [int]$opts[9] * $k
      $w.Height = [int]$opts[10] * $k
    } catch {}
  }
}
while ($true) {
  $line = [Console]::In.ReadLine()
  if ($null -eq $line) { break }
  $verb, $arg = $line.Split(' ', 2)
  try {
    if ($verb -eq 'options') {
      $opts = $arg.Split(' ')
      [Console]::Out.WriteLine('ok 0 0')
      continue
    }
    if ($verb -eq 'open') {
      if ($null -ne $p) { try { $p.Close() } catch {} }
      if ($null -eq $app) { $app = New-Object -ComObject PowerPoint.Application }
      $p = $app.Presentations.Open($arg, -1, 0, 0)
      Start-Show
    }
    if ($null -eq $p) { [Console]::Out.WriteLine('ended'); continue }
    try { $v = $p.SlideShowWindow.View } catch { [Console]::Out.WriteLine('ended'); continue }
    if ($verb -eq 'stop') {
      $v.Exit()
      $p.Close()
      $p = $null
      [Console]::Out.WriteLine('ended')
      continue
    }
    if ($verb -eq 'next') { $v.Next() }
    elseif ($verb -eq 'previous') { $v.Previous() }
    elseif ($verb -eq 'slide') {
      $n = [int]$arg
      if ($opts[2] -eq '1' -and $v.CurrentShowPosition -eq $n -and $v.GetClickIndex() -lt $v.GetClickCount()) { $v.Next() }
      else { $v.GotoSlide($n) }
    }
    # While a transition plays, PowerPoint says it is at slide 0.
    $at = $v.CurrentShowPosition
    for ($i = 0; $at -eq 0 -and $i -lt 50; $i++) {
      Start-Sleep -Milliseconds 20
      $at = $v.CurrentShowPosition
    }
    [Console]::Out.WriteLine("ok $at $($p.Slides.Count)")
  } catch {
    $message = $_.Exception.Message -replace '\s+', ' '
    [Console]::Out.WriteLine("error $message")
  }
}
"#;

/// The `options` line that tells the helper how to run the next show.
#[must_use]
pub fn options_line(options: &opal_core::ports::ShowOptions) -> String {
    let flag = |on: bool| if on { '1' } else { '0' };
    let settings = &options.settings;
    let mut line = format!(
        "options {} {} {}",
        flag(settings.slide_timings),
        flag(settings.presenter_view),
        flag(settings.click_plays_builds)
    );
    if let Some(screen) = options
        .screen
        .as_ref()
        .filter(|_| !settings.app_chooses_screen)
    {
        let _ = write!(
            line,
            " {} {} {} {}",
            screen.x, screen.y, screen.width, screen.height
        );
        if let Some(area) = options.area {
            let _ = write!(
                line,
                " {} {} {} {}",
                area.x.round(),
                area.y.round(),
                area.width.round(),
                area.height.round()
            );
        }
    }
    line
}

/// `text` as a PowerShell string literal, in single quotes (which take
/// everything as it is, but a single quote, written twice).
#[must_use]
pub fn literal(text: &str) -> String {
    // A path in Windows's verbatim form (`\\?\C:\…`) makes `PowerPoint`
    // refuse the file as a security problem; the ordinary form is the
    // same file.
    let text = opal_model::real_path::plain(text);
    format!("'{}'", text.replace('\'', "''"))
}

/// The start of every one-shot script: `PowerPoint`, with the file open
/// read-only and without a window, as `$p`. `$was` says how many
/// presentations it had open before, so it can be closed again if Opal
/// started it.
fn opening(file: &str, read_only: bool, window: bool) -> String {
    format!(
        "$ErrorActionPreference = 'Stop'\n\
         $ProgressPreference = 'SilentlyContinue'\n\
         $app = New-Object -ComObject PowerPoint.Application\n\
         $was = $app.Presentations.Count\n\
         $p = $app.Presentations.Open({}, {}, 0, {})\n",
        literal(file),
        if read_only { -1 } else { 0 },
        if window { -1 } else { 0 }
    )
}

/// Closes the file, and `PowerPoint` too when nothing else is open in it.
const CLOSING: &str = "} finally {\n\
     \t$p.Close()\n\
     \tif ($was -eq 0 -and $app.Presentations.Count -eq 0) { $app.Quit() }\n\
     }\n";

/// Exports each slide of `file` that is not hidden as `SlideN.png` in the
/// folder `out`, 1920 pixels wide and as tall as the slides' shape makes it.
#[must_use]
pub fn export_pictures(file: &str, out: &str) -> String {
    format!(
        "{}try {{\n\
         \t$w = 1920\n\
         \t$h = [int][Math]::Round($w * $p.PageSetup.SlideHeight / $p.PageSetup.SlideWidth)\n\
         \t$n = 0\n\
         \tforeach ($s in $p.Slides) {{\n\
         \t\tif ($s.SlideShowTransition.Hidden -eq -1) {{ continue }}\n\
         \t\t$n++\n\
         \t\t$s.Export((Join-Path {} (\"Slide{{0}}.png\" -f $n)), 'PNG', $w, $h)\n\
         \t}}\n\
         {CLOSING}",
        opening(file, true, false),
        literal(out)
    )
}

/// Saves `file` as a PDF at `out` (`ppSaveAsPDF` is 32).
#[must_use]
pub fn export_pdf(file: &str, out: &str) -> String {
    format!(
        "{}try {{\n\t$p.SaveAs({}, 32)\n{CLOSING}",
        opening(file, true, false),
        literal(out)
    )
}

/// Opens `file` in `PowerPoint`, in a window, and shows its Set Up Show
/// window.
#[must_use]
pub fn set_up_show(file: &str) -> String {
    format!(
        "$ErrorActionPreference = 'Stop'\n\
         $app = New-Object -ComObject PowerPoint.Application\n\
         $app.Visible = -1\n\
         $p = $app.Presentations.Open({}, 0, 0, -1)\n\
         $app.Activate()\n\
         $app.CommandBars.ExecuteMso('SlideShowSetUpDialog')\n",
        literal(file)
    )
}

/// The line that asks the helper for `step` (`None` asks where it is).
#[must_use]
pub fn command(step: Option<ShowStep>) -> String {
    match step {
        Some(ShowStep::Next) => "next".into(),
        Some(ShowStep::Previous) => "previous".into(),
        Some(ShowStep::Slide(slide)) => format!("slide {slide}"),
        None => "place".into(),
    }
}

/// Reads one of the helper's answers.
pub fn answer(line: &str) -> Result<ShowPlace, ShowError> {
    let line = line.trim();
    if line == "ended" {
        return Err(ShowError::Ended);
    }
    if let Some(message) = line.strip_prefix("error ") {
        return Err(ShowError::Failed(message.trim().to_owned()));
    }
    line.strip_prefix("ok ")
        .and_then(|rest| crate::parse_place(rest.split(' ')))
        .ok_or_else(|| ShowError::Failed(format!("PowerPoint answered `{line}`")))
}

/// PowerShell's `-EncodedCommand` form of a script: base64 of its UTF-16
/// (little-endian) text, so no quoting can go wrong.
#[must_use]
pub fn encoded(script: &str) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(DIGITS[(n >> (18 - 6 * i)) as usize & 63]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Whether `PowerPoint` is installed: its automation class is registered.
#[cfg(windows)]
#[must_use]
pub fn installed() -> bool {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CLASSES_ROOT, KEY_READ, RegCloseKey, RegOpenKeyExW,
    };
    use windows::core::w;
    let mut key = HKEY::default();
    // Asked of Windows directly: running `reg` would flash a console
    // window. SAFETY: `key` outlives the call, and is closed if opened.
    #[allow(unsafe_code, reason = "Win32 registry calls")]
    unsafe {
        let opened = RegOpenKeyExW(
            HKEY_CLASSES_ROOT,
            w!("PowerPoint.Application"),
            None,
            KEY_READ,
            &raw mut key,
        );
        if opened.is_err() {
            return false;
        }
        let _ = RegCloseKey(key);
    }
    true
}

/// Runs a one-shot `script` in PowerShell, without a window, giving up
/// after `limit`. With `leave`, a script still running then is left to
/// finish (it is waiting on a window the operator has open) and counts as
/// done.
///
/// # Errors
///
/// What PowerShell said when the script fails, or that it took too long.
#[cfg(windows)]
pub fn run(script: &str, limit: std::time::Duration, leave: bool) -> Result<(), ShowError> {
    run_until(script, limit, leave, &|| false)
}

/// Runs `script` as [`run`] does, ending it early once `stopped` says so.
///
/// # Errors
///
/// What PowerShell said when the script fails, or that it took too long or
/// was stopped.
#[cfg(windows)]
pub fn run_until(
    script: &str,
    limit: std::time::Duration,
    leave: bool,
    stopped: &dyn Fn() -> bool,
) -> Result<(), ShowError> {
    use std::io::Read as _;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    /// No console window flashes up.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut child = Command::new("powershell.exe")
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-OutputFormat",
            "Text",
            "-EncodedCommand",
        ])
        .arg(encoded(script))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|error| ShowError::Failed(format!("PowerShell did not start: {error}")))?;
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
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            Ok(None) if leave => return Ok(()),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(ShowError::Failed("PowerPoint took too long".into()));
            }
            Err(error) => return Err(ShowError::Failed(error.to_string())),
        }
    };
    if status.success() {
        return Ok(());
    }
    let mut said = String::new();
    if let Some(mut stderr) = child.stderr.take() {
        let _ = stderr.read_to_string(&mut said);
    }
    Err(ShowError::Failed(error_text(&said)))
}

/// The message in PowerShell's report of an error, on one line.
///
/// With its error stream redirected, PowerShell may write it as
/// serialised objects (`#< CLIXML` and XML, with progress records mixed
/// in) rather than text; the error lines are read out of that.
#[must_use]
pub fn error_text(stderr: &str) -> String {
    let decoded;
    let stderr = if stderr.trim_start().starts_with("#< CLIXML") {
        decoded = clixml_errors(stderr);
        decoded.as_str()
    } else {
        stderr
    };
    let first = stderr
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    let message = first
        .split_once(" : ")
        .map_or(first, |(_, message)| message)
        .trim();
    if message.is_empty() {
        "PowerPoint did not say why".into()
    } else {
        message.to_owned()
    }
}

/// The text of the error records (`<S S="Error">…</S>`) in PowerShell's
/// serialised error stream, one record a line.
fn clixml_errors(xml: &str) -> String {
    let mut lines = String::new();
    let mut rest = xml;
    while let Some(start) = rest.find(r#"<S S="Error">"#) {
        rest = &rest[start + r#"<S S="Error">"#.len()..];
        let Some(end) = rest.find("</S>") else { break };
        lines.push_str(&unescape_clixml(&rest[..end]));
        rest = &rest[end..];
    }
    lines
}

/// Undoes CLIXML's escapes: XML entities, and `_xHHHH_` for characters
/// such as line breaks.
fn unescape_clixml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(['_', '&']) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let escape = if rest.starts_with("_x") && rest.len() >= 7 && rest.as_bytes()[6] == b'_' {
            u32::from_str_radix(&rest[2..6], 16)
                .ok()
                .and_then(char::from_u32)
                .map(|c| (c, 7))
        } else {
            [
                ("&lt;", '<'),
                ("&gt;", '>'),
                ("&amp;", '&'),
                ("&quot;", '"'),
                ("&apos;", '\''),
            ]
            .iter()
            .find(|(entity, _)| rest.starts_with(entity))
            .map(|(entity, c)| (*c, entity.len()))
        };
        if let Some((c, len)) = escape {
            out.push(c);
            rest = &rest[len..];
        } else {
            out.push_str(&rest[..1]);
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

/// Drives `PowerPoint` through the helper.
#[cfg(windows)]
pub struct PowerShellDriver {
    helper: Option<Helper>,
}

#[cfg(windows)]
struct Helper {
    child: std::process::Child,
    input: std::process::ChildStdin,
    output: std::io::BufReader<std::process::ChildStdout>,
}

#[cfg(windows)]
impl Default for PowerShellDriver {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(windows)]
impl PowerShellDriver {
    /// A driver. The helper starts when a presentation is opened.
    #[must_use]
    pub fn new() -> Self {
        Self { helper: None }
    }

    fn start() -> Result<Helper, ShowError> {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        /// No console window flashes up.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut child = Command::new("powershell.exe")
            .args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-EncodedCommand",
            ])
            .arg(encoded(HELPER))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|error| ShowError::Failed(format!("PowerShell did not start: {error}")))?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            return Err(ShowError::Failed("PowerShell gave no pipes".into()));
        };
        Ok(Helper {
            child,
            input,
            output: std::io::BufReader::new(output),
        })
    }

    fn ask(&mut self, line: &str) -> Result<ShowPlace, ShowError> {
        use std::io::{BufRead, Write};
        let Some(helper) = self.helper.as_mut() else {
            return Err(ShowError::Ended);
        };
        let mut answer_line = String::new();
        let asked = writeln!(helper.input, "{line}")
            .and_then(|()| helper.input.flush())
            .and_then(|()| helper.output.read_line(&mut answer_line));
        match asked {
            Ok(n) if n > 0 => answer(&answer_line),
            _ => {
                self.close();
                Err(ShowError::Failed("the PowerShell helper stopped".into()))
            }
        }
    }

    fn close(&mut self) {
        if let Some(mut helper) = self.helper.take() {
            let _ = helper.child.kill();
            let _ = helper.child.wait();
        }
    }
}

#[cfg(windows)]
impl crate::Driver for PowerShellDriver {
    fn open(
        &mut self,
        path: &std::path::Path,
        options: &opal_core::ports::ShowOptions,
    ) -> Result<ShowPlace, ShowError> {
        if self.helper.is_none() {
            self.helper = Some(Self::start()?);
        }
        self.ask(&options_line(options))?;
        self.ask(&format!(
            "open {}",
            opal_model::real_path::plain(&path.to_string_lossy())
        ))
    }

    fn step(&mut self, step: ShowStep) -> Result<ShowPlace, ShowError> {
        self.ask(&command(Some(step)))
    }

    fn place(&mut self) -> Result<ShowPlace, ShowError> {
        self.ask(&command(None))
    }

    fn stop(&mut self) {
        let _ = self.ask("stop");
        self.close();
    }
}

#[cfg(windows)]
impl Drop for PowerShellDriver {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_and_answers() {
        assert_eq!(command(Some(ShowStep::Next)), "next");
        assert_eq!(command(Some(ShowStep::Previous)), "previous");
        assert_eq!(command(Some(ShowStep::Slide(3))), "slide 3");
        assert_eq!(command(None), "place");
        assert_eq!(
            answer("ok 3 10\r\n"),
            Ok(ShowPlace {
                slide: 3,
                count: 10
            })
        );
        assert_eq!(answer("ended"), Err(ShowError::Ended));
        assert_eq!(
            answer("error The file could not be found."),
            Err(ShowError::Failed("The file could not be found.".into()))
        );
        assert!(matches!(answer("ok three"), Err(ShowError::Failed(_))));
    }

    #[test]
    fn encodes_like_powershell() {
        // `[Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes('dir'))`
        assert_eq!(encoded("dir"), "ZABpAHIA");
        assert_eq!(encoded("ab"), "YQBiAA==");
        assert_eq!(encoded(""), "");
    }

    #[test]
    fn options_say_how_the_show_runs() {
        use opal_core::ports::ShowOptions;
        let mut options = ShowOptions::default();
        assert_eq!(options_line(&options), "options 0 0 0");
        options.settings.slide_timings = true;
        options.settings.click_plays_builds = true;
        options.screen = Some(opal_api::Monitor {
            index: 1,
            name: None,
            width: 1920,
            height: 1080,
            x: -1920,
            y: 0,
            refresh_hz: None,
            primary: false,
            arranged: None,
        });
        assert_eq!(options_line(&options), "options 1 0 1 -1920 0 1920 1080");
        // The audience output in a window on that screen.
        options.area = Some(opal_api::ScreenArea {
            x: -1200.0,
            y: 100.4,
            width: 640.0,
            height: 360.0,
        });
        assert_eq!(
            options_line(&options),
            "options 1 0 1 -1920 0 1920 1080 -1200 100 640 360"
        );
        // PowerPoint keeps its own screen when told to.
        options.settings.app_chooses_screen = true;
        assert_eq!(options_line(&options), "options 1 0 1");
    }

    #[test]
    fn verbatim_paths_reach_powerpoint_in_the_ordinary_form() {
        // `\\?\` paths made PowerPoint say "A security problem occurred
        // (0x800C000E)" when a library item went live.
        assert_eq!(literal(r"\\?\C:\Lib\a.pptx"), r"'C:\Lib\a.pptx'");
        assert!(
            export_pictures(r"\\?\C:\Lib\a.pptx", r"\\?\C:\out").contains(r"Open('C:\Lib\a.pptx'")
        );
    }

    #[test]
    fn errors_written_as_clixml_are_read_as_text() {
        // What PowerShell 5.1 writes to a redirected error stream: a
        // progress record, then the error, with escaped line breaks.
        let said = concat!(
            "#< CLIXML\r\n",
            r#"<Objs Version="1.1.0.1" xmlns="http://schemas.microsoft.com/powershell/2004/04">"#,
            r#"<Obj S="progress" RefId="0"><TN RefId="0"><T>System.Management.Automation.PSCustomObject</T>"#,
            r#"<T>System.Object</T></TN><MS><I64 N="SourceId">1</I64><PR N="Record"><AV>Preparing modules for first use.</AV>"#,
            r#"<AI>0</AI><Nil /><PI>-1</PI><PC>-1</PC><T>Completed</T><SR>-1</SR><SD> </SD></PR></MS></Obj>"#,
            r#"<S S="Error">Exception calling "Open" with "4" argument(s): "PowerPoint can&apos;t read C:\a.pptx."_x000D__x000A_</S>"#,
            r#"<S S="Error">At line:4 char:1_x000D__x000A_</S>"#,
            "</Objs>",
        );
        assert_eq!(
            error_text(said),
            r#"Exception calling "Open" with "4" argument(s): "PowerPoint can't read C:\a.pptx.""#
        );
    }

    #[test]
    fn one_shot_scripts() {
        assert_eq!(
            literal(r"C:\Talks\Ann's talk.pptx"),
            r"'C:\Talks\Ann''s talk.pptx'"
        );
        let pictures = export_pictures(r"C:\a.pptx", r"C:\out");
        assert!(pictures.contains(r"$p = $app.Presentations.Open('C:\a.pptx', -1, 0, 0)"));
        assert!(
            pictures.contains(
                r#"$s.Export((Join-Path 'C:\out' ("Slide{0}.png" -f $n)), 'PNG', $w, $h)"#
            )
        );
        assert!(pictures.contains("$p.Close()"));
        let pdf = export_pdf(r"C:\a.pptx", r"C:\a.pdf");
        assert!(pdf.contains(r"$p.SaveAs('C:\a.pdf', 32)"));
        assert!(set_up_show(r"C:\a.pptx").contains("ExecuteMso('SlideShowSetUpDialog')"));
        assert_eq!(
            error_text(
                "Exception calling \"Open\" with \"4\" argument(s): \"The file is missing.\"\nAt line:4 char:1\n"
            ),
            "Exception calling \"Open\" with \"4\" argument(s): \"The file is missing.\""
        );
        assert_eq!(
            error_text("x : PowerPoint could not open it\n+ more"),
            "PowerPoint could not open it"
        );
    }

    #[test]
    fn the_helper_answers_every_command() {
        for verb in [
            "'options'",
            "'open'",
            "'stop'",
            "'next'",
            "'previous'",
            "'slide'",
        ] {
            assert!(HELPER.contains(verb), "{verb}");
        }
        assert!(HELPER.contains(r#"WriteLine("ok $at $($p.Slides.Count)")"#));
    }
}
