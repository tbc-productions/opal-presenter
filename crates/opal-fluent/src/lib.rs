//! Fluent (`WinUI` 3) controls for Slint, shared by Opal and other apps.
//!
//! The controls are Slint files under `ui/`, used as a Slint library named
//! `opal-fluent`. An app adds this crate as a dependency and as a build
//! dependency, then compiles its interface with [`library_paths`]:
//!
//! ```rust,ignore
//! // build.rs
//! let config = slint_build::CompilerConfiguration::new()
//!     .with_library_paths(opal_fluent::library_paths());
//! slint_build::compile_with_config("ui/app.slint", config).unwrap();
//! ```
//!
//! and imports what it needs:
//!
//! ```slint,ignore
//! import { FluentTheme, TypeScale } from "@opal-fluent/theme.slint";
//! import { DialogFrame, InfoBar } from "@opal-fluent/widgets.slint";
//! ```
//!
//! The controls hold no words of their own: labels come in as properties,
//! and the few shared words (help tips, info bars, tags, the colour
//! picker) through globals the app fills with [`install!`], from its own
//! translations. Re-export those globals from the app's main `.slint` file
//! (`HelpTips`, `InfoBarText`, `TagTools`, `ComboTools`, `FieldTextTools`,
//! `ColourTools`, `ParsedColour`, `GalleryTools`, `GalleryItem`) so Slint
//! generates them.

use std::collections::HashMap;
use std::path::PathBuf;

/// The folder holding the library's `.slint` files.
#[must_use]
pub fn library_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("ui")
}

/// The library paths to give `slint_build`, naming this library
/// `opal-fluent`.
#[must_use]
pub fn library_paths() -> HashMap<String, PathBuf> {
    HashMap::from([("opal-fluent".to_owned(), library_path())])
}

/// The words the shared controls show or read out, in the app's language.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Texts {
    /// A help tip's button, read out ("Help").
    pub help_tip_button: String,
    /// A help tip's close button.
    pub help_tip_close: String,
    /// The close button at the top right of a dialog.
    pub dialog_close: String,
    /// An informational info bar, as read out ("Information").
    pub info_informational: String,
    /// A success info bar, as read out ("Success").
    pub info_success: String,
    /// A warning info bar, as read out ("Warning").
    pub info_warning: String,
    /// An error info bar, as read out ("Error").
    pub info_error: String,
    /// The tags field's add button.
    pub tags_add: String,
    /// Each tag's remove button.
    pub tags_remove: String,
    /// The colour picker's button, read out.
    pub colour_choose: String,
    /// The colour picker's shade square.
    pub colour_shade: String,
    /// The colour picker's hue slider.
    pub colour_hue: String,
    /// The colour picker's hex field.
    pub colour_hex: String,
    /// The colour picker's red field.
    pub colour_red: String,
    /// The colour picker's green field.
    pub colour_green: String,
    /// The colour picker's blue field.
    pub colour_blue: String,
    /// The colour picker's button that keeps the colour.
    pub colour_select: String,
    /// The colour picker's button that puts it back.
    pub colour_cancel: String,
    /// What an empty colour reads as ("None").
    pub colour_none: String,
    /// The heading over a picker's named colours, such as "Theme colours".
    pub colour_swatches: String,
    /// A time field's parts, read out: "hours", "minutes", "seconds" and
    /// "am or pm".
    pub time_hours: String,
    /// A time field's minutes, read out.
    pub time_minutes: String,
    /// A time field's seconds, read out.
    pub time_seconds: String,
    /// A time field's am or pm part, read out.
    pub time_period: String,
    /// An empty time field's parts, such as "hh", "mm" and "ss".
    pub time_hours_empty: String,
    /// An empty minutes part ("mm").
    pub time_minutes_empty: String,
    /// An empty seconds part ("ss").
    pub time_seconds_empty: String,
    /// A 12-hour clock's "am" and "pm".
    pub time_am: String,
    /// A 12-hour clock's "pm".
    pub time_pm: String,
    /// The time field's clock button, and its picker's buttons.
    pub time_open_picker: String,
    /// A time field's clear button ("Clear time").
    pub time_clear: String,
    /// The picker's button that keeps the time.
    pub time_accept: String,
    /// The picker's button that puts it back.
    pub time_cancel: String,
    /// A toggle switch's words beside it: "On" and "Off".
    pub toggle_on: String,
    /// A switched-off toggle's word.
    pub toggle_off: String,
}

/// Runs `f`, for [`install!`] without a guard of the app's own.
pub fn unguarded<R>(f: impl FnOnce() -> R) -> R {
    f()
}

