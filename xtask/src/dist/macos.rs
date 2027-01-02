//! The macOS installer: `Opal Presenter.app` in a `.dmg`, for Apple
//! Silicon.
//!
//! GStreamer comes from its official framework packages. The build links
//! against the whole framework (runtime and development files), unpacked
//! into the cache; the app carries only the parts Opal plays with, thinned
//! to arm64, in `Contents/Frameworks/GStreamer.framework`. The libraries
//! name each other through `@rpath`, and GStreamer finds its plugins beside
//! its own library, so one rpath on Opal's program is all the relocation
//! needed. pdfium goes in `Contents/Frameworks`, where Opal looks for it.

use std::ffi::OsStr;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::signing::Signing;
use super::{
    Context, Download, GSTREAMER_VERSION, copy_file, describe, fresh_dir, remove_left_out_plugins,
    run, write_notices,
};

const GSTREAMER_RUNTIME: Download = Download {
    url: "https://gstreamer.freedesktop.org/data/pkg/osx/1.28.9/gstreamer-1.0-1.28.9-universal.pkg",
    sha256: "05d27c8e9b4374bbcf1788cf1604bb4b1a4bdcbdc13bc37b67d3a225c8aa86a6",
};

const GSTREAMER_DEVEL: Download = Download {
    url: "https://gstreamer.freedesktop.org/data/pkg/osx/1.28.9/gstreamer-1.0-devel-1.28.9-universal.pkg",
    sha256: "54e27ccc9af096f7f12cff32b6111b7f1b867d968cb8888e80719ad46a97c777",
};

const PDFIUM: Download = Download {
    url: "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium/8125/pdfium-mac-arm64.tgz",
    sha256: "4939bd935ac83ddc09a3a4f038bc43a19cea1660316a3667f26cb07a070e139d",
};

/// The parts of GStreamer's runtime package the app carries: `GLib` and the
/// libraries under it, the core plugins, playback, decoders (GStreamer's
/// own, libav, and Apple's through `VideoToolbox`), effects such as
/// deinterlacing, cameras and sound devices, and network streams.
const GSTREAMER_PARTS: &[&str] = &[
    "osx-framework",
    "base-system-1.0",
    "base-crypto",
    "gstreamer-1.0-core",
    "gstreamer-1.0-system",
    "gstreamer-1.0-playback",
    "gstreamer-1.0-codecs",
    "gstreamer-1.0-codecs-restricted",
    "gstreamer-1.0-libav",
    "gstreamer-1.0-effects",
    "gstreamer-1.0-capture",
    "gstreamer-1.0-net",
    "gstreamer-1.0-net-restricted",
];

/// Where the official framework expects to be installed; its pkg-config
/// files name it.
const FRAMEWORK_PREFIX: &str = "/Library/Frameworks/GStreamer.framework/Versions/1.0";

/// The rpath that finds the bundled GStreamer's libraries.
const GSTREAMER_RPATH: &str = "@executable_path/../Frameworks/GStreamer.framework/Versions/1.0/lib";

const APP_NAME: &str = "Opal Presenter.app";

pub fn dist(context: &Context) -> Result<(), String> {
    // First, so a mistake in its settings shows before the long build.
    let signing = Signing::from_env()?;
    let gstreamer = prepare_gstreamer(context)?;
    let pdfium = prepare_pdfium(context)?;

    let pkg_config = gstreamer.sdk.join("Versions/1.0/lib/pkgconfig");
    let release = context.build(&[
        // Only the framework's pkg-config files, never Homebrew's.
        ("PKG_CONFIG_LIBDIR", pkg_config.as_os_str()),
        ("PKG_CONFIG_PATH", OsStr::new("")),
        ("MACOSX_DEPLOYMENT_TARGET", OsStr::new("12.0")),
        // Cargo strips with the toolchain's rust-objcopy, which can't find
        // its libLLVM on macOS and aborts; `bundle` strips with Apple's own
        // tool instead.
        ("CARGO_PROFILE_RELEASE_STRIP", OsStr::new("false")),
    ])?;

    let stage = context.out.join("macos");
    fresh_dir(&stage)?;
    let app = stage.join(APP_NAME);
    bundle(context, &app, &release, &gstreamer.runtime, &pdfium)?;

    let packaging = context.root.join("packaging");
    signing.sign_app(&app, &packaging.join("macos/entitlements.plist"))?;
    // The app gets a ticket of its own, as well as the disk image, so it
    // still opens offline once it is copied out.
    signing.notarise(&app, &stage)?;

    let dmg = context.artefact("macos-arm64.dmg");
    make_dmg(&packaging, &stage, &app, &dmg)?;
    signing.sign_dmg(&dmg)?;
    signing.notarise(&dmg, &stage)?;
    println!("Wrote {}", dmg.display());
    Ok(())
}

