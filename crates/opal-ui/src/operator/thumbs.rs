//! Thumbnails in the interface: asked of the core (`library.thumbnail`),
//! which draws them off the interface's thread and keeps them in Opal's
//! cache, and held here as images while they are shown. The library, the
//! media picker, the Service panel and Preview and Live's slide lists all
//! share them.
//!
//! A thumbnail not drawn yet is asked for once; whoever asked is told when
//! it arrives, and fills it in. Until then a neutral placeholder of the
//! same size shows, so nothing moves.

use std::collections::{HashMap, HashSet};

use super::{Operator, spawn};

/// One thumbnail as the interface has it.
#[derive(Clone)]
pub(super) enum Thumb {
    /// Asked for, not here yet.
    Pending,
    /// Drawn.
    Ready(slint::Image),
    /// Asked for again since its file changed: the picture it had, which
    /// shows until the new one arrives.
    Redrawing(slint::Image),
    /// There is none (sound, a live feed, a missing or unreadable file).
    None,
}

/// What to do when a thumbnail arrives.
type Then = Box<dyn Fn(&Operator)>;

/// The thumbnails the interface holds, by item id and slide.
#[derive(Default)]
pub(super) struct ThumbView {
    thumbs: HashMap<(String, u32), Thumb>,
    /// When each was last asked for (a count of asks), so the least
    /// recently used go first.
    used: HashMap<(String, u32), u64>,
    asks: u64,
    /// The pictures of thumbnails forgotten since their files changed,
    /// to show while they are drawn again.
    old: HashMap<(String, u32), slint::Image>,
    /// Who to tell when each pending one arrives.
    waiting: HashMap<(String, u32), Vec<Then>>,
    /// The items Live's and Preview's slide lists picture, if they do.
    live: Option<String>,
    preview: Option<String>,
}

/// The most thumbnails held at once (each up to about 330 KB, so about
/// 130 MB in all); past it, the least recently used quarter are let go
/// (and asked for again if they are shown again: the core has them
/// cached on disk).
const HELD: usize = 400;

impl Operator {
    /// Slide `index` of item `id`'s thumbnail as it is now. When it hasn't
    /// been asked for, asks for it, and calls `then` once it has arrived
    /// (to fill it in).
    pub(super) fn thumb(&self, id: &str, index: u32, then: impl Fn(&Self) + 'static) -> Thumb {
        let key = (id.to_owned(), index);
        let mut view = self.thumbs.borrow_mut();
        view.asks += 1;
        let asks = view.asks;
        view.used.insert(key.clone(), asks);
        match view.thumbs.get(&key) {
            Some(thumb @ (Thumb::Pending | Thumb::Redrawing(_))) => {
                let thumb = thumb.clone();
                view.waiting.entry(key).or_default().push(Box::new(then));
                return thumb;
            }
            Some(thumb) => return thumb.clone(),
            None => {}
        }
        if view.thumbs.len() >= HELD {
            view.let_go();
        }
        let asked = view
            .old
            .remove(&key)
            .map_or(Thumb::Pending, Thumb::Redrawing);
        view.thumbs.insert(key.clone(), asked.clone());
        view.waiting
            .entry(key.clone())
            .or_default()
            .push(Box::new(then));
        drop(view);
        let operator = self.rc();
        // Lists ask while they are drawn; the task starts from a timer once
        // that is done.
        slint::Timer::single_shot(std::time::Duration::ZERO, move || {
            opal_crash::guard(|| {
                spawn(async move {
                    let answer = operator
                        .core
                        .ask(opal_api::GetThumbnail {
                            id: key.0.clone(),
                            index: Some(key.1),
                            library: None,
                        })
                        .await;
                    let pixels = match answer.ok().and_then(|thumbnail| thumbnail.path) {
                        Some(path) => decode(path.into()).await,
                        None => None,
                    };
                    let thumb = pixels
                        .map(slint::Image::from_rgba8)
                        .map_or(Thumb::None, Thumb::Ready);
                    let waiting = {
                        let mut view = operator.thumbs.borrow_mut();
                        view.thumbs.insert(key.clone(), thumb);
                        view.waiting.remove(&key).unwrap_or_default()
                    };
                    for then in waiting {
                        then(&operator);
                    }
                    // A presentation's first picture is when it is drawn,
                    // which is when its missing fonts are found.
                    if key.1 == 0 && operator.listed_fonts(&key.0).is_some() {
                        operator.check_listed_fonts();
                    }
                });
            });
        });
        asked
    }

