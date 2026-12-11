//! The media picker: one dialog, in the editor window and the operator
//! window, where a picture or a video is chosen from the library's media
//! for a theme's background or the church logo. It shows the Media tab's
//! items as thumbnails with its folders and tags, searches them, and adds
//! a file to the library (`library.add_media`) and chooses it at once.
//! No file dialog is shown until Add media… is chosen.
//!
//! Thumbnails come from the core (`library.thumbnail`), drawn off the
//! interface's thread and kept in Opal's cache, so the dialog opens at
//! once and fills in as they come. Only the tiles that can be seen (and a
//! row or two either side) ask for theirs, so a library of thousands opens
//! as quickly as one of ten. An item's file is read only when it is
//! chosen.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "thumbnails are a few hundred pixels"
)]

use std::path::PathBuf;

use opal_api::{AddMedia, Event, FolderTab, GetItem, ListFolders, ListTags, Search, SearchSort};
use opal_model::AssetRef;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use super::thumbs::Thumb;
use super::{Operator, spawn};
use crate::{MediaPickerFolder, MediaPickerItem, MediaPickerLabels, MediaPickerModel};

/// What the chosen item is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Purpose {
    /// The open theme's background picture.
    ThemePicture,
    /// The open theme's background video.
    ThemeVideo,
    /// A logo or picture added to the open theme.
    ThemeArea { logo: bool },
    /// The church logo, in Settings.
    Logo,
    /// A background picture for slides of the song or slides in the
    /// editor.
    SlidePicture,
    /// A background video for the song or slides in the editor.
    SlideVideo,
    /// The open theme's background live feed.
    ThemeFeed,
    /// A background live feed for the song or slides in the editor.
    SlideFeed,
}

impl Purpose {
    const fn video(self) -> bool {
        matches!(self, Self::ThemeVideo | Self::SlideVideo)
    }

    /// Whether it offers live feeds rather than files.
    const fn feed(self) -> bool {
        matches!(self, Self::ThemeFeed | Self::SlideFeed)
    }

    /// Whether it opens in the editor window (else the operator window).
    const fn in_editor(self) -> bool {
        !matches!(self, Self::Logo)
    }

    const fn title(self) -> &'static str {
        match self {
            Self::ThemePicture | Self::SlidePicture | Self::ThemeArea { .. } => {
                "media-picker-title-picture"
            }
            Self::ThemeVideo | Self::SlideVideo => "media-picker-title-video",
            Self::ThemeFeed | Self::SlideFeed => "media-picker-title-feed",
            Self::Logo => "media-picker-title-logo",
        }
    }
}

/// An item shown.
#[derive(Debug, Clone)]
struct Shown {
    id: String,
    title: String,
}

/// How many tiles ask for their thumbnails before the grid says which it
/// shows.
const FIRST_TILES: usize = 48;

/// The picker's own state.
#[derive(Default)]
pub(super) struct PickerView {
    purpose: Option<Purpose>,
    items: Vec<Shown>,
    folders: Vec<String>,
    folder: Option<usize>,
    tag: String,
    query: String,
    /// Bumped by each search, so an older one's answer is dropped.
    search: u64,
    /// The item to choose once it shows (one just added).
    select: Option<String>,
    /// The tiles the grid shows (first and last, as positions in
    /// `items`).
    seen: Option<(usize, usize)>,
    /// The items whose thumbnails have been asked for.
    asked: std::collections::HashSet<String>,
}

