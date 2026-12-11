//! LibreOffice, run on its own (`soffice --headless`) to convert Impress
//! and `PowerPoint` files to PDFs, on every system where it is installed.
//! Opal finds it but never installs it.
//!
//! Each conversion gets a profile folder of its own, so it never waits on,
//! or hands its work to, a LibreOffice the operator has open.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use opal_model::presentation::PresentationType;

/// How long a conversion may take: a large presentation takes a while.
const LIMIT: Duration = Duration::from_mins(10);

/// Whether LibreOffice converts presentations of `kind`. It reads Impress
/// and `PowerPoint` files well; Keynote files not well enough.
#[must_use]
pub fn converts(kind: &PresentationType) -> bool {
    matches!(
        kind,
        PresentationType::Impress | PresentationType::Powerpoint
    )
}

/// Where LibreOffice's `soffice` program is, if it is installed:
/// `OPAL_SOFFICE`, the usual places on each system, then the `PATH`.
#[must_use]
pub fn find() -> Option<PathBuf> {
    if let Some(given) = std::env::var_os("OPAL_SOFFICE").map(PathBuf::from) {
        return given.is_file().then_some(given);
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    if cfg!(target_os = "macos") {
        candidates.push("/Applications/LibreOffice.app/Contents/MacOS/soffice".into());
        if let Some(home) = std::env::var_os("HOME") {
            candidates.push(
                PathBuf::from(home).join("Applications/LibreOffice.app/Contents/MacOS/soffice"),
            );
        }
    }
    if cfg!(windows) {
        for variable in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
            if let Some(folder) = std::env::var_os(variable) {
                candidates.push(PathBuf::from(folder).join(r"LibreOffice\program\soffice.exe"));
            }
        }
    }
    let names: &[&str] = if cfg!(windows) {
        &["soffice.exe", "soffice.com"]
    } else {
        &["soffice", "libreoffice"]
    };
    if let Some(path) = std::env::var_os("PATH") {
        for folder in std::env::split_paths(&path) {
            candidates.extend(names.iter().map(|name| folder.join(name)));
        }
    }
    candidates.into_iter().find(|path| path.is_file())
}

/// A folder as a `file://` address, as LibreOffice takes its profile.
#[must_use]
pub fn file_url(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let mut url = String::from("file://");
    if !text.starts_with('/') {
        url.push('/'); // C:/… on Windows.
    }
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~:".contains(&byte) {
            url.push(char::from(byte));
        } else {
            let _ = write!(url, "%{byte:02X}");
        }
    }
    url
}

/// Converts the presentation at `file` to a PDF written to `out`, with the
/// LibreOffice at `soffice`.
///
/// # Errors
///
/// What went wrong, in words, when LibreOffice fails, takes too long or
/// makes no PDF.
pub fn to_pdf(
    soffice: &Path,
    file: &Path,
    out: &Path,
    stopped: &dyn Fn() -> bool,
) -> Result<(), String> {
    let work = std::env::temp_dir().join(format!(
        "opal-libreoffice-{}-{}",
        std::process::id(),
        blake3::hash(file.as_os_str().as_encoded_bytes()).to_hex()
    ));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let result = convert_in(soffice, file, out, &work, stopped);
    let _ = std::fs::remove_dir_all(&work);
    result
}

fn convert_in(
    soffice: &Path,
    file: &Path,
    out: &Path,
    work: &Path,
    stopped: &dyn Fn() -> bool,
) -> Result<(), String> {
    // A plain name, so the PDF's name is known and no odd characters reach
    // the command line.
    let extension = file
        .extension()
        .map_or_else(String::new, |e| e.to_string_lossy().to_ascii_lowercase());
    let source = work.join(format!("presentation.{extension}"));
    std::fs::copy(file, &source).map_err(|e| e.to_string())?;
    let mut command = std::process::Command::new(soffice);
    command
        .arg(format!(
            "-env:UserInstallation={}",
            file_url(&work.join("profile"))
        ))
        .args([
            "--headless",
            "--norestore",
            "--nologo",
            "--convert-to",
            "pdf",
            "--outdir",
        ])
        .arg(work)
        .arg(&source)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        /// No console window flashes up.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .spawn()
        .map_err(|e| format!("LibreOffice did not start: {e}"))?;
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if stopped() => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(crate::STOPPED.to_owned());
            }
            Ok(None) if started.elapsed() < LIMIT => {
                std::thread::sleep(Duration::from_millis(200));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("LibreOffice took too long".to_owned());
            }
            Err(error) => return Err(error.to_string()),
        }
    };
    let made = work.join("presentation.pdf");
    if !made.is_file() {
        let mut said = String::new();
        if let Some(mut stderr) = child.stderr.take() {
            use std::io::Read as _;
            let _ = stderr.read_to_string(&mut said);
        }
        let said = said.trim();
        return Err(if said.is_empty() {
            format!("LibreOffice made no PDF ({status})")
        } else {
            said.to_owned()
        });
    }
    std::fs::copy(&made, out).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_are_file_addresses() {
        assert_eq!(
            file_url(Path::new("/tmp/opal work/profile")),
            "file:///tmp/opal%20work/profile"
        );
        assert_eq!(
            file_url(Path::new(r"C:\Users\Ann\Temp\profile")),
            "file:///C:/Users/Ann/Temp/profile"
        );
    }

    #[test]
    fn converts_impress_and_powerpoint() {
        assert!(converts(&PresentationType::Impress));
        assert!(converts(&PresentationType::Powerpoint));
        assert!(!converts(&PresentationType::Keynote));
        assert!(!converts(&PresentationType::Pdf));
    }

    /// Converts a real file when LibreOffice is installed here (machines
    /// without it skip this).
    #[test]
    fn makes_a_pdf_when_installed() {
        let Some(soffice) = find() else {
            eprintln!("SKIPPED: LibreOffice is not installed here");
            return;
        };
        let Some(sample) = std::env::var_os("OPAL_SAMPLE_PRESENTATION").map(PathBuf::from) else {
            eprintln!("SKIPPED: set OPAL_SAMPLE_PRESENTATION to a .pptx or .odp file");
            return;
        };
        let out = std::env::temp_dir().join(format!("opal-lo-test-{}.pdf", std::process::id()));
        to_pdf(&soffice, &sample, &out, &|| false).unwrap();
        assert!(std::fs::read(&out).unwrap().starts_with(b"%PDF-"));
        let _ = std::fs::remove_file(out);
    }
}
