//! The Windows installers: a `Setup.exe` (Inno Setup) that installs for the
//! current user without administrator rights, and the same folder as a
//! portable zip.
//!
//! GStreamer comes from its official MSVC installer, unpacked into the cache
//! in portable mode (no administrator rights, nothing in the registry) with
//! its development files, to build against. The program folder keeps
//! GStreamer's own layout, which is how GStreamer finds its plugins from
//! where its library is:
//!
//! ```text
//! Opal Presenter\
//!   bin\       opal-presenter.exe, opal-mcp-stdio.exe, GStreamer's DLLs,
//!              pdfium.dll and the Visual C++ runtime
//!   lib\       gstreamer-1.0\ (plugins), gio\modules\ (TLS)
//!   libexec\   gstreamer-1.0\ (the plugin scanner)
//!   etc\       ssl\ (certificates for network streams)
//!   licences\
//! ```

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::{
    Context, Download, GSTREAMER_VERSION, copy_file, describe, fresh_dir, is_left_out_plugin, run,
    write_notices,
};

const GSTREAMER: Download = Download {
    url: "https://gstreamer.freedesktop.org/data/pkg/windows/1.28.9/msvc/gstreamer-1.0-msvc-x86_64-1.28.9.exe",
    sha256: "ce4008705e8c6fe92803535b82fb3d6551e183f438e6ef26682ac4d0aca61076",
};

const PDFIUM: Download = Download {
    url: "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium/8125/pdfium-win-x64.tgz",
    sha256: "9a964261760cff52570aabf038ab346d3a5034dd8b30d0d5fe8861235d356b8b",
};

const INNO_SETUP: Download = Download {
    url: "https://github.com/jrsoftware/issrc/releases/download/is-6_7_4/innosetup-6.7.4.exe",
    sha256: "a549929319f9120716677c685535ca4671e4b937b5fdc87e2585f32d8eb30e8c",
};

const FOLDER_NAME: &str = "Opal Presenter";

pub fn dist(context: &Context) -> Result<(), String> {
    let gstreamer = prepare_gstreamer(context)?;
    let pdfium = prepare_pdfium(context)?;

    let pkg_config_path = gstreamer.join("lib").join("pkgconfig");
    let mut env = vec![("PKG_CONFIG_PATH", pkg_config_path.as_os_str())];
    // GStreamer's development files bring a pkg-config; without one, one
    // on PATH is used.
    let pkg_config = ["pkg-config.exe", "pkgconf.exe"]
        .iter()
        .map(|name| gstreamer.join("bin").join(name))
        .find(|path| path.is_file());
    if let Some(pkg_config) = &pkg_config {
        env.push(("PKG_CONFIG", pkg_config.as_os_str()));
    } else if Command::new("pkg-config")
        .arg("--version")
        .output()
        .is_err()
    {
        return Err(
            "GStreamer's development files brought no pkg-config, and there is none on PATH. \
             Install one (choco install pkgconfiglite) and run this again."
                .to_owned(),
        );
    }
    let release = context.build(&env)?;

    let stage = context.out.join("windows");
    fresh_dir(&stage)?;
    let program = stage.join(FOLDER_NAME);
    assemble(context, &program, &release, &gstreamer, &pdfium)?;

    let zip = context.artefact("windows-x64.zip");
    if zip.exists() {
        fs::remove_file(&zip).map_err(|error| describe(&zip, &error))?;
    }
    run(Command::new(tar())
        .arg("-a")
        .arg("-c")
        .arg("-f")
        .arg(&zip)
        .arg("-C")
        .arg(&stage)
        .arg(FOLDER_NAME))?;
    println!("Wrote {}", zip.display());

    let compiler = prepare_inno_setup(context)?;
    let setup_name = format!("Opal-Presenter-{}-windows-x64-setup", context.version);
    run(Command::new(compiler)
        .arg("/Q")
        .arg(format!("/DAppVersion={}", context.version))
        .arg(format!("/DNumericVersion={}", context.numeric_version()))
        .arg(define("SourceDir", &program))
        .arg(define("OutputDir", &context.out))
        .arg(format!("/DOutputBase={setup_name}"))
        .arg(context.root.join("packaging/windows/opal-presenter.iss")))?;
    println!(
        "Wrote {}",
        context.out.join(format!("{setup_name}.exe")).display()
    );
    Ok(())
}

