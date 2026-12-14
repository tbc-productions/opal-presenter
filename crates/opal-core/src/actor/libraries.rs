//! The libraries this computer knows (`library.list`), and moving one's
//! folder (`library.move`), which happens here, off the actor, because it
//! can take a while.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use opal_api::{ApiError, Event, KnownLibrary, LibraryList, LibraryStats};

use super::{CoreHandle, Message};
use crate::state::State;

impl CoreHandle {
    /// `library.show_folder`: only a library this computer knows, so the
    /// command can't open any folder at all.
    pub(super) async fn show_library_folder(&self, path: Option<&str>) -> Result<(), ApiError> {
        let list = Box::pin(self.libraries()).await?;
        let known = match path {
            None => list.libraries.into_iter().find(|library| library.open),
            Some(path) => list.libraries.into_iter().find(|library| {
                crate::library::same_folder(Path::new(&library.path), Path::new(path))
            }),
        };
        let Some(library) = known else {
            return Err(match path {
                None => ApiError::NoLibrary,
                Some(path) => ApiError::InvalidArguments {
                    command: "library.show_folder".into(),
                    problem: format!(
                        "{path:?} isn't a library this computer knows; see library.list"
                    ),
                },
            });
        };
        let folder = PathBuf::from(&library.path);
        if !folder.is_dir() {
            return Err(ApiError::FileError {
                path: library.path,
                problem: "the folder isn't there; connect its disk, or move the library".into(),
            });
        }
        let port = std::sync::Arc::clone(&self.ports.files);
        self.runtime
            .spawn_blocking(move || {
                port.open(&folder).map_err(|problem| ApiError::FileError {
                    path: folder.to_string_lossy().into_owned(),
                    problem,
                })
            })
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the file manager task failed: {error}"),
            })?
    }

    /// `library.list`.
    pub(super) async fn libraries(&self) -> Result<LibraryList, ApiError> {
        let known = self.read(|state| state.settings().libraries).await?;
        let open = Box::pin(self.ask(opal_api::GetLibraryState {}))
            .await?
            .library
            .map(|library| PathBuf::from(library.root));
        self.runtime
            .spawn_blocking(move || {
                let mut list = LibraryList {
                    libraries: known
                        .into_iter()
                        .map(|path| {
                            let folder = Path::new(&path);
                            let manifest = opal_library::read_manifest(folder);
                            KnownLibrary {
                                name: manifest.as_ref().map(|m| m.name.clone()),
                                shared: manifest.as_ref().is_some_and(|m| m.shared),
                                versions_to_keep: manifest
                                    .as_ref()
                                    .map_or(opal_model::manifest::DEFAULT_VERSIONS_TO_KEEP, |m| {
                                        m.versions_to_keep
                                    }),
                                require_contributor_name: manifest
                                    .as_ref()
                                    .is_some_and(|m| m.require_contributor_name),
                                open: open
                                    .as_deref()
                                    .is_some_and(|open| crate::library::same_folder(open, folder)),
                                path,
                            }
                        })
                        .collect(),
                };
                // By name, as people read them; one whose folder can't be
                // read goes last.
                list.libraries.sort_by_cached_key(|library| {
                    (
                        library.name.is_none(),
                        library
                            .name
                            .as_deref()
                            .map_or_default(opal_library::natural_key),
                        library.path.clone(),
                    )
                });
                list
            })
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the library list task failed: {error}"),
            })
    }

    /// `library.stats`: only a library this computer knows, so the query
    /// can't be used to look into any folder at all.
    pub(super) async fn library_stats(&self, path: &str) -> Result<LibraryStats, ApiError> {
        let known = self.read(|state| state.settings().libraries).await?;
        let Some(folder) = known
            .into_iter()
            .find(|known| crate::library::same_folder(Path::new(known), Path::new(path)))
        else {
            return Err(ApiError::InvalidArguments {
                command: "library.stats".into(),
                problem: format!("{path:?} isn't a library this computer knows; see library.list"),
            });
        };
        self.runtime
            .spawn_blocking(move || {
                opal_library::folder_stats(Path::new(&folder))
                    .map(|stats| LibraryStats {
                        items: u32::try_from(stats.items).unwrap_or(u32::MAX),
                        bytes: stats.bytes,
                    })
                    .map_err(|error| ApiError::FileError {
                        path: folder.clone(),
                        problem: match error {
                            opal_library::LibraryError::Io { source, .. } => source.to_string(),
                            other => other.to_string(),
                        },
                    })
            })
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the library stats task failed: {error}"),
            })?
    }

    /// `library.list_changes`.
    pub(super) async fn shared_changes(
        &self,
        only: Option<String>,
    ) -> Result<opal_api::SharedChanges, ApiError> {
        let (known, me) = self
            .read(|state| {
                let settings = state.settings();
                (settings.libraries, settings.contributor_name)
            })
            .await?;
        let open = Box::pin(self.ask(opal_api::GetLibraryState {}))
            .await?
            .library
            .map(|library| PathBuf::from(library.root));
        let shared = Arc::clone(&self.shared);
        self.runtime
            .spawn_blocking(move || opal_api::SharedChanges {
                libraries: shared.changes(&known, open.as_deref(), me.as_deref(), only.as_deref()),
            })
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the shared libraries could not be read: {error}"),
            })
    }

    /// `library.mark_seen`: then counts again, for the status bar.
    pub(super) async fn mark_shared_seen(&self, library: &str) -> Result<(), ApiError> {
        let shared = Arc::clone(&self.shared);
        let root = PathBuf::from(library);
        self.runtime
            .spawn_blocking(move || shared.mark(&root))
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the shared library could not be marked: {error}"),
            })?;
        let changes = Box::pin(self.shared_changes(None)).await?;
        let event = Event::SharedChangesCounted {
            libraries: crate::shared::counts(&changes.libraries),
        };
        let _ = self.requests.send(Message::Announce(vec![event])).await;
        Ok(())
    }

    /// Moves a library's folder into `to`, then opens it there if it was
    /// open. The state's list follows once this returns.
    pub(super) async fn move_library(&self, path: &str, to: &str) -> Result<(), ApiError> {
        const COMMAND: &str = "library.move";
        let invalid = |problem: &str| ApiError::InvalidArguments {
            command: COMMAND.into(),
            problem: problem.into(),
        };
        let known = self
            .read(|state: &State| state.settings().libraries)
            .await?;
        if !known
            .iter()
            .any(|known| opal_model::real_path::plain(known) == opal_model::real_path::plain(path))
        {
            return Err(invalid("this computer doesn't know that library"));
        }
        let from = PathBuf::from(path);
        let into = PathBuf::from(to);
        if !into.is_dir() {
            return Err(invalid("the folder to move it into isn't there"));
        }
        if into.starts_with(&from) {
            return Err(invalid("a library can't move into its own folder"));
        }
        let Some(name) = from.file_name().map(std::ffi::OsStr::to_os_string) else {
            return Err(invalid("that isn't a library's folder"));
        };
        let target = into.join(name);
        let open = self
            .ask(opal_api::GetLibraryState {})
            .await?
            .library
            .is_some_and(|library| crate::library::same_folder(Path::new(&library.root), &from));
        let requests = self.requests.clone();
        let shown = path.to_owned();
        let (source, destination) = (from.clone(), target.clone());
        self.runtime
            .spawn_blocking(move || {
                opal_library::move_folder(&source, &destination, &|done, total| {
                    let event = Event::LibraryMoveProgress {
                        path: shown.clone(),
                        done,
                        total,
                    };
                    let _ = requests.try_send(Message::Announce(vec![event]));
                })
            })
            .await
            .map_err(|error| ApiError::Internal {
                problem: format!("the move task failed: {error}"),
            })?
            .map_err(|error| ApiError::FileError {
                path: path.to_owned(),
                problem: error.to_string(),
            })?;
        if open {
            Box::pin(self.dispatch(opal_api::OpenLibrary {
                path: target.to_string_lossy().into_owned(),
            }))
            .await?;
        }
        Ok(())
    }
}
