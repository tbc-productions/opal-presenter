//! Presentations converted to pictures that Opal shows itself, with its
//! own transitions, on every output.
//!
//! - PDFs are drawn page by page with pdfium, a library downloaded
//!   separately (pdfium-binaries) and found at run time: `OPAL_PDFIUM`
//!   (the library file, or a folder holding it), beside Opal's program (and
//!   in a macOS app's `Frameworks` or Linux's `../lib`), Opal's data folder's
//!   `pdfium` folder, then wherever the system finds libraries.
//! - Keynote and `PowerPoint` files are exported by the app itself, each
//!   slide as a PNG: on macOS through `AppleScript`, on Windows through
//!   PowerShell and `PowerPoint`'s COM automation.
//! - Impress files, and `PowerPoint` files when neither app may be used,
//!   are converted to a PDF by LibreOffice, then drawn as PDFs are.
//!
//! [`to_pdf`] makes a PDF the same ways, for `library.convert_to_pdf`.
//!
//! Pictures are kept in Opal's cache, never in a library, under
//! `presentations/<BLAKE3 of the file>/`: each picture as
//! `assets/<first two hex digits>/<BLAKE3>.png` (the library's asset layout,
//! so the renderer reads them as it reads a library's files) and their
//! order in `pages.txt`. A file converted once is not converted again.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use opal_api::{ApiError, PresentationApp, PresentationSettings};
use opal_model::presentation::PresentationType;

use crate::{App, libreoffice};
use opal_core::ports::Progress;
use pdfium_render::prelude::{PdfRenderConfig, Pdfium};

/// How wide pictures are drawn, in pixels: enough for a 1080p output.
const WIDTH: i32 = 1920;
/// The tallest a picture may be, for very tall pages.
const MAX_HEIGHT: i32 = 2160;

/// A presentation converted to pictures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pictures {
    /// The folder holding them, laid out like a library's assets.
    pub root: PathBuf,
    /// Each slide's picture, by its BLAKE3 hash, in order.
    pub pages: Vec<String>,
}

/// Converts `file` (a `kind` presentation) to pictures, or finds them in
/// `cache` from before, with the apps `settings` let Opal use. Slides made
/// are reported to `progress`; once it is stopped, the conversion ends and
/// what it made is deleted.
///
/// # Errors
///
/// [`ApiError::PresentationNotImported`] when the file is empty, isn't
/// what its name says, has no slides or went missing,
/// [`ApiError::NoPresentationApp`] when nothing here can convert this kind
/// of file (no pdfium for a PDF, no app for the others), and
/// [`ApiError::PresentationAppFailed`] when converting fails (its problem
/// is `stopped` when it was stopped).
pub fn convert(
    file: &Path,
    kind: &PresentationType,
    cache: &Path,
    settings: &PresentationSettings,
    progress: &Progress,
) -> Result<Pictures, ApiError> {
    let not_imported = |reason: &str| ApiError::PresentationNotImported {
        file: file
            .file_name()
            .map_or_default(|name| name.to_string_lossy().into_owned()),
        reason: reason.to_owned(),
    };
    let bytes = std::fs::read(file).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => not_imported("missing"),
        _ => failed("Opal", error.to_string()),
    })?;
    if bytes.is_empty() {
        return Err(not_imported("empty"));
    }
    if !looks_like(kind, &bytes) {
        return Err(not_imported("unreadable"));
    }
    let root = cache
        .join("presentations")
        .join(blake3::hash(&bytes).to_hex().as_str());
    drop(bytes);
    if let Some(pages) = read_index(&root) {
        let count = pages.len() as u64;
        progress.report(count, Some(count));
        return Ok(Pictures { root, pages });
    }
    let made = make(file, kind, &root, settings, progress);
    if progress.stopped() || made.is_err() {
        // Nothing half made is left behind.
        let _ = std::fs::remove_dir_all(&root);
    }
    if progress.stopped() {
        return Err(failed("Opal", crate::STOPPED.to_owned()));
    }
    match made {
        Ok(pages) if pages.is_empty() => Err(not_imported("no_slides")),
        Ok(pages) => Ok(Pictures { root, pages }),
        // pdfium says little that helps about a file it can't read.
        Err(ApiError::PresentationAppFailed { app, .. }) if app == PDFIUM => {
            Err(not_imported("unreadable"))
        }
        Err(error) => Err(error),
    }
}

