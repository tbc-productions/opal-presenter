//! The interface tests, as one test program with a runner of its own.
//!
//! Each test program is linked on its own, and linking is slow on Windows,
//! so the interface tests share one program. Slint's testing backend can be
//! set up only once in a process, and Slint's windows belong to the thread
//! that made them, so the standard test harness, which runs each test on a
//! thread of its own, can't run more than one of them. This runner sets the
//! backend up once and runs the tests one after another on the main thread.
//!
//! It takes the standard harness's usual arguments: name filters, `--exact`,
//! `--skip`, `--ignored`, `--include-ignored` and `--list`. Output is never
//! captured, so a failing test's panic shows where it happened.

use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::ExitCode;
use std::time::Instant;

mod dialogs;
mod editing;
mod footer_template;
mod help_tips;
mod item_details;
mod logo;
mod print_dialog;
mod service_pane;
mod shared_libraries;
mod slide_keys;
mod slide_list;
mod slide_properties;
mod slider_fields;
mod spelling;
mod theme_restore;
mod window_menu;
mod words_box;
mod words_columns;

struct Test {
    name: &'static str,
    run: fn(),
    ignore: Option<&'static str>,
}

/// `test!(module::function)`, or with `ignore = reason` after it.
macro_rules! test {
    ($module:ident :: $function:ident) => {
        Test {
            name: concat!(stringify!($module), "::", stringify!($function)),
            run: $module::$function,
            ignore: None,
        }
    };
    ($module:ident :: $function:ident, ignore = $why:expr) => {
        Test {
            name: concat!(stringify!($module), "::", stringify!($function)),
            run: $module::$function,
            ignore: Some($why),
        }
    };
}

const TESTS: &[Test] = &[
    test!(dialogs::conflicts_and_packs_through_the_dialogs),
    test!(dialogs::an_import_started_elsewhere_leaves_the_card),
    test!(shared_libraries::whats_new_previews_copies_and_asks_about_arrangements),
    test!(editing::editing_a_song_through_the_panels),
    test!(footer_template::the_footer_field_holds_the_template_and_resets),
    test!(help_tips::help_tips_open_close_and_describe),
    test!(item_details::a_web_page_opens_in_the_details_dialog),
    test!(logo::the_logo_chosen_in_settings_is_kept),
    test!(print_dialog::the_print_buttons_stay_in_view_on_a_short_window),
    test!(service_pane::opening_a_service_shows_its_pane_if_open),
    test!(slide_keys::the_slide_keys_move_the_panel_clicked),
    test!(slide_list::long_slides_stay_inside_their_rows),
    test!(slide_properties::slide_properties_change_the_slide_its_section_and_reset),
    test!(
        slider_fields::slider_and_number_agree,
        ignore = "out of date: a video opens in the details dialog now, not the editor window"
    ),
    test!(spelling::the_spelling_menu_and_half_typed_words),
    test!(theme_restore::restoring_a_theme_group_puts_back_only_that_group),
    test!(window_menu::the_window_and_edit_menus),
    test!(words_box::the_words_box_shows_formatting_and_types_as_before),
    test!(words_columns::the_words_page_has_the_words_beside_the_slide_under_the_ribbon),
];

/// Which ignored tests run, as `--ignored` and `--include-ignored` say.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ignored {
    Skip,
    Only,
    Include,
}

struct Options {
    filters: Vec<String>,
    skip: Vec<String>,
    exact: bool,
    ignored: Ignored,
    list: bool,
}

impl Options {
    fn from_args() -> Self {
        let mut options = Self {
            filters: Vec::new(),
            skip: Vec::new(),
            exact: false,
            ignored: Ignored::Skip,
            list: false,
        };
        let mut args = std::env::args().skip(1);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--exact" => options.exact = true,
                "--ignored" => options.ignored = Ignored::Only,
                "--include-ignored" => options.ignored = Ignored::Include,
                "--list" => options.list = true,
                "--skip" => options.skip.extend(args.next()),
                // The standard harness's options that take a value, which
                // mean nothing here: the tests always run one at a time
                // and print as they go.
                "--test-threads" | "--format" | "--color" | "--logfile" | "-Z"
                | "--shuffle-seed" => {
                    args.next();
                }
                _ if arg.starts_with('-') => {}
                _ => options.filters.push(arg),
            }
        }
        options
    }

    fn matches(&self, name: &str) -> bool {
        let hit = |pattern: &String| {
            if self.exact {
                name == pattern
            } else {
                name.contains(pattern.as_str())
            }
        };
        (self.filters.is_empty() || self.filters.iter().any(hit)) && !self.skip.iter().any(hit)
    }
}

fn main() -> ExitCode {
    let options = Options::from_args();
    let chosen: Vec<&Test> = TESTS.iter().filter(|t| options.matches(t.name)).collect();
    let filtered_out = TESTS.len() - chosen.len();

    if options.list {
        for test in &chosen {
            println!("{}: test", test.name);
        }
        return ExitCode::SUCCESS;
    }

    let runs = |test: &Test| match options.ignored {
        Ignored::Skip => test.ignore.is_none(),
        Ignored::Only => test.ignore.is_some(),
        Ignored::Include => true,
    };
    if chosen.iter().any(|t| runs(t)) {
        i_slint_backend_testing::init_integration_test_with_system_time();
    }

    println!("\nrunning {} tests", chosen.len());
    let start = Instant::now();
    let (mut passed, mut ignored) = (0, 0);
    let mut failed = Vec::new();
    for test in chosen {
        if !runs(test) {
            let why = test.ignore.map_or_default(|why| format!(", {why}"));
            println!("test {} ... ignored{why}", test.name);
            ignored += 1;
            continue;
        }
        print!("test {} ... ", test.name);
        let _ = std::io::stdout().flush();
        if catch_unwind(AssertUnwindSafe(test.run)).is_ok() {
            println!("ok");
            passed += 1;
        } else {
            println!("FAILED");
            failed.push(test.name);
        }
    }

    if !failed.is_empty() {
        println!("\nfailures:");
        for name in &failed {
            println!("    {name}");
        }
    }
    println!(
        "\ntest result: {}. {passed} passed; {} failed; {ignored} ignored; 0 measured; \
         {filtered_out} filtered out; finished in {:.2}s\n",
        if failed.is_empty() { "ok" } else { "FAILED" },
        failed.len(),
        start.elapsed().as_secs_f64(),
    );
    if failed.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(101)
    }
}