impl Operator {
    /// Runs `f` with the picker's model in the window it shows in.
    fn picker_model(&self, f: impl FnOnce(&MediaPickerModel<'_>)) {
        let in_editor = self
            .media_picker
            .borrow()
            .purpose
            .is_some_and(Purpose::in_editor);
        if in_editor {
            f(&self.editor_window.global::<MediaPickerModel<'_>>());
        } else {
            f(&self.window.global::<MediaPickerModel<'_>>());
        }
    }

    /// Sets the picker's words and hears it, in both windows.
    pub(super) fn connect_media_picker(&self) {
        let labels = MediaPickerLabels {
            search: self.text.text("media-picker-search").into(),
            add: self.text.text("media-picker-add").into(),
            choose: self.text.text("media-picker-choose").into(),
            cancel: self.text.text("media-picker-cancel").into(),
            all: self.text.text("media-picker-all").into(),
            folders: self.text.text("media-picker-folders").into(),
            tags: self.text.text("media-picker-tags").into(),
            empty: SharedString::new(),
        };
        self.connect_picker_in(
            &self.editor_window.global::<MediaPickerModel<'_>>(),
            &labels,
        );
        self.connect_picker_in(&self.window.global::<MediaPickerModel<'_>>(), &labels);
    }

    fn connect_picker_in(&self, model: &MediaPickerModel<'_>, labels: &MediaPickerLabels) {
        model.set_labels(labels.clone());
        let weak = self.this.clone();
        model.on_tiles_shown(move |first, last| {
            opal_crash::guard(|| {
                if let Some(o) = weak.upgrade() {
                    let first = usize::try_from(first).unwrap_or(0);
                    let last = usize::try_from(last).unwrap_or(0);
                    o.media_picker.borrow_mut().seen = Some((first, last.max(first)));
                    o.picker_ask_thumbnails();
                }
            });
        });
        let weak = self.this.clone();
        model.on_searched(move |query| {
            opal_crash::guard(|| {
                if let Some(o) = weak.upgrade() {
                    o.media_picker.borrow_mut().query = query.to_string();
                    o.picker_search();
                }
            });
        });
        let weak = self.this.clone();
        model.on_folder_chosen(move |index| {
            opal_crash::guard(|| {
                if let Some(o) = weak.upgrade() {
                    {
                        let mut view = o.media_picker.borrow_mut();
                        view.folder = usize::try_from(index).ok();
                        if index < 0 {
                            view.tag.clear();
                        }
                    }
                    o.picker_search();
                }
            });
        });
        let weak = self.this.clone();
        model.on_tag_chosen(move |tag| {
            opal_crash::guard(|| {
                if let Some(o) = weak.upgrade() {
                    o.media_picker.borrow_mut().tag = tag.to_string();
                    o.picker_search();
                }
            });
        });
        let weak = self.this.clone();
        model.on_add(move || {
            opal_crash::guard(|| {
                if let Some(o) = weak.upgrade() {
                    o.picker_add();
                }
            });
        });
        let weak = self.this.clone();
        model.on_chosen(move |index| {
            opal_crash::guard(|| {
                if let Some(o) = weak.upgrade() {
                    o.picker_chosen(index);
                }
            });
        });
        let weak = self.this.clone();
        model.on_cancelled(move || {
            opal_crash::guard(|| {
                if let Some(o) = weak.upgrade() {
                    o.close_media_picker();
                }
            });
        });
    }

    /// Opens the picker for `purpose`, showing the library's pictures (or
    /// videos).
    pub(super) fn open_media_picker(&self, purpose: Purpose) {
        {
            let mut view = self.media_picker.borrow_mut();
            let kept_folder = view.purpose == Some(purpose);
            view.purpose = Some(purpose);
            view.query.clear();
            view.select = None;
            if !kept_folder {
                view.folder = None;
                view.tag.clear();
            }
        }
        let title = self.text.text(purpose.title());
        let empty = self.text.text(if purpose.feed() {
            "media-picker-empty-feed"
        } else if purpose.video() {
            "media-picker-empty-video"
        } else {
            "media-picker-empty-picture"
        });
        self.picker_model(|model| {
            model.set_title(title.as_str().into());
            let mut labels = model.get_labels();
            labels.empty = empty.as_str().into();
            model.set_labels(labels);
            model.set_query(SharedString::new());
            model.set_selected(-1);
            model.set_items(ModelRc::default());
            model.set_loading(true);
            // Live feeds are added with New › Add a live feed…, not here.
            model.set_can_add(!purpose.feed());
            model.set_open(true);
        });
        self.picker_search();
    }

    pub(super) fn close_media_picker(&self) {
        self.picker_model(|model| model.set_open(false));
        self.media_picker.borrow_mut().purpose = None;
    }

    /// Reads the folders, tags and items again, as the picker's filters
    /// have them.
    #[allow(clippy::too_many_lines, reason = "reads, then fills the dialog")]
    fn picker_search(&self) {
        let (purpose, query, folder_index, tag, number) = {
            let mut view = self.media_picker.borrow_mut();
            view.search += 1;
            (
                view.purpose,
                view.query.clone(),
                view.folder,
                view.tag.clone(),
                view.search,
            )
        };
        let Some(purpose) = purpose else { return };
        let operator = self.rc();
        spawn(async move {
            let folders = operator
                .core
                .ask(ListFolders {
                    tab: FolderTab::Media,
                })
                .await
                .map_or_else(|_| Vec::new(), |list| list.folders);
            let tags = operator
                .core
                .ask(ListTags {
                    tab: Some(FolderTab::Media),
                })
                .await
                .map_or_else(|_| Vec::new(), |list| list.tags);
            let folder = folder_index
                .and_then(|i| folders.get(i))
                .map(|f| f.path.clone());
            let search = Search {
                query,
                kinds: vec![if purpose.feed() { "camera" } else { "media" }.into()],
                types: if purpose.feed() {
                    Vec::new()
                } else {
                    vec![if purpose.video() { "video" } else { "image" }.into()]
                },
                fields: Vec::new(),
                favourites: false,
                tags: if tag.is_empty() {
                    Vec::new()
                } else {
                    vec![tag]
                },
                folder,
                subfolders: true,
                sort: SearchSort::Title,
                sort_field: None,
                descending: false,
                limit: Some(1000),
                offset: 0,
            };
            let hits = operator
                .core
                .ask(search)
                .await
                .map_or_else(|_| Vec::new(), |results| results.hits);
            if operator.media_picker.borrow().search != number {
                return;
            }
            // Each item's length or size, from the search; its
            // thumbnail when the grid shows it.
            let mut shown = Vec::new();
            let mut rows = Vec::new();
            for hit in hits {
                let detail = hit
                    .columns
                    .get(if purpose.video() { "duration" } else { "size" })
                    .cloned()
                    .unwrap_or_default();
                // A live feed has no picture: its icon shows.
                let thumb = if purpose.feed() {
                    Some(Thumb::None)
                } else {
                    operator.thumb_held(&hit.item.id, 0)
                };
                rows.push(MediaPickerItem {
                    id: hit.item.id.clone().into(),
                    title: hit.item.title.clone().into(),
                    detail: detail.into(),
                    thumbnail: thumb
                        .as_ref()
                        .map_or_else(slint::Image::default, Thumb::image),
                    no_picture: thumb.as_ref().is_some_and(Thumb::none),
                    video: purpose.video(),
                    feed: purpose.feed(),
                });
                shown.push(Shown {
                    id: hit.item.id,
                    title: hit.item.title,
                });
            }
            if operator.media_picker.borrow().search != number {
                return;
            }
            let (select, folder_index, tag) = {
                let mut view = operator.media_picker.borrow_mut();
                view.items.clone_from(&shown);
                view.asked.clear();
                view.seen = None;
                view.folders = folders.iter().map(|f| f.path.clone()).collect();
                (view.select.take(), view.folder, view.tag.clone())
            };
            let selected = select
                .and_then(|id| shown.iter().position(|s| s.id == id))
                .and_then(|i| i32::try_from(i).ok());
            operator.picker_model(|model| {
                model.set_folders(ModelRc::new(VecModel::from(
                    folders
                        .iter()
                        .map(|f| MediaPickerFolder {
                            path: f.path.as_str().into(),
                            name: f.name.as_str().into(),
                            depth: i32::try_from(f.path.matches('/').count()).unwrap_or(0),
                        })
                        .collect::<Vec<_>>(),
                )));
                model.set_folder(
                    folder_index
                        .and_then(|i| i32::try_from(i).ok())
                        .unwrap_or(-1),
                );
                model.set_tags(ModelRc::new(VecModel::from(
                    tags.iter()
                        .map(|t| SharedString::from(t.tag.as_str()))
                        .collect::<Vec<_>>(),
                )));
                model.set_tag(tag.as_str().into());
                model.set_items(ModelRc::new(VecModel::from(rows)));
                let keep = model.get_selected();
                model.set_selected(selected.unwrap_or(
                    if keep < i32::try_from(shown.len()).unwrap_or(0) {
                        keep
                    } else {
                        -1
                    },
                ));
                model.set_loading(false);
            });
            operator.picker_ask_thumbnails();
        });
    }

    /// Asks for the thumbnails of the tiles the grid shows, and a row or
    /// two either side, that it hasn't asked for yet.
    fn picker_ask_thumbnails(&self) {
        let wanted: Vec<String> = {
            let mut view = self.media_picker.borrow_mut();
            let (first, last) = view.seen.unwrap_or((0, FIRST_TILES));
            let ahead = (last - first + 1).min(FIRST_TILES);
            let range = first.saturating_sub(ahead)..=(last + ahead);
            let ids: Vec<String> = view
                .items
                .iter()
                .enumerate()
                .filter(|(i, _)| range.contains(i))
                .map(|(_, item)| item.id.clone())
                .filter(|id| !view.asked.contains(id))
                .collect();
            view.asked.extend(ids.iter().cloned());
            ids
        };
        for id in wanted {
            if self.thumb_held(&id, 0).is_some() {
                continue;
            }
            let shown = id.clone();
            self.thumb(&id, 0, move |operator| {
                if let Some(thumb) = operator.thumb_held(&shown, 0) {
                    operator.picker_thumbnail(&shown, &thumb);
                }
            });
        }
    }

    /// Puts item `id`'s thumbnail in the picker, if it shows it.
    fn picker_thumbnail(&self, id: &str, thumb: &Thumb) {
        self.picker_model(|model| {
            let items = model.get_items();
            for row in 0..items.row_count() {
                if let Some(mut item) = items.row_data(row)
                    && item.id.as_str() == id
                {
                    item.thumbnail = thumb.image();
                    item.no_picture = thumb.none();
                    items.set_row_data(row, item);
                }
            }
        });
    }

    /// Asks for files, adds them to the library's media and chooses the
    /// first.
    fn picker_add(&self) {
        let Some(purpose) = self.media_picker.borrow().purpose else {
            return;
        };
        let operator = self.rc();
        spawn(async move {
            let text = &operator.text;
            let extensions = if purpose.video() {
                opal_model::media::VIDEO_EXTENSIONS
            } else {
                opal_model::media::IMAGE_EXTENSIONS
            };
            let title = text.text("media-picker-add-title");
            let kind = text.text(if purpose.video() {
                "media-picker-video-files"
            } else {
                "media-picker-picture-files"
            });
            let chosen = if purpose.in_editor() {
                crate::pickers::open_files(&operator.editor_window, &title, &kind, extensions).await
            } else {
                crate::pickers::open_files(&operator.window, &title, &kind, extensions).await
            };
            if chosen.is_empty() {
                return;
            }
            let paths = chosen
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect();
            match operator.core.dispatch(AddMedia { paths }).await {
                Ok(receipt) => {
                    let added = receipt.events.iter().find_map(|event| match event {
                        Event::LibraryItemAdded { id, .. } => Some(id.clone()),
                        _ => None,
                    });
                    // Into the folder shown, as the Media tab's Add does.
                    let folder = {
                        let view = operator.media_picker.borrow();
                        view.folder.and_then(|i| view.folders.get(i).cloned())
                    };
                    let ids: Vec<String> = receipt
                        .events
                        .iter()
                        .filter_map(|event| match event {
                            Event::LibraryItemAdded { id, .. } => Some(id.clone()),
                            _ => None,
                        })
                        .collect();
                    if let Some(folder) = folder
                        && !ids.is_empty()
                    {
                        let _ = operator
                            .core
                            .dispatch(opal_api::MoveToFolder { items: ids, folder })
                            .await;
                    }
                    {
                        let mut view = operator.media_picker.borrow_mut();
                        view.select = added;
                        view.query.clear();
                        view.tag.clear();
                    }
                    operator.picker_model(|model| model.set_query(SharedString::new()));
                    operator.picker_search();
                }
                Err(error) => operator.picker_error(&error),
            }
        });
    }

    fn picker_error(&self, error: &opal_api::ApiError) {
        self.picker_problem(crate::text::error(&self.text, error));
    }

    /// Says what is wrong, where the picker shows.
    fn picker_problem(&self, message: String) {
        if self
            .media_picker
            .borrow()
            .purpose
            .is_some_and(Purpose::in_editor)
        {
            self.editor.borrow_mut().theme_editor.problem = message;
            self.show_editor(super::editor::Shown::Status);
        } else {
            self.show_message(&message, true);
        }
    }

    /// Uses item `index`, then closes.
    fn picker_chosen(&self, index: i32) {
        let (purpose, item) = {
            let view = self.media_picker.borrow();
            (
                view.purpose,
                usize::try_from(index)
                    .ok()
                    .and_then(|i| view.items.get(i).cloned()),
            )
        };
        let (Some(purpose), Some(item)) = (purpose, item) else {
            return;
        };
        // Its file, read now it is chosen.
        let operator = self.rc();
        spawn(async move {
            let details = operator
                .core
                .ask(GetItem {
                    id: item.id.clone(),
                })
                .await;
            let Ok(details) = details else { return };
            let content = &details.item["content"];
            if purpose.feed() {
                let text = |key: &str| {
                    content[key]
                        .as_str()
                        .map(str::to_owned)
                        .filter(|t| !t.trim().is_empty())
                };
                let feed = match (text("device"), text("url")) {
                    (Some(device), _) => Some((true, device)),
                    (None, Some(url)) => Some((false, url)),
                    (None, None) => None,
                };
                let Some(feed) = feed else {
                    let message = operator.text.text("media-picker-feed-unset");
                    operator.picker_problem(message);
                    return;
                };
                operator.close_media_picker();
                if purpose == Purpose::ThemeFeed {
                    operator.theme_editor_feed_chosen(&feed);
                } else {
                    operator.slide_feed_chosen(&feed);
                }
                return;
            }
            let asset = content["asset"].as_str().map(AssetRef::from);
            if let Some(asset) = asset {
                operator.picker_use(purpose, &item, asset);
            }
        });
    }

    /// Uses `asset` (the file of `item`, chosen) for `purpose`, and closes.
    fn picker_use(&self, purpose: Purpose, item: &Shown, asset: AssetRef) {
        match purpose {
            Purpose::ThemePicture | Purpose::ThemeVideo => {
                self.close_media_picker();
                self.theme_editor_media_chosen(asset, purpose.video(), &item.title);
            }
            Purpose::ThemeArea { logo } => {
                self.close_media_picker();
                self.theme_editor_picture_area(&asset, &item.title, logo);
            }
            Purpose::SlidePicture | Purpose::SlideVideo => {
                self.close_media_picker();
                self.slide_media_chosen(&asset, purpose.video(), &item.title);
            }
            // Chosen by their device or address, in `picker_chosen`.
            Purpose::ThemeFeed | Purpose::SlideFeed => {}
            Purpose::Logo => {
                let root = self
                    .library
                    .borrow()
                    .info()
                    .map(|info| PathBuf::from(info.root));
                let path = root.and_then(|root| opal_render::FolderAssets::new(&root).path(&asset));
                let Some(path) = path else {
                    return;
                };
                // Only PNG and JPEG pictures draw as the logo: another is
                // refused now, with the picker still open, rather than
                // when Settings is closed.
                if !logo_drawable(&path) {
                    self.show_message(&self.text.text("settings-logo-format"), true);
                    return;
                }
                self.close_media_picker();
                // From Settings it waits for OK; from the Live panel's
                // logo button it is set, and the outputs blank to it.
                if self.window.global::<crate::SettingsModel<'_>>().get_open() {
                    self.settings_logo_chosen(&path, &item.title);
                } else {
                    let path = path.to_string_lossy().into_owned();
                    let title = item.title.clone();
                    let operator = self.rc();
                    spawn(async move {
                        let set = opal_api::SetLogo {
                            path: Some(path),
                            name: Some(title),
                        };
                        match operator.core.dispatch(set).await {
                            Ok(_) => operator.blank_to(opal_api::BlankMode::Logo),
                            Err(error) => operator.show_error(&error),
                        }
                    });
                }
            }
        }
    }

    /// Opens the picker on its own, for checking it by screenshot: for a
    /// theme's picture or video (`which` is the dialog's name), or the logo.
    pub(super) fn dev_media_picker(&self, which: &str) {
        self.open_media_picker(match which {
            "media-picker-logo" => Purpose::Logo,
            "media-picker-video" => Purpose::ThemeVideo,
            "media-picker-feed" => Purpose::ThemeFeed,
            _ => Purpose::ThemePicture,
        });
    }
}

/// Whether the picture at `path` is one the outputs can draw as the logo,
/// by its first bytes.
fn logo_drawable(path: &std::path::Path) -> bool {
    use std::io::Read;
    let mut head = [0_u8; 8];
    std::fs::File::open(path)
        .and_then(|mut file| file.read(&mut head))
        .is_ok_and(|read| opal_core::items::Logo::drawable(&head[..read]))
}
