//! Loops in the service and in the editor: what the handle looks up in the
//! library before the actor makes a loop of entries, adds entries to one,
//! keeps one in the library, or asks the editor to change one; and what
//! `service.state` says about each loop's items.

use std::collections::HashMap;
use std::sync::Arc;

use opal_api::{ApiError, Command};
use opal_model::loops::{LoopContent, LoopItem, LoopKind};
use opal_model::service::ServiceEntry;

use super::{CoreHandle, Message, State, bare_file, boxed};
use crate::items::ItemFile;

/// What the library says about a loop's items: each item's kind, or
/// `None` when it has gone missing. Items not looked up (no library open)
/// aren't in it.
type Kinds = HashMap<opal_model::ItemId, Option<LoopKind>>;

/// A loop item made from `found`, as `content`'s next item.
fn loop_item_of(content: &LoopContent, entry: &ServiceEntry, item: &opal_model::Item) -> LoopItem {
    let mut made = LoopItem::of(content.new_item_id(), item);
    // Custom slides with words of their own for this service keep them,
    // inside the loop.
    if entry.own_copy
        && entry.use_snapshot
        && let Some(own) = entry.snapshot.clone()
        && item.kind() == opal_model::Kind::Slides
    {
        made.snapshot = Some(own);
        made.own_copy = true;
    }
    made
}

/// A loop item, as a library item of its own, with `content`.
fn loop_as_item(id: opal_model::ItemId, title: &str, content: LoopContent) -> opal_model::Item {
    opal_model::Item::new(
        id,
        title,
        opal_model::Body::Loop {
            core: opal_model::Extra::new(),
            content,
        },
    )
}

impl CoreHandle {
    /// The open service, for the loop commands.
    async fn service_for_loops(&self) -> Result<opal_model::Item, ApiError> {
        boxed(|| self.read(State::open_service))
            .await?
            .ok_or(ApiError::NoService)
    }

    /// `content` with the items of service entries `entries` added at its
    /// end, in the order given. Refuses entries that can't be in a loop.
    async fn loop_with_entries(
        &self,
        command: &str,
        service: &opal_model::Item,
        entries: &[String],
        mut content: LoopContent,
    ) -> Result<LoopContent, ApiError> {
        let service = service.body.service().ok_or(ApiError::NoService)?;
        let refuse = |problem: String| ApiError::InvalidArguments {
            command: command.to_owned(),
            problem,
        };
        for id in entries {
            let entry = service
                .entry(id)
                .ok_or_else(|| ApiError::EntryNotFound { entry: id.clone() })?;
            if entry.is_heading() {
                return Err(refuse(format!(
                    "`{id}` is a heading, which can't be in a loop"
                )));
            }
            if entry.is_passage() {
                return Err(refuse(format!(
                    "`{id}` is a Bible passage, which can't be in a loop"
                )));
            }
            let Some(item) = entry.item.filter(|_| !entry.is_loop()) else {
                return Err(refuse(format!(
                    "`{id}` is a loop, which can't go inside a loop"
                )));
            };
            let item = item.to_string();
            let found = boxed(|| self.library_item(&item)).await?;
            if LoopKind::of(&found).is_none() {
                return Err(refuse(format!(
                    "`{id}` is a {}, which can't be in a loop (only custom slides, pictures, \
                     videos, presentations, countdowns and web pages can)",
                    found.kind()
                )));
            }
            let made = loop_item_of(&content, entry, &found);
            content.items.push(made);
        }
        Ok(content)
    }

    /// For `service.new_loop`: the loop the entries make.
    pub(super) async fn new_loop_file(
        &self,
        entries: &[String],
    ) -> Result<Option<Arc<ItemFile>>, ApiError> {
        if entries.is_empty() {
            return Ok(None);
        }
        let service = boxed(|| self.service_for_loops()).await?;
        let content = boxed(|| {
            self.loop_with_entries(
                "service.new_loop",
                &service,
                entries,
                LoopContent::default(),
            )
        })
        .await?;
        Ok(Some(Arc::new(bare_file(loop_as_item(
            opal_model::ItemId::generate(),
            "",
            content,
        )))))
    }

