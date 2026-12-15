//! `library.item_preview`: what an item shows, for a quick look at it
//! (What's new): its slides' words, or its picture or video file.

use opal_api::{ApiError, ItemPreview};
use opal_library::Library;
use opal_model::{Body, Item, LyricContent};

use crate::library::{api_error, query_id};

/// Item `id` of `library` as a preview, a song in arrangement
/// `arrangement` (by name) or its first.
pub(crate) fn preview(
    library: &Library,
    id: &str,
    arrangement: Option<&str>,
) -> Result<ItemPreview, ApiError> {
    let item_id = query_id(id)?;
    if library.entry(&item_id).is_none() {
        return Err(ApiError::ItemNotFound { id: id.to_owned() });
    }
    let item = library
        .read_item(&item_id)
        .map_err(|error| api_error(error, "library.item_preview"))?
        .item;
    let mut preview = ItemPreview {
        title: item.title.clone(),
        kind: item.kind().as_str().to_owned(),
        slides: Vec::new(),
        file: None,
        video: false,
        pictures: 0,
        duration: None,
    };
    match &item.body {
        Body::Song { content, .. } => preview.slides = words(content, arrangement, false),
        Body::Slides { content, .. } => preview.slides = words(content, arrangement, true),
        Body::Media { content, .. } => {
            use opal_model::media::MediaType;
            preview.video = content.media_type == MediaType::Video;
            preview.file = file(library, &item, &content.asset);
            if matches!(content.media_type, MediaType::Image | MediaType::Video) {
                preview.pictures = 1;
            }
            if preview.video {
                preview.duration = content.duration;
            }
        }
        Body::Presentation { content, .. } => {
            preview.pictures = if content.images.is_empty() {
                1
            } else {
                u32::try_from(content.images.len()).unwrap_or(u32::MAX)
            };
        }
        Body::Loop { content, .. } => {
            preview.slides = content
                .items
                .iter()
                .map(|entry| {
                    library
                        .entry(&entry.item)
                        .map_or_else(|| entry.title.clone(), |found| found.summary.title.clone())
                })
                .collect();
        }
        _ => {}
    }
    Ok(preview)
}

/// The words of each slide `content` shows in arrangement `arrangement`
/// (by name; its first when none or none by that name), in order. Songs
/// leave out blank slides; custom slides keep them (`keep_blank`).
fn words(content: &LyricContent, arrangement: Option<&str>, keep_blank: bool) -> Vec<String> {
    let variation = arrangement
        .and_then(|name| content.variations.iter().find(|v| v.name == name))
        .or_else(|| content.variations.first());
    let sections: Vec<&opal_model::Section> =
        match variation.and_then(|variation| variation.order.as_ref()) {
            Some(order) => order.iter().filter_map(|id| content.section(id)).collect(),
            None => content.sections.iter().collect(),
        };
    sections
        .into_iter()
        .flat_map(|section| &section.slides)
        .map(|slide| {
            slide
                .iter()
                .map(opal_model::Line::plain_text)
                .collect::<Vec<_>>()
                .join("\n")
        })
        .filter(|slide| keep_blank || !slide.trim().is_empty())
        .collect()
}

/// Where `asset` of `item` is in `library`, when it is there.
fn file(library: &Library, item: &Item, asset: &opal_model::AssetRef) -> Option<String> {
    opal_library::asset_path(library.root(), asset)
        .or_else(|| {
            let path = library.root().join(item.asset_path(asset)?);
            path.is_file().then_some(path)
        })
        .map(|path| path.to_string_lossy().into_owned())
}