/// Fills the shared controls' globals in one window: their words from a
/// [`Texts`], and the Rust helpers behind the tags field, the `ComboBox` (and font picker),
/// the field text box and the colour picker. Call it for each window, and again when the
/// language changes.
///
/// The app's generated globals and structs (`HelpTips`, `InfoBarText`,
/// `TagTools`, `ComboTools`, `FieldTextTools`, `ColourTools`, `ParsedColour`, `GalleryTools`,
/// `GalleryItem`, `Menus`, `MenuChoice`, `TimeFields` and `ToggleText`) must be in scope where it is called. A third argument names a function that runs each callback,
/// such as one that catches panics (`fn(impl FnOnce() -> R) -> R`).
#[macro_export]
macro_rules! install {
    ($window:expr, $texts:expr) => {
        $crate::install!($window, $texts, $crate::unguarded)
    };
    ($window:expr, $texts:expr, $guard:path) => {{
        use ::slint::ComponentHandle as _;
        use ::slint::Model as _;
        let window = &$window;
        let texts: &$crate::Texts = &$texts;
        let words = |text: &str| ::slint::SharedString::from(text);
        let names = |list: &::slint::ModelRc<::slint::SharedString>| {
            list.iter()
                .map(|name| name.to_string())
                .collect::<::std::vec::Vec<_>>()
        };
        let index = |found: ::std::option::Option<usize>| {
            found.and_then(|i| i32::try_from(i).ok()).unwrap_or(-1)
        };

        let tips = window.global::<HelpTips<'_>>();
        tips.set_button_label(words(&texts.help_tip_button));
        tips.set_close_label(words(&texts.help_tip_close));
        tips.set_dialog_close_label(words(&texts.dialog_close));

        let bars = window.global::<InfoBarText<'_>>();
        bars.set_informational(words(&texts.info_informational));
        bars.set_success(words(&texts.info_success));
        bars.set_warning(words(&texts.info_warning));
        bars.set_error(words(&texts.info_error));

        let tags = window.global::<TagTools<'_>>();
        let list = |items: ::std::vec::Vec<::std::string::String>| {
            ::slint::ModelRc::new(::slint::VecModel::from(
                items
                    .into_iter()
                    .map(::slint::SharedString::from)
                    .collect::<::std::vec::Vec<_>>(),
            ))
        };
        tags.on_split(move |text| $guard(|| list($crate::tags::split(&text))));
        tags.on_add(move |text, typed| $guard(|| $crate::tags::add(&text, &typed).into()));
        tags.on_remove(move |text, at| {
            $guard(|| {
                let at = usize::try_from(at).unwrap_or(usize::MAX);
                $crate::tags::remove(&text, at).into()
            })
        });
        tags.set_add_label(words(&texts.tags_add));
        tags.set_remove_label(words(&texts.tags_remove));

        let combos = window.global::<ComboTools<'_>>();
        combos.on_matching(move |list, typed| {
            $guard(|| index($crate::combo::matching(&names(&list), &typed)))
        });
        combos.on_nearest(move |list, typed| {
            $guard(|| index($crate::combo::nearest(&names(&list), &typed)))
        });
        combos.on_position(move |list, name| {
            $guard(|| index(names(&list).iter().position(|item| *item == name.as_str())))
        });
        combos.on_byte_offset(|text, characters| {
            $guard(|| {
                let characters = usize::try_from(characters).unwrap_or(0);
                let at = $crate::combo::byte_offset(&text, characters);
                i32::try_from(at).unwrap_or(i32::MAX)
            })
        });

        // Types `text` into what has the keyboard, as if typed (empty
        // `text`: Backspace, which deletes the selection).
        fn field_type(shown: &::slint::Window, text: ::slint::SharedString) {
            use ::slint::platform::WindowEvent;
            let text = if text.is_empty() {
                ::slint::SharedString::from(::slint::platform::Key::Backspace)
            } else {
                text
            };
            shown.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            shown.dispatch_event(WindowEvent::KeyReleased { text });
        }
        let field_texts = window.global::<FieldTextTools<'_>>();
        {
            let weak = ::slint::ComponentHandle::as_weak(window);
            field_texts.on_type_text(move |text| {
                $guard(|| {
                    if let ::std::option::Option::Some(window) = weak.upgrade() {
                        field_type(window.window(), text);
                    }
                })
            });
        }
        field_texts.on_appended(move |text, code| {
            $guard(|| $crate::fields::appended(&text, &code).into())
        });
        field_texts.on_drag_data(move |code, label| {
            $guard(|| {
                let mut data = ::slint::DataTransfer::default();
                data.set_user_data(::std::rc::Rc::new($crate::fields::FieldDrag {
                    code: code.to_string(),
                    label: label.to_string(),
                }));
                data
            })
        });
        field_texts.on_code_of(move |data| {
            $guard(|| {
                let code = data
                    .user_data()
                    .and_then(|any| {
                        any.downcast_ref::<$crate::fields::FieldDrag>()
                            .map(|field| ::slint::SharedString::from(field.code.as_str()))
                    })
                    .unwrap_or_default();
                code
            })
        });
        {
            let weak = ::slint::ComponentHandle::as_weak(window);
            field_texts.on_dropped(move |code, x, y| {
                $guard(|| {
                    let weak = weak.clone();
                    // Once the drop is over: a click where it landed puts
                    // the cursor there, then the code is typed.
                    ::slint::Timer::single_shot(::std::time::Duration::ZERO, move || {
                        $guard(|| {
                            if let ::std::option::Option::Some(window) = weak.upgrade() {
                                use ::slint::platform::{PointerEventButton, WindowEvent};
                                let position = ::slint::LogicalPosition::new(x, y);
                                let shown = window.window();
                                shown.dispatch_event(WindowEvent::PointerPressed {
                                    position,
                                    button: PointerEventButton::Left,
                                });
                                shown.dispatch_event(WindowEvent::PointerReleased {
                                    position,
                                    button: PointerEventButton::Left,
                                });
                                field_type(shown, code.clone());
                            }
                        });
                    });
                });
            });
        }

        let colours = window.global::<ColourTools<'_>>();
        colours.on_parse(|typed| {
            $guard(|| match $crate::colour::parse(&typed) {
                ::std::option::Option::Some((red, green, blue)) => ParsedColour {
                    ok: true,
                    colour: ::slint::Color::from_rgb_u8(red, green, blue),
                },
                ::std::option::Option::None => ParsedColour::default(),
            })
        });
        colours.set_choose_label(words(&texts.colour_choose));
        colours.set_shade_label(words(&texts.colour_shade));
        colours.set_hue_label(words(&texts.colour_hue));
        colours.set_hex_label(words(&texts.colour_hex));
        colours.set_red_label(words(&texts.colour_red));
        colours.set_green_label(words(&texts.colour_green));
        colours.set_blue_label(words(&texts.colour_blue));
        colours.set_select_text(words(&texts.colour_select));
        colours.set_cancel_text(words(&texts.colour_cancel));
        colours.set_none_text(words(&texts.colour_none));
        colours.set_swatches_label(words(&texts.colour_swatches));

        let times = window.global::<TimeFields<'_>>();
        times.set_hours(words(&texts.time_hours));
        times.set_minutes(words(&texts.time_minutes));
        times.set_seconds(words(&texts.time_seconds));
        times.set_period(words(&texts.time_period));
        times.set_hours_empty(words(&texts.time_hours_empty));
        times.set_minutes_empty(words(&texts.time_minutes_empty));
        times.set_seconds_empty(words(&texts.time_seconds_empty));
        times.set_am(words(&texts.time_am));
        times.set_pm(words(&texts.time_pm));
        times.set_open_picker(words(&texts.time_open_picker));
        times.set_clear(words(&texts.time_clear));
        times.set_accept(words(&texts.time_accept));
        times.set_cancel(words(&texts.time_cancel));
        times.set_twelve_hour($crate::clock::twelve_hour());

        let toggles = window.global::<ToggleText<'_>>();
        toggles.set_on(words(&texts.toggle_on));
        toggles.set_off(words(&texts.toggle_off));

        let galleries = window.global::<GalleryTools<'_>>();
        galleries.on_filter(move |items, query| {
            $guard(|| {
                let mut found: ::std::vec::Vec<GalleryItem> = items.iter().collect();
                let mut slots = ::std::collections::HashMap::<i32, i32>::new();
                for item in &mut found {
                    item.shown = $crate::gallery::matches(&item.name, &query);
                    let slot = slots.entry(item.group).or_insert(0);
                    item.slot = if item.shown { *slot } else { -1 };
                    *slot += i32::from(item.shown);
                }
                ::slint::ModelRc::new(::slint::VecModel::from(found))
            })
        });
        let menus = window.global::<Menus<'_>>();
        let menu_items =
            |choices: &::slint::ModelRc<MenuChoice>| -> ::std::vec::Vec<$crate::menus::Item> {
                choices
                    .iter()
                    .map(|choice| $crate::menus::Item {
                        title: choice.text.to_string(),
                        choosable: !choice.disabled && !choice.separator,
                    })
                    .collect()
            };
        let menu_lines =
            |choices: &::slint::ModelRc<MenuChoice>| -> ::std::vec::Vec<$crate::menus::Line> {
                choices
                    .iter()
                    .map(|choice| $crate::menus::Line {
                        level: choice.level,
                        hidden: choice.hidden,
                        separator: choice.separator,
                    })
                    .collect()
            };
        let menu_parent = |parent: i32| usize::try_from(parent).ok();
        let menu_place = |at: usize| i32::try_from(at).unwrap_or(-1);
        let menu_pick = move |choices: &::slint::ModelRc<MenuChoice>, shown: &[(usize, bool)]| {
            let picked: ::std::vec::Vec<MenuChoice> = shown
                .iter()
                .filter_map(|&(at, submenu)| {
                    choices.row_data(at).map(|mut choice| {
                        choice.submenu = submenu;
                        choice.at = menu_place(at);
                        choice
                    })
                })
                .collect();
            ::slint::ModelRc::new(::slint::VecModel::from(picked))
        };
        {
            let weak = ::slint::ComponentHandle::as_weak(window);
            $crate::menus::watch_buttons(
                ::std::ptr::from_ref(window.window()) as usize,
                move |right, down| {
                    weak.upgrade()
                        .map(|window| {
                            let menus = window.global::<Menus<'_>>();
                            if right {
                                menus.set_right_down(down);
                            } else {
                                menus.set_left_down(down);
                            }
                            // A press handed on is over once its button is
                            // let go and the window has had the release.
                            if !down && menus.get_passing() {
                                let weak = ::slint::ComponentHandle::as_weak(&window);
                                ::slint::Timer::single_shot(
                                    ::std::time::Duration::ZERO,
                                    move || {
                                        if let ::std::option::Option::Some(window) = weak.upgrade()
                                        {
                                            window.global::<Menus<'_>>().set_passing(false);
                                        }
                                    },
                                );
                            }
                        })
                        .is_some()
                },
            );
        }
        {
            let weak = ::slint::ComponentHandle::as_weak(window);
            menus.on_pass_press(move |x, y, right| {
                let weak = weak.clone();
                // Once the menu has closed and this press is done with.
                ::slint::Timer::single_shot(::std::time::Duration::ZERO, move || {
                    $guard(|| {
                        let ::std::option::Option::Some(window) = weak.upgrade() else {
                            return;
                        };
                        let menus = window.global::<Menus<'_>>();
                        let held = if right {
                            menus.get_right_down()
                        } else {
                            menus.get_left_down()
                        };
                        menus.set_passing(true);
                        if right {
                            menus.set_right_down(true);
                        }
                        // The press again, for what is there: its release
                        // too when the button is no longer held, or the
                        // real release follows.
                        let position = ::slint::LogicalPosition::new(x, y);
                        let button = if right {
                            ::slint::platform::PointerEventButton::Right
                        } else {
                            ::slint::platform::PointerEventButton::Left
                        };
                        let shown = window.window();
                        shown.dispatch_event(::slint::platform::WindowEvent::PointerMoved {
                            position,
                        });
                        shown.dispatch_event(::slint::platform::WindowEvent::PointerPressed {
                            position,
                            button,
                        });
                        if !held {
                            shown.dispatch_event(::slint::platform::WindowEvent::PointerReleased {
                                position,
                                button,
                            });
                        }
                        if !held {
                            if right {
                                menus.set_right_down(false);
                            }
                            menus.set_passing(false);
                        }
                    });
                });
            });
        }
        menus.on_access_key(move |title| $guard(|| $crate::menus::access_key(&title).into()));
        menus.on_find(move |choices, letter, after| {
            $guard(|| {
                let after = usize::try_from(after).ok();
                $crate::menus::find(&menu_items(&choices), &letter, after)
                    .and_then(|at| i32::try_from(at + 1).ok())
                    .unwrap_or(0)
            })
        });
        menus.on_count(move |choices, letter| {
            $guard(|| {
                i32::try_from($crate::menus::count(&menu_items(&choices), &letter))
                    .unwrap_or(i32::MAX)
            })
        });
        menus.on_entries(move |choices, parent| {
            $guard(|| {
                let shown: ::std::vec::Vec<(usize, bool)> =
                    $crate::menus::children(&menu_lines(&choices), menu_parent(parent))
                        .into_iter()
                        .map(|shown| (shown.at, shown.submenu))
                        .collect();
                menu_pick(&choices, &shown)
            })
        });
        menus.on_run(move |choices, parent, slot| {
            $guard(|| {
                let slot = usize::try_from(slot).unwrap_or(usize::MAX);
                let shown: ::std::vec::Vec<(usize, bool)> =
                    $crate::menus::run(&menu_lines(&choices), menu_parent(parent), slot)
                        .into_iter()
                        .map(|at| (at, false))
                        .collect();
                menu_pick(&choices, &shown)
            })
        });
        menus.on_join(move |parts| {
            $guard(|| {
                let all: ::std::vec::Vec<MenuChoice> = parts
                    .iter()
                    .flat_map(|part| part.iter().collect::<::std::vec::Vec<_>>())
                    .collect();
                ::slint::ModelRc::new(::slint::VecModel::from(all))
            })
        });
        menus.on_list(move |texts, level, id| {
            $guard(|| {
                let all: ::std::vec::Vec<MenuChoice> = texts
                    .iter()
                    .enumerate()
                    .map(|(at, text)| MenuChoice {
                        id: ::std::format!("{id}{at}").into(),
                        text,
                        level,
                        ..::std::default::Default::default()
                    })
                    .collect();
                ::slint::ModelRc::new(::slint::VecModel::from(all))
            })
        });
        menus.on_ticked_list(move |texts, ticked, level, id| {
            $guard(|| {
                let all: ::std::vec::Vec<MenuChoice> = texts
                    .iter()
                    .enumerate()
                    .map(|(at, text)| MenuChoice {
                        id: ::std::format!("{id}{at}").into(),
                        text,
                        level,
                        checkable: true,
                        checked: usize::try_from(ticked).is_ok_and(|ticked| ticked == at),
                        ..::std::default::Default::default()
                    })
                    .collect();
                ::slint::ModelRc::new(::slint::VecModel::from(all))
            })
        });
        menus.on_submenu(move |choices, parent, slot| {
            $guard(|| {
                let slot = usize::try_from(slot).unwrap_or(usize::MAX);
                let shown: ::std::vec::Vec<(usize, bool)> =
                    $crate::menus::head(&menu_lines(&choices), menu_parent(parent), slot)
                        .into_iter()
                        .map(|at| (at, true))
                        .collect();
                menu_pick(&choices, &shown)
            })
        });
        menus.on_head(move |choices, parent, slot| {
            $guard(|| {
                let slot = usize::try_from(slot).unwrap_or(usize::MAX);
                $crate::menus::head(&menu_lines(&choices), menu_parent(parent), slot)
                    .map_or(-1, menu_place)
            })
        });

        galleries.on_shown_count(move |items, group| {
            $guard(|| {
                let count = items
                    .iter()
                    .filter(|item| item.shown && (group < 0 || item.group == group))
                    .count();
                index(::std::option::Option::Some(count))
            })
        });
    }};
}

