//! The core actor, through its public handle.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use opal_api::{
    ApiError, Blank, Envelope, Event, EventRecord, GetLiveState, GoToSlide, ListCommands,
    LiveState, LoadSlides, NextSlide, OutputId, PreviousSlide, Receipt, Scope, Screenshot,
    TakeScreenshot, Unblank, Undo,
};
use opal_core::CoreBuilder;
use opal_core::ports::{BoxFuture, OutputPort};
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;

fn slides(count: usize) -> LoadSlides {
    LoadSlides {
        slides: (0..count).map(|i| format!("Slide {i}")).collect(),
    }
}

/// Applies events to a copy of the live state, the way a subscriber would.
#[derive(Debug, Default, PartialEq)]
struct Mirror {
    revision: u64,
    count: usize,
    index: Option<usize>,
    text: Option<String>,
    blanked: bool,
}

impl Mirror {
    #[allow(clippy::too_many_lines, reason = "one arm for each event")]
    fn apply(&mut self, record: &EventRecord) {
        assert!(
            record.revision >= self.revision,
            "revision went backwards: {} after {}",
            record.revision,
            self.revision
        );
        self.revision = record.revision;
        match &record.event {
            Event::SlidesReplaced { count } => self.count = *count,
            Event::LiveSlideChanged { index, text, .. } => {
                self.index = *index;
                self.text.clone_from(text);
            }
            Event::BlankChanged { blank } => self.blanked = blank.is_some(),
            Event::HistoryChanged { .. }
            | Event::LayoutChanged { .. }
            | Event::OutputMonitorChanged { .. }
            | Event::OutputRemoved { .. }
            | Event::EditorChanged { .. }
            | Event::LibraryOpened { .. }
            | Event::LibraryItemAdded { .. }
            | Event::LibraryItemChanged { .. }
            | Event::LibraryItemRemoved { .. }
            | Event::LibraryConflictFound { .. }
            | Event::LibraryConflictResolved { .. }
            | Event::LibraryFileUnreadable { .. }
            | Event::LibraryAssetAdded { .. }
            | Event::LibraryReindexed { .. }
            | Event::LibraryPackExported { .. }
            | Event::LibraryPackImported { .. }
            | Event::LibraryImported { .. }
            | Event::LibraryThemesChanged { .. }
            | Event::LibraryFoldersChanged { .. }
            | Event::LibraryFiltersChanged { .. }
            | Event::LibraryLanguagesChanged { .. }
            | Event::CcliLicenceChanged { .. }
            | Event::LogoChanged { .. }
            | Event::ReopenChanged { .. }
            | Event::PresentationImportChanged { .. }
            | Event::LibrariesChanged {}
            | Event::PluginsChanged {}
            | Event::PluginNotice { .. }
            | Event::ContributorNameChanged { .. }
            | Event::LayoutPresetsChanged { .. }
            | Event::LibraryMoveProgress { .. }
            | Event::LibraryImportProgress { .. }
            | Event::EntriesExpanded { .. }
            | Event::GeneralSettingsChanged { .. }
            | Event::LanguageModelChanged { .. }
            | Event::LanguageModelStatusChanged { .. }
            | Event::SpellingChanged { .. }
            | Event::SpellingWordAccepted { .. }
            | Event::BibleChoiceChanged { .. }
            | Event::PanelsLockedChanged { .. }
            | Event::RemoteControlChanged { .. }
            | Event::KeepPointerOffChanged { .. }
            | Event::SectionNumberingChanged { .. }
            | Event::ServiceTimesChanged { .. }
            | Event::EditorSplitsChanged { .. }
            | Event::ThemeShapesChanged { .. }
            | Event::ShortcutsChanged { .. }
            | Event::SectionColoursChanged { .. }
            | Event::UsageTrackingChanged { .. }
            | Event::AppearanceChanged { .. }
            | Event::ThemeLevelChanged { .. }
            | Event::ChordsChanged { .. }
            | Event::EditorRequested { .. }
            | Event::PaletteOpened { .. }
            | Event::HistoryShown { .. }
            | Event::SharedChangesCounted { .. }
            | Event::SharedChangesShown { .. }
            | Event::ItemsCopied { .. }
            | Event::LiveBehaviourChanged { .. }
            | Event::PresentationSettingsChanged { .. }
            | Event::PreviewChanged { .. }
            | Event::SetupFinished {}
            | Event::TourStarted { .. }
            | Event::TourEnded { .. }
            | Event::McpTokenCreated { .. }
            | Event::McpAccessChanged {}
            | Event::ObsSettingsChanged {}
            | Event::NdiSettingsChanged { .. }
            | Event::NdiStreamChanged { .. }
            | Event::ScreensIdentified { .. }
            | Event::TrackChanged { .. }
            | Event::MediaControlled { .. }
            | Event::PreviewMediaControlled { .. }
            | Event::SoundOutputChanged { .. }
            | Event::DefaultsChanged { .. }
            | Event::LibraryColumnsChanged { .. }
            | Event::LibraryViewChanged { .. }
            | Event::AdvanceChanged { .. }
            | Event::SlideNotesShown { .. }
            | Event::LoopChanged { .. }
            | Event::AlertChanged { .. }
            | Event::AlertsChanged { .. }
            | Event::AlertStyleChanged { .. }
            | Event::BibleAdded { .. }
            | Event::BibleChanged { .. }
            | Event::BibleRemoved { .. }
            | Event::OutputSettingsChanged { .. }
            | Event::ServiceChanged { .. }
            | Event::LiveEntryChanged { .. } => {}
        }
    }