/// An ISCC `/D` definition of a path.
fn define(name: &str, path: &Path) -> String {
    format!("/D{name}={}", path.display())
}

/// Windows' own tar (bsdtar), which reads `.tgz` and writes `.zip`. Another
/// tar earlier on PATH (Git's) reads `C:` as a host name.
fn tar() -> PathBuf {
    std::env::var_os("SystemRoot").map_or_else(
        || PathBuf::from("tar"),
        |root| PathBuf::from(root).join("System32").join("tar.exe"),
    )
}

/// Runs an Inno Setup installer quietly, for this user only, into `folder`.
fn install_quietly(installer: &Path, folder: &Path, extra: &[&str]) -> Result<(), String> {
    let log = folder.with_extension("log");
    run(Command::new(installer)
        .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-"])
        .args(["/CURRENTUSER", "/NOICONS"])
        .args(extra)
        .arg(format!("/DIR={}", folder.display()))
        .arg(format!("/LOG={}", log.display())))
}

fn prepare_gstreamer(context: &Context) -> Result<PathBuf, String> {
    let folder = context
        .cache
        .join(format!("gstreamer-{GSTREAMER_VERSION}-windows"));
    let library = folder.join("bin").join("gstreamer-1.0-0.dll");
    if library.is_file() && folder.join("lib/pkgconfig/gstreamer-1.0.pc").is_file() {
        return Ok(folder);
    }
    let installer = context.fetch(&GSTREAMER)?;
    fresh_dir(&folder)?;
    // Portable: no environment variables or registry entries. "devel": the
    // runtime and the development files.
    install_quietly(&installer, &folder, &["/PORTABLE=1", "/TYPE=devel"])?;
    if library.is_file() {
        Ok(folder)
    } else {
        Err(format!(
            "GStreamer's installer finished without putting {} in place. Its log is {}.",
            library.display(),
            folder.with_extension("log").display()
        ))
    }
}

fn prepare_pdfium(context: &Context) -> Result<PathBuf, String> {
    let archive = context.fetch(&PDFIUM)?;
    let folder = context.cache.join("pdfium-8125-windows-x64");
    if !folder.join("bin/pdfium.dll").is_file() {
        fresh_dir(&folder)?;
        run(Command::new(tar())
            .arg("-xzf")
            .arg(&archive)
            .arg("-C")
            .arg(&folder))?;
    }
    Ok(folder)
}

fn prepare_inno_setup(context: &Context) -> Result<PathBuf, String> {
    let folder = context.cache.join("innosetup-6.7.4");
    let compiler = folder.join("ISCC.exe");
    if compiler.is_file() {
        return Ok(compiler);
    }
    let installer = context.fetch(&INNO_SETUP)?;
    fresh_dir(&folder)?;
    install_quietly(&installer, &folder, &[])?;
    if compiler.is_file() {
        Ok(compiler)
    } else {
        Err(format!(
            "Inno Setup's installer finished without putting {} in place. Its log is {}.",
            compiler.display(),
            folder.with_extension("log").display()
        ))
    }
}

