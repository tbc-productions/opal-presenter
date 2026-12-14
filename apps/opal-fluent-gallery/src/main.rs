//! Every shared Fluent control on one page, for checking them by eye.
//!
//! `opal-fluent-gallery [--dark | --light] [--long] [--expand]
//! [--size WxH] [--shot FILE]`: `--long` starts with worst-case text,
//! `--expand` opens the gallery picker's flyout, and `--shot` saves a
//! picture of the window and quits.

use std::error::Error;
use std::path::PathBuf;

use slint::ComponentHandle as _;

/// Code generated from the Slint files.
#[allow(missing_docs, clippy::all, clippy::pedantic)]
mod generated {
    slint::include_modules!();
}

use generated::{
    ColourTools, ComboTools, FieldTextTools, GalleryItem, GalleryTools, GalleryWindow, HelpTips,
    InfoBarText, MenuChoice, Menus, Motion, Palette, ParsedColour, TagTools, TimeFields,
    ToggleText,
};

#[derive(Default)]
struct Args {
    scheme: Option<slint::language::ColorScheme>,
    long: bool,
    expand: bool,
    size: Option<(f32, f32)>,
    shot: Option<PathBuf>,
}

impl Args {
    fn parse() -> Result<Self, String> {
        let mut args = Self::default();
        let mut iter = std::env::args().skip(1);
        while let Some(arg) = iter.next() {
            match arg.as_str() {
                "--dark" => args.scheme = Some(slint::language::ColorScheme::Dark),
                "--light" => args.scheme = Some(slint::language::ColorScheme::Light),
                "--long" => args.long = true,
                "--expand" => args.expand = true,
                "--shot" => {
                    args.shot = Some(PathBuf::from(iter.next().ok_or("--shot needs a file")?));
                }
                "--size" => {
                    let size = iter.next().ok_or("--size needs WIDTHxHEIGHT")?;
                    args.size = size
                        .split_once('x')
                        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
                    if args.size.is_none() {
                        return Err(format!("--size wants WIDTHxHEIGHT, not {size}"));
                    }
                }
                other => return Err(format!("unknown option {other}")),
            }
        }
        Ok(args)
    }
}

fn texts() -> opal_fluent::Texts {
    let text = |s: &str| s.to_owned();
    opal_fluent::Texts {
        help_tip_button: text("Help"),
        help_tip_close: text("Close"),
        dialog_close: text("Close"),
        info_informational: text("Information"),
        info_success: text("Success"),
        info_warning: text("Warning"),
        info_error: text("Error"),
        tags_add: text("Add tag"),
        tags_remove: text("Remove tag"),
        colour_choose: text("Choose a colour"),
        colour_shade: text("Shade"),
        colour_hue: text("Hue"),
        colour_hex: text("Hex"),
        colour_red: text("Red"),
        colour_green: text("Green"),
        colour_blue: text("Blue"),
        colour_select: text("OK"),
        colour_swatches: text("Theme colours"),
        colour_cancel: text("Cancel"),
        colour_none: text("None"),
        time_hours: text("hours"),
        time_minutes: text("minutes"),
        time_seconds: text("seconds"),
        time_period: text("am or pm"),
        time_hours_empty: text("hh"),
        time_minutes_empty: text("mm"),
        time_seconds_empty: text("ss"),
        time_am: text("am"),
        time_pm: text("pm"),
        time_open_picker: text("Choose a time"),
        time_clear: text("Clear time"),
        time_accept: text("OK"),
        time_cancel: text("Cancel"),
        toggle_on: text("On"),
        toggle_off: text("Off"),
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = Args::parse()?;
    let ui = GalleryWindow::new()?;
    opal_fluent::install!(ui, texts());
    if let Some(scheme) = args.scheme {
        ui.global::<Palette<'_>>().set_color_scheme(scheme);
    }
    ui.set_long(args.long);
    if let Some((width, height)) = args.size {
        ui.window().set_size(slint::LogicalSize::new(width, height));
    }
    let Some(path) = args.shot else {
        return Ok(ui.run()?);
    };
    ui.global::<Motion<'_>>().set_reduce(true);
    ui.show()?;
    if args.expand {
        ui.invoke_expand_picker();
    }
    let weak = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(600), move || {
        if let Some(ui) = weak.upgrade()
            && let Err(error) = save_snapshot(&ui, &path)
        {
            eprintln!("couldn’t save {}: {error}", path.display());
        }
        let _ = slint::quit_event_loop();
    });
    slint::run_event_loop()?;
    Ok(())
}

fn save_snapshot(ui: &GalleryWindow, path: &PathBuf) -> Result<(), Box<dyn Error>> {
    let pixels = ui.window().take_snapshot()?;
    let file = std::fs::File::create(path)?;
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(file),
        pixels.width(),
        pixels.height(),
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(pixels.as_bytes())?;
    Ok(())
}
