//! The church logo, chosen in Settings from the library's media: it is
//! kept, and still there when Opal starts again with the same settings.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use opal_api::{AddMedia, CreateLibrary, GetSettings};
use opal_core::CoreBuilder;
use opal_ui::operator::Operator;
use opal_ui::{LiveModel, MediaPickerModel, OperatorModel, SettingsModel};
use slint::{ComponentHandle, Model};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("opal-ui-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn pump(millis: u64) {
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::SingleShot,
        Duration::from_millis(millis),
        || {
            let _ = slint::quit_event_loop();
        },
    );
    slint::run_event_loop().unwrap();
}

fn wait_for(what: &str, done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "timed out: {what}"
        );
        pump(20);
    }
}

/// A GIF of one white pixel.
const GIF: &[u8] = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff!\xf9\x04\x01\x00\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;";

/// A small PNG picture, a square of one colour.
fn write_png(path: &Path) {
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), 4, 4);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[0x40_u8; 4 * 4 * 4]).unwrap();
}

pub(super) fn the_logo_chosen_in_settings_is_kept() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let dir = TempDir::new("logo");
    let cache = TempDir::new("logo-cache");
    let settings = dir.0.join("config").join("settings.json");
    let core = CoreBuilder::new()
        .settings_file(&settings)
        .library_cache_dir(&cache.0)
        .spawn_on(runtime.handle());
    let library = dir.0.join("Library");
    runtime
        .block_on(core.dispatch(CreateLibrary {
            path: library.to_string_lossy().into_owned(),
            name: "Church".into(),
        }))
        .unwrap();
    let picture = dir.0.join("Church logo.png");
    write_png(&picture);
    // A GIF: a picture the library keeps, but not one the outputs can
    // draw as the logo.
    let banner = dir.0.join("Banner.gif");
    std::fs::write(&banner, GIF).unwrap();
    runtime
        .block_on(core.dispatch(AddMedia {
            paths: vec![
                picture.to_string_lossy().into_owned(),
                banner.to_string_lossy().into_owned(),
            ],
        }))
        .unwrap();

    let operator =
        Operator::new(core.clone(), opal_docking::panels::default_layout(), None).unwrap();
    operator.show().unwrap();
    let window = operator.window();
    let dialog = window.global::<SettingsModel<'_>>();
    let picker = window.global::<MediaPickerModel<'_>>();
    let live = window.global::<LiveModel<'_>>();
    let logo_tip = || live.get_blank_modes().row_data(2).unwrap_or_default();
    // With no logo, the Live panel's logo button blanks to Opal's.
    wait_for("the blank tooltips", || logo_tip() == "Blank to logo (L)");

    operator.dev_dialog("settings");
    wait_for("Settings", || dialog.get_open());
    dialog.invoke_choose_logo();
    wait_for("the library's pictures", || {
        picker.get_open() && picker.get_items().row_count() == 2
    });
    let place = |title: &str| {
        picker
            .get_items()
            .iter()
            .position(|item| item.title == title)
            .and_then(|i| i32::try_from(i).ok())
            .unwrap()
    };
    // The GIF is refused at once, saying what to choose instead, and the
    // picker stays open for another.
    picker.invoke_chosen(place("Banner"));
    let message = window.global::<OperatorModel<'_>>();
    wait_for("the refusal", || message.get_message().contains("PNG"));
    assert!(message.get_message_is_error());
    assert!(picker.get_open());
    assert!(dialog.get_logo().is_empty());
    picker.invoke_chosen(place("Church logo"));
    wait_for("the picture chosen", || !dialog.get_logo().is_empty());
    dialog.invoke_accept();
    wait_for("the logo set", || {
        runtime
            .block_on(core.ask(GetSettings {}))
            .unwrap()
            .logo
            .is_some()
    });
    assert_eq!(logo_tip(), "Blank to logo (L)");
    drop(operator);
    drop(core);

    // Opal starts again with the same settings: the logo is there, and
    // shows when the outputs blank to it.
    let core = CoreBuilder::new()
        .settings_file(&settings)
        .library_cache_dir(&cache.0)
        .spawn_on(runtime.handle());
    let kept = runtime.block_on(core.ask(GetSettings {})).unwrap();
    assert!(kept.logo.is_some(), "{kept:?}");
    assert!(core.live_logo().borrow().is_some());
}