/// A list of tags kept as text with commas between them, as the tags field
/// holds it.
pub mod tags {
    /// Each tag once (ignoring case), with runs of spaces made one and
    /// empty tags left out, in the order first given.
    pub fn normalise<I, S>(tags: I) -> Vec<String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut kept: Vec<String> = Vec::new();
        for tag in tags {
            let tag = tag
                .as_ref()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if !tag.is_empty() && !kept.iter().any(|k| k.to_lowercase() == tag.to_lowercase()) {
                kept.push(tag);
            }
        }
        kept
    }

    /// The tags in `text`.
    #[must_use]
    pub fn split(text: &str) -> Vec<String> {
        normalise(text.split(','))
    }

    /// `text` with `typed` added (several, if it has commas), each once.
    #[must_use]
    pub fn add(text: &str, typed: &str) -> String {
        let mut all = split(text);
        all.extend(split(typed));
        normalise(&all).join(", ")
    }

    /// `text` without the tag at `index` (unchanged if there is none).
    #[must_use]
    pub fn remove(text: &str, index: usize) -> String {
        let mut all = split(text);
        if index < all.len() {
            all.remove(index);
        }
        all.join(", ")
    }
}

/// Access keys in menus, as Windows finds them for items without one of
/// their own: the first letter or digit of an item's title.
pub mod menus {
    /// A menu item, as far as access keys go.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Item {
        /// What the item says.
        pub title: String,
        /// Whether it can be chosen (not a separator, not turned off).
        pub choosable: bool,
    }

    /// The letter or digit that chooses an item titled `title`, in
    /// capitals, as its key tip shows it: the first one in the title.
    /// Empty when there is none.
    #[must_use]
    pub fn access_key(title: &str) -> String {
        title
            .chars()
            .find(|c| c.is_alphanumeric())
            .map_or_default(|c| c.to_uppercase().collect())
    }

    fn matches(item: &Item, letter: &str) -> bool {
        let letter = letter.to_lowercase();
        item.choosable
            && letter.chars().count() == 1
            && letter.chars().all(char::is_alphanumeric)
            && access_key(&item.title).to_lowercase() == letter
    }

    /// The next item after `after` (from the start when `None`), wrapping
    /// round, that `letter` chooses.
    #[must_use]
    pub fn find(items: &[Item], letter: &str, after: Option<usize>) -> Option<usize> {
        let count = items.len();
        let start = after.map_or(0, |at| at + 1);
        (0..count)
            .map(|step| (start + step) % count)
            .find(|&at| matches(&items[at], letter))
    }

    /// How many items `letter` chooses.
    #[must_use]
    pub fn count(items: &[Item], letter: &str) -> usize {
        items.iter().filter(|item| matches(item, letter)).count()
    }

    type Buttons = Box<dyn Fn(bool, bool) -> bool>;

    std::thread_local! {
        /// What tells each window's `Menus` a button went down or up, by
        /// the window's address.
        static BUTTONS: std::cell::RefCell<Vec<(usize, Buttons)>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }

    /// Has `tell` called with each change to the right button (`true`) or
    /// the left, and whether it is down, in the window at `window` (the
    /// address of its `slint::Window`), from [`button`]. `tell` returns
    /// false once the window is gone. `install!` does this for each window.
    pub fn watch_buttons(window: usize, tell: impl Fn(bool, bool) -> bool + 'static) {
        BUTTONS.with_borrow_mut(|all| {
            all.retain(|(at, _)| *at != window);
            all.push((window, Box::new(tell)));
        });
    }

    /// Tells the window at `window` (the address of its `slint::Window`)
    /// that the right button (`right`) or the left went down or up. Call it
    /// before the window handles the press, so a menu opened by a
    /// right-click catches it before what is under it.
    pub fn button(window: usize, right: bool, down: bool) {
        BUTTONS.with_borrow_mut(|all| {
            all.retain(|(at, tell)| *at != window || tell(right, down));
        });
    }

    /// A line of a menu written as a list, as far as its shape goes: how
    /// deep it is (0 for the top, 1 inside the submenu of the line above
    /// it at 0, and so on), and whether it is left out or a divider.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Line {
        /// How deep the line is.
        pub level: i32,
        /// Left out of the menu for now.
        pub hidden: bool,
        /// A divider rather than an item.
        pub separator: bool,
    }

    /// A line shown in a menu: where it is in the list, and whether it
    /// opens a submenu.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Shown {
        /// Its place in the list.
        pub at: usize,
        /// It opens a submenu (it has lines under it that show).
        pub submenu: bool,
    }

    /// The lines shown directly in the menu that `parent` opens (the top
    /// menu for `None`), as Slint and Windows show them: no hidden lines,
    /// no line whose own lines are all hidden, and no divider at either
    /// end or straight after another.
    #[must_use]
    pub fn children(lines: &[Line], parent: Option<usize>) -> Vec<Shown> {
        let (start, level) = match parent {
            Some(at) if at < lines.len() => (at + 1, lines[at].level + 1),
            Some(_) => return Vec::new(),
            None => (0, 0),
        };
        let mut shown: Vec<Shown> = Vec::new();
        let mut at = start;
        while at < lines.len() && lines[at].level >= level {
            let line = lines[at];
            let mut end = at + 1;
            while end < lines.len() && lines[end].level > line.level {
                end += 1;
            }
            if line.level == level && !line.hidden {
                let below = &lines[at + 1..end];
                let written = below.iter().any(|l| l.level == level + 1);
                let submenu = written && !children(lines, Some(at)).is_empty();
                if line.separator {
                    if shown.last().is_some_and(|last| !lines[last.at].separator) {
                        shown.push(Shown { at, submenu: false });
                    }
                } else if submenu
                    || !written
                    || below.iter().any(|l| l.level == level + 1 && !l.hidden)
                {
                    // A submenu whose lines are all hidden is left out; one
                    // written with no lines at all is an item.
                    shown.push(Shown { at, submenu });
                }
            }
            at = end;
        }
        if shown.last().is_some_and(|last| lines[last.at].separator) {
            shown.pop();
        }
        shown
    }

    /// The `slot`th run of items between submenus in the menu that
    /// `parent` opens, for drawing with Slint's own menus, which can't
    /// mix items and submenus in one list: the items before the first
    /// submenu are run 0, those after it run 1, and so on.
    #[must_use]
    pub fn run(lines: &[Line], parent: Option<usize>, slot: usize) -> Vec<usize> {
        children(lines, parent)
            .split(|shown| shown.submenu)
            .nth(slot)
            .map_or_default(|items| items.iter().map(|shown| shown.at).collect())
    }

    /// The `slot`th submenu in the menu that `parent` opens, as its place
    /// in the list.
    #[must_use]
    pub fn head(lines: &[Line], parent: Option<usize>, slot: usize) -> Option<usize> {
        children(lines, parent)
            .into_iter()
            .filter(|shown| shown.submenu)
            .nth(slot)
            .map(|shown| shown.at)
    }
}

