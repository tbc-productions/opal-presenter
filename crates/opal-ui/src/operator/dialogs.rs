//! The conflict chooser (items with more than one file) and the pack import
//! dialog. Both read the library through queries and change it through
//! commands: `library.list_conflicts` and `library.resolve_conflict`,
//! `library.inspect_pack` and `library.import_pack`.

use std::collections::{BTreeMap, BTreeSet};

use opal_api::{
    ConflictAction, ConflictFileInfo, ConflictInfo, ConflictKind, Event, ImportPack, InspectPack,
    ListConflicts, PackClash, PackContents, PackItemChoice, PackStyleChoice, ResolveConflict, Undo,
};
use opal_model::LibraryManifest;
use serde_json::{Value, json};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{Operator, spawn, strings};
use crate::editing::draft::{Draft, SheetOf};
use crate::{ConflictFile, ConflictModel, PackModel, PackRow, pickers, text};

/// The conflicts, and which is showing.
#[derive(Default)]
pub(super) struct ConflictView {
    list: Vec<ConflictInfo>,
    index: usize,
}

/// The pack being looked at, and the choices made for it.
#[derive(Default)]
pub(super) struct PackView {
    path: String,
    contents: Option<PackContents>,
    /// For each item with a choice to make, the position chosen in its
    /// list (0 is what importing does anyway).
    choices: BTreeMap<usize, usize>,
}

const ITEM_CHOICES: [PackItemChoice; 3] = [
    PackItemChoice::Copy,
    PackItemChoice::Update,
    PackItemChoice::Skip,
];
const STYLE_CHOICES: [PackStyleChoice; 3] = [
    PackStyleChoice::KeepBoth,
    PackStyleChoice::MapToMine,
    PackStyleChoice::UseTheirs,
];

impl Operator {
    pub(super) fn set_dialog_texts(&self) {
        let text = &self.text;
        let t = |id: &str| SharedString::from(text.text(id));
        let conflicts = self.window.global::<ConflictModel<'_>>();
        conflicts.set_dialog_label(t("conflicts-dialog"));
        conflicts.set_keep_text(t("conflicts-keep"));
        conflicts.set_separate_text(t("conflicts-keep-separate"));
        conflicts.set_variation_text(t("conflicts-add-as-variation"));
        conflicts.set_resolve_text(t("conflicts-resolve"));
        conflicts.set_close_text(t("conflicts-close"));
        conflicts.set_previous_text(t("conflicts-previous"));
        conflicts.set_next_text(t("conflicts-next"));
        conflicts.set_more_text(t("conflicts-more"));

        let pack = self.window.global::<PackModel<'_>>();
        pack.set_dialog_label(t("pack-dialog"));
        pack.set_heading(t("pack-heading"));
        pack.set_choose_text(t("pack-choose"));
        pack.set_import_text(t("pack-import"));
        pack.set_cancel_text(t("pack-cancel"));
    }