/// GStreamer, unpacked: the whole framework to build against, and the
/// trimmed one the app carries.
struct GStreamer {
    sdk: PathBuf,
    runtime: PathBuf,
}

fn prepare_gstreamer(context: &Context) -> Result<GStreamer, String> {
    let folder = context
        .cache
        .join(format!("gstreamer-{GSTREAMER_VERSION}-macos"));
    let gstreamer = GStreamer {
        sdk: folder.join("sdk/GStreamer.framework"),
        runtime: folder.join("runtime/GStreamer.framework"),
    };
    let done = folder.join("unpacked");
    if done.is_file() {
        return Ok(gstreamer);
    }

    let runtime_pkg = context.fetch(&GSTREAMER_RUNTIME)?;
    let devel_pkg = context.fetch(&GSTREAMER_DEVEL)?;
    fresh_dir(&folder)?;
    let expanded = folder.join("expanded");
    // pkgutil makes the last folder itself, but not the ones above it.
    fs::create_dir_all(&expanded).map_err(|error| describe(&expanded, &error))?;
    for (name, pkg) in [("runtime", &runtime_pkg), ("devel", &devel_pkg)] {
        run(Command::new("pkgutil")
            .arg("--expand-full")
            .arg(pkg)
            .arg(expanded.join(name)))?;
    }

    // Everything, as the installer would lay it out, to build against.
    let versioned = gstreamer.sdk.join("Versions/1.0");
    for part in parts(&expanded.join("runtime"))?
        .into_iter()
        .chain(parts(&expanded.join("devel"))?)
    {
        let destination = if part_name(&part).starts_with("osx-framework") {
            gstreamer.sdk.clone()
        } else {
            versioned.clone()
        };
        run(Command::new("ditto")
            .arg(part.join("Payload"))
            .arg(&destination))?;
    }
    relocate_pkg_config(&versioned)?;

    // The parts the app carries, thinned to Apple Silicon below.
    for part in parts(&expanded.join("runtime"))? {
        let name = part_name(&part);
        let Some(wanted) = GSTREAMER_PARTS
            .iter()
            .find(|wanted| name.starts_with(&format!("{wanted}-{GSTREAMER_VERSION}")))
        else {
            continue;
        };
        let destination = if *wanted == "osx-framework" {
            gstreamer.runtime.clone()
        } else {
            gstreamer.runtime.join("Versions/1.0")
        };
        run(Command::new("ditto")
            .arg(part.join("Payload"))
            .arg(&destination))?;
    }
    trim_runtime(&gstreamer.runtime.join("Versions/1.0"))?;
    thin_to_arm64(&gstreamer.runtime.join("Versions/1.0"))?;

    fs::remove_dir_all(&expanded).map_err(|error| describe(&expanded, &error))?;
    fs::write(&done, GSTREAMER_VERSION).map_err(|error| describe(&done, &error))?;
    Ok(gstreamer)
}