/// The system's clock.
pub mod clock {
    /// Whether the system shows times on a 12-hour clock with am and pm,
    /// read afresh on each call.
    #[must_use]
    pub fn twelve_hour() -> bool {
        system::twelve_hour()
    }

    #[cfg(target_os = "macos")]
    mod system {
        /// macOS: the user's own choice (System Settings › General ›
        /// Date & Time), else what the region's time format has.
        pub fn twelve_hour() -> bool {
            let read = |key: &str| {
                std::process::Command::new("defaults")
                    .args(["read", "-g", key])
                    .output()
                    .ok()
                    .filter(|out| out.status.success())
                    .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
            };
            if read("AppleICUForce24HourTime").as_deref() == Some("1") {
                return false;
            }
            if read("AppleICUForce12HourTime").as_deref() == Some("1") {
                return true;
            }
            read("AppleLocale").is_some_and(|locale| super::region_twelve_hour(&locale))
        }
    }

    #[cfg(target_os = "windows")]
    mod system {
        use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_SSHORTTIME};
        use windows::core::PCWSTR;

        /// Windows: the short time format the user has set (`h` for a
        /// 12-hour clock, `H` for 24). Asked of Windows directly: running
        /// a program to read it would flash a console window.
        pub fn twelve_hour() -> bool {
            let mut format = [0u16; 80];
            // SAFETY: a null name is the user's own locale; Windows writes
            // at most the buffer's length.
            #[allow(unsafe_code, reason = "a Win32 call")]
            let length =
                unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_SSHORTTIME, Some(&mut format)) };
            let format = usize::try_from(length)
                .ok()
                .and_then(|length| format.get(..length.saturating_sub(1)))
                .map_or_default(String::from_utf16_lossy);
            format.contains('h') && !format.contains('H')
        }
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    mod system {
        /// Linux and the rest: the region in `LC_TIME` (or `LC_ALL`,
        /// `LANG`).
        pub fn twelve_hour() -> bool {
            ["LC_ALL", "LC_TIME", "LANG"]
                .iter()
                .find_map(|key| std::env::var(key).ok().filter(|v| !v.is_empty()))
                .is_some_and(|locale| super::region_twelve_hour(&locale))
        }
    }

    /// Whether a locale such as `en_US` or `en-AU.UTF-8` writes times on a
    /// 12-hour clock: by its region, as CLDR has it.
    #[must_use]
    pub fn region_twelve_hour(locale: &str) -> bool {
        const TWELVE: [&str; 20] = [
            "US", "AU", "NZ", "CA", "IN", "PH", "EG", "SA", "PK", "BD", "MY", "CO", "MX", "SV",
            "HN", "NI", "JO", "IQ", "KW", "AE",
        ];
        let locale = locale.split(['.', '@']).next().unwrap_or(locale);
        let mut parts = locale.split(['_', '-']);
        let language = parts.next().unwrap_or("").to_ascii_lowercase();
        let region = parts
            .find(|part| part.len() == 2 && part.chars().all(|c| c.is_ascii_alphabetic()))
            .map_or_else(String::new, str::to_ascii_uppercase);
        if region.is_empty() {
            return language == "en";
        }
        TWELVE.contains(&region.as_str())
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn regions_pick_their_clock() {
            assert!(super::region_twelve_hour("en_AU"));
            assert!(super::region_twelve_hour("en-US.UTF-8"));
            assert!(!super::region_twelve_hour("en_GB"));
            assert!(!super::region_twelve_hour("de_DE.UTF-8"));
        }
    }
}

