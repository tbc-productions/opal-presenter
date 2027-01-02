//! `cargo xtask dist`: builds the installers for the platform it runs on.
//!
//! - macOS: `Opal Presenter.app` in a `.dmg`, with GStreamer and pdfium
//!   inside the app ([`macos`]).
//! - Windows: a `Setup.exe` that installs for the current user, and the same
//!   program as a portable zip ([`windows`]).
//! - Linux: a Flatpak bundle ([`linux`]).
//!
//! Everything it downloads (GStreamer, pdfium and Inno Setup) is pinned to
//! a version and checked against its SHA-256, and kept in a cache folder
//! (`OPAL_DIST_CACHE`, or `.cache/opal-dist` in the home folder) between
//! builds. The installers are written to `dist/` in the repository.
//!
//! On macOS the app is signed and notarised when the environment names a
//! certificate ([`signing`]). The Windows builds are not signed yet.

mod linux;
mod macos;
pub mod notices;
mod signing;
mod windows;

use std::ffi::OsStr;
use std::fmt::Write as _;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};

/// Something `dist` downloads, pinned by its checksum.
pub struct Download {
    /// Where it comes from.
    pub url: &'static str,
    /// Its SHA-256, in lowercase hex.
    pub sha256: &'static str,
}

impl Download {
    /// The file's name, as the last part of its address.
    fn file_name(&self) -> &str {
        self.url.rsplit('/').next().unwrap_or(self.url)
    }
}

/// GStreamer's version, the same on macOS and Windows. Linux uses the
/// Flatpak runtime's own GStreamer.
pub const GSTREAMER_VERSION: &str = "1.28.9";

/// GStreamer plugins left out of the installers. Opal never uses them, and
/// together they are well over 100 MB: WebRTC, cloud and speech services,
/// AI models, tracers, and the GPL-only codecs (Opal decodes those formats
/// with libav).
pub const LEFT_OUT_PLUGINS: &[&str] = &[
    "a52dec",
    "analyticsoverlay",
    "aws",
    "burn",
    "coretracers",
    "demucs",
    "dtsdec",
    "dvdread",
    "elevenlabs",
    "ges",
    "gtk4",
    "hlsmultivariantsink",
    "hlssink3",
    "icecast",
    "nle",
    "python",
    "quinn",
    "raptorq",
    "resindvd",
    "rsanalytics",
    "rstracers",
    "rswebrtc",
    "speechmatics",
    "tensordecoders",
    "webrtc",
    "webrtchttp",
    "x264",
    "x265",
];

/// Where `dist` works: the repository, Cargo's build folder, the output
/// folder and the download cache.
pub struct Context {
    /// The repository.
    pub root: PathBuf,
    /// Cargo's build folder (`CARGO_TARGET_DIR`, or `target`).
    pub target: PathBuf,
    /// Where the installers are written.
    pub out: PathBuf,
    /// Downloads and unpacked tools, kept between builds.
    pub cache: PathBuf,
    /// Opal's version, as in `Cargo.toml` (`0.1.0` or `0.1.0-alpha.1`).
    pub version: String,
}

impl Context {
    fn new() -> Result<Self, String> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .ok_or("The xtask folder has no parent.")?
            .to_owned();
        let target =
            std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from);
        let cache = match std::env::var_os("OPAL_DIST_CACHE") {
            Some(cache) => PathBuf::from(cache),
            None => std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(|home| PathBuf::from(home).join(".cache").join("opal-dist"))
                .ok_or("Set OPAL_DIST_CACHE to a folder for downloads.")?,
        };
        Ok(Self {
            out: root.join("dist"),
            root,
            target,
            cache,
            version: env!("CARGO_PKG_VERSION").to_owned(),
        })
    }

    /// The version's numbers only (`0.1.0` for `0.1.0-alpha.1`), for the
    /// places that allow nothing else.
    pub fn numeric_version(&self) -> &str {
        self.version
            .split(['-', '+'])
            .next()
            .unwrap_or(&self.version)
    }

    /// An installer's path in the output folder:
    /// `Opal-Presenter-<version>-<suffix>`.
    pub fn artefact(&self, suffix: &str) -> PathBuf {
        self.out
            .join(format!("Opal-Presenter-{}-{suffix}", self.version))
    }

    /// The release build of Opal's two programs, with video, in `env`.
    pub fn build(&self, env: &[(&str, &OsStr)]) -> Result<PathBuf, String> {
        let mut cargo = Command::new(env!("CARGO"));
        cargo
            .current_dir(&self.root)
            .args([
                "build",
                "--release",
                "--locked",
                "-p",
                "opal-presenter",
                "-p",
                "opal-mcp-stdio",
                "--features",
                "opal-presenter/video",
            ])
            .envs(env.iter().copied());
        run(&mut cargo)?;
        Ok(self.target.join("release"))
    }

    /// Downloads `download` into the cache, unless a good copy is there
    /// already, and returns its path.
    pub fn fetch(&self, download: &Download) -> Result<PathBuf, String> {
        let folder = self.cache.join("downloads");
        fs::create_dir_all(&folder).map_err(|error| describe(&folder, &error))?;
        let path = folder.join(download.file_name());
        if path.is_file() && sha256(&path)? == download.sha256 {
            return Ok(path);
        }
        let partial = path.with_extension("partial");
        run(Command::new("curl")
            .args(["--fail", "--location", "--retry", "3", "--silent"])
            .args(["--show-error", "--output"])
            .arg(&partial)
            .arg(download.url))?;
        let got = sha256(&partial)?;
        if got != download.sha256 {
            let _ = fs::remove_file(&partial);
            return Err(format!(
                "{} has the wrong checksum ({got}, expected {}). Try again; if it \
                 keeps happening, the file has changed and must be checked.",
                download.url, download.sha256
            ));
        }
        fs::rename(&partial, &path).map_err(|error| describe(&path, &error))?;
        Ok(path)
    }
}

