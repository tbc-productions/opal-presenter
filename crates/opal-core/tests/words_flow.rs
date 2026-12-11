//! Words that don't fit flow onto more slides: the core lists the parts,
//! steps through them and keeps the song as written. The words are
//! made-up filler.

use std::path::PathBuf;
use std::sync::Arc;

use opal_api::{GetLiveState, LoadItem, NextSlide, PreviousSlide, SetDefaults};
use opal_core::CoreBuilder;
use opal_core::items::ItemSlides;
use opal_core::ports::TextFit;
use serde_json::json;

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "opal-words-flow-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |t| t.as_nanos())
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A text box that holds four lines: a longer slide is cut at its optional
/// breaks when they make every part four lines or fewer, otherwise into
/// even parts of at most four.
struct FourLines;

impl TextFit for FourLines {
    fn fits(&self, slides: &ItemSlides) -> Option<Vec<bool>> {
        Some(
            slides
                .slides
                .iter()
                .map(|s| s.primary.lines.len() <= 4)
                .collect(),
        )
    }

    fn flow(&self, slides: &ItemSlides) -> Option<Vec<Vec<usize>>> {
        Some(
            slides
                .slides
                .iter()
                .map(|slide| {
                    let count = slide.primary.lines.len();
                    if count <= 4 {
                        return Vec::new();
                    }
                    let breaks = &slide.primary.breaks;
                    let mut edges = vec![0];
                    edges.extend(breaks);
                    edges.push(count);
                    if !breaks.is_empty() && edges.windows(2).all(|p| p[1] - p[0] <= 4) {
                        return breaks.clone();
                    }
                    let parts = count.div_ceil(4);
                    (1..parts).map(|i| i * count / parts).collect()
                })
                .collect(),
        )
    }
}

const EIGHT: [&str; 8] = [
    "Paper boats along the river",
    "Carry lanterns through the reeds",
    "Morning finds the meadow singing",
    "Every field is sown with seeds",
    "Clouds are folding over hilltops",
    "Kettles hum on kitchen shelves",
    "Bicycles lean on the fences",
    "Gardens tidy up themselves",
];

fn song(dir: &TempDir) -> PathBuf {
    let path = dir.0.join("paper-boats.opal");
    let second: Vec<String> = (1..=8).map(|i| format!("ligne {i}")).collect();
    let v2 = json!([
        "Swallows trace the evening",
        "Harbour bells begin",
        "Window boxes full",
        {"break": "optional"},
        "Everyone has songs",
        "Kettles hum along",
        "Gardens sing"
    ]);
    let item = json!({
        "format": "opal-item", "version": 1,
        "id": "0193b6c2-6d1e-7c55-9a0e-5a5a5a5a0f10",
        "kind": "song", "title": "Paper Boats",
        "core": {}, "metadata": {},
        "content": {
            "language": "en",
            "sections": [
                {"id": "v1", "type": "verse", "slides": [EIGHT]},
                {"id": "v2", "type": "verse", "slides": [v2]},
                {"id": "c1", "type": "chorus", "slides": [["Sing along", "All the boats come home"]]}
            ],
            "translations": {"fr": {"v1": {"slides": [second]}}}
        },
        "styleFallbacks": {}, "assets": []
    });
    std::fs::write(&path, serde_json::to_vec_pretty(&item).unwrap()).unwrap();
    path
}

fn load(path: &std::path::Path, languages: Option<Vec<String>>) -> LoadItem {
    LoadItem {
        path: path.to_string_lossy().into_owned(),
        variation: None,
        languages,
    }
}