/// Converts `file` and writes its pictures under `root`, the index last.
fn make(
    file: &Path,
    kind: &PresentationType,
    root: &Path,
    settings: &PresentationSettings,
    progress: &Progress,
) -> Result<Vec<String>, ApiError> {
    let stopped = || progress.stopped();
    let mut pages = Vec::new();
    let mut keep = |png: &[u8]| -> Result<(), ApiError> {
        let hash = blake3::hash(png).to_hex().to_string();
        let path = root
            .join("assets")
            .join(&hash[..2])
            .join(format!("{hash}.png"));
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(|e| failed("Opal", e.to_string()))?;
        }
        std::fs::write(&path, png).map_err(|e| failed("Opal", e.to_string()))?;
        pages.push(hash);
        Ok(())
    };
    match kind {
        PresentationType::Pdf => pdf_pages(file, progress, &mut keep)?,
        other => {
            if let Some(app) = App::for_type(other, settings) {
                progress.report(0, None);
                #[cfg(target_os = "macos")]
                if app == App::PowerPoint && pdfium().is_some() {
                    powerpoint_pages(file, progress, &mut keep)?;
                    return finish(root, pages, progress);
                }
                let pictures = app_pages(file, app, &stopped)?;
                // An app that says it is done but saved nothing (as a
                // sandboxed app does when it may not write there).
                if pictures.is_empty() && !stopped() {
                    return Err(failed(app.name(), NOTHING_SAVED.to_owned()));
                }
                let total = pictures.len() as u64;
                for (done, png) in pictures.iter().enumerate() {
                    if stopped() {
                        break;
                    }
                    keep(png)?;
                    progress.report(done as u64 + 1, Some(total));
                }
            } else {
                let soffice = libreoffice_for(other, settings)?;
                let pdf = scratch(file, "pdf")?.join("presentation.pdf");
                progress.report(0, None);
                let made = libreoffice::to_pdf(&soffice, file, &pdf, &stopped)
                    .map_err(|problem| failed("LibreOffice", problem))
                    .and_then(|()| pdf_pages(&pdf, progress, &mut keep));
                if let Some(folder) = pdf.parent() {
                    let _ = std::fs::remove_dir_all(folder);
                }
                made?;
            }
        }
    }
    finish(root, pages, progress)
}

/// Writes the index of `pages` under `root`, last, so a conversion cut
/// short is done again next time.
fn finish(root: &Path, pages: Vec<String>, progress: &Progress) -> Result<Vec<String>, ApiError> {
    if progress.stopped() || pages.is_empty() {
        return Ok(Vec::new());
    }
    let index = root.join("pages.txt");
    let temporary = root.join("pages.txt.part");
    std::fs::write(&temporary, pages.join("\n")).map_err(|e| failed("Opal", e.to_string()))?;
    std::fs::rename(&temporary, &index).map_err(|e| failed("Opal", e.to_string()))?;
    Ok(pages)
}

/// What an app that saved nothing is said to have done.
const NOTHING_SAVED: &str =
    "it didn’t save any slides. Open the file in it to check, then add it again";

/// How long `PowerPoint` may be busy before it is brought forward, in case
/// it is asking the operator something (such as for access to Opal's
/// folder, the first time).
#[cfg(target_os = "macos")]
const SHOW_POWERPOINT_AFTER: std::time::Duration = std::time::Duration::from_secs(15);

/// Where `PowerPoint` is given files to export, best first: its own
/// sandbox container, where it reads and writes without asking, then
/// Opal's data folder (for an older, unsandboxed copy, or when macOS
/// keeps Opal out of the container; `PowerPoint` then asks for the folder).
#[cfg(target_os = "macos")]
fn powerpoint_folders() -> Vec<PathBuf> {
    let container = std::env::var_os("HOME")
        .map(|home| {
            PathBuf::from(home)
                .join("Library/Containers")
                .join(crate::apple::POWERPOINT_ID)
                .join("Data/Library/Caches")
        })
        .filter(|caches| caches.is_dir())
        .map(|caches| caches.join("Opal Presenter"));
    let own = opal_dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("PowerPoint export");
    container.into_iter().chain([own]).collect()
}

/// Copies `file` into a new folder named `name` under the first of
/// `places` that lets it, beside an empty `export.pdf` (`PowerPoint` saves
/// only over a file that is there already). Returns the folder.
#[cfg(any(target_os = "macos", test))]
fn staged_for_export(file: &Path, places: &[PathBuf], name: &str) -> std::io::Result<PathBuf> {
    let mut last = std::io::Error::from(std::io::ErrorKind::NotFound);
    for place in places {
        let folder = place.join(name);
        let staged = std::fs::create_dir_all(&folder)
            .and_then(|()| std::fs::copy(file, folder.join(file.file_name().unwrap_or_default())))
            .and_then(|_| std::fs::write(folder.join("export.pdf"), b""));
        match staged {
            Ok(()) => return Ok(folder),
            Err(error) => {
                let _ = std::fs::remove_dir_all(&folder);
                last = error;
            }
        }
    }
    Err(last)
}

