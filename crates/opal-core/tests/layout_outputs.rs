//! The panel layout and output placement, which the core owns like the
//! slides.

use std::collections::HashMap;
use std::sync::Arc;

use opal_api::{
    ApiError, ClosePanel, DockEdge, DockTarget, Event, GetLayout, ListOutputs, Monitor, MovePanel,
    OutputId, OutputState, PanelId, ResetLayout, ResizeSplit, RestoreLayout, Scope, Screenshot,
    SetOutputMonitor, SetPanelsLocked, ShowPanel,
};
use opal_core::ports::{BoxFuture, OutputPort, OutputReport};
use opal_core::{CoreBuilder, CoreHandle};
use serde_json::json;

fn panel(id: &str) -> PanelId {
    PanelId::new(id)
}

/// A core with its panels unlocked (they start locked), so they can be
/// closed and moved.
async fn unlocked(builder: CoreBuilder) -> CoreHandle {
    let core = builder.spawn();
    core.dispatch(SetPanelsLocked {
        locked: Some(false),
    })
    .await
    .unwrap();
    core
}

#[tokio::test]
async fn starts_with_the_default_layout() {
    let core = CoreBuilder::new().spawn();
    let layout = core.ask(GetLayout {}).await.unwrap();
    assert_eq!(layout.revision, 0);
    assert_eq!(layout.closed, Vec::<PanelId>::new());
    let mut open: Vec<_> = layout
        .groups
        .iter()
        .flat_map(|g| g.panels.clone())
        .collect();
    open.sort();
    let mut all = layout.panels.clone();
    all.sort();
    assert_eq!(open, all, "every panel starts open");
    assert_ne!(layout.splits.len(), 0);
}

#[tokio::test]
async fn closing_and_showing_panels_announce_the_layout() {
    let core = unlocked(CoreBuilder::new()).await;
    let mut events = core.subscribe();

    let receipt = core
        .dispatch(ClosePanel {
            panel: panel("songs"),
        })
        .await
        .unwrap();
    assert_eq!(receipt.revision, 2);
    let Event::LayoutChanged { tree } = &receipt.events[0] else {
        panic!("expected a layout change, got {:?}", receipt.events);
    };
    assert_eq!(events.recv().await.unwrap().revision, 2);

    let layout = core.ask(GetLayout {}).await.unwrap();
    assert_eq!(layout.closed, [panel("songs")]);
    assert_eq!(&layout.tree, tree, "the event carries the new tree");

    // Closing it again changes nothing, so a stray click shows no error.
    let receipt = core
        .dispatch(ClosePanel {
            panel: panel("songs"),
        })
        .await
        .unwrap();
    assert!(!receipt.changed());

    core.dispatch(ShowPanel {
        panel: panel("songs"),
    })
    .await
    .unwrap();
    let layout = core.ask(GetLayout {}).await.unwrap();
    assert_eq!(layout.closed, Vec::<PanelId>::new());
    let group = layout
        .groups
        .iter()
        .find(|g| g.panels.contains(&panel("songs")))
        .unwrap();
    assert_eq!(
        group.active,
        panel("songs"),
        "showing brings the tab forward"
    );
}

#[tokio::test]
async fn moves_panels_and_resizes_splits() {
    let core = unlocked(CoreBuilder::new()).await;
    core.dispatch(MovePanel {
        panel: panel("live"),
        target: DockTarget::Window {
            edge: DockEdge::Bottom,
        },
    })
    .await
    .unwrap();
    let layout = core.ask(GetLayout {}).await.unwrap();
    let live_group = layout
        .groups
        .iter()
        .find(|g| g.panels == [panel("live")])
        .expect("live has a group of its own");

    // Into another group as a tab.
    let preview_group = layout
        .groups
        .iter()
        .find(|g| g.panels.contains(&panel("preview")))
        .unwrap()
        .id;
    core.dispatch(MovePanel {
        panel: panel("live"),
        target: DockTarget::Tabs {
            group: preview_group,
            index: 0,
        },
    })
    .await
    .unwrap();
    let layout = core.ask(GetLayout {}).await.unwrap();
    assert!(layout.groups.iter().all(|g| g.id != live_group.id));
    let group = layout
        .groups
        .iter()
        .find(|g| g.id == preview_group)
        .unwrap();
    assert_eq!(group.panels, [panel("live"), panel("preview")]);

    let split = &layout.splits[0];
    core.dispatch(ResizeSplit {
        split: split.id,
        handle: 0,
        position: 0.3,
    })
    .await
    .unwrap();
    let resized = core.ask(GetLayout {}).await.unwrap();
    assert_ne!(resized.splits[0].weights, split.weights);

    core.dispatch(ResetLayout {}).await.unwrap();
    let reset = core.ask(GetLayout {}).await.unwrap();
    assert_eq!(
        reset.tree,
        CoreBuilder::new()
            .spawn()
            .ask(GetLayout {})
            .await
            .unwrap()
            .tree
    );
}