/// Searching a gallery's choices.
pub mod gallery {
    /// Whether a choice named `name` is shown while `query` is typed: an
    /// empty query shows every choice, otherwise those whose name
    /// contains it (ignoring case and spaces at the ends).
    #[must_use]
    pub fn matches(name: &str, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        query.is_empty() || name.to_lowercase().contains(&query)
    }
}

/// Finding items by name, as the editable `ComboBox` (and the font picker
/// built on it) does while typing, the way Word's font box does.
pub mod combo {
    /// The place in `items` of the first whose name starts with `typed`,
    /// ignoring case. `None` when none does, or nothing is typed.
    #[must_use]
    pub fn matching<S: AsRef<str>>(items: &[S], typed: &str) -> Option<usize> {
        if typed.is_empty() {
            return None;
        }
        let typed = typed.to_lowercase();
        items
            .iter()
            .position(|item| item.as_ref().to_lowercase().starts_with(&typed))
    }

    /// Where `typed` would be in alphabetical order among `items`
    /// (ignoring case): the first that comes after it, else the last.
    /// `None` for an empty list.
    #[must_use]
    pub fn nearest<S: AsRef<str>>(items: &[S], typed: &str) -> Option<usize> {
        let typed = typed.to_lowercase();
        items
            .iter()
            .position(|item| item.as_ref().to_lowercase() > typed)
            .or_else(|| items.len().checked_sub(1))
    }