/// `PowerPoint` on macOS is sandboxed: it may write only to folders the
/// operator has let it, and asks (Grant File Access) for anywhere else. Its
/// own container is always its own, so a copy of the file goes there,
/// `PowerPoint` opens the copy (never the operator's file, which `AutoSave`
/// could change, on `OneDrive` say), saves it as a PDF beside it, and the
/// PDF is drawn page by page as PDFs are. The copy and the PDF go after.
#[cfg(target_os = "macos")]
fn powerpoint_pages(
    file: &Path,
    progress: &Progress,
    keep: &mut dyn FnMut(&[u8]) -> Result<(), ApiError>,
) -> Result<(), ApiError> {
    let app = App::PowerPoint;
    let scripts = crate::apple::scripts_for(app).ok_or_else(|| ApiError::NoPresentationApp {
        kind: "powerpoint".to_owned(),
    })?;
    let name = format!(
        "{}-{}",
        std::process::id(),
        blake3::hash(file.as_os_str().as_encoded_bytes()).to_hex()
    );
    let folder = staged_for_export(file, &powerpoint_folders(), &name)
        .map_err(|e| failed("Opal", e.to_string()))?;
    let copy = folder.join(file.file_name().unwrap_or_default());
    let out = folder.join("export.pdf");
    let result = (|| {
        let opened = std::process::Command::new("/usr/bin/open")
            .args(["-g", "-b", crate::apple::POWERPOINT_ID])
            .arg(&copy)
            .status()
            .map_err(|e| failed(app.name(), e.to_string()))?;
        if !opened.success() {
            return Err(failed(app.name(), "it couldn’t open the file".to_owned()));
        }
        let name = file
            .file_name()
            .map_or_default(|n| n.to_string_lossy().into_owned());
        let script = scripts.export_opened_pdf(&name, &out.to_string_lossy());
        let started = std::time::Instant::now();
        let shown = std::sync::atomic::AtomicBool::new(false);
        let stopped = || {
            if started.elapsed() > SHOW_POWERPOINT_AFTER
                && !shown.swap(true, std::sync::atomic::Ordering::Relaxed)
            {
                let _ = std::process::Command::new("/usr/bin/open")
                    .args(["-b", crate::apple::POWERPOINT_ID])
                    .status();
            }
            progress.stopped()
        };
        crate::apple::run_until(&script, EXPORT_LIMIT, &stopped).map_err(|e| e.into_api(app))?;
        let made = std::fs::read(&out).is_ok_and(|bytes| bytes.starts_with(b"%PDF-"));
        if !made {
            return Err(failed(app.name(), NOTHING_SAVED.to_owned()));
        }
        pdf_pages(&out, progress, keep).map_err(|error| match error {
            ApiError::PresentationAppFailed { problem, .. } => failed(app.name(), problem),
            other => other,
        })
    })();
    let _ = std::fs::remove_dir_all(&folder);
    result
}

/// Whether `bytes` start as a `kind` file does: a PDF with `%PDF-`,
/// PowerPoint, Keynote and Impress files as zip files (or, for old
/// PowerPoint files, as Office's compound files).
fn looks_like(kind: &PresentationType, bytes: &[u8]) -> bool {
    const ZIP: &[u8] = b"PK\x03\x04";
    const COMPOUND: &[u8] = &[0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];
    match kind {
        // Some PDFs have a little before their header.
        PresentationType::Pdf => bytes
            .get(..1024.min(bytes.len()))
            .is_some_and(|start| start.windows(5).any(|w| w == b"%PDF-")),
        PresentationType::Powerpoint => bytes.starts_with(ZIP) || bytes.starts_with(COMPOUND),
        PresentationType::Keynote | PresentationType::Impress => bytes.starts_with(ZIP),
        PresentationType::Unknown(_) => true,
    }
}

/// Converts `file` (a `kind` presentation) to a PDF at `out`, with the app
/// that shows it (`PowerPoint` or Keynote) or else LibreOffice, of those
/// `settings` let Opal use.
///
/// # Errors
///
/// [`ApiError::NoPresentationApp`] when nothing here can convert it, and
/// [`ApiError::PresentationAppFailed`] when converting fails.
pub fn to_pdf(
    file: &Path,
    kind: &PresentationType,
    out: &Path,
    settings: &PresentationSettings,
) -> Result<(), ApiError> {
    if let Some(app) = App::for_type(kind, settings) {
        return app_pdf(file, app, out);
    }
    let soffice = libreoffice_for(kind, settings)?;
    libreoffice::to_pdf(&soffice, file, out, &|| false)
        .map_err(|problem| failed("LibreOffice", problem))
}