    pub(super) fn connect_dialogs(&self) {
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        let conflicts = self.window.global::<ConflictModel<'_>>();
        {
            let with = with.clone();
            conflicts.on_close(move || {
                opal_crash::guard(|| {
                    with(&|o| o.window.global::<ConflictModel<'_>>().set_open(false));
                });
            });
        }
        {
            let with = with.clone();
            conflicts.on_previous(move || opal_crash::guard(|| with(&|o| o.step_conflict(-1))));
        }
        {
            let with = with.clone();
            conflicts.on_next(move || opal_crash::guard(|| with(&|o| o.step_conflict(1))));
        }
        {
            let with = with.clone();
            conflicts.on_resolve_suggested(move || {
                opal_crash::guard(|| with(&Operator::resolve_suggested));
            });
        }
        {
            let with = with.clone();
            conflicts.on_resolve(move |file, action| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let action = match action.as_str() {
                            "keep_separate" => ConflictAction::KeepSeparate,
                            "add_as_variation" => ConflictAction::AddAsVariation,
                            _ => ConflictAction::Keep,
                        };
                        o.resolve_file(usize::try_from(file).unwrap_or(0), action);
                    });
                });
            });
        }

        let pack = self.window.global::<PackModel<'_>>();
        {
            let with = with.clone();
            pack.on_inspect(move |path| {
                opal_crash::guard(|| with(&|o| o.inspect_pack(path.trim())));
            });
        }
        {
            let with = with.clone();
            pack.on_choose(move || opal_crash::guard(|| with(&Operator::choose_pack)));
        }
        {
            let with = with.clone();
            pack.on_choose_item(move |row, choice| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let (Ok(row), Ok(choice)) = (usize::try_from(row), usize::try_from(choice))
                        else {
                            return;
                        };
                        o.packs.borrow_mut().choices.insert(row, choice);
                    });
                });
            });
        }
        {
            let with = with.clone();
            pack.on_import(move || opal_crash::guard(|| with(&Operator::import_pack)));
        }
        {
            let with = with.clone();
            pack.on_cancel(move || {
                opal_crash::guard(|| {
                    with(&|o| o.window.global::<PackModel<'_>>().set_open(false));
                });
            });
        }
    }

    // The conflict chooser -------------------------------------------------------

    /// Opens the conflict chooser.
    pub(super) fn open_conflicts(&self) {
        self.conflicts.borrow_mut().index = 0;
        self.window.global::<ConflictModel<'_>>().set_open(true);
        let operator = self.rc();
        spawn(async move { operator.refresh_conflicts().await });
    }

    /// Follows events while the chooser is open.
    pub(super) fn dialog_event(&self, event: &Event) {
        let open = self.window.global::<ConflictModel<'_>>().get_open();
        if open
            && matches!(
                event,
                Event::LibraryConflictFound { .. }
                    | Event::LibraryConflictResolved { .. }
                    | Event::LibraryItemChanged { .. }
                    | Event::LibraryItemRemoved { .. }
                    | Event::LibraryOpened { .. }
            )
        {
            let operator = self.rc();
            spawn(async move { operator.refresh_conflicts().await });
        }
    }

    async fn refresh_conflicts(&self) {
        match self.core.ask(ListConflicts {}).await {
            Ok(list) => {
                let mut view = self.conflicts.borrow_mut();
                // Stay on the same conflict if it is still there.
                let current = view.list.get(view.index).map(|c| c.id.clone());
                view.index = current
                    .and_then(|id| list.conflicts.iter().position(|c| c.id == id))
                    .unwrap_or(view.index)
                    .min(list.conflicts.len().saturating_sub(1));
                view.list = list.conflicts;
            }
            Err(error) => self.show_error(&error),
        }
        self.show_conflict();
    }

    fn step_conflict(&self, by: isize) {
        {
            let mut view = self.conflicts.borrow_mut();
            let Some(index) = view.index.checked_add_signed(by) else {
                return;
            };
            if index < view.list.len() {
                view.index = index;
            }
        }
        self.show_conflict();
    }

    fn show_conflict(&self) {
        let text = &self.text;
        let model = self.window.global::<ConflictModel<'_>>();
        let view = self.conflicts.borrow();
        let count = view.list.len();
        model.set_can_previous(view.index > 0);
        model.set_can_next(view.index + 1 < count);
        model.set_position(if count > 1 {
            text.text_with(
                "conflicts-position",
                &[
                    ("number", &(view.index + 1).to_string()),
                    ("count", &count.to_string()),
                ],
            )
            .into()
        } else {
            SharedString::new()
        });
        let Some(conflict) = view.list.get(view.index) else {
            model.set_heading(text.text("conflicts-none-heading").into());
            model.set_explanation(SharedString::new());
            model.set_files(ModelRc::default());
            model.set_suggestion(SharedString::new());
            return;
        };

        let title = conflict
            .files
            .iter()
            .find_map(|file| {
                file.item
                    .as_ref()?
                    .get("title")?
                    .as_str()
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| conflict.id.clone());
        model.set_heading(
            text.text_with(
                "conflicts-heading",
                &[
                    ("title", &title),
                    ("count", &conflict.files.len().to_string()),
                ],
            )
            .into(),
        );
        let client = conflict
            .files
            .iter()
            .find_map(|file| file.sync_client.as_deref())
            .map(|client| client_name(text, client));
        model.set_explanation(
            match (conflict.kind, client) {
                (ConflictKind::SyncConflict, Some(client)) => {
                    text.text_with("conflicts-kind-sync", &[("client", &client)])
                }
                (ConflictKind::SyncConflict, None) => text.text("conflicts-kind-sync-unknown"),
                (ConflictKind::Copy, _) => text.text("conflicts-kind-copy"),
                (ConflictKind::DuplicateId, _) => text.text("conflicts-kind-duplicate"),
            }
            .into(),
        );

        let names = self.editor_names();
        let primary_lines: BTreeSet<String> = conflict
            .files
            .iter()
            .find(|file| file.primary)
            .map_or_default(|file| item_lines(&names, file).into_iter().collect());
        let files: Vec<ConflictFile> = conflict
            .files
            .iter()
            .map(|file| self.conflict_file(conflict, file, &names, &primary_lines))
            .collect();
        model.set_files(ModelRc::new(VecModel::from(files)));

        let suggested = &conflict.suggested;
        model.set_suggested_index(
            conflict
                .files
                .iter()
                .position(|file| file.path == suggested.file)
                .and_then(|index| i32::try_from(index).ok())
                .unwrap_or(0),
        );
        let file_name = file_name(&suggested.file);
        model.set_suggestion(
            text.text_with(
                match suggested.action {
                    ConflictAction::Keep => "conflicts-suggest-keep",
                    ConflictAction::KeepSeparate => "conflicts-suggest-separate",
                    ConflictAction::AddAsVariation => "conflicts-suggest-variation",
                },
                &[("file", &file_name)],
            )
            .into(),
        );
    }

    fn conflict_file(
        &self,
        conflict: &ConflictInfo,
        file: &ConflictFileInfo,
        names: &crate::editing::sheet::Names,
        primary_lines: &BTreeSet<String>,
    ) -> ConflictFile {
        let text = &self.text;
        let role = if file.primary {
            text.text("conflicts-role-primary")
        } else if let Some(client) = &file.sync_client {
            text.text_with(
                "conflicts-role-sync",
                &[("client", &client_name(text, client))],
            )
        } else if file.copy_name {
            text.text("conflicts-role-copy")
        } else {
            text.text("conflicts-role-other")
        };
        let mut details = Vec::new();
        if let Some(modified) = &file.file_modified {
            details.push(text.text_with("conflicts-changed", &[("when", &when(text, modified))]));
        }
        if file.identical && !file.primary {
            details.push(text.text("conflicts-identical"));
        }
        if file.read_only {
            details.push(text.text("conflicts-read-only"));
        }
        let lines = item_lines(names, file);
        let body = lines
            .iter()
            .map(|line| {
                if line.is_empty() {
                    // Keeps the gap between slides.
                    return "\u{a0}".to_owned();
                }
                let escaped = escape(line);
                if file.primary || primary_lines.contains(line) {
                    escaped
                } else {
                    format!("<font color=\"#e8a400\">{escaped}</font>")
                }
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        let kind = file
            .item
            .as_ref()
            .and_then(|item| item.get("kind")?.as_str())
            .unwrap_or_default();
        ConflictFile {
            path: file.path.as_str().into(),
            role: role.into(),
            detail: details.join("\n").into(),
            body: slint::StyledText::from_markdown(&body)
                .unwrap_or_else(|_| slint::StyledText::from_plain_text(&lines.join("\n"))),
            problem: file
                .problem
                .as_ref()
                .map_or_default(|problem| text::problem(text, problem))
                .into(),
            primary: file.primary,
            suggested: file.path == conflict.suggested.file,
            lyrics: matches!(kind, "song" | "slides"),
        }
    }

    fn resolve_suggested(&self) {
        let command = {
            let view = self.conflicts.borrow();
            let Some(conflict) = view.list.get(view.index) else {
                return;
            };
            ResolveConflict {
                id: conflict.id.clone(),
                action: conflict.suggested.action,
                file: conflict.suggested.file.clone(),
                into: conflict.suggested.into.clone(),
                name: None,
            }
        };
        self.dispatch_resolution(command);
    }

    fn resolve_file(&self, file: usize, action: ConflictAction) {
        let command = {
            let view = self.conflicts.borrow();
            let Some(conflict) = view.list.get(view.index) else {
                return;
            };
            let Some(file) = conflict.files.get(file) else {
                return;
            };
            ResolveConflict {
                id: conflict.id.clone(),
                action,
                file: file.path.clone(),
                into: None,
                name: None,
            }
        };
        self.dispatch_resolution(command);
    }

    fn dispatch_resolution(&self, command: ResolveConflict) {
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            match core.dispatch(command).await {
                Ok(_) => {
                    let message = operator.text.text("conflicts-resolved");
                    let undo = operator.text.text("library-panel-undo");
                    operator.show_message_with_action(&message, &undo, Undo {}.into());
                    operator.refresh_conflicts().await;
                }
                Err(error) => operator.show_error(&error),
            }
        });
    }

    // Importing a pack --------------------------------------------------------------

    /// Asks for a pack with the system's picker, then shows what is in it.
    pub(super) fn choose_pack(&self) {
        let operator = self.rc();
        spawn(async move {
            let text = &operator.text;
            let chosen = pickers::open_file(
                &operator.window,
                &text.text("pack-choose-title"),
                &text.text("library-panel-pack-files"),
                &["opal-pack"],
            )
            .await;
            if let Some(path) = chosen {
                if !operator.window.global::<PackModel<'_>>().get_open() {
                    operator.open_pack();
                }
                operator.inspect_pack(&path.to_string_lossy());
            }
        });
    }

    /// Opens the pack import dialog, empty.
    pub(super) fn open_pack(&self) {
        *self.packs.borrow_mut() = PackView::default();
        let model = self.window.global::<PackModel<'_>>();
        model.set_file(SharedString::new());
        model.set_inspected(false);
        model.set_problem(SharedString::new());
        model.set_rows(ModelRc::default());
        model.set_open(true);
    }

    fn inspect_pack(&self, path: &str) {
        self.inspect_pack_then(path, false);
    }

    /// Opens the pack dialog on `path` and, with `import`, imports it as
    /// it suggests, for checking both by screenshot (`--dialog pack:FILE`
    /// and `pack-import:FILE`).
    pub(super) fn dev_pack(&self, path: &str, import: bool) {
        self.open_pack();
        self.inspect_pack_then(path, import);
    }

    fn inspect_pack_then(&self, path: &str, import: bool) {
        if path.is_empty() {
            return;
        }
        let operator = self.rc();
        let core = self.core.clone();
        let path = path.to_owned();
        spawn(async move {
            let result = core.ask(InspectPack { path: path.clone() }).await;
            let model = operator.window.global::<PackModel<'_>>();
            match result {
                Ok(contents) => {
                    let file = std::path::Path::new(&path)
                        .file_name()
                        .map_or_else(|| path.clone(), |name| name.to_string_lossy().into_owned());
                    model.set_file(file.into());
                    {
                        let mut view = operator.packs.borrow_mut();
                        view.path = path;
                        view.choices.clear();
                        view.contents = Some(contents);
                    }
                    model.set_problem(SharedString::new());
                    operator.show_pack();
                    if import {
                        operator.import_pack();
                    }
                }
                Err(error) => {
                    model.set_inspected(false);
                    model.set_problem(text::error(&operator.text, &error).into());
                }
            }
        });
    }

    fn show_pack(&self) {
        let text = &self.text;
        let model = self.window.global::<PackModel<'_>>();
        let view = self.packs.borrow();
        let Some(contents) = &view.contents else {
            return;
        };
        let rows: Vec<PackRow> = contents
            .items
            .iter()
            .map(|item| {
                let kind = super::library::kind_label(text, &item.kind);
                let library = item.library_item.clone().unwrap_or_default();
                let (status, choices) = match item.clash {
                    PackClash::None => (String::new(), Vec::new()),
                    PackClash::SameId if item.identical => (String::new(), Vec::new()),
                    PackClash::SameId => (
                        text.text_with("pack-same-id", &[("title", &library)]),
                        item_choices(item.default_item)
                            .iter()
                            .map(|choice| text.text(item_choice_message(*choice)))
                            .collect(),
                    ),
                    PackClash::StyleName => (
                        text.text("pack-style-name"),
                        style_choices(item.default_style)
                            .iter()
                            .map(|choice| text.text(style_choice_message(*choice)))
                            .collect(),
                    ),
                };
                let outcome = match item.clash {
                    PackClash::None => text.text("pack-new"),
                    PackClash::SameId if item.identical => text.text("pack-same"),
                    _ => String::new(),
                };
                PackRow {
                    title: item.title.as_str().into(),
                    status: if status.is_empty() {
                        kind.into()
                    } else {
                        text.text_with("pack-row", &[("kind", &kind), ("status", &status)])
                            .into()
                    },
                    outcome: outcome.into(),
                    choices: strings(choices),
                    choice: 0,
                }
            })
            .collect();
        let clashes = contents
            .items
            .iter()
            .filter(|item| item.clash != PackClash::None && !item.identical)
            .count();
        let mut summary = text.text_with(
            if clashes == 0 {
                "pack-summary"
            } else {
                "pack-summary-clashes"
            },
            &[
                ("items", &contents.items.len().to_string()),
                ("assets", &contents.new_assets.to_string()),
                ("clashes", &clashes.to_string()),
            ],
        );
        // A service sent as one file: say it opens once imported.
        if let Some(service) = contents.items.first().filter(|item| item.kind == "service") {
            summary = format!(
                "{} {summary}",
                text.text_with("pack-holds-service", &[("title", &service.title)])
            );
        }
        model.set_summary(summary.into());
        model.set_rows(ModelRc::new(VecModel::from(rows)));
        model.set_inspected(true);
    }

    fn import_pack(&self) {
        let command = {
            let view = self.packs.borrow();
            let Some(contents) = &view.contents else {
                return;
            };
            // Only the choices that differ from what importing does anyway.
            let mut items = BTreeMap::new();
            let mut styles = BTreeMap::new();
            for (row, choice) in &view.choices {
                let Some(item) = contents.items.get(*row) else {
                    continue;
                };
                match item.clash {
                    PackClash::SameId => {
                        if let Some(choice) = item_choices(item.default_item).get(*choice)
                            && Some(*choice) != item.default_item
                        {
                            items.insert(item.id.clone(), *choice);
                        }
                    }
                    PackClash::StyleName => {
                        if let Some(choice) = style_choices(item.default_style).get(*choice)
                            && Some(*choice) != item.default_style
                        {
                            styles.insert(item.id.clone(), *choice);
                        }
                    }
                    PackClash::None => {}
                }
            }
            ImportPack {
                path: view.path.clone(),
                items,
                styles,
            }
        };
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            match core.dispatch(command).await {
                Ok(receipt) => {
                    operator.window.global::<PackModel<'_>>().set_open(false);
                    let (added, updated) = receipt
                        .events
                        .iter()
                        .find_map(|event| match event {
                            Event::LibraryPackImported { added, updated, .. } => {
                                Some((*added, *updated))
                            }
                            _ => None,
                        })
                        .unwrap_or_default();
                    let message = operator.text.text_with(
                        "pack-imported",
                        &[
                            ("added", &added.to_string()),
                            ("updated", &updated.to_string()),
                        ],
                    );
                    let undo = operator.text.text("library-panel-undo");
                    operator.show_message_with_action(&message, &undo, Undo {}.into());
                }
                Err(error) => {
                    operator
                        .window
                        .global::<PackModel<'_>>()
                        .set_problem(text::error(&operator.text, &error).into());
                }
            }
        });
    }
}