/// The packages inside an expanded product package.
fn parts(expanded: &Path) -> Result<Vec<PathBuf>, String> {
    let mut parts = Vec::new();
    for entry in fs::read_dir(expanded).map_err(|error| describe(expanded, &error))? {
        let path = entry.map_err(|error| describe(expanded, &error))?.path();
        if path.extension().is_some_and(|extension| extension == "pkg")
            && path.join("Payload").is_dir()
        {
            parts.push(path);
        }
    }
    parts.sort();
    Ok(parts)
}

fn part_name(part: &Path) -> String {
    part.file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

/// Points the framework's pkg-config files at where it was unpacked.
fn relocate_pkg_config(versioned: &Path) -> Result<(), String> {
    let folder = versioned.join("lib/pkgconfig");
    let here = versioned.to_string_lossy();
    for entry in fs::read_dir(&folder).map_err(|error| describe(&folder, &error))? {
        let path = entry.map_err(|error| describe(&folder, &error))?.path();
        if path.extension().is_none_or(|extension| extension != "pc") {
            continue;
        }
        let text = fs::read_to_string(&path).map_err(|error| describe(&path, &error))?;
        if text.contains(FRAMEWORK_PREFIX) {
            fs::write(&path, text.replace(FRAMEWORK_PREFIX, &here))
                .map_err(|error| describe(&path, &error))?;
        }
    }
    Ok(())
}

/// Removes what a running app never uses: command-line tools, headers,
/// static libraries, pkg-config files, documentation and the plugins Opal
/// leaves out.
fn trim_runtime(versioned: &Path) -> Result<(), String> {
    for unused in [
        "bin",
        "include",
        "Headers",
        "lib/pkgconfig",
        "share/doc",
        "share/gtk-doc",
        "share/man",
    ] {
        let path = versioned.join(unused);
        if path.exists() {
            fs::remove_dir_all(&path).map_err(|error| describe(&path, &error))?;
        }
    }
    let lib = versioned.join("lib");
    for entry in fs::read_dir(&lib).map_err(|error| describe(&lib, &error))? {
        let path = entry.map_err(|error| describe(&lib, &error))?.path();
        let unused = path
            .extension()
            .is_some_and(|extension| extension == "a" || extension == "la");
        if unused {
            fs::remove_file(&path).map_err(|error| describe(&path, &error))?;
        }
    }
    remove_left_out_plugins(&lib.join("gstreamer-1.0"))?;
    // Links to the folders just removed, and a stray file at the
    // framework's top, which code signing refuses to seal.
    let framework = versioned.parent().and_then(Path::parent);
    let mut strays = vec![versioned.join("Commands"), versioned.join("Headers")];
    if let Some(framework) = framework {
        strays.extend(["Commands", "Headers", ".gitignore"].map(|name| framework.join(name)));
    }
    for path in strays {
        if path.symlink_metadata().is_ok() {
            fs::remove_file(&path).map_err(|error| describe(&path, &error))?;
        }
    }
    Ok(())
}

/// Keeps only the Apple Silicon half of every universal program and
/// library under `folder`, which halves GStreamer's size.
fn thin_to_arm64(folder: &Path) -> Result<(), String> {
    for entry in fs::read_dir(folder).map_err(|error| describe(folder, &error))? {
        let entry = entry.map_err(|error| describe(folder, &error))?;
        let path = entry.path();
        let kind = entry.file_type().map_err(|error| describe(&path, &error))?;
        if kind.is_dir() {
            thin_to_arm64(&path)?;
        } else if kind.is_file() && is_universal(&path)? {
            run(Command::new("lipo")
                .arg(&path)
                .args(["-thin", "arm64", "-output"])
                .arg(&path))?;
        }
    }
    Ok(())
}

/// Whether `path` is a universal (fat) Mach-O file, by its first bytes.
fn is_universal(path: &Path) -> Result<bool, String> {
    let mut magic = [0; 4];
    let mut file = fs::File::open(path).map_err(|error| describe(path, &error))?;
    Ok(file.read_exact(&mut magic).is_ok() && matches!(magic, [0xCA, 0xFE, 0xBA, 0xBE | 0xBF]))
}

fn prepare_pdfium(context: &Context) -> Result<PathBuf, String> {
    let archive = context.fetch(&PDFIUM)?;
    let folder = context.cache.join("pdfium-8125-mac-arm64");
    if !folder.join("lib/libpdfium.dylib").is_file() {
        fresh_dir(&folder)?;
        run(Command::new("tar")
            .arg("-xzf")
            .arg(&archive)
            .arg("-C")
            .arg(&folder))?;
    }
    Ok(folder)
}

fn bundle(
    context: &Context,
    app: &Path,
    release: &Path,
    gstreamer: &Path,
    pdfium: &Path,
) -> Result<(), String> {
    let contents = app.join("Contents");
    let packaging = context.root.join("packaging");

    let plist = fs::read_to_string(packaging.join("macos/Info.plist"))
        .map_err(|error| describe(&packaging.join("macos/Info.plist"), &error))?
        .replace("@VERSION@", context.numeric_version())
        .replace("@BUILD@", context.numeric_version());
    let plist_path = contents.join("Info.plist");
    fs::create_dir_all(&contents).map_err(|error| describe(&contents, &error))?;
    fs::write(&plist_path, plist).map_err(|error| describe(&plist_path, &error))?;

    for program in ["opal-presenter", "opal-mcp-stdio"] {
        let to = contents.join("MacOS").join(program);
        copy_file(&release.join(program), &to)?;
        // The debug information the release profile would have stripped.
        run(Command::new("strip").arg("-S").arg(&to))?;
    }
    copy_file(
        &packaging.join("icons/opal-presenter.icns"),
        &contents.join("Resources/opal-presenter.icns"),
    )?;
    // macOS 26 and later draw the icon from the compiled asset catalogue,
    // in light, dark, clear and tinted; earlier versions use the .icns.
    copy_file(
        &packaging.join("icons/Assets.car"),
        &contents.join("Resources/Assets.car"),
    )?;

    let frameworks = contents.join("Frameworks");
    run(Command::new("ditto")
        .arg(gstreamer)
        .arg(frameworks.join("GStreamer.framework")))?;
    copy_file(
        &pdfium.join("lib/libpdfium.dylib"),
        &frameworks.join("libpdfium.dylib"),
    )?;

    let licences = contents.join("Resources/Licences");
    copy_file(
        &context.root.join("LICENSE"),
        &licences.join("Opal Presenter.txt"),
    )?;
    copy_file(&pdfium.join("LICENSE"), &licences.join("pdfium.txt"))?;
    write_notices(context, &licences, pdfium)?;

    run(Command::new("install_name_tool")
        .args(["-add_rpath", GSTREAMER_RPATH])
        .arg(contents.join("MacOS/opal-presenter")))
}

fn make_dmg(packaging: &Path, stage: &Path, app: &Path, dmg: &Path) -> Result<(), String> {
    let contents = stage.join("dmg");
    fresh_dir(&contents)?;
    run(Command::new("ditto").arg(app).arg(contents.join(APP_NAME)))?;
    // A link to drag the app onto. (`ln`, so this file builds everywhere.)
    run(Command::new("ln")
        .args(["-s", "/Applications"])
        .arg(contents.join("Applications")))?;
    // Finder's window: Opal's background, the app beside Applications, no
    // toolbar. The layout (`DS_Store`) names the background on a volume
    // called "Opal Presenter", so the volume keeps that name.
    for (from, to) in [
        ("DS_Store", ".DS_Store"),
        ("background.tiff", ".background.tiff"),
    ] {
        let from = packaging.join("macos/dmg").join(from);
        fs::copy(&from, contents.join(to)).map_err(|error| describe(&from, &error))?;
    }
    if dmg.exists() {
        fs::remove_file(dmg).map_err(|error| describe(dmg, &error))?;
    }
    run(Command::new("hdiutil")
        .args(["create", "-volname", "Opal Presenter", "-fs", "HFS+"])
        .args(["-format", "ULFO", "-srcfolder"])
        .arg(&contents)
        .arg(dmg))
}