#[tokio::test]
async fn rejects_unknown_panels_and_stale_ids_without_changing_anything() {
    let core = unlocked(CoreBuilder::new()).await;
    assert_eq!(
        core.dispatch(ShowPanel {
            panel: panel("lyrics")
        })
        .await,
        Err(ApiError::UnknownPanel {
            panel: panel("lyrics")
        })
    );
    let stale = core
        .dispatch(MovePanel {
            panel: panel("live"),
            target: DockTarget::Tabs {
                group: 999,
                index: 0,
            },
        })
        .await;
    assert!(
        matches!(stale, Err(ApiError::InvalidLayout { .. })),
        "{stale:?}"
    );
    let resize = core
        .dispatch(ResizeSplit {
            split: 1,
            handle: 0,
            position: f32::NAN,
        })
        .await;
    assert!(
        matches!(resize, Err(ApiError::InvalidLayout { .. })),
        "{resize:?}"
    );
    assert_eq!(core.ask(GetLayout {}).await.unwrap().revision, 1);
}

#[tokio::test]
async fn restores_a_saved_tree() {
    let core = unlocked(CoreBuilder::new()).await;
    core.dispatch(ClosePanel {
        panel: panel("media"),
    })
    .await
    .unwrap();
    let saved = core.ask(GetLayout {}).await.unwrap().tree;
    core.dispatch(ResetLayout {}).await.unwrap();

    core.dispatch(RestoreLayout {
        tree: saved.clone(),
    })
    .await
    .unwrap();
    let layout = core.ask(GetLayout {}).await.unwrap();
    assert_eq!(layout.closed, [panel("media")]);
    assert_eq!(layout.tree, saved);

    let broken = core.dispatch(RestoreLayout { tree: json!(42) }).await;
    assert!(
        matches!(broken, Err(ApiError::InvalidLayout { .. })),
        "{broken:?}"
    );
}

#[tokio::test]
async fn starts_from_a_saved_layout() {
    let first = unlocked(CoreBuilder::new()).await;
    first
        .dispatch(ClosePanel {
            panel: panel("bible"),
        })
        .await
        .unwrap();
    let tree = first.ask(GetLayout {}).await.unwrap().tree;
    let saved: opal_docking::Layout = serde_json::from_value(tree).unwrap();

    let core = unlocked(CoreBuilder::new().layout(saved)).await;
    assert_eq!(
        core.ask(GetLayout {}).await.unwrap().closed,
        [panel("bible")]
    );
}

#[tokio::test]
async fn layout_commands_need_control_through_call() {
    let core = unlocked(CoreBuilder::new()).await;
    let denied = core
        .call("layout.reset", serde_json::Value::Null, Scope::Read)
        .await;
    assert!(matches!(denied, Err(ApiError::PermissionDenied { .. })));
    let state = core
        .call("layout.state", serde_json::Value::Null, Scope::Read)
        .await
        .unwrap();
    assert!(state["groups"].is_array());
}

struct TwoMonitors;

impl OutputPort for TwoMonitors {
    fn screenshot(&self, _: Option<OutputId>) -> BoxFuture<'_, Result<Screenshot, ApiError>> {
        Box::pin(async { Err(ApiError::OutputUnavailable) })
    }

    fn report(&self) -> BoxFuture<'_, OutputReport> {
        Box::pin(async {
            let monitor = |index: usize, primary| Monitor {
                index,
                name: Some(format!("Screen {index}")),
                width: 1920,
                height: 1080,
                x: i32::try_from(index).unwrap() * 1920,
                y: 0,
                refresh_hz: Some(60.0),
                primary,
                arranged: None,
            };
            OutputReport {
                monitors: vec![monitor(0, true), monitor(1, false)],
                states: HashMap::from([(
                    OutputId::main(),
                    OutputState::Open {
                        width: 1920,
                        height: 1080,
                    },
                )]),
                sound_outputs: vec!["Hall speakers".into()],
                cameras: vec!["Stage camera".into()],
            }
        })
    }
}