/// The item choices in the order the list shows them: the default first.
fn item_choices(default: Option<PackItemChoice>) -> Vec<PackItemChoice> {
    let default = default.unwrap_or(PackItemChoice::Copy);
    std::iter::once(default)
        .chain(ITEM_CHOICES.into_iter().filter(|c| *c != default))
        .collect()
}

/// The style choices in the order the list shows them: the default first.
fn style_choices(default: Option<PackStyleChoice>) -> Vec<PackStyleChoice> {
    let default = default.unwrap_or(PackStyleChoice::KeepBoth);
    std::iter::once(default)
        .chain(STYLE_CHOICES.into_iter().filter(|c| *c != default))
        .collect()
}

const fn item_choice_message(choice: PackItemChoice) -> &'static str {
    match choice {
        PackItemChoice::Copy => "pack-choice-copy",
        PackItemChoice::Update => "pack-choice-update",
        PackItemChoice::Skip => "pack-choice-skip",
    }
}

const fn style_choice_message(choice: PackStyleChoice) -> &'static str {
    match choice {
        PackStyleChoice::KeepBoth => "pack-choice-keep-both",
        PackStyleChoice::MapToMine => "pack-choice-map-to-mine",
        PackStyleChoice::UseTheirs => "pack-choice-use-theirs",
    }
}

