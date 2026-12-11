//! The operator interface's panels and their ready-made arrangements.

use crate::tree::{Layout, LayoutSpec, PanelId};

/// The library's songs.
pub const SONGS: &str = "songs";
/// The library's custom slides, countdowns, web pages and presentations.
pub const PRESENTATIONS: &str = "presentations";
/// The library's loops.
pub const LOOPS: &str = "loops";
/// The library's themes and text styles.
pub const THEMES: &str = "themes";
/// The service (running order).
pub const SERVICE: &str = "service";
/// The preview of what goes live next.
pub const PREVIEW: &str = "preview";
/// What the audience sees now.
pub const LIVE: &str = "live";
/// Bible passages: choosing one and showing it.
pub const BIBLE: &str = "bible";
/// The library's media: images, videos, audio and live feeds.
pub const MEDIA: &str = "media";

/// Panels earlier versions had. Saved layouts that name them still load:
/// [`Layout::reconcile`] leaves them out. The editor is its own window now.
pub const RETIRED: &[&str] = &["editor"];

/// The library's tabs, in order.
const LIBRARY: [&str; 6] = [SONGS, PRESENTATIONS, MEDIA, BIBLE, LOOPS, THEMES];

/// The narrowest panel `panel` may be, when it needs more than any panel:
/// the Service its toolbar, and the library's tabs room for two tabs (the
/// one showing, with its name, and another folded to its icon) beside the
/// ⋯ button.
#[must_use]
pub fn min_width(panel: &PanelId) -> Option<f32> {
    match panel.as_str() {
        SERVICE => Some(300.0),
        SONGS | PRESENTATIONS | LOOPS | MEDIA | BIBLE | THEMES => Some(220.0),
        _ => None,
    }
}

/// Every panel the operator interface offers, in menu order.
#[must_use]
pub fn operator_panels() -> Vec<PanelId> {
    [
        SERVICE,
        SONGS,
        PRESENTATIONS,
        MEDIA,
        BIBLE,
        LOOPS,
        THEMES,
        PREVIEW,
        LIVE,
    ]
    .into_iter()
    .map(PanelId::new)
    .collect()
}

/// The Workspace preset: what a new installation starts with, and what
/// "Reset layout" returns to. The service above the library's tabs on the
/// left, then Preview, then Live, each the full height.
#[must_use]
pub fn default_layout() -> Layout {
    Layout::from_spec(LayoutSpec::row(vec![
        (
            0.28,
            LayoutSpec::column(vec![
                (0.35, LayoutSpec::tabs(&[SERVICE])),
                (0.65, LayoutSpec::tabs(&LIBRARY)),
            ]),
        ),
        (0.36, LayoutSpec::tabs(&[PREVIEW])),
        (0.36, LayoutSpec::tabs(&[LIVE])),
    ]))
}

/// The Prepare preset, for getting a service ready: the library's tabs
/// wide on the left, then the service, then Preview. Live is closed; opened
/// again, it is a tab beside Preview.
#[must_use]
pub fn prepare_layout() -> Layout {
    Layout::from_spec(LayoutSpec::row(vec![
        (0.42, LayoutSpec::tabs(&LIBRARY)),
        (0.22, LayoutSpec::tabs(&[SERVICE])),
        (0.36, LayoutSpec::tabs(&[PREVIEW, LIVE])),
    ]))
    .close_panel(&PanelId::new(LIVE))
    .unwrap_or_else(|_| default_layout())
}