#[tokio::test]
async fn words_flow_onto_more_slides() {
    let dir = TempDir::new("parts");
    let path = song(&dir);
    let written = std::fs::read(&path).unwrap();
    let core = CoreBuilder::new().text_fit(Arc::new(FourLines)).spawn();
    core.dispatch(load(&path, None)).await.unwrap();
    let live = core.ask(GetLiveState {}).await.unwrap();
    // Eight lines: two parts of four. The second verse: at its break,
    // three and three.
    assert_eq!(
        live.slides,
        [
            EIGHT[..4].join("\n"),
            EIGHT[4..].join("\n"),
            "Swallows trace the evening\nHarbour bells begin\nWindow boxes full".into(),
            "Everyone has songs\nKettles hum along\nGardens sing".into(),
            "Sing along\nAll the boats come home".into(),
        ]
    );
    // Each section is still one, holding its parts.
    let sections: Vec<(String, usize, usize)> = live
        .item
        .unwrap()
        .sections
        .iter()
        .map(|s| (s.id.clone(), s.start, s.count))
        .collect();
    assert_eq!(
        sections,
        [
            ("v1".into(), 0, 2),
            ("v2".into(), 2, 2),
            ("c1".into(), 4, 1)
        ]
    );
    // Next and Previous step through the parts.
    core.dispatch(NextSlide {}).await.unwrap();
    assert_eq!(core.ask(GetLiveState {}).await.unwrap().index, Some(1));
    core.dispatch(NextSlide {}).await.unwrap();
    core.dispatch(NextSlide {}).await.unwrap();
    assert_eq!(core.ask(GetLiveState {}).await.unwrap().index, Some(3));
    core.dispatch(PreviousSlide {}).await.unwrap();
    assert_eq!(core.ask(GetLiveState {}).await.unwrap().index, Some(2));
    // The song as written is untouched.
    assert_eq!(std::fs::read(&path).unwrap(), written);
}

#[tokio::test]
async fn a_second_language_stays_with_its_lines() {
    let dir = TempDir::new("languages");
    let path = song(&dir);
    let core = CoreBuilder::new().text_fit(Arc::new(FourLines)).spawn();
    core.dispatch(load(&path, Some(vec!["en".into(), "fr".into()])))
        .await
        .unwrap();
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert!(
        live.slides[0].ends_with("ligne 1\nligne 2\nligne 3\nligne 4"),
        "{}",
        live.slides[0]
    );
    assert!(
        live.slides[1].ends_with("ligne 5\nligne 6\nligne 7\nligne 8"),
        "{}",
        live.slides[1]
    );
}

#[tokio::test]
async fn words_flow_again_when_shown_again() {
    let dir = TempDir::new("again");
    let path = song(&dir);
    let core = CoreBuilder::new().text_fit(Arc::new(FourLines)).spawn();
    core.dispatch(load(&path, None)).await.unwrap();
    core.dispatch(NextSlide {}).await.unwrap();
    // Capitals show the song again: it flows the same way, on the same
    // slide.
    core.dispatch(SetDefaults {
        song_capitals: Some(true),
        ..SetDefaults::default()
    })
    .await
    .unwrap();
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(live.slides.len(), 5);
    assert_eq!(live.index, Some(1));
}

#[tokio::test]
async fn without_a_measure_slides_stay_whole() {
    let dir = TempDir::new("whole");
    let path = song(&dir);
    let core = CoreBuilder::new().spawn();
    core.dispatch(load(&path, None)).await.unwrap();
    assert_eq!(core.ask(GetLiveState {}).await.unwrap().slides.len(), 3);
}

/// A box whose size changes with the outputs: as many lines fit as it
/// holds.
struct Room(std::sync::atomic::AtomicUsize);

impl TextFit for Room {
    fn fits(&self, _slides: &ItemSlides) -> Option<Vec<bool>> {
        None
    }

    fn flow(&self, slides: &ItemSlides) -> Option<Vec<Vec<usize>>> {
        let room = self.0.load(std::sync::atomic::Ordering::SeqCst);
        Some(
            slides
                .slides
                .iter()
                .map(|slide| {
                    let count = slide.primary.lines.len();
                    (1..count.div_ceil(room)).map(|i| i * room).collect()
                })
                .collect(),
        )
    }
}

#[tokio::test]
async fn words_flow_again_when_the_outputs_change() {
    let dir = TempDir::new("outputs");
    let path = song(&dir);
    let room = Arc::new(Room(std::sync::atomic::AtomicUsize::new(8)));
    let core = CoreBuilder::new().text_fit(room.clone()).spawn();
    core.dispatch(load(&path, None)).await.unwrap();
    assert_eq!(core.ask(GetLiveState {}).await.unwrap().slides.len(), 3);
    // A portrait screen opens: two lines a slide.
    room.0.store(2, std::sync::atomic::Ordering::SeqCst);
    core.outputs_changed().await.unwrap();
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(live.slides.len(), 4 + 3 + 1);
    assert_eq!(live.slides[0], EIGHT[..2].join("\n"));
}