    /// Where the first `characters` characters of `text` end, in bytes:
    /// the end of `text` when it has fewer.
    #[must_use]
    pub fn byte_offset(text: &str, characters: usize) -> usize {
        text.char_indices()
            .nth(characters)
            .map_or(text.len(), |(at, _)| at)
    }
}

/// The field text box's pills: what a drag from one carries, and how a
/// field goes at the end of the text.
pub mod fields {
    /// What a drag from a field text box's pill carries: the field's code
    /// and the pill's words (for a drag's ghost).
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct FieldDrag {
        /// What the pill puts in the text, such as `{name}`.
        pub code: String,
        /// The pill's words.
        pub label: String,
    }

    /// `code` as it goes at the end of `text`: after a space, unless the
    /// text is empty or already ends in white space.
    #[must_use]
    pub fn appended(text: &str, code: &str) -> String {
        if text.is_empty() || text.ends_with(char::is_whitespace) {
            code.to_owned()
        } else {
            format!(" {code}")
        }
    }
}

/// Reading a colour typed as hex.
pub mod colour {
    /// The red, green and blue in `#rrggbb` (or `rrggbb`). With an alpha
    /// (`#rrggbbaa`), the colour alone. `None` when it isn't a colour.
    #[must_use]
    pub fn parse(text: &str) -> Option<(u8, u8, u8)> {
        let text = text.trim();
        let hex = text.strip_prefix('#').unwrap_or(text);
        if !hex.is_ascii() || (hex.len() != 6 && hex.len() != 8) {
            return None;
        }
        let part = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
        Some((part(0)?, part(2)?, part(4)?))
    }
}

