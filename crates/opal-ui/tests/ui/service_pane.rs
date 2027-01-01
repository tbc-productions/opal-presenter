//! Opening a service file brings the Service panel's tab forward, in a
//! workspace that has the panel open.

use std::time::{Duration, Instant};

use opal_api::{
    ApplyLayoutPreset, ClosePanel, GetServiceState, NewService, PanelId, SaveServiceAs, ShowPanel,
};
use opal_core::{CoreBuilder, CoreHandle};
use opal_docking::{Layout, panels};
use opal_ui::operator::Operator;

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

fn layout(runtime: &tokio::runtime::Runtime, core: &CoreHandle) -> Layout {
    let state = runtime.block_on(core.layout_state()).unwrap();
    serde_json::from_value(state.tree).unwrap()
}

/// Whether the Service panel's tab is the one in front.
fn in_front(layout: &Layout) -> bool {
    let service = opal_docking::PanelId::new(panels::SERVICE);
    layout
        .group_of(&service)
        .is_some_and(|group| *group.active() == service)
}

pub(super) fn opening_a_service_shows_its_pane_if_open() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let dir = std::env::temp_dir().join(format!("opal-ui-service-pane-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let core = CoreBuilder::new()
        .library_cache_dir(dir.join("cache"))
        .spawn_on(runtime.handle());
    let do_it = |command: opal_api::Command| runtime.block_on(core.dispatch(command)).unwrap();
    do_it(
        opal_api::CreateLibrary {
            path: dir.join("Library").to_string_lossy().into_owned(),
            name: "Church".into(),
        }
        .into(),
    );
    let new = |title: &str| NewService {
        title: Some(title.into()),
        date: None,
    };
    let file = dir.join("Sunday.opal-service");
    do_it(new("Sunday").into());
    do_it(
        SaveServiceAs {
            path: file.to_string_lossy().into_owned(),
            without_media: false,
        }
        .into(),
    );

    // The Live preset, which has the service and the songs in one group.
    do_it(
        ApplyLayoutPreset {
            preset: "live".into(),
        }
        .into(),
    );
    let show_songs = || ShowPanel {
        panel: PanelId::new(panels::SONGS),
    };
    do_it(show_songs().into());
    let operator =
        Operator::new(core.clone(), opal_docking::panels::default_layout(), None).unwrap();
    operator.show().unwrap();
    pump(300);
    assert!(!in_front(&layout(&runtime, &core)));

    operator.open_document(&file);
    let start = Instant::now();
    while !in_front(&layout(&runtime, &core)) {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "the Service panel never came forward"
        );
        pump(20);
    }

    // Closed, it stays closed, though the service opens.
    do_it(
        opal_api::SetPanelsLocked {
            locked: Some(false),
        }
        .into(),
    );
    do_it(
        ClosePanel {
            panel: PanelId::new(panels::SERVICE),
        }
        .into(),
    );
    do_it(new("Another").into());
    do_it(opal_api::DiscardServiceChanges {}.into());
    pump(300);
    operator.open_document(&file);
    pump(1000);
    let service = opal_docking::PanelId::new(panels::SERVICE);
    assert!(!layout(&runtime, &core).is_open(&service));
    let state = runtime.block_on(core.ask(GetServiceState {})).unwrap();
    assert_eq!(state.service.unwrap().title, "Sunday");

    drop(operator);
    let _ = std::fs::remove_dir_all(&dir);
}
