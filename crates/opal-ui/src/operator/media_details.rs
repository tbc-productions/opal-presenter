//! A picture's, video's or sound's details in the editor window: start and
//! end, going round, volume, fit and focal point, background colour and
//! tags. Each change goes into the editor's draft, which is saved with
//! `library.save_item` like any other item.

use opal_model::Body;
use opal_model::media::{MediaContent, MediaType, VideoFit, VideoPlacement};
use opal_model::theme::MediaFit;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::editor::Shown;
use super::{Operator, strings};
use crate::MediaDetailsModel;

/// The background colours offered with a click: black, a dark grey, white.
const SWATCHES: &[(&str, &str)] = &[
    ("#000000", "media-details-black"),
    ("#1F2328", "media-details-charcoal"),
    ("#FFFFFF", "media-details-white"),
];

/// The shape of the screen the focal point is shown on.
const SCREEN_ASPECT: f64 = 16.0 / 9.0;

/// A time as typed: none (empty), or seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Typed {
    Empty,
    Seconds(f64),
}

/// A time typed as seconds (`90`, `12.5`), `m:ss` or `h:mm:ss`, or nothing;
/// `None` for something else.
pub(super) fn parse_time(typed: &str) -> Option<Typed> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Some(Typed::Empty);
    }
    let number = |text: &str| {
        text.trim()
            .replace(',', ".")
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite() && *n >= 0.0)
    };
    let parts: Vec<&str> = typed.split(':').collect();
    let seconds = match parts.as_slice() {
        [seconds] => number(seconds)?,
        [minutes, seconds] => number(minutes)? * 60.0 + number(seconds)?,
        [hours, minutes, seconds] => {
            number(hours)? * 3600.0 + number(minutes)? * 60.0 + number(seconds)?
        }
        _ => return None,
    };
    Some(Typed::Seconds(seconds))
}

/// A time as `m:ss` (or `h:mm:ss`), with tenths when it has them.
pub(super) fn time_text(seconds: f64) -> String {
    let whole = super::service::clock(seconds.trunc());
    let tenths = ((seconds - seconds.trunc()) * 10.0).round();
    if (1.0..10.0).contains(&tenths) {
        format!("{whole}.{tenths}")
    } else {
        whole
    }
}

/// The part of a picture of `aspect` a 16:9 screen shows when covered
/// around `focus`: left, top, width and height, as fractions of the
/// picture.
fn crop(aspect: f64, focus: (f64, f64)) -> (f32, f32, f32, f32) {
    let placement = VideoPlacement {
        fit: VideoFit::Cover,
        focus,
        background: None,
        within: None,
    };
    let (scale, offset) = placement.rect(aspect, SCREEN_ASPECT);
    #[allow(clippy::cast_possible_truncation, reason = "fractions of a picture")]
    let part = |scale: f64, offset: f64| ((-offset / scale) as f32, (1.0 / scale) as f32);
    let (x, width) = part(scale[0], offset[0]);
    let (y, height) = part(scale[1], offset[1]);
    (x, y, width, height)
}

/// The colour `#RRGGBB` names, for a swatch.
fn colour(text: &str) -> Option<slint::Color> {
    let c = opal_model::theme::Colour::parse(text)?;
    Some(slint::Color::from_argb_u8(c.a, c.r, c.g, c.b))
}

/// The picture file for an asset of the library at `root`.
fn asset_file(root: &str, asset: &opal_model::AssetRef) -> Option<std::path::PathBuf> {
    opal_render::FolderAssets::new(root).path(asset)
}