    /// For `service.add_to_loop`: the loop entry's loop as it shows in the
    /// service, with the entries' items added at its end.
    pub(super) async fn add_to_loop_file(
        &self,
        loop_entry: &str,
        entries: &[String],
    ) -> Result<Option<Arc<ItemFile>>, ApiError> {
        let command = "service.add_to_loop";
        if entries.is_empty() {
            return Err(ApiError::InvalidArguments {
                command: command.into(),
                problem: "give the entries to move into the loop".into(),
            });
        }
        let service = boxed(|| self.service_for_loops()).await?;
        let content = service.body.service().ok_or(ApiError::NoService)?;
        let found = content
            .entry(loop_entry)
            .ok_or_else(|| ApiError::EntryNotFound {
                entry: loop_entry.to_owned(),
            })?;
        let shown = boxed(|| self.entry_loop_item(command, found)).await?;
        let looped = shown.body.looped().cloned().unwrap_or_default();
        let looped = boxed(|| self.loop_with_entries(command, &service, entries, looped)).await?;
        Ok(Some(Arc::new(bare_file(loop_as_item(
            shown.id,
            &shown.title,
            looped,
        )))))
    }

    /// The loop a service entry shows, as an item: a loop only in the
    /// service, a library loop's own copy for this service, or the
    /// library's loop.
    async fn entry_loop_item(
        &self,
        command: &str,
        found: &ServiceEntry,
    ) -> Result<opal_model::Item, ApiError> {
        if let Some(content) = found.loop_content() {
            return Ok(loop_as_item(
                opal_model::ItemId::generate(),
                found.shown_title(),
                content.clone(),
            ));
        }
        let not_a_loop = || ApiError::InvalidArguments {
            command: command.to_owned(),
            problem: format!("`{}` isn't a loop", found.id),
        };
        if found.is_heading() || found.is_passage() {
            return Err(not_a_loop());
        }
        if found.use_snapshot
            && let Some(own) = found.snapshot_item()
        {
            return if own.kind() == opal_model::Kind::Loop {
                Ok(own)
            } else {
                Err(not_a_loop())
            };
        }
        let id = found.item.ok_or_else(not_a_loop)?;
        let id = id.to_string();
        let item = boxed(|| self.library_item(&id)).await?;
        if item.kind() == opal_model::Kind::Loop {
            Ok(item)
        } else {
            Err(not_a_loop())
        }
    }

    /// For `service.save_loop_to_library`: keeps the service's own loop in
    /// the library, and hands the saved loop to the actor to link the
    /// entry to it.
    pub(super) async fn saved_loop_file(
        &self,
        entry: &str,
    ) -> Result<Option<Arc<ItemFile>>, ApiError> {
        let service = boxed(|| self.service_for_loops()).await?;
        let content = service.body.service().ok_or(ApiError::NoService)?;
        let found = content
            .entry(entry)
            .ok_or_else(|| ApiError::EntryNotFound {
                entry: entry.to_owned(),
            })?;
        let Some(looped) = found.loop_content() else {
            return Err(ApiError::InvalidArguments {
                command: "service.save_loop_to_library".into(),
                problem: format!("`{entry}` isn't a loop only in this service"),
            });
        };
        // A loop in the library never has its slides' own copies inside
        // it: those stay with the service.
        let mut looped = looped.clone();
        for item in &mut looped.items {
            item.snapshot = None;
            item.own_copy = false;
        }
        let item = loop_as_item(opal_model::ItemId::generate(), found.shown_title(), looped);
        let json = serde_json::from_str(&item.to_canonical_string()).map_err(|error| {
            ApiError::Internal {
                problem: format!("a loop did not serialise: {error}"),
            }
        })?;
        boxed(|| self.dispatch(opal_api::SaveItem { item: json })).await?;
        Ok(Some(Arc::new(bare_file(item))))
    }

