//! Which icon each command shows in the command palette and the menus.
//! The names are the `Icons.named` keys in `ui/icons.slint`.

/// Every icon name this table gives, so a test can check `ui/icons.slint`
/// knows each one.
pub const NAMES: &[&str] = &[
    "add",
    "add-to-service",
    "bible",
    "blank-black",
    "blank-background",
    "blank-desktop",
    "blank-logo",
    "copy",
    "delete",
    "dismiss",
    "download",
    "edit",
    "export",
    "identify",
    "import",
    "key",
    "library",
    "live",
    "megaphone",
    "new",
    "next",
    "open",
    "panels",
    "play",
    "prepare",
    "preview",
    "previous",
    "record",
    "remove",
    "restart",
    "save",
    "save-as",
    "screen",
    "search",
    "service",
    "settings",
    "show",
    "songs",
    "speaker",
    "star",
    "themes",
    "timer",
    "undo",
    "redo",
    "move-up",
    "expand-all",
    "collapse-all",
    "media",
    "presentations",
    "web",
    "alert",
    "columns",
    "info",
    "help",
    "print",
    "repeat",
    "chords",
    "properties-panel",
    "transpose-up",
    "transpose-down",
    "sparkle",
];

/// The icon for the command (or query) with id `id`.
#[must_use]
#[allow(clippy::too_many_lines, reason = "one arm for each group of commands")]
pub fn for_command(id: &str) -> &'static str {
    match id {
        "live.next_slide" => "next",
        "editor.toggle_chords" | "settings.set_chords" => "chords",
        "editor.transpose_up" => "transpose-up",
        "editor.transpose_down" => "transpose-down",
        "app.open_user_guide" => "help",
        "live.previous_slide" => "previous",
        "live.set_advance" => "timer",
        "live.show_alert" | "live.hide_alert" => "megaphone",
        "live.blank" | "live.blank_to_black" => "blank-black",
        "live.blank_to_background" => "blank-background",
        "live.blank_to_desktop" => "blank-desktop",
        "live.unblank" => "show",
        "live.show_passage" | "service.add_passage" => "bible",
        "live.play_track"
        | "library.add_track"
        | "library.add_song_from_text"
        | "library.add_song"
        | "library.prepare_song" => "songs",
        "settings.set_language_model"
        | "language_model.status"
        | "language_model.download"
        | "language_model.cancel"
        | "language_model.remove" => "sparkle",
        "live.control_media" | "preview.control_media" => "play",
        "edit.undo" => "undo",
        "edit.redo" => "redo",
        "layout.close_panel" | "editor.close" | "live.clear" => "dismiss",
        "layout.reset" | "layout.restore" | "library.reindex" | "library.rescan" => "restart",
        "output.identify" => "identify",
        "output.screenshot" | "settings.set_logo" | "live.blank_to_logo" => "blank-logo",
        "library.add_starter_themes"
        | "library.add_starter_styles"
        | "library.set_default_theme"
        | "library.set_bible_theme"
        | "library.theme_for"
        | "settings.set_theme_level"
        | "service.entry_theme"
        | "output.set_theme"
        | "service.set_theme"
        | "theme.change"
        | "theme.change_layer"
        | "theme.set_background" => "themes",
        "library.import"
        | "library.import_pack"
        | "library.inspect_pack"
        | "bible.import"
        | "bible.inspect" => "import",
        "library.export_pack"
        | "library.export_openlyrics"
        | "ccli.export_usage"
        | "service.export" => "export",
        "service.save_as" => "save-as",
        "library.rename_shared_value"
        | "service.set_entry"
        | "editor.open"
        | "editor.insert_copyright"
        | "editor.state"
        | "library.rename_folder"
        | "library.set_tags"
        | "bible.set_details" => "edit",
        "library.set_columns" => "columns",
        "library.open"
        | "service.open"
        | "library.show_in_folder"
        | "library.edit_presentation_file"
        | "library.show_folder"
        | "library.move_to_folder"
        | "library.folders" => "open",
        "library.create" | "service.new" => "new",
        "library.save_item" | "service.save" | "library.save_filter" => "save",
        "library.set_favourite" => "star",
        "library.delete_item" | "library.delete_folder" | "library.delete_filter" => "delete",
        "library.duplicate_item" | "library.find_duplicates" => "copy",
        "library.add_presentation" => "presentations",
        "library.add_web_page" | "ndi.open_website" => "web",
        "library.add_live_feed"
        | "library.add_asset"
        | "library.add_media"
        | "settings.set_ndi"
        | "ndi.status" => "media",
        "library.resolve_conflict" | "library.list_conflicts" => "alert",
        "library.search" | "library.match_songs" | "commands.list" | "library.tags" => "search",
        "bible.download" | "bible.catalogue" => "download",
        "service.add" => "add-to-service",
        "service.add_set"
        | "service.add_to_set"
        | "service.remove_from_set"
        | "service.move_in_set"
        | "service.move_into_set"
        | "service.move_out_of_set" => "repeat",
        "service.export_order" | "service.print_order" => "print",
        "bible.add_bundled" | "service.add_heading" | "library.create_folder" => "add",
        "service.remove" => "remove",
        "service.move" => "move-up",
        "service.expand" => "expand-all",
        "service.collapse" => "collapse-all",
        "preview.go_live" => "live",
        "settings.set_sound_output" => "speaker",
        "settings.set_ccli_licence" | "ccli.usage_report" => "info",
        "mcp.create_token" | "mcp.revoke_token" | "mcp.set_network" | "mcp.access" => "key",
        _ => match id.split_once('.').map_or(id, |(group, _)| group) {
            "live" => "live",
            "preview" => "preview",
            "service" => "service",
            "bible" => "bible",
            "output" => "screen",
            "layout" => "panels",
            "obs" => "record",
            "settings" => "settings",
            "ccli" => "info",
            "plugin" => "web",
            _ => "library",
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_has_a_known_icon() {
        for descriptor in opal_api::registry().iter() {
            let icon = for_command(descriptor.meta().id);
            assert!(
                NAMES.contains(&icon),
                "{} has unknown icon {icon}",
                descriptor.meta().id
            );
        }
    }

    #[test]
    fn the_interface_draws_every_icon() {
        let slint = include_str!("../../opal-ui-slint/ui/icons.slint");
        for name in NAMES {
            assert!(
                slint.contains(&format!("name == \"{name}\"")),
                "ui/icons.slint has no `{name}` in Icons.named"
            );
        }
    }
}