/// A sync client's name as people know it.
fn client_name(text: &opal_i18n::Localiser, client: &str) -> String {
    let id = format!("conflicts-client-{}", client.replace('_', "-"));
    if text.has(&id) {
        text.text(&id)
    } else {
        client.to_owned()
    }
}

/// The last part of a path.
fn file_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_owned()
}

/// An RFC 3339 time (as the library reports it, in UTC) as a date and time:
/// "28 Nov 2026, 15:10 UTC".
fn when(text: &opal_i18n::Localiser, timestamp: &str) -> String {
    let parts = (|| {
        let (date, time) = timestamp.split_once('T')?;
        let mut date = date.split('-');
        let (year, month, day) = (date.next()?, date.next()?, date.next()?);
        let month: usize = month.parse().ok()?;
        let day: u32 = day.parse().ok()?;
        Some((
            year.to_owned(),
            month,
            day.to_string(),
            time.get(..5)?.to_owned(),
        ))
    })();
    match parts {
        Some((year, month, day, time)) if (1..=12).contains(&month) => text.text_with(
            "conflicts-when",
            &[
                ("day", &day),
                ("month", &text.text(&format!("conflicts-month-{month}"))),
                ("year", &year),
                ("time", &time),
            ],
        ),
        _ => timestamp.to_owned(),
    }
}