fn assemble(
    context: &Context,
    program: &Path,
    release: &Path,
    gstreamer: &Path,
    pdfium: &Path,
) -> Result<(), String> {
    let bin = program.join("bin");
    for name in ["opal-presenter.exe", "opal-mcp-stdio.exe"] {
        copy_file(&release.join(name), &bin.join(name))?;
    }
    copy_file(&pdfium.join("bin/pdfium.dll"), &bin.join("pdfium.dll"))?;

    // GStreamer's libraries, its plugins (less those Opal leaves out), the
    // TLS module and certificates network streams need, and the scanner
    // that reads plugins in a separate process.
    copy_matching(&gstreamer.join("bin"), &bin, |path| {
        has_extension(path, "dll")
    })?;
    copy_matching(
        &gstreamer.join("lib/gstreamer-1.0"),
        &program.join("lib/gstreamer-1.0"),
        |path| has_extension(path, "dll") && !is_left_out_plugin(path),
    )?;
    copy_matching(
        &gstreamer.join("lib/gio/modules"),
        &program.join("lib/gio/modules"),
        |path| has_extension(path, "dll"),
    )?;
    copy_matching(
        &gstreamer.join("libexec/gstreamer-1.0"),
        &program.join("libexec/gstreamer-1.0"),
        |path| has_extension(path, "exe") || has_extension(path, "dll"),
    )?;
    copy_tree(&gstreamer.join("etc/ssl"), &program.join("etc/ssl"))?;

    copy_visual_cpp_runtime(&bin)?;

    let packaging = context.root.join("packaging");
    copy_file(
        &packaging.join("icons/opal-presenter.ico"),
        &program.join("opal-presenter.ico"),
    )?;
    let licences = program.join("licences");
    copy_file(&context.root.join("LICENSE"), &licences.join("LICENSE.txt"))?;
    copy_file(&pdfium.join("LICENSE"), &licences.join("pdfium.txt"))?;
    write_notices(context, &licences, pdfium)
}

/// The Visual C++ runtime, beside the program, so Opal runs on computers
/// that never installed it. Visual Studio's developer shell says where its
/// redistributable copy is.
fn copy_visual_cpp_runtime(bin: &Path) -> Result<(), String> {
    let redist = std::env::var_os("VCToolsRedistDir").ok_or(
        "VCToolsRedistDir isn't set: run this from a Visual Studio developer shell, so the \
         Visual C++ runtime can go in the installer.",
    )?;
    let x64 = PathBuf::from(redist).join("x64");
    let runtime = fs::read_dir(&x64)
        .map_err(|error| describe(&x64, &error))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| {
            path.file_name()
                .and_then(OsStr::to_str)
                .is_some_and(|name| {
                    name.starts_with("Microsoft.VC")
                        && Path::new(name)
                            .extension()
                            .is_some_and(|extension| extension.eq_ignore_ascii_case("crt"))
                })
        })
        .ok_or_else(|| format!("{} has no Visual C++ runtime folder.", x64.display()))?;
    copy_matching(&runtime, bin, |path| has_extension(path, "dll"))
}

fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension()
        .is_some_and(|found| found.eq_ignore_ascii_case(extension))
}

/// Copies the files directly in `from` that `wanted` accepts.
fn copy_matching(from: &Path, to: &Path, wanted: impl Fn(&Path) -> bool) -> Result<(), String> {
    if !from.is_dir() {
        return Ok(());
    }
    for entry in fs::read_dir(from).map_err(|error| describe(from, &error))? {
        let path = entry.map_err(|error| describe(from, &error))?.path();
        if path.is_file()
            && wanted(&path)
            && let Some(name) = path.file_name()
        {
            copy_file(&path, &to.join(name))?;
        }
    }
    Ok(())
}

/// Copies the folder `from`, and everything in it, to `to`.
fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    if !from.is_dir() {
        return Ok(());
    }
    for entry in fs::read_dir(from).map_err(|error| describe(from, &error))? {
        let path = entry.map_err(|error| describe(from, &error))?.path();
        let Some(name) = path.file_name() else {
            continue;
        };
        if path.is_dir() {
            copy_tree(&path, &to.join(name))?;
        } else {
            copy_file(&path, &to.join(name))?;
        }
    }
    Ok(())
}
