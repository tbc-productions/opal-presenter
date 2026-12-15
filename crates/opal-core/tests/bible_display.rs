//! How Bible passages are laid out: whole verses as they fit, chapter
//! numbers, the separators and names in references, a service entry's own
//! layout, and a Bible's details.

use std::path::PathBuf;
use std::sync::Arc;

use opal_api::{
    AddPassageToService, ApiError, CreateLibrary, Event, GetLiveState, GetPassage, GetServiceState,
    GoToEntry, ImportBible, ListBibles, NewService, ReferenceSeparators, SetBibleDetails,
    SetDefaults, SetServiceEntry, ShowPassage, VerseLayout,
};
use opal_core::CoreBuilder;
use opal_core::items::ItemSlides;
use opal_core::ports::TextFit;

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "opal-bible-display-{name}-{}-{}",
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

/// A text box that holds three lines: a slide fits when it has three or
/// fewer.
struct ThreeLines;

impl TextFit for ThreeLines {
    fn fits(&self, slides: &ItemSlides) -> Option<Vec<bool>> {
        Some(
            slides
                .slides
                .iter()
                .map(|slide| slide.primary.lines.len() <= 3)
                .collect(),
        )
    }
}

/// A core with a library holding a sample Bible (`smp`): John 3:13–18 and
/// 4:1–2.
async fn core_with_bible(name: &str) -> (opal_core::CoreHandle, TempDir, TempDir) {
    let dir = TempDir::new(name);
    let cache = TempDir::new(&format!("{name}-cache"));
    let core = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .library_watching(false, opal_library::watch::DEBOUNCE)
        .text_fit(Arc::new(ThreeLines))
        .spawn();
    core.dispatch(CreateLibrary {
        path: dir.0.join("Library").to_string_lossy().into_owned(),
        name: "Church".into(),
    })
    .await
    .unwrap();
    let file = dir.0.join("sample.xml");
    std::fs::write(
        &file,
        r#"<XMLBIBLE biblename="Sample">
          <INFORMATION><title>Sample Bible</title><identifier>SMP</identifier><rights>Public domain</rights></INFORMATION>
          <BIBLEBOOK bnumber="43" bname="Jean"><CHAPTER cnumber="3">
            <VERS vnumber="13">Thirteen.</VERS><VERS vnumber="14">Fourteen.</VERS>
            <VERS vnumber="15">Fifteen.</VERS><VERS vnumber="16">Sixteen.</VERS>
            <VERS vnumber="17">Seventeen.</VERS><VERS vnumber="18">Eighteen.</VERS>
          </CHAPTER><CHAPTER cnumber="4">
            <VERS vnumber="1">One.</VERS><VERS vnumber="2">Two.</VERS>
          </CHAPTER></BIBLEBOOK>
        </XMLBIBLE>"#,
    )
    .unwrap();
    core.dispatch(ImportBible {
        paths: vec![file.to_string_lossy().into_owned()],
        ..Default::default()
    })
    .await
    .unwrap();
    (core, dir, cache)
}

fn defaults() -> SetDefaults {
    SetDefaults {
        verse_numbers: None,
        verse_layout: None,
        verse_brackets: None,
        new_chapters_only: None,
        reference_separators: None,
        book_names: None,
        slides_advance: None,
        countdown_seconds: None,
        song_capitals: None,
        song_cover: None,
        song_footer: None,
        bible_footer: None,
        bible_reference: None,
        update_service_on_edit: None,
        service_name: None,
        service_day: None,
        service_time: None,
        service_folder: None,
        item_transition: None,
        item_transition_seconds: None,
        item_transition_direction: None,
    }
}

fn entry_change(entry: &str) -> SetServiceEntry {
    SetServiceEntry {
        entry: entry.to_owned(),
        notes: None,
        length: None,
        variation: None,
        title: None,
        advance: None,
        looped: None,
        theme: None,
        transition: None,
        transition_seconds: None,
        transition_direction: None,
        item_transition: None,
        item_transition_seconds: None,
        item_transition_direction: None,
        start: None,
        end: None,
        verse_layout: None,
        passage_reference: None,
        passage_bible: None,
        second_bible: None,
    }
}