/// The Live preset, for running a service: the service and the library's
/// tabs together in a narrow column on the left, then Preview, then Live,
/// wide.
#[must_use]
pub fn live_layout() -> Layout {
    Layout::from_spec(LayoutSpec::row(vec![
        (
            0.22,
            LayoutSpec::tabs(&[SERVICE, SONGS, PRESENTATIONS, MEDIA, BIBLE, LOOPS, THEMES]),
        ),
        (0.34, LayoutSpec::tabs(&[PREVIEW])),
        (0.44, LayoutSpec::tabs(&[LIVE])),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorted(mut panels: Vec<PanelId>) -> Vec<PanelId> {
        panels.sort();
        panels
    }

    /// Each preset has every panel once: open, or closed and ready to open
    /// again where it belongs. None is open twice.
    #[test]
    fn every_preset_has_every_panel_once() {
        let all = sorted(operator_panels());
        for layout in [default_layout(), prepare_layout(), live_layout()] {
            layout.check().unwrap();
            let open = layout.open_panels();
            let closed: Vec<PanelId> = layout
                .closed()
                .iter()
                .map(|closed| closed.panel().clone())
                .collect();
            assert!(closed.iter().all(|panel| !open.contains(panel)));
            assert_eq!(sorted(open.into_iter().chain(closed).collect()), all);
        }
    }

    #[test]
    fn workspace_and_live_show_every_panel_and_prepare_leaves_out_live() {
        let all = sorted(operator_panels());
        for layout in [default_layout(), live_layout()] {
            assert_eq!(sorted(layout.open_panels()), all);
        }
        let live = PanelId::new(LIVE);
        let prepare = prepare_layout();
        assert!(!prepare.is_open(&live));
        assert_eq!(prepare.groups().len(), 3);
        // Opened again, it goes beside Preview.
        let reopened = prepare.reopen_panel(&live);
        reopened.check().unwrap();
        let group = reopened.group_of(&live).unwrap();
        assert!(group.panels().contains(&PanelId::new(PREVIEW)));
    }

    /// Live keeps the library's tabs after the Service, in the order the
    /// other presets show them.
    #[test]
    fn live_has_every_library_panel_after_the_service_in_order() {
        let live = live_layout();
        let group = live.group_of(&PanelId::new(SERVICE)).unwrap();
        let expected: Vec<PanelId> = std::iter::once(SERVICE)
            .chain(LIBRARY)
            .map(PanelId::new)
            .collect();
        assert_eq!(group.panels(), expected.as_slice());
        for other in [default_layout(), prepare_layout()] {
            let library = other.group_of(&PanelId::new(SONGS)).unwrap();
            assert_eq!(library.panels(), &expected[1..]);
        }
    }

    /// A Live arrangement kept from before a panel existed gets it back in
    /// its place, not at the end.
    #[test]
    fn a_missing_panel_goes_back_in_its_place() {
        let kept = Layout::from_spec(LayoutSpec::row(vec![
            (
                0.3,
                LayoutSpec::tabs(&[SERVICE, SONGS, PRESENTATIONS, MEDIA, BIBLE, THEMES]),
            ),
            (0.3, LayoutSpec::tabs(&[PREVIEW])),
            (0.4, LayoutSpec::tabs(&[LIVE])),
        ]));
        let fitted = kept.reconcile(&operator_panels(), &live_layout());
        fitted.check().unwrap();
        let group = fitted.group_of(&PanelId::new(SERVICE)).unwrap();
        let names: Vec<&str> = group.panels().iter().map(PanelId::as_str).collect();
        assert_eq!(
            names,
            [SERVICE, SONGS, PRESENTATIONS, MEDIA, BIBLE, LOOPS, THEMES]
        );
        // Measured against the Workspace layout, as the core does.
        let fitted = kept.reconcile(&operator_panels(), &default_layout());
        let group = fitted.group_of(&PanelId::new(SERVICE)).unwrap();
        let names: Vec<&str> = group.panels().iter().map(PanelId::as_str).collect();
        assert_eq!(
            names,
            [SERVICE, SONGS, PRESENTATIONS, MEDIA, BIBLE, LOOPS, THEMES]
        );
    }

    #[test]
    fn saved_layouts_with_retired_panels_still_load() {
        let saved = Layout::from_spec(LayoutSpec::row(vec![
            (0.5, LayoutSpec::tabs(&[SERVICE])),
            (0.5, LayoutSpec::tabs(&[PREVIEW, RETIRED[0]])),
        ]));
        let layout = saved.reconcile(&operator_panels(), &default_layout());
        layout.check().unwrap();
        assert!(!layout.is_open(&PanelId::new(RETIRED[0])));
        assert_eq!(sorted(layout.open_panels()), sorted(operator_panels()));
    }
}