#[tokio::test]
async fn outputs_move_between_monitors() {
    let core = CoreBuilder::new()
        .output_port(Arc::new(TwoMonitors))
        .outputs(vec![(OutputId::main(), Some(1))])
        .spawn();
    let list = core.ask(ListOutputs {}).await.unwrap();
    assert_eq!(list.monitors.len(), 2);
    assert_eq!(list.sound_outputs, ["Hall speakers"]);
    assert_eq!(list.outputs[0].id, OutputId::main());
    assert_eq!(list.outputs[0].monitor, Some(1));
    assert!(matches!(list.outputs[0].state, OutputState::Open { .. }));

    let receipt = core
        .dispatch(SetOutputMonitor {
            output: None,
            monitor: None,
        })
        .await
        .unwrap();
    assert_eq!(
        receipt.events,
        [Event::OutputMonitorChanged {
            output: OutputId::main(),
            monitor: None
        }]
    );
    assert_eq!(
        core.ask(ListOutputs {}).await.unwrap().outputs[0].monitor,
        None
    );

    // Monitors that are not connected, and outputs that do not exist, are
    // refused.
    assert_eq!(
        core.dispatch(SetOutputMonitor {
            output: None,
            monitor: Some(7)
        })
        .await,
        Err(ApiError::MonitorNotFound { monitor: 7 })
    );
    assert_eq!(
        core.dispatch(SetOutputMonitor {
            output: Some(OutputId::new("stage")),
            monitor: None
        })
        .await,
        Err(ApiError::OutputNotFound {
            output: OutputId::new("stage")
        })
    );
}

#[tokio::test]
async fn screens_are_given_roles() {
    use opal_api::{GetSettings, ScreenRole, SetScreenRole};
    let core = CoreBuilder::new()
        .output_port(Arc::new(TwoMonitors))
        .outputs(vec![(OutputId::main(), None)])
        .spawn();
    let role = |monitor, role| SetScreenRole { monitor, role };
    let where_is = async |core: &opal_core::CoreHandle| {
        let list = core.ask(ListOutputs {}).await.unwrap();
        list.outputs
            .iter()
            .map(|output| (output.id.0.clone(), output.monitor))
            .collect::<Vec<_>>()
    };

    // The audience on screen 2, the stage on screen 1.
    core.dispatch(role(1, ScreenRole::Audience)).await.unwrap();
    let receipt = core.dispatch(role(0, ScreenRole::Stage)).await.unwrap();
    assert!(receipt.events.contains(&Event::OutputMonitorChanged {
        output: OutputId::stage(),
        monitor: Some(0)
    }));
    assert_eq!(
        where_is(&core).await,
        [("main".into(), Some(1)), ("stage".into(), Some(0))]
    );
    let settings = core.ask(GetSettings {}).await.unwrap();
    assert!(settings.outputs[&OutputId::stage()].stage);

    // Swapping: the audience takes the stage's screen; the stage goes.
    let receipt = core.dispatch(role(0, ScreenRole::Audience)).await.unwrap();
    assert!(receipt.events.contains(&Event::OutputRemoved {
        output: OutputId::stage()
    }));
    assert_eq!(where_is(&core).await, [("main".into(), Some(0))]);

    // Nothing on the audience's screen: the main output becomes a window.
    core.dispatch(role(0, ScreenRole::None)).await.unwrap();
    assert_eq!(where_is(&core).await, [("main".into(), None)]);

    // Screens that aren't connected are refused.
    assert_eq!(
        core.dispatch(role(7, ScreenRole::Stage)).await,
        Err(ApiError::MonitorNotFound { monitor: 7 })
    );
}

#[tokio::test]
async fn without_outputs_the_main_output_is_listed_as_closed() {
    let core = unlocked(CoreBuilder::new()).await;
    let list = core.ask(ListOutputs {}).await.unwrap();
    assert_eq!(list.outputs.len(), 1);
    assert_eq!(list.outputs[0].state, OutputState::Closed);
    assert_eq!(list.monitors.len(), 0);
    assert_eq!(
        core.dispatch(SetOutputMonitor {
            output: None,
            monitor: Some(0)
        })
        .await,
        Err(ApiError::MonitorNotFound { monitor: 0 })
    );
}

#[tokio::test]
async fn a_closed_panel_comes_back_with_a_preset_or_reset() {
    use opal_api::{ApplyLayoutPreset, ClosePanel, ResetLayout};

    let core = unlocked(CoreBuilder::new()).await;
    let open = |state: &opal_api::LayoutState, name: &str| {
        state
            .groups
            .iter()
            .any(|group| group.panels.contains(&panel(name)))
    };
    let apply = |preset: &str| ApplyLayoutPreset {
        preset: preset.into(),
    };
    core.dispatch(apply("workspace")).await.unwrap();
    core.dispatch(ClosePanel {
        panel: panel("themes"),
    })
    .await
    .unwrap();
    assert!(!open(&core.layout_state().await.unwrap(), "themes"));
    // Another preset has it.
    core.dispatch(apply("live")).await.unwrap();
    assert!(open(&core.layout_state().await.unwrap(), "themes"));
    // Workspace is as it was left, until Reset layout.
    core.dispatch(apply("workspace")).await.unwrap();
    assert!(!open(&core.layout_state().await.unwrap(), "themes"));
    core.dispatch(ResetLayout {}).await.unwrap();
    let reset = core.layout_state().await.unwrap();
    assert!(open(&reset, "themes"));
    assert_eq!(reset.closed, Vec::<opal_api::PanelId>::new());
}