async fn live_slides(core: &opal_core::CoreHandle) -> Vec<String> {
    core.ask(GetLiveState {}).await.unwrap().slides
}

#[tokio::test]
async fn whole_verses_fill_each_slide_and_new_chapters_are_numbered() {
    let (core, _dir, _cache) = core_with_bible("fit").await;
    core.dispatch(SetDefaults {
        verse_layout: Some(VerseLayout::VersePerLine),
        ..defaults()
    })
    .await
    .unwrap();
    core.dispatch(ShowPassage {
        bible: "smp".into(),
        reference: "John 3:14-4:2".into(),
        verse_layout: None,
        second_bible: None,
    })
    .await
    .unwrap();
    // Three verses fit a slide; none is split; the chapter shows where it
    // changes.
    assert_eq!(
        live_slides(&core).await,
        [
            "3:14 Fourteen.\n15 Fifteen.\n16 Sixteen.",
            "17 Seventeen.\n18 Eighteen.\n4:1 One.",
            "2 Two."
        ]
    );
    // Each slide's row goes by the chapter and verse it starts at.
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(live.item.unwrap().sections[0].tags, ["3:14", "3:17", "4:2"]);
    // With every verse numbered with its chapter.
    core.dispatch(SetDefaults {
        new_chapters_only: Some(false),
        ..defaults()
    })
    .await
    .unwrap();
    core.dispatch(ShowPassage {
        bible: "smp".into(),
        reference: "John 3:17-4:1".into(),
        verse_layout: Some(VerseLayout::VersePerLine),
        second_bible: None,
    })
    .await
    .unwrap();
    assert_eq!(
        live_slides(&core).await,
        ["3:17 Seventeen.\n3:18 Eighteen.\n4:1 One."]
    );
}

#[tokio::test]
async fn references_are_read_and_written_with_the_chosen_separators() {
    let (core, _dir, _cache) = core_with_bible("separators").await;
    let passage = |reference: &str| GetPassage {
        bible: "smp".into(),
        reference: reference.into(),
    };
    // The Bible's own book names by default, read as well as written.
    let found = core.ask(passage("Jean 3:16-end")).await.unwrap();
    assert_eq!(found.reference, "Jean 3:16–18");
    assert_eq!(found.verses.len(), 3);

    core.dispatch(SetDefaults {
        reference_separators: Some(ReferenceSeparators {
            verse: ",".into(),
            range: " - | bis ".into(),
            list: ".".into(),
            end: String::new(),
        }),
        book_names: Some(opal_api::BookNames::English),
        ..defaults()
    })
    .await
    .unwrap();
    let found = core.ask(passage("Joh 3,13 bis 14.16")).await.unwrap();
    assert_eq!(found.reference, "John 3,13-14.16");
    assert_eq!(found.verses.len(), 3);
    // Settings keep the separators tidied.
    let settings = core.ask(opal_api::GetSettings {}).await.unwrap();
    assert_eq!(settings.defaults.reference_separators.range, "-|bis");
    // A separator can't be a number, or the mark between books.
    for bad in ["1", ";"] {
        assert!(matches!(
            core.dispatch(SetDefaults {
                reference_separators: Some(ReferenceSeparators {
                    verse: bad.into(),
                    ..ReferenceSeparators::default()
                }),
                ..defaults()
            })
            .await,
            Err(ApiError::InvalidArguments { .. })
        ));
    }
    // The title of a passage shown live uses them too.
    core.dispatch(ShowPassage {
        bible: "smp".into(),
        reference: "John 3,17-4,1".into(),
        verse_layout: Some(VerseLayout::VersePerLine),
        second_bible: None,
    })
    .await
    .unwrap();
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(live.item.unwrap().title, "John 3,17-4,1 (SMP)");
    assert_eq!(live.slides, ["3,17 Seventeen.\n18 Eighteen.\n4,1 One."]);
}

