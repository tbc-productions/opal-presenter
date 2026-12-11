//! Every command and query must be reachable from the interface.
//!
//! The command palette is generated from the registry, so being listed is
//! automatic. What can go wrong is the palette being unable to *run* an
//! entry. An entry counts as bound when:
//!
//! - its title and description resolve in the bundled Fluent files;
//! - the palette can ask for every required argument (a choice list, a
//!   number, text, or JSON), and each argument has a label
//!   (`palette-arg-<name>`);
//! - each default shortcut can be typed and shown.
//!
//! A new command with an argument the palette cannot ask for fails here
//! until `crates/opal-ui/src/palette.rs` learns how.

use opal_api::registry;
use opal_ui::{palette, shortcuts, text};

#[test]
fn every_command_has_a_ui_binding() {
    let localiser = text::localiser();
    let missing = registry().uncovered(|meta| {
        let Some(descriptor) = registry().get(meta.id) else {
            return false;
        };
        let titled = localiser.has(meta.title_key().message)
            && localiser.has_attribute(meta.description_key().message, "description");
        let prompts = match palette::binding(descriptor) {
            Ok(prompts) => prompts,
            Err(problem) => {
                eprintln!("{problem}");
                return false;
            }
        };
        let labelled = prompts.iter().all(|prompt| {
            let ok = localiser.has(&prompt.label_id());
            if !ok {
                eprintln!("`{}` has no `{}` message", meta.id, prompt.label_id());
            }
            ok
        });
        let shortcuts_shown = meta
            .shortcuts
            .iter()
            .all(|shortcut| !shortcuts::display(&localiser, *shortcut).is_empty());
        titled && labelled && shortcuts_shown
    });
    assert!(missing.is_empty(), "no UI binding for {missing:?}");
}

#[test]
fn the_palette_lists_every_entry() {
    let entries = palette::entries(&text::localiser());
    let listed: Vec<&str> = entries.iter().map(|e| e.descriptor.meta().id).collect();
    let all: Vec<&str> = registry().iter().map(|d| d.meta().id).collect();
    assert_eq!(listed, all);
}