/// `ApiError::PresentationAppFailed` for `app`.
fn failed(app: &str, problem: String) -> ApiError {
    ApiError::PresentationAppFailed {
        app: app.to_owned(),
        problem,
    }
}

/// LibreOffice, when it is installed, may be used and converts `kind`.
fn libreoffice_for(
    kind: &PresentationType,
    settings: &PresentationSettings,
) -> Result<PathBuf, ApiError> {
    libreoffice::find()
        .filter(|_| settings.uses(PresentationApp::Libreoffice) && libreoffice::converts(kind))
        .ok_or_else(|| ApiError::NoPresentationApp {
            kind: kind.to_string(),
        })
}

/// A new empty folder of Opal's own for converting `file`.
fn scratch(file: &Path, what: &str) -> Result<PathBuf, ApiError> {
    let folder = std::env::temp_dir().join(format!(
        "opal-{what}-{}-{}",
        std::process::id(),
        blake3::hash(file.as_os_str().as_encoded_bytes()).to_hex()
    ));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).map_err(|e| failed("Opal", e.to_string()))?;
    Ok(folder)
}

/// The pages listed in `root`'s index, when every picture is there.
fn read_index(root: &Path) -> Option<Vec<String>> {
    let text = std::fs::read_to_string(root.join("pages.txt")).ok()?;
    let pages: Vec<String> = text.lines().map(str::to_owned).collect();
    let whole = !pages.is_empty()
        && pages.iter().all(|hash| {
            hash.len() == 64
                && root
                    .join("assets")
                    .join(&hash[..2])
                    .join(format!("{hash}.png"))
                    .is_file()
        });
    whole.then_some(pages)
}

/// pdfium, loaded the first time it is needed, or `None` when it can't be
/// found.
fn pdfium() -> Option<&'static Pdfium> {
    static PDFIUM: OnceLock<Option<Pdfium>> = OnceLock::new();
    PDFIUM
        .get_or_init(|| {
            let bindings = library_candidates()
                .into_iter()
                .find_map(|path| Pdfium::bind_to_library(path).ok())
                .or_else(|| Pdfium::bind_to_system_library().ok())?;
            Some(Pdfium::new(bindings))
        })
        .as_ref()
}

/// Where pdfium may be, most specific first.
fn library_candidates() -> Vec<PathBuf> {
    let mut folders = Vec::new();
    if let Some(given) = std::env::var_os("OPAL_PDFIUM").map(PathBuf::from) {
        if given.is_file() {
            return vec![given];
        }
        folders.push(given);
    }
    if let Some(program) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_owned))
    {
        folders.push(program.join("../Frameworks"));
        folders.push(program.join("../lib"));
        folders.push(program);
    }
    if let Some(data) = opal_dirs::data_dir() {
        folders.push(data.join("pdfium"));
    }
    folders
        .into_iter()
        .map(|folder| Pdfium::pdfium_platform_library_name_at_path(&folder))
        .filter(|path| path.is_file())
        .collect()
}

/// Whether pdfium can be found here, so PDFs can be shown as pictures.
#[must_use]
pub fn pdfium_available() -> bool {
    pdfium().is_some()
}

/// What pdfium is called in errors, which never reach people as they are.
const PDFIUM: &str = "pdfium";