#[tokio::test]
async fn a_passage_in_a_service_keeps_its_own_layout() {
    let (core, _dir, _cache) = core_with_bible("entry").await;
    core.dispatch(NewService {
        title: None,
        date: None,
    })
    .await
    .unwrap();
    core.dispatch(AddPassageToService {
        bible: "smp".into(),
        reference: "John 3:13-16".into(),
        verse_layout: None,
        second_bible: None,
        at: None,
    })
    .await
    .unwrap();
    let state = core.ask(GetServiceState {}).await.unwrap().service.unwrap();
    let entry = state.entries[0].id.clone();

    core.dispatch(SetServiceEntry {
        verse_layout: Some("continuous_whole_verses".into()),
        ..entry_change(&entry)
    })
    .await
    .unwrap();
    let state = core.ask(GetServiceState {}).await.unwrap().service.unwrap();
    let passage = state.entries[0].passage.clone().unwrap();
    assert_eq!(
        passage.verse_layout,
        Some(VerseLayout::ContinuousWholeVerses)
    );
    // The service's own list of its slides fits them the same way.
    let listed = core
        .ask(opal_api::GetEntrySlides {
            entry: entry.clone(),
        })
        .await
        .unwrap();
    assert_eq!(listed.slides.len(), 1);
    assert_eq!(listed.sections[0].tags, ["3:13"]);
    core.dispatch(GoToEntry {
        entry: entry.clone(),
    })
    .await
    .unwrap();
    // Run on as one paragraph, every verse fits on the one line.
    assert_eq!(
        live_slides(&core).await,
        ["13 Thirteen. 14 Fourteen. 15 Fifteen. 16 Sixteen."]
    );

    // Back to this computer's default: here, a verse a slide.
    core.dispatch(SetDefaults {
        verse_layout: Some(VerseLayout::VersePerSlide),
        ..defaults()
    })
    .await
    .unwrap();
    core.dispatch(SetServiceEntry {
        verse_layout: Some(String::new()),
        ..entry_change(&entry)
    })
    .await
    .unwrap();
    core.dispatch(GoToEntry {
        entry: entry.clone(),
    })
    .await
    .unwrap();
    assert_eq!(
        live_slides(&core).await,
        ["13 Thirteen.", "14 Fourteen.", "15 Fifteen.", "16 Sixteen."]
    );
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(
        live.item.unwrap().sections[0].tags,
        ["3:13", "3:14", "3:15", "3:16"]
    );
    assert!(matches!(
        core.dispatch(SetServiceEntry {
            verse_layout: Some("sideways".into()),
            ..entry_change(&entry)
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));
    // Only a passage has a verse layout.
    core.dispatch(opal_api::AddServiceHeading {
        title: "Readings".into(),
        at: None,
    })
    .await
    .unwrap();
    let state = core.ask(GetServiceState {}).await.unwrap().service.unwrap();
    assert!(matches!(
        core.dispatch(SetServiceEntry {
            verse_layout: Some("verse_per_line".into()),
            ..entry_change(&state.entries[1].id)
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));
}

#[tokio::test]
async fn a_bibles_details_can_be_changed() {
    let (core, _dir, _cache) = core_with_bible("details").await;
    let receipt = core
        .dispatch(SetBibleDetails {
            bible: "smp".into(),
            name: Some("Sample Translation".into()),
            abbreviation: Some("ST".into()),
            attribution: Some("© The Translators".into()),
            copyright: Some("Shown in church with permission".into()),
            language: Some("fr-CA".into()),
        })
        .await
        .unwrap();
    assert!(matches!(
        receipt.events.as_slice(),
        [Event::BibleChanged { id, name }] if id == "smp" && name == "Sample Translation"
    ));
    let bibles = core.ask(ListBibles {}).await.unwrap().bibles;
    assert_eq!(bibles[0].name, "Sample Translation");
    assert_eq!(bibles[0].abbreviation, "ST");
    assert_eq!(bibles[0].language.as_deref(), Some("fr-CA"));
    assert_eq!(bibles[0].attribution.as_deref(), Some("© The Translators"));
    assert_eq!(
        bibles[0].copyright.as_deref(),
        Some("Shown in church with permission")
    );
    // Passages read it again.
    core.dispatch(ShowPassage {
        bible: "smp".into(),
        reference: "John 3:16".into(),
        verse_layout: None,
        second_bible: None,
    })
    .await
    .unwrap();
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(live.item.unwrap().title, "Jean 3:16 (ST)");
    // Empty text clears the attribution; a Bible needs a name.
    core.dispatch(SetBibleDetails {
        bible: "smp".into(),
        name: None,
        abbreviation: None,
        attribution: Some(" ".into()),
        copyright: None,
        language: None,
    })
    .await
    .unwrap();
    let bibles = core.ask(ListBibles {}).await.unwrap().bibles;
    assert_eq!(bibles[0].attribution, None);
    for (bible, name) in [("smp", ""), ("none", "Other")] {
        assert!(matches!(
            core.dispatch(SetBibleDetails {
                bible: bible.into(),
                name: Some(name.into()),
                abbreviation: None,
                attribution: None,
                copyright: None,
                language: None,
            })
            .await,
            Err(ApiError::InvalidArguments { .. })
        ));
    }
}

/// Removing a Bible says which services use it first, then moves its file
/// to the library's trash.
#[tokio::test]
async fn a_bible_can_be_removed_after_seeing_what_uses_it() {
    let (core, dir, _cache) = core_with_bible("remove").await;
    let usage = core
        .ask(opal_api::GetBibleUsage {
            bible: "smp".into(),
        })
        .await
        .unwrap();
    assert_eq!(usage.services, []);

    core.dispatch(NewService {
        title: Some("Sunday".into()),
        date: None,
    })
    .await
    .unwrap();
    core.dispatch(AddPassageToService {
        bible: "smp".into(),
        reference: "John 3:16".into(),
        verse_layout: None,
        second_bible: None,
        at: None,
    })
    .await
    .unwrap();
    let usage = core
        .ask(opal_api::GetBibleUsage {
            bible: "smp".into(),
        })
        .await
        .unwrap();
    assert_eq!(usage.services.len(), 1);
    assert_eq!(usage.services[0].title, "Sunday");
    assert_eq!(usage.services[0].path, None);

    let receipt = core
        .dispatch(opal_api::RemoveBible {
            bible: "smp".into(),
        })
        .await
        .unwrap();
    assert!(matches!(
        receipt.events.as_slice(),
        [Event::BibleRemoved { id }] if id == "smp"
    ));
    assert_eq!(core.ask(ListBibles {}).await.unwrap().bibles, []);
    let library = dir.0.join("Library");
    assert!(!library.join("bibles/smp.opal-bible").exists());
    let trashed = std::fs::read_dir(library.join(".trash"))
        .unwrap()
        .filter_map(Result::ok)
        .any(|day| day.path().join("bibles/smp.opal-bible").is_file());
    assert!(trashed);
    // A Bible the library doesn't have can't be removed.
    assert!(
        core.dispatch(opal_api::RemoveBible {
            bible: "smp".into(),
        })
        .await
        .is_err()
    );
}

#[tokio::test]
async fn a_passage_in_preview_goes_live_as_it_shows() {
    let (core, _dir, _cache) = core_with_bible("preview").await;
    core.dispatch(opal_api::PreviewPassage {
        bible: "smp".into(),
        reference: "John 3:13, 15-16".into(),
        verse_layout: Some(VerseLayout::VersePerLine),
        second_bible: None,
    })
    .await
    .unwrap();
    let preview = core.ask(opal_api::GetPreviewState {}).await.unwrap();
    // A gap in the verses starts a slide.
    assert_eq!(preview.slides, ["13 Thirteen.", "15 Fifteen.\n16 Sixteen."]);
    // The verse numbers are raised: the lists show them so.
    assert_eq!(preview.raised, [vec![[0, 2]], vec![[0, 2], [12, 14]]]);
    // The audience sees nothing yet.
    assert_eq!(live_slides(&core).await, Vec::<String>::new());
    core.dispatch(opal_api::GoLive {}).await.unwrap();
    assert_eq!(
        live_slides(&core).await,
        ["13 Thirteen.", "15 Fifteen.\n16 Sixteen."]
    );
}