/// A file's item as lines to compare: its title, then its words (headings,
/// lines and the gaps between slides).
fn item_lines(names: &crate::editing::sheet::Names, file: &ConflictFileInfo) -> Vec<String> {
    let Some(item) = &file.item else {
        return Vec::new();
    };
    let title = item
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let manifest: LibraryManifest = serde_json::from_value(json!({
        "format": "opal-library", "version": 1,
        "id": "00000000-0000-7000-8000-000000000000", "name": ""
    }))
    .expect("an empty manifest is valid");
    let words = Draft::load(item, true, manifest)
        .ok()
        .filter(|draft| draft.item().body.lyrics().is_some())
        .map_or_default(|draft| draft.sheet(&SheetOf::Words, names));
    std::iter::once(title)
        .chain(std::iter::once(String::new()))
        .chain(words.lines().map(str::to_owned))
        .collect()
}

/// Text for Slint's Markdown, shown as written.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_choice_comes_first() {
        assert_eq!(
            item_choices(Some(PackItemChoice::Skip)),
            vec![
                PackItemChoice::Skip,
                PackItemChoice::Copy,
                PackItemChoice::Update
            ]
        );
        assert_eq!(style_choices(None)[0], PackStyleChoice::KeepBoth);
    }

    #[test]
    fn times_are_shown_for_people() {
        let text = crate::text::localiser();
        assert_eq!(
            when(&text, "2026-11-28T15:10:03Z"),
            "28 Nov 2026, 15:10 UTC"
        );
        assert_eq!(when(&text, "yesterday"), "yesterday");
        assert_eq!(client_name(&text, "one_drive"), "OneDrive");
        assert_eq!(file_name("songs/grace.opal"), "grace.opal");
    }
}
