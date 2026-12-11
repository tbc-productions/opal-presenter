//! Media files added to the library: each is stored once and gets an item
//! of its own (`kind: media`) saying what it is. Saving the item puts the
//! file beside it.

use std::path::Path;

use opal_model::media::MediaType;
use serde_json::{Value, json};

use crate::StoredAsset;

/// The new media item for a file just added to the library, as JSON for
/// `library.save_item` (without an id), or `None` when the file is not a
/// picture, video or sound Opal knows by its extension. A picture's size is
/// read from its header.
#[must_use]
pub fn media_item(path: &Path, stored: &StoredAsset) -> Option<Value> {
    let media_type = path
        .extension()
        .and_then(|e| e.to_str())
        .and_then(MediaType::from_extension)?;
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned());
    let title = path
        .file_stem()
        .map_or_else(String::new, |stem| stem.to_string_lossy().into_owned())
        .replace(['_', '-'], " ");
    let mut content = json!({
        "type": media_type.as_str(),
        "asset": stored.asset.as_str(),
        "fileName": file_name,
    });
    if media_type == MediaType::Image
        && let Ok(size) = imagesize::size(path)
    {
        content["width"] = json!(size.width);
        content["height"] = json!(size.height);
    }
    Some(json!({
        "kind": "media",
        "title": title.trim(),
        "content": content,
        "assets": [asset_entry(stored)],
    }))
}

/// The new presentation item for a file just added to the library, as JSON
/// for `library.save_item` (without an id), or `None` when the file is not a
/// presentation Opal knows by its extension.
#[must_use]
pub fn presentation_item(path: &Path, stored: &StoredAsset) -> Option<Value> {
    let presentation_type = path
        .extension()
        .and_then(|e| e.to_str())
        .and_then(opal_model::presentation::PresentationType::from_extension)?;
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned());
    let title = path
        .file_stem()
        .map_or_else(String::new, |stem| stem.to_string_lossy().into_owned())
        .replace(['_', '-'], " ");
    Some(json!({
        "kind": "presentation",
        "title": title.trim(),
        "content": {
            "type": presentation_type.as_str(),
            "asset": stored.asset.as_str(),
            "fileName": file_name,
        },
        "assets": [asset_entry(stored)],
    }))
}

/// The item's `assets` entry for `stored`.
fn asset_entry(stored: &StoredAsset) -> Value {
    json!({
        "path": stored.path,
        "blake3": stored.asset.hash().unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_become_media_items_by_their_extension() {
        let stored = StoredAsset {
            asset: opal_model::AssetRef::new(format!("blake3:{}", "a".repeat(64))),
            path: format!(".incoming/{}/x.mp4", "a".repeat(64)),
            size: 10,
            existing: false,
        };
        let item = media_item(Path::new("/tmp/sunrise_loop.MP4"), &stored).unwrap();
        assert_eq!(item["title"], "sunrise loop");
        assert_eq!(item["content"]["type"], "video");
        assert_eq!(item["content"]["fileName"], "sunrise_loop.MP4");
        assert_eq!(
            format!("blake3:{}", item["assets"][0]["blake3"].as_str().unwrap()),
            item["content"]["asset"]
        );
        assert!(media_item(Path::new("/tmp/notes.pdf"), &stored).is_none());
    }
}