impl Operator {
    pub(super) fn set_media_details_texts(&self) {
        let text = &self.text;
        let model = self.window.global::<MediaDetailsModel<'_>>();
        let set = |id: &str| SharedString::from(text.text(id));
        model.set_playing_heading(set("media-details-playing"));
        model.set_screen_heading(set("media-details-screen"));
        model.set_start_label(set("media-details-start"));
        model.set_end_label(set("media-details-end"));
        model.set_times_hint(set("media-details-times-hint"));
        model.set_loop_text(set("media-details-loop"));
        model.set_volume_label(set("media-details-volume"));
        model.set_fit_label(set("media-details-fit"));
        model.set_fits(strings(vec![
            text.text("media-details-cover"),
            text.text("media-details-contain"),
            text.text("media-details-stretch"),
        ]));
        model.set_focus_label(set("media-details-focus"));
        model.set_focus_hint(set("media-details-focus-hint"));
        model.set_anchor_names(strings(
            crate::editing::theme::ANCHORS
                .iter()
                .map(|id| text.text(id))
                .collect(),
        ));
        model.set_background_label(set("media-details-background"));
        model.set_tags_label(set("media-details-tags"));
        let swatches: Vec<slint::Color> =
            SWATCHES.iter().filter_map(|(hex, _)| colour(hex)).collect();
        model.set_swatches(ModelRc::new(VecModel::from(swatches)));
        model.set_swatch_names(strings(
            SWATCHES.iter().map(|(_, id)| text.text(id)).collect(),
        ));
    }

