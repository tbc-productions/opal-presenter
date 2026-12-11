//! Downloading the engine and the model: over HTTPS, checked against the
//! SHA-256 the catalogue gives, into a temporary file renamed into place
//! only once it is whole and right.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::Error;
use crate::catalogue::Download;

fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .user_agent("Opal Presenter")
        .build()
        .into()
}

/// Downloads `download` to `to`. `progress` hears the bytes received so
/// far; `cancel` stops it. Nothing is left at `to` unless it all arrived
/// and its SHA-256 is right.
///
/// # Errors
///
/// When it can't be fetched or written, is cancelled, or isn't the file
/// the catalogue names.
pub fn fetch(
    download: &Download,
    to: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> Result<(), Error> {
    let part = to.with_extension("part");
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder).map_err(Error::file)?;
    }
    let result = (|| {
        let mut response = agent()
            .get(download.url)
            .call()
            .map_err(|error| Error::Network(error.to_string()))?;
        let mut body = response
            .body_mut()
            .with_config()
            .limit(download.bytes + 1)
            .reader();
        let mut file = std::fs::File::create(&part).map_err(Error::file)?;
        let mut hash = Sha256::new();
        let mut buffer = vec![0_u8; 1 << 16];
        let mut done = 0_u64;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            let read = body
                .read(&mut buffer)
                .map_err(|error| Error::Network(error.to_string()))?;
            if read == 0 {
                break;
            }
            hash.update(&buffer[..read]);
            file.write_all(&buffer[..read]).map_err(Error::file)?;
            done += read as u64;
            progress(done);
        }
        file.sync_all().map_err(Error::file)?;
        let sum: String = hash.finalize().iter().fold(String::new(), |mut sum, byte| {
            let _ = std::fmt::Write::write_fmt(&mut sum, format_args!("{byte:02x}"));
            sum
        });
        if done != download.bytes || sum != download.sha256 {
            return Err(Error::Corrupt);
        }
        std::fs::rename(&part, to).map_err(Error::file)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

/// Unpacks the engine archive at `archive` into `folder` (emptied first):
/// a `.zip`, or a `.tar.gz`.
///
/// # Errors
///
/// When the archive can't be read or the files written.
pub fn unpack(archive: &Path, folder: &Path) -> Result<(), Error> {
    let _ = std::fs::remove_dir_all(folder);
    std::fs::create_dir_all(folder).map_err(Error::file)?;
    let file = std::fs::File::open(archive).map_err(Error::file)?;
    let name = archive.to_string_lossy();
    if name.ends_with(".zip") {
        let mut zip = zip::ZipArchive::new(file).map_err(|_| Error::Corrupt)?;
        zip.extract(folder).map_err(|_| Error::Corrupt)?;
    } else {
        let gz = flate2::read::GzDecoder::new(file);
        let mut tar = tar::Archive::new(gz);
        tar.set_preserve_permissions(true);
        tar.unpack(folder).map_err(|_| Error::Corrupt)?;
    }
    Ok(())
}

/// The engine's server program under `folder`, wherever the archive put
/// it.
#[must_use]
pub fn find_server(folder: &Path) -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "llama-server.exe"
    } else {
        "llama-server"
    };
    let mut stack = vec![folder.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).ok()?.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.file_name().is_some_and(|n| n == name) {
                return Some(path);
            }
        }
    }
    None
}