#[cfg(test)]
mod tests {
    use super::{colour, combo, fields, menus, tags};

    #[test]
    fn menu_access_keys() {
        let item = |title: &str, choosable| menus::Item {
            title: title.to_owned(),
            choosable,
        };
        assert_eq!(menus::access_key("“Recent” services"), "R");
        assert_eq!(menus::access_key("…"), "");
        let list = [
            item("Save", true),
            item("Save as…", true),
            item("Print", false),
            item("Properties", true),
        ];
        assert_eq!(menus::find(&list, "s", None), Some(0));
        assert_eq!(menus::find(&list, "S", Some(0)), Some(1));
        assert_eq!(menus::find(&list, "s", Some(1)), Some(0));
        // Items that can't be chosen are passed over.
        assert_eq!(menus::find(&list, "p", None), Some(3));
        assert_eq!(menus::count(&list, "p"), 1);
        assert_eq!(menus::count(&list, "s"), 2);
        // Keys that aren't letters, such as the arrows, choose nothing.
        assert_eq!(menus::find(&list, "\u{f700}", None), None);
        assert_eq!(menus::find(&[], "a", None), None);
    }

    #[test]
    fn menu_shapes() {
        let line = |level, hidden, separator| menus::Line {
            level,
            hidden,
            separator,
        };
        let lines = [
            line(0, false, true),  // 0: a divider first, dropped
            line(0, false, false), // 1: an item
            line(0, false, false), // 2: a submenu
            line(1, false, false), // 3
            line(1, true, false),  // 4: hidden
            line(0, false, true),  // 5: a divider
            line(0, false, true),  // 6: a second divider, dropped
            line(0, false, false), // 7: a submenu with every line hidden
            line(1, true, false),  // 8
            line(0, false, false), // 9: written as a submenu with no lines
            line(0, true, false),  // 10: hidden
            line(0, false, true),  // 11: a divider last, dropped
        ];
        let shown = menus::children(&lines, None);
        let at: Vec<usize> = shown.iter().map(|s| s.at).collect();
        assert_eq!(at, [1, 2, 5, 9]);
        assert!(shown[1].submenu && !shown[0].submenu && !shown[3].submenu);
        assert_eq!(menus::children(&lines, Some(2)).len(), 1);
        assert_eq!(menus::run(&lines, None, 0), [1]);
        assert_eq!(menus::head(&lines, None, 0), Some(2));
        assert_eq!(menus::run(&lines, None, 1), [5, 9]);
        assert_eq!(menus::head(&lines, None, 1), None);
        assert_eq!(menus::run(&lines, None, 2), Vec::<usize>::new());
    }