    pub(super) fn connect_media_details(&self) {
        let model = self.window.global::<MediaDetailsModel<'_>>();
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        {
            let with = with.clone();
            model.on_text_edited(move |field, value| {
                opal_crash::guard(|| {
                    with(&|o| o.media_text(field.as_str(), value.as_str()));
                });
            });
        }
        {
            let with = with.clone();
            model.on_loop_toggled(move |on| {
                opal_crash::guard(|| {
                    with(&|o| {
                        o.edit(Shown::Details, |d| {
                            d.change_media(|c| c.looped = on.then_some(true));
                        });
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_volume_changed(move |volume| {
                opal_crash::guard(|| {
                    with(&|o| {
                        // Whole per cents; full volume is the file as recorded.
                        let volume = (f64::from(volume) * 100.0).round() / 100.0;
                        o.edit(Shown::Details, |d| {
                            d.change_media(|c| {
                                c.volume = (volume < 1.0).then_some(volume.clamp(0.0, 1.0));
                            });
                        });
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_fit_chosen(move |fit| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let fit = match fit {
                            1 => MediaFit::Contain,
                            2 => MediaFit::Stretch,
                            _ => MediaFit::Cover,
                        };
                        o.edit(Shown::Details, |d| d.change_media(|c| c.fit = Some(fit)));
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_focus_moved(move |x, y| {
                opal_crash::guard(|| {
                    with(&|o| {
                        let at = |v: f32| (f64::from(v.clamp(0.0, 1.0)) * 100.0).round() / 100.0;
                        let (x, y) = (at(x), at(y));
                        o.edit(Shown::Details, |d| {
                            d.change_media(|c| {
                                let mut focus = c.focus.clone().unwrap_or_default();
                                focus.x = Some(x);
                                focus.y = Some(y);
                                let centred = (x - 0.5).abs() < f64::EPSILON
                                    && (y - 0.5).abs() < f64::EPSILON
                                    && focus.extra.is_empty();
                                c.focus = (!centred).then_some(focus);
                            });
                        });
                    });
                });
            });
        }
        model.on_swatch_chosen(move |index| {
            opal_crash::guard(|| {
                with(&|o| {
                    let Some((hex, _)) = usize::try_from(index).ok().and_then(|i| SWATCHES.get(i))
                    else {
                        return;
                    };
                    o.media_text("background", hex);
                });
            });
        });
    }

    fn media_text(&self, field: &str, value: &str) {
        match field {
            "start" | "end" => {
                let Some(time) = parse_time(value) else {
                    self.editor.borrow_mut().media_problem =
                        self.text.text("media-details-time-problem");
                    self.show_media_details();
                    return;
                };
                self.editor.borrow_mut().media_problem.clear();
                let time = match time {
                    Typed::Empty => None,
                    Typed::Seconds(seconds) => Some(seconds),
                };
                let start = field == "start";
                self.edit(Shown::Details, |d| {
                    d.change_media(|c| {
                        if start {
                            c.start = time.filter(|t| *t > 0.0);
                        } else {
                            c.end = time;
                        }
                    });
                });
            }
            "background" => {
                let colour = value.trim();
                let colour = if colour.is_empty() {
                    None
                } else if opal_model::text::is_colour(colour) {
                    Some(colour.to_uppercase())
                } else if opal_model::text::is_colour(&format!("#{colour}")) {
                    Some(format!("#{}", colour.to_uppercase()))
                } else {
                    // Not a colour yet: wait for more typing.
                    return;
                };
                let from_swatch =
                    !value.trim().is_empty() && SWATCHES.iter().any(|(hex, _)| *hex == value);
                self.edit(Shown::Details, |d| {
                    d.change_media(|c| c.background = colour);
                });
                if from_swatch {
                    self.window
                        .global::<MediaDetailsModel<'_>>()
                        .set_background(value.into());
                }
            }
            "tags" => {
                let tags: Vec<String> = value.split(',').map(str::to_owned).collect();
                self.edit(Shown::Status, |d| d.set_tags(&tags));
            }
            _ => {}
        }
    }

    /// Shows the open item's media details, if it is a picture, video or
    /// sound.
    pub(super) fn show_media_details(&self) {
        let text = &self.text;
        let model = self.window.global::<MediaDetailsModel<'_>>();
        let view = self.editor.borrow();
        let Some(draft) = &view.draft else { return };
        let item = draft.item();
        let Body::Media { content, .. } = &item.body else {
            return;
        };
        model.set_read_only(draft.is_read_only());
        model.set_plays(content.plays());
        model.set_seen(matches!(
            content.media_type,
            MediaType::Image | MediaType::Video
        ));
        model.set_facts(facts(text, content).into());
        model.set_start(content.start.map_or_default(time_text).into());
        model.set_end(content.end.map_or_default(time_text).into());
        let ordered = match (content.start, content.end) {
            (Some(start), Some(end)) => end > start,
            _ => true,
        };
        let problem = if !view.media_problem.is_empty() {
            view.media_problem.clone()
        } else if ordered {
            String::new()
        } else {
            text.text("media-details-order-problem")
        };
        model.set_times_problem(problem.into());
        model.set_looped(content.looped.unwrap_or(false));
        let volume = content.volume.unwrap_or(1.0).clamp(0.0, 1.0);
        #[allow(clippy::cast_possible_truncation, reason = "0 to 1")]
        model.set_volume(volume as f32);
        let placement = content.placement();
        model.set_fit(match content.fit {
            Some(MediaFit::Contain) => 1,
            Some(MediaFit::Stretch) => 2,
            _ => 0,
        });
        #[allow(clippy::cast_possible_truncation, reason = "fractions")]
        {
            model.set_focus_x(placement.focus.0 as f32);
            model.set_focus_y(placement.focus.1 as f32);
        }
        let aspect = match (content.width, content.height) {
            (Some(w), Some(h)) if w > 0 && h > 0 => f64::from(w) / f64::from(h),
            _ => SCREEN_ASPECT,
        };
        let (x, y, w, h) = crop(aspect, placement.focus);
        model.set_crop_x(x);
        model.set_crop_y(y);
        model.set_crop_width(w);
        model.set_crop_height(h);
        model.set_background(content.background.clone().unwrap_or_default().into());
        model.set_swatch(
            content
                .background_colour()
                .and_then(colour)
                .unwrap_or_else(|| slint::Color::from_rgb_u8(0, 0, 0)),
        );
        let chosen = content.background.as_deref().unwrap_or("#000000");
        model.set_chosen_swatch(
            SWATCHES
                .iter()
                .position(|(hex, _)| hex.eq_ignore_ascii_case(chosen))
                .and_then(|i| i32::try_from(i).ok())
                .unwrap_or(-1),
        );
        model.set_tags(item.tags.join(", ").into());

        // The picture itself, read once per item.
        let picture_key = (item.id, content.asset.clone());
        let known = view.media_picture.as_ref().map(|(key, _)| key) == Some(&picture_key);
        let wanted = (!known).then(|| {
            (
                content.media_type == MediaType::Image,
                content.asset.clone(),
            )
        });
        drop(view);
        if let Some((image, asset)) = wanted {
            let root = self.library.borrow().info().map(|info| info.root);
            let picture = image
                .then(|| root.and_then(|root| asset_file(&root, &asset)))
                .flatten()
                .and_then(|path| slint::Image::load_from_path(&path).ok());
            self.editor.borrow_mut().media_picture = Some((picture_key, picture));
        }
        let view = self.editor.borrow();
        show_picture(&model, view.media_picture.as_ref(), aspect);
    }
}

#[allow(clippy::type_complexity, reason = "an item's picture, cached")]
fn show_picture(
    model: &MediaDetailsModel<'_>,
    picture: Option<&(
        (opal_model::ItemId, opal_model::AssetRef),
        Option<slint::Image>,
    )>,
    aspect: f64,
) {
    #[allow(clippy::cast_possible_truncation, reason = "a picture's shape")]
    model.set_picture_aspect(aspect as f32);
    match picture.and_then(|(_, picture)| picture.clone()) {
        Some(picture) => {
            model.set_picture(picture);
            model.set_has_picture(true);
        }
        None => model.set_has_picture(false),
    }
}

/// "Video · 1920 × 1080 · 0:32 · sunrise.mp4": what Opal read from the
/// file.
fn facts(text: &opal_i18n::Localiser, content: &MediaContent) -> String {
    let mut facts = vec![text.text(match content.media_type {
        MediaType::Image => "library-type-image",
        MediaType::Video => "library-type-video",
        _ => "library-type-audio",
    })];
    if let (Some(width), Some(height)) = (content.width, content.height) {
        facts.push(format!("{width} × {height}"));
    }
    if let Some(duration) = content.duration {
        facts.push(time_text(duration));
    }
    if let Some(name) = &content.file_name {
        facts.push(name.clone());
    }
    facts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_typed_as_seconds_or_minutes() {
        assert_eq!(parse_time(""), Some(Typed::Empty));
        assert_eq!(parse_time("90"), Some(Typed::Seconds(90.0)));
        assert_eq!(parse_time("1:30"), Some(Typed::Seconds(90.0)));
        assert_eq!(parse_time("1:02:03"), Some(Typed::Seconds(3723.0)));
        assert_eq!(parse_time("0:12,5"), Some(Typed::Seconds(12.5)));
        assert_eq!(parse_time("soon"), None);
        assert_eq!(time_text(90.0), "1:30");
        assert_eq!(time_text(12.5), "0:12.5");
    }

    #[test]
    fn the_crop_shows_what_a_screen_keeps() {
        // A 4:3 picture on a 16:9 screen loses a quarter of its height,
        // shared top and bottom around the middle.
        let (x, y, w, h) = crop(4.0 / 3.0, (0.5, 0.5));
        assert!(x.abs() < 1e-6 && (w - 1.0).abs() < 1e-6);
        assert!((h - 0.75).abs() < 1e-6 && (y - 0.125).abs() < 1e-6);
        // Kept at the top.
        let (_, y, _, _) = crop(4.0 / 3.0, (0.5, 0.0));
        assert!(y.abs() < 1e-6);
    }

    #[test]
    fn swatches_are_colours() {
        for (hex, _) in SWATCHES {
            assert!(opal_model::text::is_colour(hex));
        }
    }
}