    /// Forgets the thumbnails of the items `ids` (their files may have
    /// changed), so they are asked for again. With `keep`, the pictures
    /// they had show while they are drawn again. A slide list showing one
    /// of them asks again at once: its rows are in view already, and
    /// would otherwise keep what they had (nothing, for a presentation
    /// whose pictures have only now been made).
    pub(super) fn forget_thumbs(&self, ids: &HashSet<String>, keep: bool) {
        let (gone, preview, live) = {
            let mut view = self.thumbs.borrow_mut();
            let gone = view.forget(ids, keep);
            (gone, view.preview.clone(), view.live.clone())
        };
        for (id, index) in gone {
            let Ok(index) = usize::try_from(index) else {
                continue;
            };
            if preview.as_deref() == Some(id.as_str()) {
                self.slide_thumbnail_wanted(SlideList::Preview, index);
            }
            if live.as_deref() == Some(id.as_str()) {
                self.slide_thumbnail_wanted(SlideList::Live, index);
            }
        }
    }
}

impl ThumbView {
    /// Forgets the thumbnails of the items `ids`, but none still being
    /// drawn, and says which. With `keep`, their pictures are kept to show
    /// meanwhile.
    fn forget(&mut self, ids: &HashSet<String>, keep: bool) -> Vec<(String, u32)> {
        let waited = |thumb: &Thumb| matches!(thumb, Thumb::Pending | Thumb::Redrawing(_));
        let gone: Vec<(String, u32)> = self
            .thumbs
            .iter()
            .filter(|((id, _), thumb)| ids.contains(id) && !waited(thumb))
            .map(|(key, _)| key.clone())
            .collect();
        if self.old.len() + gone.len() > HELD {
            self.old.clear();
        }
        self.old.retain(|(id, _), _| !ids.contains(id));
        for key in &gone {
            if let (Some(Thumb::Ready(image)), true) = (self.thumbs.remove(key), keep) {
                self.old.insert(key.clone(), image);
            }
        }
        self.used.retain(|(id, _), _| !ids.contains(id));
        gone
    }

    /// Lets go of the least recently used quarter of the thumbnails held
    /// (never one still being drawn).
    fn let_go(&mut self) {
        let mut held: Vec<(u64, (String, u32))> = self
            .thumbs
            .iter()
            .filter(|(_, thumb)| !matches!(thumb, Thumb::Pending | Thumb::Redrawing(_)))
            .map(|(key, _)| (self.used.get(key).copied().unwrap_or(0), key.clone()))
            .collect();
        held.sort_unstable_by_key(|(used, _)| *used);
        for (_, key) in held.into_iter().take(HELD / 4) {
            self.thumbs.remove(&key);
            self.used.remove(&key);
        }
    }
}

/// Pixels decoded off the interface's thread.
type Pixels = slint::SharedPixelBuffer<slint::Rgba8Pixel>;

/// A decoding job: the PNG's file, and who to tell.
type Decode = (
    std::path::PathBuf,
    tokio::sync::oneshot::Sender<Option<Pixels>>,
);

/// How many threads decode thumbnails.
const DECODERS: usize = 2;

/// Reads and decodes a thumbnail's PNG on one of the decoding threads, so
/// a screenful arriving at once never holds up the interface.
pub(super) async fn decode(path: std::path::PathBuf) -> Option<Pixels> {
    use std::sync::{Arc, Mutex, OnceLock, mpsc};
    static JOBS: OnceLock<Option<mpsc::Sender<Decode>>> = OnceLock::new();
    let jobs = JOBS.get_or_init(|| {
        let (send, receive) = mpsc::channel::<Decode>();
        let receive = Arc::new(Mutex::new(receive));
        let mut started = false;
        for n in 0..DECODERS {
            let receive = Arc::clone(&receive);
            started |= std::thread::Builder::new()
                .name(format!("opal-ui thumbnails {n}"))
                .spawn(move || {
                    loop {
                        let job = receive
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .recv();
                        let Ok((path, reply)) = job else { return };
                        let _ = reply.send(pixels_of(&path));
                    }
                })
                .is_ok();
        }
        started.then_some(send)
    });
    let Some(jobs) = jobs else {
        // No thread could start: decoded here instead.
        return pixels_of(&path);
    };
    let (reply, answer) = tokio::sync::oneshot::channel();
    jobs.send((path, reply)).ok()?;
    answer.await.ok().flatten()
}

/// A thumbnail's PNG, read and decoded.
fn pixels_of(path: &std::path::Path) -> Option<Pixels> {
    let bytes = std::fs::read(path).ok()?;
    let image = opal_render::theme::decode_image(&bytes)?;
    if image.width == 0 || image.height == 0 {
        return None;
    }
    Some(Pixels::clone_from_slice(
        image.data.data(),
        image.width,
        image.height,
    ))
}