    #[test]
    fn fields_go_at_the_end_after_a_space() {
        assert_eq!(fields::appended("", "{name}"), "{name}");
        assert_eq!(fields::appended("Dear", "{name}"), " {name}");
        assert_eq!(fields::appended("Dear ", "{name}"), "{name}");
        assert_eq!(fields::appended("Señor\n", "{name}"), "{name}");
        assert_eq!(fields::appended("Liebe Grüße", "{name}"), " {name}");
    }

    #[test]
    fn typing_finds_an_item_as_words_font_box_does() {
        let list = ["Arial", "Avenir", "Georgia", "Noto Sans", "Open Sans"];
        assert_eq!(combo::matching(&list, "geo"), Some(2));
        assert_eq!(combo::matching(&list, "A"), Some(0));
        assert_eq!(combo::matching(&list, "av"), Some(1));
        // Only the start of a name counts.
        assert_eq!(combo::matching(&list, "sans"), None);
        assert_eq!(combo::matching(&list, ""), None);
        // Not an item: where it would be.
        assert_eq!(combo::nearest(&list, "Helvetica"), Some(3));
        assert_eq!(combo::nearest(&list, "zzz"), Some(4));
        assert_eq!(combo::nearest::<&str>(&[], "a"), None);
        assert_eq!(combo::byte_offset("Español", 6), 7);
        assert_eq!(combo::byte_offset("Español", 99), 8);
    }

    #[test]
    fn tags_are_kept_once() {
        assert_eq!(
            tags::split(" Travel ,  travel, Day  trips,,"),
            ["Travel", "Day trips"]
        );
        assert_eq!(
            tags::add("Travel", "food, travel, Maps"),
            "Travel, food, Maps"
        );
        assert_eq!(tags::remove("Travel, Food", 0), "Food");
        assert_eq!(tags::remove("Travel, Food", 5), "Travel, Food");
    }

    #[test]
    fn gallery_search() {
        assert!(super::gallery::matches("Fade through black", ""));
        assert!(super::gallery::matches("Fade through black", " BLACK "));
        assert!(!super::gallery::matches("Push", "fade"));
    }

    #[test]
    fn colours_read_as_hex() {
        assert_eq!(colour::parse("#FF8000"), Some((255, 128, 0)));
        assert_eq!(colour::parse(" ff800080 "), Some((255, 128, 0)));
        assert_eq!(colour::parse("#f80"), None);
        assert_eq!(colour::parse("#ggg000"), None);
        assert_eq!(colour::parse("#ß0000"), None);
    }
}
