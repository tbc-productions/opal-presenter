//! A tour of the main window shows a sample service, which can't be saved
//! or changed, and puts the operator's service back when it
//! ends.

use opal_api::{
    ApiError, EndTour, GetLiveState, GetServiceState, GetSettings, GoLive, NewService,
    PreviewEntry, SaveService, StartTour, Tour,
};
use opal_core::CoreBuilder;

#[tokio::test]
async fn the_sample_service_stands_in_until_the_tour_ends() {
    let core = CoreBuilder::new().spawn();
    core.dispatch(NewService {
        title: Some("Mine".into()),
        date: None,
    })
    .await
    .unwrap();

    core.dispatch(StartTour {
        tour: Tour::MainWindow,
    })
    .await
    .unwrap();
    let sample = core
        .ask(GetServiceState {})
        .await
        .unwrap()
        .service
        .expect("the sample service");
    assert_ne!(sample.title, "Mine");
    let titles: Vec<_> = sample.entries.iter().map(|e| e.title.as_str()).collect();
    assert_eq!(
        titles,
        ["Amazing Grace", "Psalm 23:1-3", "Holy, Holy, Holy"]
    );

    // Its first song shows in Preview without a library.
    let first = sample.entries[0].id.clone();
    core.dispatch(PreviewEntry { entry: first }).await.unwrap();

    // It can go live, but never into a file.
    core.dispatch(GoLive {}).await.unwrap();
    assert!(matches!(
        core.dispatch(SaveService {}).await,
        Err(ApiError::TourShowing)
    ));

    core.dispatch(EndTour {
        tour: Tour::MainWindow,
        finished: true,
    })
    .await
    .unwrap();
    // Live no longer shows the sample.
    assert_eq!(core.ask(GetLiveState {}).await.unwrap().slides.len(), 0);
    let back = core.ask(GetServiceState {}).await.unwrap().service.unwrap();
    assert_eq!(back.title, "Mine");
    assert_eq!(back.entries.len(), 0);
    let settings = core.ask(GetSettings {}).await.unwrap();
    assert_eq!(settings.tours_done, [Tour::MainWindow]);
}

#[tokio::test]
async fn a_tour_closed_part_way_is_not_marked_done() {
    let core = CoreBuilder::new().spawn();
    core.dispatch(StartTour {
        tour: Tour::MainWindow,
    })
    .await
    .unwrap();
    core.dispatch(EndTour {
        tour: Tour::MainWindow,
        finished: false,
    })
    .await
    .unwrap();
    assert!(
        core.ask(GetServiceState {})
            .await
            .unwrap()
            .service
            .is_none()
    );
    let settings = core.ask(GetSettings {}).await.unwrap();
    assert_eq!(settings.tours_done.len(), 0);
}