/// Runs `dist` for this platform.
pub fn run_dist() -> Result<(), String> {
    let context = Context::new()?;
    fs::create_dir_all(&context.out).map_err(|error| describe(&context.out, &error))?;
    println!(
        "Building Opal Presenter {} installers into {}",
        context.version,
        context.out.display()
    );
    match std::env::consts::OS {
        "macos" => macos::dist(&context),
        "windows" => windows::dist(&context),
        "linux" => linux::dist(&context),
        other => Err(format!("There are no installers for {other}.")),
    }
}

/// Runs `command`, showing it first, and fails if it does.
pub fn run(command: &mut Command) -> Result<(), String> {
    let shown = format!(
        "{} {}",
        command.get_program().to_string_lossy(),
        command
            .get_args()
            .map(OsStr::to_string_lossy)
            .collect::<Vec<_>>()
            .join(" ")
    );
    println!("==> {shown}");
    let status = command
        .status()
        .map_err(|error| format!("Couldn't run {shown}: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{shown} failed ({status})."))
    }
}

/// A file's SHA-256, in lowercase hex.
pub fn sha256(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|error| describe(path, &error))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 1 << 20];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| describe(path, &error))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .fold(String::with_capacity(64), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        }))
}

/// Empties `path`, making it if need be.
pub fn fresh_dir(path: &Path) -> Result<(), String> {
    if path.exists() {
        fs::remove_dir_all(path).map_err(|error| describe(path, &error))?;
    }
    fs::create_dir_all(path).map_err(|error| describe(path, &error))
}

/// Copies the file `from` to `to`, making `to`'s folder if need be.
pub fn copy_file(from: &Path, to: &Path) -> Result<(), String> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).map_err(|error| describe(parent, &error))?;
    }
    fs::copy(from, to).map(drop).map_err(|error| {
        format!(
            "Couldn't copy {} to {}: {error}",
            from.display(),
            to.display()
        )
    })
}

/// Whether `file` is one of [`LEFT_OUT_PLUGINS`]: `libgst<name>.dylib`,
/// `gst<name>.dll` or `libgst<name>.so`.
pub fn is_left_out_plugin(file: &Path) -> bool {
    let Some(stem) = file.file_stem().and_then(OsStr::to_str) else {
        return false;
    };
    let name = stem.strip_prefix("lib").unwrap_or(stem);
    name.strip_prefix("gst")
        .is_some_and(|plugin| LEFT_OUT_PLUGINS.contains(&plugin))
}

/// Removes the plugins Opal leaves out from GStreamer's plugin folder.
pub fn remove_left_out_plugins(plugins: &Path) -> Result<(), String> {
    for entry in fs::read_dir(plugins).map_err(|error| describe(plugins, &error))? {
        let path = entry.map_err(|error| describe(plugins, &error))?.path();
        if is_left_out_plugin(&path) {
            fs::remove_file(&path).map_err(|error| describe(&path, &error))?;
        }
    }
    Ok(())
}

/// An input or output error, with the path it happened to.
pub fn describe(path: &Path, error: &std::io::Error) -> String {
    format!("{}: {error}", path.display())
}

/// Writes the third-party licence file into `licences`, for an installer
/// that bundles GStreamer and pdfium beside Opal.
pub fn write_notices(context: &Context, licences: &Path, pdfium: &Path) -> Result<(), String> {
    let mut bundled = vec![notices::Bundled {
        name: format!("GStreamer {GSTREAMER_VERSION}, with GLib and FFmpeg"),
        licence: "LGPL-2.1-or-later",
        source: "https://gstreamer.freedesktop.org/src/ and https://ffmpeg.org/download.html",
        texts: vec![context.root.join("packaging/licences/LGPL-2.1.txt")],
    }];
    // pdfium's own licence goes beside this file; the code it includes
    // from others has its licences in a folder of their own.
    let mut pdfium_texts = vec![pdfium.join("LICENSE")];
    if let Ok(entries) = fs::read_dir(pdfium.join("licenses")) {
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_file())
            .collect();
        files.sort();
        pdfium_texts.extend(files);
    }
    bundled.push(notices::Bundled {
        name: "pdfium".to_owned(),
        licence: "BSD-3-Clause, and the licences of the code it includes",
        source: "https://pdfium.googlesource.com/pdfium/ (built by https://github.com/bblanchon/pdfium-binaries)",
        texts: pdfium_texts,
    });
    let count = notices::write(&context.root, &licences.join(notices::FILE_NAME), &bundled)?;
    println!("Listed {count} crates in {}", notices::FILE_NAME);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn left_out_plugins_are_found_on_every_platform() {
        assert!(is_left_out_plugin(Path::new("libgstaws.dylib")));
        assert!(is_left_out_plugin(Path::new("gstrswebrtc.dll")));
        assert!(is_left_out_plugin(Path::new("libgstx264.so")));
        assert!(!is_left_out_plugin(Path::new("libgstplayback.dylib")));
        assert!(!is_left_out_plugin(Path::new("gstlibav.dll")));
        assert!(!is_left_out_plugin(Path::new("libgstreamer-1.0.0.dylib")));
    }

    #[test]
    fn the_numeric_version_drops_a_pre_release() {
        let mut context = Context::new().unwrap();
        context.version = "0.1.0-alpha.1".to_owned();
        assert_eq!(context.numeric_version(), "0.1.0");
        context.version = "1.2.3".to_owned();
        assert_eq!(context.numeric_version(), "1.2.3");
    }
}