    /// The loop open in the editor, as saved (the library's, or the
    /// service's copy), or `None` when what is open isn't a loop (or
    /// nothing is).
    async fn editor_loop(&self) -> Result<Option<LoopContent>, ApiError> {
        let editor = boxed(|| self.read(State::editor_state)).await?;
        if let Some(entry) = &editor.entry {
            let service = boxed(|| self.service_for_loops()).await?;
            let content = service.body.service().ok_or(ApiError::NoService)?;
            let Some(found) = content.entry(entry) else {
                return Ok(None);
            };
            return Ok(boxed(|| self.entry_loop_item("", found))
                .await
                .ok()
                .and_then(|item| item.body.looped().cloned()));
        }
        let Some(id) = editor.id else {
            return Ok(None);
        };
        let item = boxed(|| self.library_item(&id)).await?;
        Ok(item.body.looped().cloned())
    }

    /// What the library says each of `ids` is, in a loop.
    async fn loop_kinds(&self, ids: Vec<opal_model::ItemId>) -> Kinds {
        let mut kinds = Kinds::new();
        for id in ids {
            if kinds.contains_key(&id) {
                continue;
            }
            let named = id.to_string();
            match boxed(|| self.library_item(&named)).await {
                Ok(item) => {
                    kinds.insert(id, LoopKind::of(&item));
                }
                Err(ApiError::ItemNotFound { .. }) => {
                    kinds.insert(id, None);
                }
                Err(_) => {}
            }
        }
        kinds
    }

    /// Checks a `loop.*` command against the loop open in the editor, as
    /// saved, refusing what can't be done to it; and, for
    /// `loop.add_items`, fetches the library items to add.
    pub(super) async fn loop_edit_preflight(
        &self,
        command: &Command,
    ) -> Result<Option<Arc<ItemFile>>, ApiError> {
        let id = command.id();
        let mut added = Vec::new();
        if let Command::AddLoopItems(opal_api::AddLoopItems { items, .. }) = command {
            for item in items {
                let found = boxed(|| self.library_item(item)).await?;
                if LoopKind::of(&found).is_none() {
                    return Err(ApiError::InvalidArguments {
                        command: id.to_owned(),
                        problem: format!(
                            "`{item}` is a {}, which can't be in a loop (only custom slides, \
                             pictures, videos, presentations, countdowns and web pages can)",
                            found.kind()
                        ),
                    });
                }
                added.push(bare_file(found));
            }
        }
        let request = crate::state::loop_request(command, &added)?;
        if let Some(request) = &request {
            if let Some(mut looped) = boxed(|| self.editor_loop()).await? {
                let ids = looped.items.iter().map(|item| item.item).collect();
                let kinds = boxed(|| self.loop_kinds(ids)).await;
                let kind_of = |item: &opal_model::ItemId| kinds.get(item).copied().flatten();
                match crate::loops::edit_loop(&mut looped, request, &kind_of) {
                    // An item added in the editor since the loop was saved:
                    // the editor checks it.
                    Ok(()) | Err(crate::loops::LoopEditError::NoItem(_)) => {}
                    Err(crate::loops::LoopEditError::Invalid(problem)) => {
                        return Err(ApiError::InvalidArguments {
                            command: id.to_owned(),
                            problem,
                        });
                    }
                }
            } else {
                let open = boxed(|| self.read(State::editor_state)).await?;
                if open.id.is_some() || open.entry.is_some() {
                    return Err(ApiError::InvalidArguments {
                        command: id.to_owned(),
                        problem: "the editor has no loop open".into(),
                    });
                }
            }
        }
        if added.is_empty() {
            return Ok(None);
        }
        let mut file = bare_file(loop_as_item(
            opal_model::ItemId::generate(),
            "",
            LoopContent::default(),
        ));
        file.members = added;
        Ok(Some(Arc::new(file)))
    }

