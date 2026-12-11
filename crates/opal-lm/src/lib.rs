//! The optional language model that tidies songs read from copied text.
//!
//! Nothing here runs unless someone turns the language model on. Then
//! Opal downloads llama.cpp's server (the engine) and, unless a model file
//! of their own is chosen, Phi-4-mini, into its data folder
//! (`<data>/language-model`). The engine runs on this computer only,
//! started when a song is read and stopped when idle; see [`engine`].
//! [`tidy`] checks every answer against the source.

pub mod catalogue;
pub mod download;
pub mod engine;
pub mod tidy;

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use opal_api::{LanguageModelSettings, LanguageModelStatus, SongDraft};

use catalogue::{BuiltInModel, MODELS};

/// What went wrong, in English.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The download couldn't reach the server.
    Network(String),
    /// A file couldn't be read or written.
    File(String),
    /// A download wasn't the file Opal expected.
    Corrupt,
    /// Someone stopped it.
    Cancelled,
    /// The engine couldn't start or answer.
    Engine(String),
    /// Nothing is ready to run yet.
    NotReady,
    /// The engine isn't built for this computer.
    Unsupported,
}

impl Error {
    #[allow(
        clippy::needless_pass_by_value,
        reason = "used as `map_err(Error::file)`"
    )]
    fn file(error: std::io::Error) -> Self {
        Self::File(error.to_string())
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Network(problem) => write!(f, "the download failed: {problem}"),
            Self::File(problem) => write!(f, "a file couldn't be written: {problem}"),
            Self::Corrupt => write!(f, "the download wasn't the file expected; try again"),
            Self::Cancelled => write!(f, "it was stopped"),
            Self::Engine(problem) => write!(f, "the language model couldn't run: {problem}"),
            Self::NotReady => write!(f, "the language model isn't downloaded yet"),
            Self::Unsupported => write!(f, "the language model can't run on this computer"),
        }
    }
}

impl std::error::Error for Error {}

/// The language model on this computer: what is downloaded, any download
/// under way, and the engine while it runs.
pub struct LanguageModel {
    folder: PathBuf,
    cancel: AtomicBool,
    downloading: Mutex<Option<(u64, u64)>>,
    server: Mutex<Option<engine::Server>>,
    /// Stops the running engine without waiting for its answer.
    killer: Mutex<Option<std::sync::Arc<Mutex<std::process::Child>>>>,
}

impl std::fmt::Debug for LanguageModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LanguageModel")
            .field("folder", &self.folder)
            .finish_non_exhaustive()
    }
}

/// The GGUF file signature.
const GGUF: &[u8; 4] = b"GGUF";

