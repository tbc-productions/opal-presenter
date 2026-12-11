//! A service written as a presentation file, through the core and Opal's
//! renderer: a slide for each slide, a section for each entry, the words
//! as text.

use std::io::Read as _;
use std::sync::Arc;

use opal_api::{
    AddSongFromText, AddToService, CreateLibrary, Event, ExportServiceSlides, NewService,
};
use opal_core::CoreBuilder;
use opal_output::SlidesWriter;

fn added(events: &[Event]) -> String {
    events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, kind, .. } if kind == "song" => Some(id.clone()),
            _ => None,
        })
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_service_becomes_a_pptx_and_an_odp() {
    if opal_render::HeadlessRenderer::new().is_err() {
        println!("SKIPPED: presentation files need a GPU adapter and none was found");
        return;
    }
    let dir = std::env::temp_dir().join(format!("opal-slides-file-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let core = CoreBuilder::new()
        .slides_port(Arc::new(SlidesWriter))
        .spawn();
    core.dispatch(CreateLibrary {
        path: dir.join("library").to_string_lossy().into_owned(),
        name: "Test".into(),
    })
    .await
    .unwrap();
    let receipt = core
        .dispatch(AddSongFromText {
            text: "Verse 1\nAmazing grace, how sweet the sound\nThat saved a wretch like me\n\nI once was lost, but now am found\nWas blind, but now I see".into(),
            title: Some("Amazing Grace".into()),
        })
        .await
        .unwrap();
    let song = added(&receipt.events);
    core.dispatch(NewService {
        title: Some("Sunday".into()),
        date: None,
    })
    .await
    .unwrap();
    core.dispatch(AddToService {
        item: song,
        variation: None,
        at: None,
        others: Vec::new(),
    })
    .await
    .unwrap();

    let out =
        std::env::var_os("OPAL_EXPORT_OUT").map_or_else(|| dir.clone(), std::path::PathBuf::from);
    std::fs::create_dir_all(&out).unwrap();
    for name in ["service.pptx", "service.odp"] {
        let path = out.join(name);
        core.dispatch(ExportServiceSlides {
            path: path.to_string_lossy().into_owned(),
        })
        .await
        .unwrap();
        let mut archive = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let mut read = |name: &str| {
            let mut text = String::new();
            archive
                .by_name(name)
                .unwrap()
                .read_to_string(&mut text)
                .unwrap();
            text
        };
        if name.ends_with("pptx") {
            assert!(read("ppt/presentation.xml").contains(r#"name="Amazing Grace""#));
            let slide = read("ppt/slides/slide1.xml");
            assert!(
                slide.contains("Amazing grace, how sweet the sound"),
                "{slide}"
            );
            assert!(read("docProps/core.xml").contains("<dc:title>Sunday</dc:title>"));
        } else {
            let content = read("content.xml");
            assert!(content.contains("Amazing grace, how sweet the sound"));
            assert!(content.contains("Amazing Grace"));
        }
    }
    assert!(
        core.dispatch(ExportServiceSlides {
            path: dir.join("service.key").to_string_lossy().into_owned(),
        })
        .await
        .is_err(),
        "only .pptx and .odp can be written"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// By hand: exports the service in `OPAL_EXPORT_SERVICE` from the library
/// in `OPAL_EXPORT_LIBRARY` to `OPAL_EXPORT_OUT`, for looking at.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs a library and a service named in the environment"]
async fn a_real_service_by_hand() {
    let var = |name: &str| std::env::var(name).unwrap();
    let core = CoreBuilder::new()
        .slides_port(Arc::new(SlidesWriter))
        .spawn();
    core.dispatch(opal_api::OpenLibrary {
        path: var("OPAL_EXPORT_LIBRARY"),
    })
    .await
    .unwrap();
    core.dispatch(opal_api::OpenService {
        path: var("OPAL_EXPORT_SERVICE"),
    })
    .await
    .unwrap();
    let out = std::path::PathBuf::from(var("OPAL_EXPORT_OUT"));
    for name in ["real.pptx", "real.odp"] {
        core.dispatch(ExportServiceSlides {
            path: out.join(name).to_string_lossy().into_owned(),
        })
        .await
        .unwrap();
    }
}