    fn matches(&self, live: &LiveState) -> bool {
        self.revision == live.revision
            && self.count == live.slides.len()
            && self.index == live.index
            && self.text == live.index.map(|i| live.slides[i].clone())
            && self.blanked == live.blank.is_some()
    }
}

#[tokio::test]
async fn dispatches_and_answers_queries() {
    let core = CoreBuilder::new().spawn();
    let receipt = core.dispatch(slides(3)).await.unwrap();
    assert_eq!(receipt.revision, 1);
    assert!(receipt.changed());

    core.dispatch(NextSlide {}).await.unwrap();
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(live.index, Some(1));
    assert_eq!(live.revision, 2);

    assert_eq!(
        core.dispatch(GoToSlide { index: 9 }).await,
        Err(ApiError::SlideOutOfRange { index: 9, count: 3 })
    );
}

#[tokio::test]
async fn broadcasts_events_with_their_revision() {
    let core = CoreBuilder::new().spawn();
    let mut events = core.subscribe();
    core.dispatch(slides(2)).await.unwrap();
    core.dispatch(NextSlide {}).await.unwrap();
    // No change, so no event.
    core.dispatch(NextSlide {}).await.unwrap();
    core.dispatch(Blank::default()).await.unwrap();

    let mut received = Vec::new();
    while let Ok(record) = events.try_recv() {
        received.push((record.revision, record.event));
    }
    let revisions: Vec<u64> = received.iter().map(|(revision, _)| *revision).collect();
    assert_eq!(revisions, [1, 1, 1, 2, 3]);
    assert!(matches!(received[0].1, Event::SlidesReplaced { count: 2 }));
    assert!(matches!(
        received[3].1,
        Event::LiveSlideChanged { index: Some(1), .. }
    ));
    assert!(matches!(
        received[4].1,
        Event::BlankChanged { blank: Some(_) }
    ));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_dispatch_from_many_handles_stays_consistent() {
    const TASKS: usize = 8;
    const STEPS: usize = 100;

    let core = CoreBuilder::new().event_capacity(8192).spawn();
    let mut events = core.subscribe();
    core.dispatch(slides(TASKS * STEPS + 1)).await.unwrap();

    let tasks: Vec<_> = (0..TASKS)
        .map(|_| {
            let core = core.clone();
            tokio::spawn(async move {
                let mut revisions = Vec::new();
                for _ in 0..STEPS {
                    let receipt = core.dispatch(NextSlide {}).await.unwrap();
                    revisions.push(receipt.revision);
                }
                revisions
            })
        })
        .collect();
    let mut all_revisions = BTreeSet::new();
    for task in tasks {
        for revision in task.await.unwrap() {
            assert!(
                all_revisions.insert(revision),
                "revision {revision} seen twice"
            );
        }
    }

    // Every step was applied exactly once, each with its own revision.
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(live.index, Some(TASKS * STEPS));
    assert_eq!(live.revision, 1 + (TASKS * STEPS) as u64);
    assert_eq!(all_revisions, (2..=live.revision).collect());

    // A subscriber saw every change, in order, and ends up agreeing.
    let mut mirror = Mirror::default();
    let mut last_index = None;
    while let Ok(record) = events.try_recv() {
        mirror.apply(&record);
        if let Event::LiveSlideChanged { index, .. } = record.event {
            if let (Some(last), Some(index)) = (last_index, index) {
                assert_eq!(index, last + 1, "slides went out of order");
            }
            last_index = index;
        }
    }
    assert!(mirror.matches(&live), "{mirror:?} != {live:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn mixed_concurrent_commands_match_the_event_stream() {
    let core = CoreBuilder::new().event_capacity(16_384).spawn();
    let mut events = core.subscribe();
    core.dispatch(slides(20)).await.unwrap();

    let tasks: Vec<_> = (0..6)
        .map(|task| {
            let core = core.clone();
            tokio::spawn(async move {
                for step in 0..200_usize {
                    let result = match (task + step) % 6 {
                        0 => core.dispatch(NextSlide {}).await,
                        1 => core.dispatch(PreviousSlide {}).await,
                        2 => core.dispatch(GoToSlide { index: step % 25 }).await,
                        3 => core.dispatch(Blank::default()).await,
                        4 => core.dispatch(Unblank {}).await,
                        _ => core.ask(GetLiveState {}).await.map(|live| Receipt {
                            revision: live.revision,
                            events: Vec::new(),
                        }),
                    };
                    match result {
                        Ok(_) | Err(ApiError::SlideOutOfRange { .. }) => {}
                        Err(other) => panic!("unexpected error: {other}"),
                    }
                }
            })
        })
        .collect();
    for task in tasks {
        task.await.unwrap();
    }

    let live = core.ask(GetLiveState {}).await.unwrap();
    let mut mirror = Mirror::default();
    while let Ok(record) = events.try_recv() {
        mirror.apply(&record);
    }
    assert!(mirror.matches(&live), "{mirror:?} != {live:?}");
}

#[tokio::test]
async fn undo_goes_through_the_actor() {
    let core = CoreBuilder::new().spawn();
    core.dispatch(slides(2)).await.unwrap();
    core.dispatch(slides(5)).await.unwrap();
    core.dispatch(Undo {}).await.unwrap();
    assert_eq!(core.ask(GetLiveState {}).await.unwrap().slides.len(), 2);
}

#[tokio::test]
async fn lists_every_command() {
    let core = CoreBuilder::new().spawn();
    let list = core.ask(ListCommands {}).await.unwrap();
    assert_eq!(list, opal_api::registry().command_list());
}

#[tokio::test]
async fn calls_by_id_with_json_and_checks_scope() {
    let core = CoreBuilder::new().spawn();

    let result = core
        .call(
            "live.load_slides",
            json!({ "slides": ["a", "b"] }),
            Scope::Edit,
        )
        .await
        .unwrap();
    assert_eq!(result["revision"], 1);
    assert_eq!(
        result["events"][0],
        json!({ "type": "slides_replaced", "count": 2 })
    );

    let result = core
        .call("live.next_slide", serde_json::Value::Null, Scope::Control)
        .await
        .unwrap();
    assert_eq!(result["events"][0]["index"], 1);

    let result = core
        .call("live.state", json!({}), Scope::Read)
        .await
        .unwrap();
    assert_eq!(result["index"], 1);
    assert_eq!(result["slides"], json!(["a", "b"]));

    assert_eq!(
        core.call("live.next_slide", json!({}), Scope::Read).await,
        Err(ApiError::PermissionDenied {
            command: "live.next_slide".into(),
            required: Scope::Control,
        })
    );
    let envelope: Envelope<serde_json::Value> = core
        .call("live.go_to_slide", json!({}), Scope::Edit)
        .await
        .into();
    let wire = serde_json::to_value(envelope).unwrap();
    assert_eq!(wire["status"], "error");
    assert_eq!(wire["error"]["code"], "invalid_arguments");
}

struct FakeOutputs {
    delay: Duration,
    calls: AtomicUsize,
}

impl OutputPort for FakeOutputs {
    fn screenshot(&self, output: Option<OutputId>) -> BoxFuture<'_, Result<Screenshot, ApiError>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            tokio::time::sleep(self.delay).await;
            match output {
                None => Ok(Screenshot {
                    output: OutputId::new("main"),
                    width: 2,
                    height: 1,
                    png: vec![1, 2, 3],
                }),
                Some(output) => Err(ApiError::OutputNotFound { output }),
            }
        })
    }
}