impl LanguageModel {
    /// The language model kept in `folder`.
    #[must_use]
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            cancel: AtomicBool::new(false),
            downloading: Mutex::new(None),
            server: Mutex::new(None),
            killer: Mutex::new(None),
        }
    }

    /// The language model kept in Opal's data folder, or in the system's
    /// temporary folder when there is none.
    #[must_use]
    pub fn in_data_folder() -> Self {
        let data = opal_dirs_data().unwrap_or_else(std::env::temp_dir);
        Self::new(data.join("language-model"))
    }

    fn built_in() -> &'static BuiltInModel {
        &MODELS[0]
    }

    fn engine_folder(&self) -> PathBuf {
        self.folder
            .join(format!("engine-{}", catalogue::ENGINE_RELEASE))
    }

    fn built_in_file(&self) -> PathBuf {
        self.folder.join(Self::built_in().file)
    }

    fn server_program(&self) -> Option<PathBuf> {
        download::find_server(&self.engine_folder())
    }

    /// The model file `settings` choose, and its name.
    fn model_file(&self, settings: &LanguageModelSettings) -> (PathBuf, String) {
        match &settings.custom_file {
            Some(file) => {
                let path = PathBuf::from(file);
                let name = path
                    .file_stem()
                    .map_or_else(|| file.clone(), |stem| stem.to_string_lossy().into_owned());
                (path, name)
            }
            None => (self.built_in_file(), Self::built_in().name.to_owned()),
        }
    }

    /// Whether the built-in model at `path` is whole.
    fn built_in_ready(&self) -> bool {
        std::fs::metadata(self.built_in_file())
            .is_ok_and(|meta| meta.len() == Self::built_in().download.bytes)
    }

    /// What is wrong with a custom model file, if anything, and the
    /// built-in model it is a copy of.
    fn check_custom(path: &Path) -> (Option<String>, Option<String>) {
        let Ok(meta) = std::fs::metadata(path) else {
            return (Some("the file isn't there".into()), None);
        };
        let mut head = [0_u8; 4];
        let signed = std::fs::File::open(path)
            .and_then(|mut file| std::io::Read::read_exact(&mut file, &mut head))
            .is_ok()
            && &head == GGUF;
        if !signed {
            return (Some("the file isn't a GGUF model".into()), None);
        }
        let same = MODELS
            .iter()
            .find(|model| {
                model.download.bytes == meta.len() || model.other_copies.contains(&meta.len())
            })
            .map(|model| model.name.to_owned());
        (None, same)
    }

    /// The language model's state for `settings`.
    #[must_use]
    pub fn status(&self, settings: &LanguageModelSettings) -> LanguageModelStatus {
        let (path, name) = self.model_file(settings);
        let engine = catalogue::engine();
        let engine_ready = self.server_program().is_some();
        let (problem, same_as, model_ready) = match &settings.custom_file {
            Some(_) => {
                let (problem, same) = Self::check_custom(&path);
                let ready = problem.is_none();
                (problem, same, ready)
            }
            None => (None, None, self.built_in_ready()),
        };
        let problem = problem.or_else(|| {
            engine
                .is_none()
                .then(|| "the language model can't run on this computer".to_owned())
        });
        let mut download_bytes = 0;
        if !engine_ready && let Some(engine) = engine {
            download_bytes += engine.bytes;
        }
        if settings.custom_file.is_none() && !model_ready {
            download_bytes += Self::built_in().download.bytes;
        }
        LanguageModelStatus {
            name,
            file: model_ready.then(|| path.to_string_lossy().into_owned()),
            bytes: model_ready
                .then(|| std::fs::metadata(&path).map(|meta| meta.len()).ok())
                .flatten(),
            ready: engine_ready && model_ready,
            download_bytes,
            downloading: *self
                .downloading
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
            same_as,
            problem,
        }
    }

    /// Downloads what `settings` need that isn't here. `progress` hears
    /// the state as it goes.
    ///
    /// # Errors
    ///
    /// When a download fails or is cancelled; what was already finished
    /// stays.
    pub fn download(
        &self,
        settings: &LanguageModelSettings,
        progress: &dyn Fn(LanguageModelStatus),
    ) -> Result<(), Error> {
        let engine = catalogue::engine().ok_or(Error::Unsupported)?;
        self.cancel.store(false, Ordering::Relaxed);
        let total = self.status(settings).download_bytes;
        let mut before = 0;
        let mut last = Instant::now();
        let mut report = |done: u64, force: bool| {
            *self
                .downloading
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((done, total));
            if force || last.elapsed().as_millis() >= 250 {
                last = Instant::now();
                progress(self.status(settings));
            }
        };
        report(0, true);
        let result = (|| {
            if self.server_program().is_none() {
                let archive =
                    self.folder
                        .join(if engine.url.to_ascii_lowercase().ends_with(".zip") {
                            "engine.zip"
                        } else {
                            "engine.tar.gz"
                        });
                download::fetch(&engine, &archive, &self.cancel, &mut |done| {
                    report(before + done, false);
                })?;
                let unpacked = download::unpack(&archive, &self.engine_folder());
                let _ = std::fs::remove_file(&archive);
                unpacked?;
                if self.server_program().is_none() {
                    return Err(Error::Corrupt);
                }
                before += engine.bytes;
            }
            if settings.custom_file.is_none() && !self.built_in_ready() {
                let model = Self::built_in();
                download::fetch(
                    &model.download,
                    &self.built_in_file(),
                    &self.cancel,
                    &mut |done| {
                        report(before + done, false);
                    },
                )?;
            }
            Ok(())
        })();
        *self
            .downloading
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        progress(self.status(settings));
        result
    }

    /// Stops a download or the model tidying a song.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(child) = self
            .killer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            let _ = child
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .kill();
        }
    }

    /// Stops the engine.
    pub fn stop(&self) {
        *self
            .server
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }

    /// Stops the engine if it has been idle for [`engine::IDLE`].
    pub fn stop_if_idle(&self) {
        let mut server = self
            .server
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if server
            .as_ref()
            .is_some_and(|running| running.last_used.elapsed() >= engine::IDLE)
        {
            *server = None;
        }
    }

    /// Deletes the downloaded engine and built-in model.
    ///
    /// # Errors
    ///
    /// When they can't be deleted.
    pub fn remove(&self) -> Result<(), Error> {
        self.stop();
        for path in [self.built_in_file(), self.engine_folder()] {
            let result = if path.is_dir() {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            };
            match result {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(Error::file(error));
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Reads the song in `text` with Opal's rules, tidied by the model
    /// with `instructions` (the language filled in). Runs the model on the
    /// GPU when `gpu`. Blocks until the model answers.
    ///
    /// # Errors
    ///
    /// When the model isn't ready, can't run, or is cancelled.
    pub fn tidy(
        &self,
        settings: &LanguageModelSettings,
        instructions: &str,
        text: &str,
        gpu: bool,
    ) -> Result<SongDraft, Error> {
        let status = self.status(settings);
        if !status.ready {
            return Err(Error::NotReady);
        }
        let program = self.server_program().ok_or(Error::NotReady)?;
        let (model, name) = self.model_file(settings);
        self.cancel.store(false, Ordering::Relaxed);
        let mut server = self
            .server
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !server
            .as_ref()
            .is_some_and(|running| running.runs(&model, gpu))
        {
            *server = None;
            let started = engine::Server::start(&program, &model, gpu, &|| {
                self.cancel.load(Ordering::Relaxed)
            })?;
            *self
                .killer
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(started.killer());
            *server = Some(started);
        }
        let running = server.as_mut().ok_or(Error::NotReady)?;
        let mut ask = |system: &str, user: &str, schema: &str| {
            let answer = running.chat(system, user, schema);
            if self.cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            answer
        };
        let asked = ask(
            tidy::details_prompt(),
            &tidy::user_message(text),
            tidy::details_schema(),
        )
        .and_then(|details| {
            let lines = tidy::lyric_lines(text, &details);
            let lyrics = if lines.is_empty() {
                "[]".to_owned()
            } else {
                let lines = serde_json::to_string_pretty(&lines).unwrap_or_default();
                ask(
                    &tidy::lyrics_prompt(instructions),
                    &lines,
                    tidy::lyrics_schema(),
                )?
            };
            Ok((details, lyrics))
        });
        let (details, lyrics) = asked.inspect_err(|_| *server = None)?;
        let name = status.same_as.unwrap_or(name);
        Ok(tidy::apply(text, &details, &lyrics, &name))
    }
}

/// Opal's data folder, without depending on the crate that knows it: the
/// core passes it in normally; this is the fallback for tools.
fn opal_dirs_data() -> Option<PathBuf> {
    std::env::var_os("OPAL_DATA_DIR").map(PathBuf::from)
}