/// Draws each page of the PDF at `file` as a PNG and hands it to `keep`,
/// reporting each to `progress` and ending early once it is stopped.
fn pdf_pages(
    file: &Path,
    progress: &Progress,
    keep: &mut dyn FnMut(&[u8]) -> Result<(), ApiError>,
) -> Result<(), ApiError> {
    let failed = |problem: String| ApiError::PresentationAppFailed {
        app: PDFIUM.to_owned(),
        problem,
    };
    let Some(pdfium) = pdfium() else {
        return Err(ApiError::NoPresentationApp {
            kind: "pdf".to_owned(),
        });
    };
    let document = pdfium
        .load_pdf_from_file(file, None)
        .map_err(|e| failed(e.to_string()))?;
    let config = PdfRenderConfig::new()
        .set_target_width(WIDTH)
        .set_maximum_height(MAX_HEIGHT)
        .render_form_data(true);
    let total = u64::try_from(document.pages().len()).unwrap_or(0);
    progress.report(0, Some(total));
    // pdfium draws one page at a time; the pictures are made into PNGs on
    // other threads meanwhile, then kept in order.
    let workers = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 6));
    let (send, receive) = std::sync::mpsc::sync_channel::<(usize, u32, u32, Vec<u8>)>(workers);
    let receive = std::sync::Mutex::new(receive);
    let made = std::sync::Mutex::new(std::collections::BTreeMap::new());
    let done = std::sync::atomic::AtomicU64::new(0);
    let drawn: Result<(), ApiError> = std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let job = receive
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .recv();
                    let Ok((index, width, height, rgba)) = job else {
                        break;
                    };
                    let png = encode(width, height, &rgba);
                    made.lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .insert(index, png);
                    let count = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                    progress.report(count, Some(total));
                }
            });
        }
        let send = send;
        for (index, page) in document.pages().iter().enumerate() {
            if progress.stopped() {
                break;
            }
            let bitmap = page
                .render_with_config(&config)
                .map_err(|e| failed(e.to_string()))?;
            let (width, height) = (
                u32::try_from(bitmap.width()).unwrap_or(0),
                u32::try_from(bitmap.height()).unwrap_or(0),
            );
            if send
                .send((index, width, height, bitmap.as_rgba_bytes()))
                .is_err()
            {
                break;
            }
        }
        Ok(())
    });
    drawn?;
    if progress.stopped() {
        return Ok(());
    }
    for png in made
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .into_values()
    {
        keep(&png.map_err(failed)?)?;
    }
    Ok(())
}

/// Draws page `page` (0 is the first) of the PDF at `file` with its
/// longest side at most `longest` pixels, keeping its shape: its width,
/// height and RGBA pixels. For thumbnails.
///
/// # Errors
///
/// When pdfium is missing, or the file can't be read or has no such page,
/// in English.
pub fn pdf_page(file: &Path, page: u32, longest: u32) -> Result<(u32, u32, Vec<u8>), String> {
    let pdfium = pdfium().ok_or("pdfium is missing")?;
    let document = pdfium
        .load_pdf_from_file(file, None)
        .map_err(|e| e.to_string())?;
    let index = i32::try_from(page).map_err(|e| e.to_string())?;
    let page = document.pages().get(index).map_err(|e| e.to_string())?;
    let side = i32::try_from(longest.max(1)).unwrap_or(i32::MAX);
    let config = PdfRenderConfig::new()
        .set_target_width(side)
        .set_maximum_width(side)
        .set_maximum_height(side)
        .render_form_data(true);
    let bitmap = page
        .render_with_config(&config)
        .map_err(|e| e.to_string())?;
    let (width, height) = (
        u32::try_from(bitmap.width()).unwrap_or(0),
        u32::try_from(bitmap.height()).unwrap_or(0),
    );
    if width == 0 || height == 0 {
        return Err("the page is empty".into());
    }
    Ok((width, height, bitmap.as_rgba_bytes()))
}

/// How many pages the PDF at `file` has. For printing it a page at a time
/// with [`pdf_page`].
///
/// # Errors
///
/// When pdfium is missing or the file can't be read, in English.
pub fn pdf_page_count(file: &Path) -> Result<u32, String> {
    let pdfium = pdfium().ok_or("pdfium is missing")?;
    let document = pdfium
        .load_pdf_from_file(file, None)
        .map_err(|e| e.to_string())?;
    Ok(u32::try_from(document.pages().len()).unwrap_or(0))
}

/// The text of every page of the PDF at `file`, page after page, a line
/// per line. For reading songs from PDFs.
///
/// # Errors
///
/// When pdfium is missing, or the file can't be read, in English.
pub fn pdf_text(file: &Path) -> Result<String, String> {
    let pdfium = pdfium().ok_or("pdfium is missing")?;
    let document = pdfium
        .load_pdf_from_file(file, None)
        .map_err(|e| e.to_string())?;
    let mut text = String::new();
    for page in document.pages().iter() {
        let page_text = page.text().map_err(|e| e.to_string())?;
        text.push_str(&page_text.all());
        text.push('\n');
    }
    Ok(text)
}