#[tokio::test]
async fn screenshots_come_from_the_output_port() {
    let port = Arc::new(FakeOutputs {
        delay: Duration::ZERO,
        calls: AtomicUsize::new(0),
    });
    let core = CoreBuilder::new().output_port(port.clone()).spawn();

    let shot = core.ask(TakeScreenshot { output: None }).await.unwrap();
    assert_eq!(shot.output, OutputId::new("main"));
    assert_eq!(shot.png, [1, 2, 3]);

    let missing = OutputId::new("stage");
    assert_eq!(
        core.ask(TakeScreenshot {
            output: Some(missing.clone())
        })
        .await,
        Err(ApiError::OutputNotFound { output: missing })
    );
    assert_eq!(port.calls.load(Ordering::SeqCst), 2);

    let result = core
        .call("output.screenshot", json!({}), Scope::Read)
        .await
        .unwrap();
    assert_eq!(result["png"], "AQID");
}

#[tokio::test]
async fn without_outputs_screenshots_are_unavailable() {
    let core = CoreBuilder::new().spawn();
    assert_eq!(
        core.ask(TakeScreenshot::default()).await,
        Err(ApiError::OutputUnavailable)
    );
}

#[tokio::test]
async fn slow_screenshots_time_out_without_holding_up_the_live_output() {
    let port = Arc::new(FakeOutputs {
        delay: Duration::from_secs(30),
        calls: AtomicUsize::new(0),
    });
    let core = CoreBuilder::new()
        .output_port(port)
        .screenshot_timeout(Duration::from_millis(200))
        .spawn();
    core.dispatch(slides(3)).await.unwrap();

    let capture = tokio::spawn({
        let core = core.clone();
        async move { core.ask(TakeScreenshot::default()).await }
    });
    // While the output is busy, the operator can still move on.
    core.dispatch(NextSlide {}).await.unwrap();
    core.dispatch(NextSlide {}).await.unwrap();
    assert!(!capture.is_finished());
    assert_eq!(core.ask(GetLiveState {}).await.unwrap().index, Some(2));

    assert_eq!(capture.await.unwrap(), Err(ApiError::OutputTimedOut));
}