impl Thumb {
    /// The image, or an empty one (the placeholder, or the icon for none).
    pub(super) fn image(&self) -> slint::Image {
        match self {
            Self::Ready(image) | Self::Redrawing(image) => image.clone(),
            Self::Pending | Self::None => slint::Image::default(),
        }
    }

    /// Whether the picture is an old one, shown while it is drawn again.
    pub(super) const fn redrawing(&self) -> bool {
        matches!(self, Self::Redrawing(_))
    }

    /// Whether there is no picture to wait for: the icon shows instead.
    pub(super) const fn none(&self) -> bool {
        matches!(self, Self::None)
    }
}

/// Which slide list: Live's or Preview's.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SlideList {
    Live,
    Preview,
}

impl Operator {
    /// The thumbnail held now for slide `index` of item `id`, without
    /// asking for it.
    pub(super) fn thumb_held(&self, id: &str, index: u32) -> Option<Thumb> {
        self.thumbs
            .borrow()
            .thumbs
            .get(&(id.to_owned(), index))
            .cloned()
    }

    /// Marks `rows` (a slide list showing item `pictured`, when it has
    /// thumbnails) as pictured, with the thumbnails held now, and notes the
    /// item for `list`.
    pub(super) fn picture_rows(
        &self,
        list: SlideList,
        rows: &mut [crate::SlideRow],
        pictured: Option<&str>,
    ) {
        {
            let mut view = self.thumbs.borrow_mut();
            let shown = match list {
                SlideList::Live => &mut view.live,
                SlideList::Preview => &mut view.preview,
            };
            *shown = pictured.map(str::to_owned);
        }
        let Some(id) = pictured else { return };
        for (index, row) in rows.iter_mut().enumerate() {
            row.pictured = true;
            let thumb = u32::try_from(index)
                .ok()
                .and_then(|index| self.thumb_held(id, index));
            if let Some(thumb) = thumb {
                row.thumbnail = thumb.image();
                row.no_picture = thumb.none();
                row.redrawing = thumb.redrawing();
            }
        }
    }

    /// Row `index` of `list` has come into view: asks for its thumbnail,
    /// and fills it in when it arrives.
    pub(super) fn slide_thumbnail_wanted(&self, list: SlideList, index: usize) {
        let id = {
            let view = self.thumbs.borrow();
            match list {
                SlideList::Live => view.live.clone(),
                SlideList::Preview => view.preview.clone(),
            }
        };
        let (Some(id), Ok(at)) = (id, u32::try_from(index)) else {
            return;
        };
        let shown = id.clone();
        let thumb = self.thumb(&id, at, move |operator| {
            if let Some(thumb) = operator.thumb_held(&shown, at) {
                operator.set_slide_thumb(list, &shown, index, &thumb);
            }
        });
        if !matches!(thumb, Thumb::Pending) {
            self.set_slide_thumb(list, &id, index, &thumb);
        }
    }

    /// Puts `thumb` in row `index` of `list`, if it still shows item `id`.
    fn set_slide_thumb(&self, list: SlideList, id: &str, index: usize, thumb: &Thumb) {
        use slint::Model;
        let (rows, shown) = {
            let view = self.thumbs.borrow();
            match list {
                SlideList::Live => (&self.live_slides, view.live.clone()),
                SlideList::Preview => (&self.preview_slides, view.preview.clone()),
            }
        };
        if shown.as_deref() != Some(id) {
            return;
        }
        if let Some(mut row) = rows.row_data(index) {
            row.thumbnail = thumb.image();
            row.no_picture = thumb.none();
            row.redrawing = thumb.redrawing();
            rows.set_row_data(index, row);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forgetting_says_which_thumbnails_to_ask_for_again() {
        let mut view = ThumbView::default();
        let key = |id: &str, index| (id.to_owned(), index);
        // One found to have no picture, one still being drawn, and one of
        // another item.
        view.thumbs.insert(key("talk", 0), Thumb::None);
        view.thumbs.insert(key("talk", 1), Thumb::Pending);
        view.thumbs.insert(key("song", 0), Thumb::None);

        let gone = view.forget(&std::iter::once("talk".to_owned()).collect(), true);
        assert_eq!(gone, vec![key("talk", 0)]);
        // The one being drawn is told of when it arrives, as before.
        assert!(view.thumbs.contains_key(&key("talk", 1)));
        assert!(view.thumbs.contains_key(&key("song", 0)));
        assert!(!view.thumbs.contains_key(&key("talk", 0)));
    }
}