/// RGBA pixels as a PNG.
fn encode(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        // Quick to make: a slide's picture is made once and kept, and a
        // smaller file isn't worth seconds per slide.
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(rgba).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

/// How long an app may take to export a presentation.
#[cfg(any(target_os = "macos", windows))]
const EXPORT_LIMIT: std::time::Duration = std::time::Duration::from_secs(180);

/// Each slide of a Keynote or `PowerPoint` file, exported by `app` as a
/// PNG, in order.
fn app_pages(file: &Path, app: App, stopped: &dyn Fn() -> bool) -> Result<Vec<Vec<u8>>, ApiError> {
    let out = scratch(file, "export")?;
    let exported = export_with(file, app, &out, stopped);
    let pages = exported
        .and_then(|()| exported_pictures(&out).map_err(|problem| failed(app.name(), problem)));
    let _ = std::fs::remove_dir_all(&out);
    pages
}

/// Has `app` export each slide of `file` as a PNG into the folder `out`.
#[cfg_attr(
    not(any(target_os = "macos", windows)),
    allow(clippy::unnecessary_wraps, reason = "other systems can export")
)]
fn export_with(
    file: &Path,
    app: App,
    out: &Path,
    stopped: &dyn Fn() -> bool,
) -> Result<(), ApiError> {
    #[cfg(target_os = "macos")]
    {
        let scripts =
            crate::apple::scripts_for(app).ok_or_else(|| ApiError::NoPresentationApp {
                kind: app.name().to_owned(),
            })?;
        let script = scripts.export_pictures(&file.to_string_lossy(), &out.to_string_lossy());
        crate::apple::run_until(&script, EXPORT_LIMIT, stopped)
            .map(drop)
            .map_err(|error| error.into_api(app))
    }
    #[cfg(windows)]
    {
        let script =
            crate::powershell::export_pictures(&file.to_string_lossy(), &out.to_string_lossy());
        crate::powershell::run_until(&script, EXPORT_LIMIT, false, stopped)
            .map_err(|error| error.into_api(app))
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = (file, out, stopped);
        Err(ApiError::NoPresentationApp {
            kind: app.name().to_owned(),
        })
    }
}

/// Has `app` save `file` as a PDF at `out`.
fn app_pdf(file: &Path, app: App, out: &Path) -> Result<(), ApiError> {
    // PowerPoint on macOS saves only over a file that is there already.
    std::fs::write(out, b"").map_err(|e| failed("Opal", e.to_string()))?;
    #[cfg(target_os = "macos")]
    {
        let scripts =
            crate::apple::scripts_for(app).ok_or_else(|| ApiError::NoPresentationApp {
                kind: app.name().to_owned(),
            })?;
        let script = scripts.export_pdf(&file.to_string_lossy(), &out.to_string_lossy());
        crate::apple::run(&script, EXPORT_LIMIT)
            .map(drop)
            .map_err(|error| error.into_api(app))
    }
    #[cfg(windows)]
    {
        let script = crate::powershell::export_pdf(&file.to_string_lossy(), &out.to_string_lossy());
        crate::powershell::run(&script, EXPORT_LIMIT, false).map_err(|error| error.into_api(app))
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = file;
        Err(ApiError::NoPresentationApp {
            kind: app.name().to_owned(),
        })
    }
}

/// The PNGs an app wrote under `folder` (perhaps in a folder of their
/// own), in slide order: by the number in each name.
fn exported_pictures(folder: &Path) -> Result<Vec<Vec<u8>>, String> {
    let mut found = Vec::new();
    let mut folders = vec![folder.to_owned()];
    while let Some(next) = folders.pop() {
        for entry in std::fs::read_dir(&next).map_err(|e| e.to_string())? {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.is_dir() {
                folders.push(path);
            } else if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("png"))
            {
                found.push(path);
            }
        }
    }
    found.sort_by_key(|path| slide_number(path));
    found
        .iter()
        .map(|path| std::fs::read(path).map_err(|e| e.to_string()))
        .collect()
}