#[tokio::test]
async fn stops_when_every_handle_is_dropped() {
    let core = CoreBuilder::new().spawn();
    let mut events = core.subscribe();
    let other = core.clone();
    drop(core);
    other.dispatch(slides(1)).await.unwrap();
    drop(other);

    // Drain the events from the load, then the channel closes because the
    // actor, the last sender, has finished.
    loop {
        match events.recv().await {
            Ok(_) => {}
            Err(RecvError::Closed) => break,
            Err(RecvError::Lagged(_)) => unreachable!(),
        }
    }
}

#[test]
fn blocking_dispatch_works_from_plain_threads() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let core = CoreBuilder::new().spawn_on(runtime.handle());

    let threads: Vec<_> = (0..4)
        .map(|_| {
            let core = core.clone();
            std::thread::spawn(move || {
                for _ in 0..25 {
                    // Loading always changes something, so each one is a
                    // revision of its own.
                    core.blocking_dispatch(slides(2)).unwrap();
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    let receipt = core.blocking_dispatch(Blank::default()).unwrap();
    assert_eq!(receipt.revision, 101);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loads_an_item_file_by_id_with_json_arguments() {
    let core = CoreBuilder::new().spawn();
    let path = format!(
        "{}/../../schemas/examples/be-thou-my-vision.opal",
        env!("CARGO_MANIFEST_DIR")
    );
    let items = core.live_item();
    let receipt = core
        .call(
            "live.load_item",
            json!({ "path": path, "variation": "low" }),
            Scope::Edit,
        )
        .await
        .unwrap();
    assert_eq!(receipt["revision"], 1);
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(live.slides.len(), 6, "v1 (two slides), v2, v1 again, ref");
    assert_eq!(
        live.item.as_ref().unwrap().variation.as_deref(),
        Some("low")
    );
    let shown = items.borrow().clone().unwrap();
    let first = shown.slide(0, &live.slides[0]).unwrap();
    // The low variation is in B flat: chords are respelled for it.
    assert_eq!(
        first.primary.lines[0],
        opal_model::Line::Text("[Bb]Be Thou my [Eb]vision, O [Bb]Lord of my heart".into())
    );

    // A missing file is explained and changes nothing.
    let missing = core
        .call(
            "live.load_item",
            json!({ "path": "/no/such/song.opal" }),
            Scope::Edit,
        )
        .await;
    assert!(
        matches!(missing, Err(ApiError::ItemUnreadable { .. })),
        "{missing:?}"
    );
    // So does a scope that may only control the live output.
    assert!(matches!(
        core.call("live.load_item", json!({ "path": path }), Scope::Control)
            .await,
        Err(ApiError::PermissionDenied { .. })
    ));
    assert_eq!(core.ask(GetLiveState {}).await.unwrap().revision, 1);
}

#[tokio::test]
async fn keeps_a_copy_of_the_logo_beside_the_settings() {
    use opal_api::{GetSettings, SetLogo};

    let dir = std::env::temp_dir().join(format!("opal-core-logo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let settings = dir.join("config").join("settings.json");
    let picture = dir.join("church.png");
    let png = b"\x89PNG\r\n\x1a\n not really, but it starts like one".to_vec();
    std::fs::write(&picture, &png).unwrap();

    let core = CoreBuilder::new().settings_file(&settings).spawn();
    assert!(core.live_logo().borrow().is_none());
    let receipt = core
        .dispatch(SetLogo {
            path: Some(picture.to_string_lossy().into_owned()),
            name: None,
        })
        .await
        .unwrap();
    assert!(matches!(
        receipt.events.as_slice(),
        [Event::LogoChanged { logo: Some(_) }]
    ));
    assert_eq!(
        core.live_logo().borrow().as_ref().map(|l| l.bytes.to_vec()),
        Some(png.clone())
    );

    // The picture can go; a new start still has the logo.
    std::fs::remove_file(&picture).unwrap();
    drop(core);
    let core = CoreBuilder::new().settings_file(&settings).spawn();
    let shown = core.ask(GetSettings {}).await.unwrap();
    assert_eq!(shown.logo, Some(picture.to_string_lossy().into_owned()));
    assert_eq!(
        core.live_logo().borrow().as_ref().map(|l| l.bytes.to_vec()),
        Some(png)
    );

    // Clearing it removes the copy.
    core.dispatch(SetLogo {
        path: None,
        name: None,
    })
    .await
    .unwrap();
    assert!(core.live_logo().borrow().is_none());
    assert!(!dir.join("config").join("logo").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn jumps_to_sections_by_key() {
    use opal_api::{GoToSection, LoadItem};

    let core = CoreBuilder::new().spawn();
    let path = format!(
        "{}/../../schemas/examples/amazing-grace.opal",
        env!("CARGO_MANIFEST_DIR")
    );
    // Verse 1 (two slides), verse 2, verse 1 again.
    core.dispatch(LoadItem {
        path,
        variation: Some("youth".into()),
        languages: None,
    })
    .await
    .unwrap();
    let live = core.ask(GetLiveState {}).await.unwrap();
    let sections = live.item.unwrap().sections;
    let keys: Vec<(&str, usize, usize)> = sections
        .iter()
        .map(|s| (s.key.as_str(), s.start, s.count))
        .collect();
    assert_eq!(keys, [("V1", 0, 2), ("V2", 2, 1), ("V1", 3, 2)]);
    assert_eq!(sections[0].kind, "verse");

    let at =
        |core: opal_core::CoreHandle| async move { core.ask(GetLiveState {}).await.unwrap().index };
    core.dispatch(GoToSection { key: "2".into() })
        .await
        .unwrap();
    assert_eq!(at(core.clone()).await, Some(2));
    // From verse 2, verse 1 is its repeat.
    core.dispatch(GoToSection { key: "v1".into() })
        .await
        .unwrap();
    assert_eq!(at(core.clone()).await, Some(3));
    assert!(matches!(
        core.dispatch(GoToSection { key: "C".into() }).await,
        Err(ApiError::InvalidArguments { .. })
    ));

    core.dispatch(slides(2)).await.unwrap();
    assert!(matches!(
        core.dispatch(GoToSection { key: "V1".into() }).await,
        Err(ApiError::InvalidArguments { .. })
    ));
}

/// Waits up to five seconds for an event that `wanted` accepts.
async fn wait_for_event(
    events: &mut tokio::sync::broadcast::Receiver<EventRecord>,
    wanted: impl Fn(&Event) -> bool,
) -> Event {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let record = events.recv().await.unwrap();
            if wanted(&record.event) {
                return record.event;
            }
        }
    })
    .await
    .expect("the event should arrive")
}

#[tokio::test]
async fn moves_on_by_itself_and_loops() {
    use opal_api::{AutoAdvance, SetAdvance};

    let core = CoreBuilder::new().spawn();
    core.dispatch(slides(3)).await.unwrap();
    let mut events = core.subscribe();
    core.dispatch(SetAdvance {
        seconds: Some(0.5),
        looped: true,
    })
    .await
    .unwrap();
    assert_eq!(
        core.ask(GetLiveState {}).await.unwrap().advance,
        Some(AutoAdvance {
            seconds: 0.5,
            looped: true
        })
    );
    // 1, 2, then round to 0.
    for expected in [1, 2, 0] {
        let event =
            wait_for_event(&mut events, |e| matches!(e, Event::LiveSlideChanged { .. })).await;
        assert!(
            matches!(event, Event::LiveSlideChanged { index: Some(i), .. } if i == expected),
            "{event:?}"
        );
    }

    // Without looping it stops on the last slide.
    core.dispatch(SetAdvance {
        seconds: Some(0.5),
        looped: false,
    })
    .await
    .unwrap();
    wait_for_event(&mut events, |e| {
        matches!(e, Event::AdvanceChanged { advance: None })
    })
    .await;
    assert_eq!(core.ask(GetLiveState {}).await.unwrap().index, Some(2));

    // Out of range, and loading other slides stops it.
    assert!(matches!(
        core.dispatch(SetAdvance {
            seconds: Some(0.1),
            looped: false
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));
    core.dispatch(SetAdvance {
        seconds: Some(60.0),
        looped: false,
    })
    .await
    .unwrap();
    core.dispatch(slides(2)).await.unwrap();
    assert_eq!(core.ask(GetLiveState {}).await.unwrap().advance, None);
}

#[tokio::test]
async fn waits_while_blanked() {
    use opal_api::SetAdvance;

    let core = CoreBuilder::new().spawn();
    core.dispatch(slides(3)).await.unwrap();
    core.dispatch(Blank::default()).await.unwrap();
    core.dispatch(SetAdvance {
        seconds: Some(0.5),
        looped: true,
    })
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(900)).await;
    assert_eq!(core.ask(GetLiveState {}).await.unwrap().index, Some(0));
    let mut events = core.subscribe();
    core.dispatch(Unblank {}).await.unwrap();
    wait_for_event(&mut events, |e| {
        matches!(e, Event::LiveSlideChanged { index: Some(1), .. })
    })
    .await;
}

#[tokio::test]
async fn an_alert_hides_by_itself() {
    use opal_api::ShowAlert;

    let core = CoreBuilder::new().spawn();
    assert!(matches!(
        core.dispatch(ShowAlert {
            text: "  ".into(),
            seconds: None,
            alert: None,
            value: None,
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));
    let mut events = core.subscribe();
    core.dispatch(ShowAlert {
        text: "Car with lights on".into(),
        seconds: Some(1.0),
        alert: None,
        value: None,
    })
    .await
    .unwrap();
    assert_eq!(
        core.ask(GetLiveState {}).await.unwrap().alert.as_deref(),
        Some("Car with lights on")
    );
    wait_for_event(&mut events, |e| {
        matches!(e, Event::AlertChanged { alert: None, .. })
    })
    .await;
    assert_eq!(core.ask(GetLiveState {}).await.unwrap().alert, None);
}

#[tokio::test]
async fn alert_styles_that_cant_be_used_are_refused() {
    use opal_api::SetAlertStyle;

    let core = CoreBuilder::new().spawn();
    // Colours and opacities that can't be used are refused.
    let unchanged = || SetAlertStyle {
        position: None,
        text_colour: None,
        background: None,
        background_opacity: None,
        font: None,
        size: None,
        scroll: None,
        repeat: None,
        seconds: None,
    };
    for wrong in [
        SetAlertStyle {
            text_colour: Some("red".into()),
            ..unchanged()
        },
        SetAlertStyle {
            background_opacity: Some(120.0),
            ..unchanged()
        },
    ] {
        assert!(matches!(
            core.dispatch(wrong).await,
            Err(ApiError::InvalidArguments { .. })
        ));
    }
}

#[tokio::test]
async fn saved_alerts_show_with_their_placeholder_filled_in() {
    use opal_api::{
        AlertPosition, DeleteAlert, GetSettings, HideAlert, ListAlerts, SaveAlert, SetAlertStyle,
        ShowAlert,
    };

    let core = CoreBuilder::new().spawn();
    core.dispatch(SaveAlert {
        alert: None,
        text: "Parents of <> to the nursery".into(),
    })
    .await
    .unwrap();
    core.dispatch(SaveAlert {
        alert: None,
        text: "Car with its lights on".into(),
    })
    .await
    .unwrap();
    let saved = core.ask(ListAlerts {}).await.unwrap().alerts;
    assert_eq!(saved.len(), 2);
    let nursery = saved[0].id.clone();
    assert!(saved[0].has_placeholder());

    // Changing one keeps its id.
    core.dispatch(SaveAlert {
        alert: Some(nursery.clone()),
        text: "Parents of <> to the crèche".into(),
    })
    .await
    .unwrap();
    assert_eq!(
        core.ask(ListAlerts {}).await.unwrap().alerts[0].text,
        "Parents of <> to the crèche"
    );

    // A placeholder needs its value.
    let show = |value: Option<&str>| ShowAlert {
        text: String::new(),
        seconds: None,
        alert: Some(nursery.clone()),
        value: value.map(str::to_owned),
    };
    assert!(matches!(
        core.dispatch(show(None)).await,
        Err(ApiError::InvalidArguments { .. })
    ));
    core.dispatch(SetAlertStyle {
        position: Some(AlertPosition::Top),
        text_colour: None,
        background: Some("#660000".into()),
        background_opacity: Some(50.0),
        font: None,
        size: None,
        scroll: Some(true),
        repeat: Some(2),
        seconds: None,
    })
    .await
    .unwrap();
    core.dispatch(show(Some("42"))).await.unwrap();
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(live.alert.as_deref(), Some("Parents of 42 to the crèche"));
    let shown = live.alert_shown.unwrap();
    assert_eq!(shown.style.position, AlertPosition::Top);
    assert_eq!(shown.style.background, "#660000");
    assert!((shown.style.background_opacity - 50.0).abs() < f64::EPSILON);
    assert_eq!(shown.passes, 2);
    assert!(shown.pass_seconds.is_some());

    // A second alert waits for the scrolling one, and hiding drops both.
    core.dispatch(ShowAlert {
        text: "Car with its lights on".into(),
        seconds: None,
        alert: None,
        value: None,
    })
    .await
    .unwrap();
    assert_eq!(
        core.ask(GetLiveState {}).await.unwrap().alerts_waiting,
        ["Car with its lights on"]
    );
    core.dispatch(HideAlert {}).await.unwrap();
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert!(live.alert.is_none() && live.alerts_waiting.is_empty());

    core.dispatch(DeleteAlert { alert: nursery }).await.unwrap();
    let settings = core.ask(GetSettings {}).await.unwrap();
    assert_eq!(settings.alerts.len(), 1);
    assert!(settings.alert_style.scroll);
}