    /// `service.entry_item` for a loop only in the service: the loop as an
    /// item, to open in the editor.
    pub(super) fn service_loop_details(found: &ServiceEntry) -> Option<opal_api::ItemDetails> {
        let content = found.loop_content()?;
        let item = loop_as_item(
            opal_model::ItemId::generate(),
            found.shown_title(),
            content.clone(),
        );
        let json = serde_json::from_str(&item.to_canonical_string()).ok()?;
        Some(opal_api::ItemDetails {
            revision: 0,
            info: opal_api::ItemInfo {
                id: item.id.to_string(),
                kind: "loop".into(),
                title: item.title.clone(),
                path: String::new(),
                read_only: false,
                errors: 0,
                warnings: 0,
                created: None,
                modified: None,
                problem: None,
                conflict: false,
                favourite: false,
                folder: String::new(),
                theme_for: None,
            },
            item: json,
            issues: Vec::new(),
        })
    }

    /// Fills in what `service.state` says about loops from the library:
    /// a library loop's items as the service shows them, and each loop
    /// item's kind and whether it has gone missing.
    pub(super) async fn fill_loops(&self, entries: &mut [opal_api::EntryInfo]) {
        if !entries
            .iter()
            .any(|entry| entry.kind == "loop" || entry.item_kind.as_deref() == Some("loop"))
        {
            return;
        }
        let Ok(Some(service)) = boxed(|| self.read(State::open_service)).await else {
            return;
        };
        let Some(content) = service.body.service() else {
            return;
        };
        for entry in entries.iter_mut() {
            if entry.looping.is_none() && entry.item_kind.as_deref() == Some("loop") {
                let Some(found) = content.entry(&entry.id) else {
                    continue;
                };
                if let Ok(item) = boxed(|| self.entry_loop_item("", found)).await
                    && let Some(looped) = item.body.looped()
                {
                    entry.looping = Some(crate::state::entry_loop(looped));
                }
            }
            let Some(looped) = entry.looping.as_mut() else {
                continue;
            };
            boxed(|| self.fill_loop_kinds(looped)).await;
        }
    }

    /// What the library says about a loop's items: their kinds, whether
    /// they have gone, and whether they show until they end.
    async fn fill_loop_kinds(&self, looped: &mut opal_api::EntryLoop) {
        let ids: Vec<opal_model::ItemId> = looped
            .items
            .iter()
            .filter_map(|item| item.item.parse().ok())
            .collect();
        let kinds = boxed(|| self.loop_kinds(ids)).await;
        for item in &mut looped.items {
            let Some(known) = item
                .item
                .parse::<opal_model::ItemId>()
                .ok()
                .and_then(|id| kinds.get(&id).copied())
            else {
                continue;
            };
            item.missing = known.is_none();
            item.kind = known.map(|kind| kind.name().to_owned());
            item.until_end = item.seconds.is_none() && known.is_some_and(LoopKind::ends_by_itself);
        }
    }

    /// The items of library loop `id` (`library.loop_items`).
    pub(super) async fn library_loop_items(
        &self,
        id: &str,
    ) -> Result<opal_api::EntryLoop, ApiError> {
        let item = boxed(|| self.library_item(id)).await?;
        let looped = item
            .body
            .looped()
            .ok_or_else(|| ApiError::InvalidArguments {
                command: "library.loop_items".into(),
                problem: format!("`{id}` is not a loop"),
            })?;
        let mut looping = crate::state::entry_loop(looped);
        boxed(|| self.fill_loop_kinds(&mut looping)).await;
        Ok(looping)
    }

    /// The outputs say the video showing at slide `slide` in Live (or
    /// Preview) reached its end: a loop waiting for it moves on. Anything
    /// else ignores it.
    pub async fn media_ended(&self, preview: bool, slide: usize) {
        let _ = self
            .requests
            .send(Message::MediaEnded { preview, slide })
            .await;
    }
}