/// The last number in a file's name ("Slide12.png", "deck.012.png"), for
/// putting exported slides in order.
fn slide_number(path: &Path) -> (u64, String) {
    let name = path
        .file_stem()
        .map_or_default(|s| s.to_string_lossy().into_owned());
    let digits: String = name
        .chars()
        .rev()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    (digits.parse().unwrap_or(0), name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn a_file_is_staged_in_the_first_place_that_takes_it() {
        let dir = std::env::temp_dir().join(format!("opal-staged-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("deck.pptx");
        std::fs::write(&file, b"deck").unwrap();
        // A file stands where the first place's folder would go.
        let closed = dir.join("closed");
        std::fs::write(&closed, b"").unwrap();
        let open = dir.join("open");
        let folder = staged_for_export(&file, &[closed.clone(), open.clone()], "1-a").unwrap();
        assert_eq!(folder, open.join("1-a"));
        assert_eq!(std::fs::read(folder.join("deck.pptx")).unwrap(), b"deck");
        assert_eq!(std::fs::read(folder.join("export.pdf")).unwrap(), b"");
        assert!(staged_for_export(&file, &[closed], "1-a").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn exported_slides_sort_by_their_numbers() {
        let mut names = ["Slide10.png", "Slide2.png", "Slide1.png", "deck.003.png"]
            .map(PathBuf::from)
            .to_vec();
        names.sort_by_key(|p| slide_number(p));
        let names: Vec<String> = names
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            ["Slide1.png", "Slide2.png", "deck.003.png", "Slide10.png"]
        );
    }

    #[test]
    fn a_whole_index_is_reused_and_a_broken_one_is_not() {
        let root = std::env::temp_dir().join(format!("opal-pictures-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let hash = "ab".repeat(32);
        std::fs::create_dir_all(root.join("assets/ab")).unwrap();
        std::fs::write(root.join("pages.txt"), &hash).unwrap();
        assert_eq!(read_index(&root), None, "the picture is missing");
        std::fs::write(root.join(format!("assets/ab/{hash}.png")), b"png").unwrap();
        assert_eq!(read_index(&root), Some(vec![hash]));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Draws a small PDF when pdfium is here (it is a separate download, so
    /// machines without it skip this).
    #[test]
    fn a_pdf_becomes_one_picture_a_page() {
        if !pdfium_available() {
            eprintln!("SKIPPED: pdfium is not installed here");
            return;
        }
        let dir = std::env::temp_dir().join(format!("opal-pdf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("two.pdf");
        std::fs::write(&file, two_page_pdf()).unwrap();
        let settings = PresentationSettings::default();
        let cache = dir.join("cache");
        let pictures = convert(
            &file,
            &PresentationType::Pdf,
            &cache,
            &settings,
            &Progress::default(),
        )
        .unwrap();
        assert_eq!(pictures.pages.len(), 2);
        let again = convert(
            &file,
            &PresentationType::Pdf,
            &cache,
            &settings,
            &Progress::default(),
        )
        .unwrap();
        assert_eq!(again, pictures, "the second time comes from the cache");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn nothing_converts_with_every_app_turned_off() {
        let off = PresentationSettings {
            apps_off: PresentationApp::ALL.to_vec(),
            ..PresentationSettings::default()
        };
        let dir = std::env::temp_dir().join(format!("opal-off-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("talk.odp");
        std::fs::write(&file, b"PK\x03\x04 not really").unwrap();
        for kind in [PresentationType::Impress, PresentationType::Powerpoint] {
            assert_eq!(
                convert(&file, &kind, &dir.join("cache"), &off, &Progress::default()),
                Err(ApiError::NoPresentationApp {
                    kind: kind.to_string()
                })
            );
            assert_eq!(
                to_pdf(&file, &kind, &dir.join("out.pdf"), &off),
                Err(ApiError::NoPresentationApp {
                    kind: kind.to_string()
                })
            );
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A folder of its own for a test.
    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("opal-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn reason(result: Result<Pictures, ApiError>) -> String {
        match result {
            Err(ApiError::PresentationNotImported { reason, .. }) => reason,
            other => panic!("expected a file that isn't imported, not {other:?}"),
        }
    }

    #[test]
    fn empty_damaged_and_missing_files_say_so() {
        let dir = folder("bad-files");
        let settings = PresentationSettings::default();
        let cache = dir.join("cache");
        let convert = |name: &str, kind: PresentationType| {
            convert(
                &dir.join(name),
                &kind,
                &cache,
                &settings,
                &Progress::default(),
            )
        };
        std::fs::write(dir.join("Empty.pdf"), b"").unwrap();
        std::fs::write(dir.join("Empty.pptx"), b"").unwrap();
        assert_eq!(reason(convert("Empty.pdf", PresentationType::Pdf)), "empty");
        assert_eq!(
            reason(convert("Empty.pptx", PresentationType::Powerpoint)),
            "empty"
        );
        // Random bytes are no presentation, whatever their name says.
        let noise: Vec<u8> = (0..4096u32)
            .map(|n| n.wrapping_mul(2_654_435_761).to_be_bytes()[1])
            .collect();
        for (name, kind) in [
            ("Broken.pdf", PresentationType::Pdf),
            ("Broken.pptx", PresentationType::Powerpoint),
            ("Broken.key", PresentationType::Keynote),
            ("Broken.odp", PresentationType::Impress),
        ] {
            std::fs::write(dir.join(name), &noise).unwrap();
            assert_eq!(reason(convert(name, kind)), "unreadable", "{name}");
        }
        assert_eq!(
            reason(convert("Gone.pdf", PresentationType::Pdf)),
            "missing"
        );
        assert!(!cache.exists(), "nothing was made");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Converts a real presentation with the apps on this computer:
    /// `OPAL_TEST_PRESENTATION=/path/to/talk.pptx cargo test -p
    /// opal-present -- --ignored converts_a_real_presentation`.
    #[test]
    #[ignore = "starts PowerPoint, Keynote or LibreOffice"]
    fn converts_a_real_presentation() {
        let Some(file) = std::env::var_os("OPAL_TEST_PRESENTATION").map(PathBuf::from) else {
            eprintln!("SKIPPED: OPAL_TEST_PRESENTATION is not set");
            return;
        };
        let kind = file
            .extension()
            .and_then(|e| e.to_str())
            .and_then(PresentationType::from_extension)
            .unwrap();
        let dir = folder("real");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let heard = Arc::clone(&seen);
        let progress = Progress::new(move |done, total| heard.lock().unwrap().push((done, total)));
        let pictures = convert(
            &file,
            &kind,
            &dir,
            &PresentationSettings::default(),
            &progress,
        )
        .unwrap();
        let distinct: std::collections::BTreeSet<&String> = pictures.pages.iter().collect();
        eprintln!(
            "{} slides ({} distinct pictures); progress {:?}",
            pictures.pages.len(),
            distinct.len(),
            seen.lock().unwrap()
        );
        assert_ne!(pictures.pages.len(), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A PDF that looks right but that pdfium can't read.
    #[test]
    fn a_damaged_pdf_is_unreadable() {
        if !pdfium_available() {
            eprintln!("SKIPPED: pdfium is not installed here");
            return;
        }
        let dir = folder("damaged-pdf");
        let file = dir.join("Damaged.pdf");
        std::fs::write(&file, b"%PDF-1.4\nthis is not the rest of a PDF").unwrap();
        let settings = PresentationSettings::default();
        let converted = convert(
            &file,
            &PresentationType::Pdf,
            &dir.join("cache"),
            &settings,
            &Progress::default(),
        );
        assert_eq!(reason(converted), "unreadable");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Pages are reported as they are drawn, and stopping part-way leaves
    /// nothing in the cache.
    #[test]
    fn a_pdf_reports_each_page_and_stops_part_way() {
        if !pdfium_available() {
            eprintln!("SKIPPED: pdfium is not installed here");
            return;
        }
        let dir = folder("pdf-progress");
        let file = dir.join("two.pdf");
        std::fs::write(&file, two_page_pdf()).unwrap();
        let settings = PresentationSettings::default();
        let cache = dir.join("cache");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let heard = Arc::clone(&seen);
        let progress = Progress::new(move |done, total| heard.lock().unwrap().push((done, total)));
        convert(&file, &PresentationType::Pdf, &cache, &settings, &progress).unwrap();
        assert_eq!(
            *seen.lock().unwrap(),
            [(0, Some(2)), (1, Some(2)), (2, Some(2))]
        );

        // Stopped after the first page: nothing is kept.
        let again = dir.join("again.pdf");
        let mut bytes = two_page_pdf();
        bytes.extend(b"\n% another file\n");
        std::fs::write(&again, bytes).unwrap();
        let progress = Progress::default();
        let stopper = progress.clone();
        let progress = Progress::new(move |done, _| {
            if done == 1 {
                stopper.stop();
            }
        })
        .with_stop_of(&progress);
        let cut_short = convert(&again, &PresentationType::Pdf, &cache, &settings, &progress);
        assert_eq!(
            cut_short,
            Err(ApiError::PresentationAppFailed {
                app: "Opal".into(),
                problem: crate::STOPPED.into()
            })
        );
        let folders = std::fs::read_dir(cache.join("presentations"))
            .unwrap()
            .count();
        assert_eq!(folders, 1, "only the first file's pictures are kept");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn exported_pictures_are_found_in_order() {
        let dir = std::env::temp_dir().join(format!("opal-exported-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("slides")).unwrap();
        std::fs::write(dir.join("slides/Slide2.PNG"), b"two").unwrap();
        std::fs::write(dir.join("slides/Slide10.png"), b"ten").unwrap();
        std::fs::write(dir.join("Slide1.png"), b"one").unwrap();
        std::fs::write(dir.join("notes.txt"), b"no").unwrap();
        assert_eq!(
            exported_pictures(&dir).unwrap(),
            [b"one".to_vec(), b"two".to_vec(), b"ten".to_vec()]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A minimal two-page PDF, written out with its cross-reference table.
    fn two_page_pdf() -> Vec<u8> {
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 320 180] >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 320 180] >>",
        ];
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (n, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.extend(format!("{} 0 obj\n{object}\nendobj\n", n + 1).as_bytes());
        }
        let xref = pdf.len();
        pdf.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
        for offset in offsets {
            pdf.extend(format!("{offset:010} 00000 n \n").as_bytes());
        }
        pdf.extend(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        pdf
    }
}
