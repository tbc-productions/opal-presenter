//! The lists that menus show, made into menu lines (`MenuChoice`) for
//! Slint, which can't turn one kind of list into another itself. Each menu
//! is written once as lines (see `opal-fluent`'s `menus.slint`); these fill
//! in the parts that come from the models.

use slint::{Model, ModelRc, SharedString, VecModel};

use crate::MenuChoice;

/// A menu's lines, for Slint.
pub(crate) fn lines<T>(
    list: &ModelRc<T>,
    line: impl Fn(usize, T) -> MenuChoice,
) -> ModelRc<MenuChoice> {
    let all: Vec<MenuChoice> = list
        .iter()
        .enumerate()
        .map(|(at, entry)| line(at, entry))
        .collect();
    ModelRc::new(VecModel::from(all))
}

/// A line chosen as `id` followed by `tail`, at `level`.
pub(crate) fn line(
    id: &str,
    tail: impl std::fmt::Display,
    text: SharedString,
    level: i32,
) -> MenuChoice {
    MenuChoice {
        id: format!("{id}{tail}").into(),
        text,
        level,
        ..MenuChoice::default()
    }
}

/// Fills in the models' menu lines in one window.
macro_rules! install {
    ($window:expr) => {{
        use slint::ComponentHandle as _;
        use $crate::menu_lines::{line, lines};
        let window = &$window;
        window
            .global::<$crate::ArrangementModel<'_>>()
            .on_section_lines(|list, by_name, level, id| {
                opal_crash::guard(|| {
                    lines(&list, |at, section| {
                        let text = if by_name { section.name } else { section.title };
                        line(&id, at, text, level)
                    })
                })
            });
        let dock = window.global::<$crate::DockModel<'_>>();
        dock.on_hidden_lines(|list, level, id| {
            opal_crash::guard(|| lines(&list, |_, tab| line(&id, tab.index, tab.title, level)))
        });
        dock.on_panel_lines(|list, locked, level, id| {
            opal_crash::guard(|| {
                lines(&list, |at, panel| $crate::MenuChoice {
                    checkable: true,
                    checked: panel.open,
                    disabled: locked,
                    ..line(&id, at, panel.title, level)
                })
            })
        });
        let library = window.global::<$crate::LibraryModel<'_>>();
        library.on_new_lines(|list, level, id| {
            opal_crash::guard(|| lines(&list, |_, new| line(&id, &new.kind, new.title, level)))
        });
        library.on_column_lines(|list, level, id| {
            opal_crash::guard(|| {
                lines(&list, |at, column| $crate::MenuChoice {
                    checkable: true,
                    checked: column.shown,
                    disabled: column.fixed,
                    ..line(&id, at, column.title, level)
                })
            })
        });
        library.on_folder_lines(|list, level, id| {
            opal_crash::guard(|| {
                lines(&list, |at, folder| {
                    // Folders inside folders, indented (up to three deep).
                    let depth = usize::try_from(folder.depth).unwrap_or(0).min(3);
                    let text = format!("{}{}", "    ".repeat(depth), folder.name);
                    line(&id, at, text.into(), level)
                })
            })
        });
        window
            .global::<$crate::ServiceModel<'_>>()
            .on_add_lines(|list, level, id| {
                opal_crash::guard(|| {
                    lines(&list, |_, choice| $crate::MenuChoice {
                        disabled: !choice.enabled,
                        ..line(&id, &choice.scope, choice.title, level)
                    })
                })
            });
        window
            .global::<$crate::ThemeEditorModel<'_>>()
            .on_shape_lines(|list, level, id| {
                opal_crash::guard(|| lines(&list, |at, offer| line(&id, at, offer.label, level)))
            });
    }};
}

pub(crate) use install;
