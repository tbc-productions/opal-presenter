//! Files that are still in cloud storage: listed in a folder, but not yet
//! on this computer.
//!
//! - macOS: iCloud Drive, and apps that use Apple's File Provider
//!   (`OneDrive`, Dropbox, Google Drive), leave "dataless" files whose
//!   contents are fetched when they are first read. Older iCloud Drive
//!   folders hold `.Name.ext.icloud` stubs instead; `brctl download` asks
//!   for the real file, which appears beside the stub.
//! - Windows: `OneDrive`, Dropbox and others use the system's cloud files,
//!   marked "recall on data access" (or open, or offline); reading them
//!   fetches them.
//! - Linux has no common way to tell, so files are read as they are.
//!
//! [`fetch`] reads a placeholder through, which makes the system download
//! it, reporting bytes fetched (where the system says) and giving up when
//! stopped.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::ports::Progress;

/// A file that has to be downloaded before it can be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Placeholder {
    /// The file is there, but its contents are not yet.
    Dataless(PathBuf),
    /// An iCloud Drive stub for the file at `real`.
    Stub {
        /// The stub itself.
        stub: PathBuf,
        /// Where the real file will be.
        real: PathBuf,
    },
}

/// The placeholder `path` is, when it is one.
pub(crate) fn placeholder(path: &Path) -> Option<Placeholder> {
    if let Some(real) = stub_target(path) {
        return Some(Placeholder::Stub {
            stub: path.to_owned(),
            real,
        });
    }
    let metadata = std::fs::metadata(path).ok()?;
    dataless(&metadata).then(|| Placeholder::Dataless(path.to_owned()))
}

/// The file an iCloud Drive stub (`.Name.ext.icloud`) stands for.
fn stub_target(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?;
    let inner = name.strip_prefix('.')?.strip_suffix(".icloud")?;
    (!inner.is_empty()).then(|| path.with_file_name(inner))
}

/// Whether the system says the file's contents are elsewhere.
#[cfg(target_os = "macos")]
fn dataless(metadata: &std::fs::Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    /// `SF_DATALESS` in `<sys/stat.h>`.
    const SF_DATALESS: u32 = 0x4000_0000;
    metadata.st_flags() & SF_DATALESS != 0
}

/// Whether the system says the file's contents are elsewhere.
#[cfg(windows)]
fn dataless(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_OFFLINE: u32 = 0x1000;
    const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x0004_0000;
    const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
    metadata.file_attributes()
        & (FILE_ATTRIBUTE_OFFLINE
            | FILE_ATTRIBUTE_RECALL_ON_OPEN
            | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)
        != 0
}

/// Whether the system says the file's contents are elsewhere.
#[cfg(not(any(target_os = "macos", windows)))]
const fn dataless(_metadata: &std::fs::Metadata) -> bool {
    false
}

/// How long a download may go without getting any further.
const STALLED: Duration = Duration::from_secs(120);

/// Downloads `placeholder`, reporting bytes fetched to `progress`, and
/// answers the real file once it is here. Blocks; gives up when stopped
/// (the system may go on fetching it), or when the download stalls.
pub(crate) fn fetch(placeholder: &Placeholder, progress: &Progress) -> Result<PathBuf, ()> {
    let real = match placeholder {
        Placeholder::Dataless(path) => path.clone(),
        Placeholder::Stub { stub, real } => {
            ask_for_stub(real);
            let mut waited = Duration::ZERO;
            while !real.is_file() {
                if progress.stopped() || waited > STALLED || !(stub.exists() || real.exists()) {
                    return Err(());
                }
                std::thread::sleep(Duration::from_millis(250));
                waited += Duration::from_millis(250);
            }
            real.clone()
        }
    };
    // Reading the file through makes the system fetch it.
    let reading = real.clone();
    let reader = std::thread::spawn(move || read_through(&reading));
    let total = std::fs::metadata(&real).map(|m| m.len()).ok();
    let mut last = (0, std::time::Instant::now());
    loop {
        if reader.is_finished() {
            return match reader.join() {
                Ok(Ok(())) if placeholder_gone(&real) => Ok(real),
                _ => Err(()),
            };
        }
        if progress.stopped() {
            return Err(());
        }
        let fetched = on_disk(&real);
        if fetched > last.0 {
            last = (fetched, std::time::Instant::now());
        } else if last.1.elapsed() > STALLED {
            return Err(());
        }
        progress.report(fetched, total);
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// Whether the file's contents are here now.
fn placeholder_gone(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|metadata| !dataless(&metadata))
}

/// Reads the file to its end, keeping nothing.
fn read_through(path: &Path) -> std::io::Result<()> {
    let mut file = std::fs::File::open(path)?;
    std::io::copy(&mut file, &mut std::io::sink()).map(drop)
}

/// How much of the file is on this computer, in bytes, where the system
/// says.
#[cfg(unix)]
fn on_disk(path: &Path) -> u64 {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(path).map_or(0, |m| (m.blocks() * 512).min(m.len()))
}

/// How much of the file is on this computer, in bytes, where the system
/// says.
#[cfg(not(unix))]
const fn on_disk(_path: &Path) -> u64 {
    0
}

/// Asks iCloud Drive for the file a stub stands for.
fn ask_for_stub(real: &Path) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("brctl")
            .arg("download")
            .arg(real)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    #[cfg(not(target_os = "macos"))]
    let _ = real;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icloud_stubs_name_their_files() {
        assert_eq!(
            stub_target(Path::new("/Drive/.Notices.pptx.icloud")),
            Some(PathBuf::from("/Drive/Notices.pptx"))
        );
        assert_eq!(stub_target(Path::new("/Drive/Notices.pptx")), None);
        assert_eq!(stub_target(Path::new("/Drive/..icloud")), None);
    }

    #[test]
    fn ordinary_files_are_not_placeholders() {
        let dir = std::env::temp_dir().join(format!("opal-cloud-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("talk.pdf");
        std::fs::write(&file, b"%PDF-1.4").unwrap();
        assert_eq!(placeholder(&file), None);
        assert_eq!(placeholder(&dir.join("missing.pdf")), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_stub_whose_file_never_comes_is_given_up_when_stopped() {
        let dir = std::env::temp_dir().join(format!("opal-cloud-stub-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let stub = dir.join(".Notices.pdf.icloud");
        std::fs::write(&stub, b"stub").unwrap();
        let found = placeholder(&stub).unwrap();
        let progress = Progress::default();
        progress.stop();
        assert_eq!(fetch(&found, &progress), Err(()));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
