//! Foretells whether vello has room for a scene's pictures.
//!
//! vello keeps the pictures it draws in one square texture, packed side by
//! side, and keeps them there between scenes. The packing leaves gaps: after
//! one presentation's pictures, a wide background of the next can find no
//! gap its size although most of the texture is free, and vello then draws
//! that picture as nothing, in that scene and every later one. It says
//! nothing when it does.
//!
//! [`Pictures`] follows the same steps as vello's own bookkeeping, scene by
//! scene, so the renderer knows before it draws that a picture would be left
//! out, and can start vello afresh instead (see
//! [`SlideRenderer`](crate::SlideRenderer)). The steps are those of the
//! pinned vello: check them when it is updated.

use std::collections::HashMap;

use guillotiere::{AllocId, AtlasAllocator, size2};

/// The side of the texture vello starts with, in pixels.
const FIRST_SIDE: i32 = 1024;
/// The largest side vello lets it grow to.
const LARGEST_SIDE: i32 = 8192;
/// A picture no scene has drawn for this many scenes gives up its place
/// when another needs room.
const KEPT_FOR: u64 = 2;

/// A picture a scene draws: what tells it from others, and its size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Wanted {
    pub id: u64,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy)]
struct Held {
    width: u32,
    height: u32,
    place: AllocId,
    used: u64,
}

/// The pictures vello holds, and where.
pub(crate) struct Pictures {
    atlas: AtlasAllocator,
    scene: u64,
    held: HashMap<u64, Held>,
}

impl Pictures {
    /// Those of a vello renderer that has drawn nothing yet.
    pub fn new() -> Self {
        Self {
            atlas: AtlasAllocator::new(size2(FIRST_SIDE, FIRST_SIDE)),
            scene: 0,
            held: HashMap::new(),
        }
    }

    /// Whether a scene drawing `wanted`, in that order, would have them all
    /// drawn. Nothing is taken.
    pub fn has_room(&self, wanted: &[Wanted]) -> bool {
        let mut after = Self {
            atlas: self.atlas.clone(),
            scene: self.scene,
            held: self.held.clone(),
        };
        after.take(wanted)
    }

    /// Takes in the pictures of the next scene, in the order it draws
    /// them. False if vello leaves one of them out.
    pub fn take(&mut self, wanted: &[Wanted]) -> bool {
        self.scene = self.scene.wrapping_add(1);
        let mut made_room = false;
        'again: loop {
            let before = self.scene.wrapping_sub(1);
            for held in self.held.values_mut() {
                if held.used == self.scene {
                    held.used = before;
                }
            }
            let mut all = true;
            for picture in wanted {
                loop {
                    if self.place(picture) {
                        break;
                    }
                    if self.fits(picture) && !made_room && self.drop_unused() {
                        made_room = true;
                        continue;
                    }
                    if self.grow() {
                        continue 'again;
                    }
                    all = false;
                    break;
                }
            }
            return all;
        }
    }

    fn place(&mut self, picture: &Wanted) -> bool {
        if let Some(held) = self.held.get_mut(&picture.id) {
            held.used = self.scene;
            return true;
        }
        let Some(place) = self.atlas.allocate(size(picture.width, picture.height)) else {
            return false;
        };
        self.held.insert(
            picture.id,
            Held {
                width: picture.width,
                height: picture.height,
                place: place.id,
                used: self.scene,
            },
        );
        true
    }

    fn fits(&self, picture: &Wanted) -> bool {
        let side = self.atlas.size().width;
        size(picture.width, picture.height).width <= side
            && size(picture.width, picture.height).height <= side
    }

    /// Lets go of the pictures no recent scene drew. False if there were
    /// none.
    fn drop_unused(&mut self) -> bool {
        let Some(before) = self.scene.checked_sub(KEPT_FOR) else {
            return false;
        };
        let unused: Vec<u64> = self
            .held
            .iter()
            .filter(|(_, held)| held.used < before)
            .map(|(id, _)| *id)
            .collect();
        for id in &unused {
            if let Some(held) = self.held.remove(id) {
                self.atlas.deallocate(held.place);
            }
        }
        !unused.is_empty()
    }

    /// Packs what is held into the next larger texture that takes it all.
    /// False at the largest.
    fn grow(&mut self) -> bool {
        let mut side = self.atlas.size().width * 2;
        while side <= LARGEST_SIDE {
            if self.repack(side) {
                return true;
            }
            side *= 2;
        }
        false
    }

    fn repack(&mut self, side: i32) -> bool {
        let mut atlas = AtlasAllocator::new(size2(side, side));
        let mut ids: Vec<u64> = self.held.keys().copied().collect();
        ids.sort_unstable();
        let mut held = HashMap::with_capacity(ids.len());
        for id in ids {
            let mut picture = self.held[&id];
            let Some(place) = atlas.allocate(size(picture.width, picture.height)) else {
                return false;
            };
            picture.place = place.id;
            held.insert(id, picture);
        }
        self.atlas = atlas;
        self.held = held;
        true
    }
}

fn size(width: u32, height: u32) -> guillotiere::Size {
    size2(
        i32::try_from(width).unwrap_or(i32::MAX),
        i32::try_from(height).unwrap_or(i32::MAX),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pictures(first: u64, sizes: &[(u32, u32)]) -> Vec<Wanted> {
        sizes
            .iter()
            .zip(first..)
            .map(|(&(width, height), id)| Wanted { id, width, height })
            .collect()
    }

    /// One presentation's pictures leave no gap for the wide background of
    /// the next, though the texture is mostly free.
    #[test]
    fn a_wide_picture_can_find_no_gap_among_others() {
        let mut held = Pictures::new();
        let first = pictures(
            1,
            &[
                (1799, 2048),
                (1784, 1462),
                (944, 1204),
                (1358, 2048),
                (1730, 2048),
            ],
        );
        let second = pictures(
            10,
            &[
                (1760, 992),
                (1760, 992),
                (1760, 992),
                (1760, 992),
                (4096, 2304),
            ],
        );
        assert!(held.take(&first));
        assert!(!held.has_room(&second));
        assert!(!held.take(&second));
        // Nor the next time: the others have kept their places.
        assert!(!held.take(&second));
        // Starting afresh, they all go in.
        assert!(Pictures::new().take(&second));
    }

    /// Pictures stay where they are while scenes keep drawing them, and
    /// give way once none has for a while.
    #[test]
    fn unused_pictures_give_way() {
        let mut held = Pictures::new();
        let large = pictures(1, &[(8000, 8000)]);
        let other = pictures(2, &[(8000, 8000)]);
        assert!(held.take(&large));
        assert!(!held.take(&other), "the first was drawn a scene ago");
        assert!(held.take(&[]));
        assert!(held.take(&[]));
        assert!(held.take(&other), "the first has not been drawn since");
    }

    /// A picture larger than the largest texture is never drawn.
    #[test]
    fn a_picture_too_large_is_left_out() {
        assert!(!Pictures::new().take(&pictures(1, &[(8193, 10)])));
    }
}
