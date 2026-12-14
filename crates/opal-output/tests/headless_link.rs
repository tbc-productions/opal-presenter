//! The headless main output follows the core and renders screenshots.

use std::sync::Arc;
use std::time::Duration;

use opal_api::{
    ApiError, Blank, GetLiveState, LoadItem, LoadSlides, NextSlide, OutputId, TakeScreenshot,
};
use opal_core::CoreBuilder;
use opal_output::HeadlessOutputs;
use opal_render::RgbaImage;

/// Whether any pixel is clearly not black.
fn has_picture(png: &[u8]) -> bool {
    let image = RgbaImage::from_png(png).unwrap();
    image
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .any(|p| p[0] > 64 || p[1] > 64 || p[2] > 64)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn follows_the_core_and_renders_screenshots() {
    let outputs = HeadlessOutputs::new((640, 360));
    let core = CoreBuilder::new()
        .output_port(Arc::new(outputs.clone()))
        .spawn();
    tokio::spawn(outputs.clone().run(core.clone()));

    core.dispatch(LoadSlides {
        slides: vec!["Amazing grace".into(), "How sweet the sound".into()],
    })
    .await
    .unwrap();
    core.dispatch(NextSlide {}).await.unwrap();
    assert_eq!(core.ask(GetLiveState {}).await.unwrap().index, Some(1));

    if !outputs.can_render() {
        println!("SKIPPED: screenshots need a GPU adapter and none was found");
        assert_eq!(
            core.ask(TakeScreenshot::default()).await,
            Err(ApiError::OutputUnavailable)
        );
        return;
    }

    // The output follows events asynchronously; give it a moment.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let shot = core.ask(TakeScreenshot::default()).await.unwrap();
    assert_eq!((shot.width, shot.height), (640, 360));
    assert_eq!(shot.output, OutputId::main());
    assert!(has_picture(&shot.png), "the slide's text should show");

    core.dispatch(Blank::default()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let blanked = core.ask(TakeScreenshot::default()).await.unwrap();
    assert!(!has_picture(&blanked.png), "a blanked output is black");

    assert_eq!(
        core.ask(TakeScreenshot {
            output: Some(OutputId::new("stage"))
        })
        .await,
        Err(ApiError::OutputNotFound {
            output: OutputId::new("stage")
        })
    );
}

/// Whether any pixel is the gold of the examples' Emphasis style.
fn has_gold(png: &[u8]) -> bool {
    let image = RgbaImage::from_png(png).unwrap();
    image
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .any(|p| p[0] > 200 && p[1] > 160 && p[2] < 110)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shows_a_loaded_song_with_its_formatting() {
    let outputs = HeadlessOutputs::new((640, 360));
    let core = CoreBuilder::new()
        .output_port(Arc::new(outputs.clone()))
        .spawn();
    tokio::spawn(outputs.clone().run(core.clone()));

    let path = format!(
        "{}/../../schemas/examples/amazing-grace.opal",
        env!("CARGO_MANIFEST_DIR")
    );
    core.dispatch(LoadItem {
        path,
        variation: None,
        languages: None,
    })
    .await
    .unwrap();
    if !outputs.can_render() {
        println!("SKIPPED: screenshots need a GPU adapter and none was found");
        return;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    let first = core.ask(TakeScreenshot::default()).await.unwrap();
    assert!(has_picture(&first.png));
    assert!(!has_gold(&first.png), "the first slide has no styled words");

    // "Was blind, but now I see": "now" uses the gold Emphasis style.
    core.dispatch(NextSlide {}).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let second = core.ask(TakeScreenshot::default()).await.unwrap();
    assert!(has_gold(&second.png), "the styled word should be gold");
}

/// The top-left pixel of a screenshot.
fn corner(png: &[u8]) -> [u8; 4] {
    let image = RgbaImage::from_png(png).unwrap();
    image.pixels[..4].try_into().unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shows_a_song_with_the_library_default_theme() {
    use opal_api::{CreateLibrary, Event, SaveItem, SetCcliLicence, SetDefaultTheme};

    let dir = std::env::temp_dir().join(format!("opal-output-theme-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let outputs = HeadlessOutputs::new((640, 360));
    let core = CoreBuilder::new()
        .output_port(Arc::new(outputs.clone()))
        .library_cache_dir(dir.join("cache"))
        .spawn();
    tokio::spawn(outputs.clone().run(core.clone()));

    let examples = format!("{}/../../schemas/examples", env!("CARGO_MANIFEST_DIR"));
    let read = |name: &str| -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(format!("{examples}/{name}")).unwrap()).unwrap()
    };
    core.dispatch(CreateLibrary {
        path: dir.join("Library").to_string_lossy().into_owned(),
        name: "Church".into(),
    })
    .await
    .unwrap();
    let light = read("opal-light.opal");
    let light_id = light["id"].as_str().unwrap().to_owned();
    core.dispatch(SaveItem { item: light }).await.unwrap();
    core.dispatch(SetDefaultTheme {
        theme: Some(light_id),
    })
    .await
    .unwrap();
    let saved = core
        .dispatch(SaveItem {
            item: read("amazing-grace.opal"),
        })
        .await
        .unwrap();
    let path = saved
        .events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { path, .. } => Some(path.clone()),
            _ => None,
        })
        .unwrap();
    core.dispatch(SetCcliLicence {
        licence: Some("1234567".into()),
    })
    .await
    .unwrap();
    core.dispatch(LoadItem {
        path: dir
            .join("Library")
            .join(path)
            .to_string_lossy()
            .into_owned(),
        variation: None,
        languages: None,
    })
    .await
    .unwrap();
    if !outputs.can_render() {
        println!("SKIPPED: screenshots need a GPU adapter and none was found");
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    tokio::time::sleep(Duration::from_millis(150)).await;
    let shot = core.ask(TakeScreenshot::default()).await.unwrap();
    // Opal Light's warm off-white background, not the built-in black.
    let [r, g, b, _] = corner(&shot.png);
    assert!(r > 220 && g > 220 && b > 210, "corner is {r},{g},{b}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_output_theme_replaces_the_item_theme() {
    use opal_api::{CreateLibrary, Event, SaveItem, SetDefaultTheme, SetOutputTheme};

    let dir = std::env::temp_dir().join(format!("opal-output-own-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let outputs = HeadlessOutputs::new((640, 360));
    let core = CoreBuilder::new()
        .output_port(Arc::new(outputs.clone()))
        .library_cache_dir(dir.join("cache"))
        .spawn();
    tokio::spawn(outputs.clone().run(core.clone()));
    let examples = format!("{}/../../schemas/examples", env!("CARGO_MANIFEST_DIR"));
    let read = |name: &str| -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(format!("{examples}/{name}")).unwrap()).unwrap()
    };
    core.dispatch(CreateLibrary {
        path: dir.join("Library").to_string_lossy().into_owned(),
        name: "Church".into(),
    })
    .await
    .unwrap();
    let light = read("opal-light.opal");
    let dark = read("opal-dark.opal");
    let (light_id, dark_id) = (
        light["id"].as_str().unwrap().to_owned(),
        dark["id"].as_str().unwrap().to_owned(),
    );
    core.dispatch(SaveItem { item: light }).await.unwrap();
    core.dispatch(SaveItem { item: dark }).await.unwrap();
    core.dispatch(SetDefaultTheme {
        theme: Some(light_id),
    })
    .await
    .unwrap();
    // The main output always uses the dark theme.
    core.dispatch(SetOutputTheme {
        output: None,
        theme: Some(dark_id),
    })
    .await
    .unwrap();
    let saved = core
        .dispatch(SaveItem {
            item: read("amazing-grace.opal"),
        })
        .await
        .unwrap();
    let path = saved
        .events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { path, .. } => Some(path.clone()),
            _ => None,
        })
        .unwrap();
    core.dispatch(LoadItem {
        path: dir
            .join("Library")
            .join(path)
            .to_string_lossy()
            .into_owned(),
        variation: None,
        languages: None,
    })
    .await
    .unwrap();
    if !outputs.can_render() {
        println!("SKIPPED: screenshots need a GPU adapter and none was found");
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    tokio::time::sleep(Duration::from_millis(150)).await;
    let shot = core.ask(TakeScreenshot::default()).await.unwrap();
    let [r, g, b, _] = corner(&shot.png);
    assert!(
        r < 40 && g < 40 && b < 40,
        "corner is {r},{g},{b}: not the dark theme"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stage_display_shows_chords_the_next_slide_and_the_time() {
    use opal_api::SetOutputStage;

    let outputs = HeadlessOutputs::new((960, 540));
    let core = CoreBuilder::new()
        .output_port(Arc::new(outputs.clone()))
        .spawn();
    tokio::spawn(outputs.clone().run(core.clone()));
    core.dispatch(SetOutputStage {
        output: None,
        stage: true,
    })
    .await
    .unwrap();
    let path = format!(
        "{}/../../schemas/examples/amazing-grace.opal",
        env!("CARGO_MANIFEST_DIR")
    );
    core.dispatch(LoadItem {
        path,
        variation: None,
        languages: None,
    })
    .await
    .unwrap();
    if !outputs.can_render() {
        println!("SKIPPED: screenshots need a GPU adapter and none was found");
        return;
    }
    tokio::time::sleep(Duration::from_millis(150)).await;
    let shot = core.ask(TakeScreenshot::default()).await.unwrap();
    if let Some(folder) = std::env::var_os("OPAL_THEME_RENDERS") {
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(std::path::Path::new(&folder).join("stage.png"), &shot.png).unwrap();
    }
    // Chords and the clock are drawn in gold on black.
    assert!(
        has_gold(&shot.png),
        "the stage display should show chords and the time"
    );
    let [r, g, b, _] = corner(&shot.png);
    assert!(r < 40 && g < 40 && b < 40);

    // Blanking hides the slide from the audience, not from the stage.
    core.dispatch(Blank::default()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let blanked = core.ask(TakeScreenshot::default()).await.unwrap();
    assert!(has_gold(&blanked.png), "a stage display ignores blanking");
}

/// The pixel at the middle of a screenshot.
fn middle(png: &[u8]) -> [u8; 4] {
    let image = RgbaImage::from_png(png).unwrap();
    let at = ((image.height / 2 * image.width + image.width / 2) * 4) as usize;
    image.pixels[at..at + 4].try_into().unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(
    clippy::too_many_lines,
    reason = "one story, from setting up to each mode"
)]
async fn blanks_to_the_background_or_the_logo() {
    use opal_api::{BlankMode, CreateLibrary, Event, SaveItem, SetDefaultTheme, SetLogo, Unblank};

    let dir = std::env::temp_dir().join(format!("opal-output-blank-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let outputs = HeadlessOutputs::new((640, 360));
    let core = CoreBuilder::new()
        .output_port(Arc::new(outputs.clone()))
        .library_cache_dir(dir.join("cache"))
        .spawn();
    tokio::spawn(outputs.clone().run(core.clone()));
    let examples = format!("{}/../../schemas/examples", env!("CARGO_MANIFEST_DIR"));
    let read = |name: &str| -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(format!("{examples}/{name}")).unwrap()).unwrap()
    };
    core.dispatch(CreateLibrary {
        path: dir.join("Library").to_string_lossy().into_owned(),
        name: "Church".into(),
    })
    .await
    .unwrap();
    let light = read("opal-light.opal");
    let light_id = light["id"].as_str().unwrap().to_owned();
    core.dispatch(SaveItem { item: light }).await.unwrap();
    core.dispatch(SetDefaultTheme {
        theme: Some(light_id),
    })
    .await
    .unwrap();
    let saved = core
        .dispatch(SaveItem {
            item: read("amazing-grace.opal"),
        })
        .await
        .unwrap();
    let path = saved
        .events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { path, .. } => Some(path.clone()),
            _ => None,
        })
        .unwrap();
    core.dispatch(LoadItem {
        path: dir
            .join("Library")
            .join(path)
            .to_string_lossy()
            .into_owned(),
        variation: None,
        languages: None,
    })
    .await
    .unwrap();

    // A plain red logo.
    let picture = RgbaImage {
        width: 32,
        height: 32,
        pixels: [220, 30, 30, 255].repeat(32 * 32),
    };
    let logo = dir.join("logo.png");
    std::fs::write(&logo, picture.to_png().unwrap()).unwrap();
    let not_a_picture = dir.join("notes.txt");
    std::fs::write(&not_a_picture, "not a picture").unwrap();
    assert!(matches!(
        core.dispatch(SetLogo {
            path: Some(not_a_picture.to_string_lossy().into_owned()),
            name: None,
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));

    if !outputs.can_render() {
        println!("SKIPPED: screenshots need a GPU adapter and none was found");
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    let shot = || async {
        tokio::time::sleep(Duration::from_millis(150)).await;
        core.ask(TakeScreenshot::default()).await.unwrap().png
    };
    let live = shot().await;

    // The background: Opal Light's off-white, without the lyrics.
    core.dispatch(Blank {
        mode: BlankMode::Background,
    })
    .await
    .unwrap();
    let background = shot().await;
    let [r, g, b, _] = corner(&background);
    assert!(r > 220 && g > 220 && b > 210, "corner is {r},{g},{b}");
    assert_ne!(background, live, "the lyrics are hidden");

    // The desktop: windows step aside (not here, headless); what is drawn
    // underneath is black.
    core.dispatch(Blank {
        mode: BlankMode::Desktop,
    })
    .await
    .unwrap();
    assert!(!has_picture(&shot().await), "desktop: black underneath");

    // With no logo set, Opal's: its white mark in the middle of the
    // screen, on its colours to the corner.
    core.dispatch(Blank {
        mode: BlankMode::Logo,
    })
    .await
    .unwrap();
    let opal = shot().await;
    assert!(has_picture(&opal), "no logo set: Opal's");
    assert!(white_between(&opal, 30, 70), "Opal's mark in the middle");
    let [r, g, b, _] = corner(&opal);
    assert!(b > r && b > g, "corner is {r},{g},{b}");

    // With a logo: it covers the screen, red to the corner, once set.
    core.dispatch(SetLogo {
        path: Some(logo.to_string_lossy().into_owned()),
        name: None,
    })
    .await
    .unwrap();
    core.dispatch(Blank {
        mode: BlankMode::Logo,
    })
    .await
    .unwrap();
    let with_logo = shot().await;
    let [r, g, b, _] = middle(&with_logo);
    assert!(r > 180 && g < 80 && b < 80, "middle is {r},{g},{b}");
    let [r, g, b, _] = corner(&with_logo);
    assert!(r > 180 && g < 80 && b < 80, "corner is {r},{g},{b}");

    // Opal kept its own copy: the logo stays when the file goes.
    std::fs::remove_file(&logo).unwrap();
    core.dispatch(Unblank {}).await.unwrap();
    core.dispatch(Blank {
        mode: BlankMode::Logo,
    })
    .await
    .unwrap();
    let [r, _, _, _] = middle(&shot().await);
    assert!(r > 180);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Whether the band of rows from `top` to `bottom` (percentages of the
/// height) has any clearly white pixel.
fn white_between(png: &[u8], top: usize, bottom: usize) -> bool {
    let image = RgbaImage::from_png(png).unwrap();
    let w = image.width as usize;
    let h = image.height as usize;
    let (a, b) = (h * top / 100, h * bottom / 100);
    image.pixels[a * w * 4..b * w * 4]
        .as_chunks::<4>()
        .0
        .iter()
        .any(|p| p[0] > 200 && p[1] > 200 && p[2] > 200)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shows_an_alert_over_a_blanked_output() {
    use opal_api::{HideAlert, ShowAlert};

    let outputs = HeadlessOutputs::new((640, 360));
    let core = CoreBuilder::new()
        .output_port(Arc::new(outputs.clone()))
        .spawn();
    tokio::spawn(outputs.clone().run(core.clone()));
    core.dispatch(LoadSlides {
        slides: vec!["Welcome".into()],
    })
    .await
    .unwrap();
    core.dispatch(Blank::default()).await.unwrap();
    core.dispatch(ShowAlert {
        text: "Parents of child 42, please come to the nursery".into(),
        seconds: None,
        alert: None,
        value: None,
    })
    .await
    .unwrap();
    assert!(
        core.ask(GetLiveState {}).await.unwrap().alert.is_some(),
        "live.state reports the alert"
    );
    if !outputs.can_render() {
        println!("SKIPPED: screenshots need a GPU adapter and none was found");
        return;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    let shot = core.ask(TakeScreenshot::default()).await.unwrap();
    if let Some(folder) = std::env::var_os("OPAL_THEME_RENDERS") {
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(std::path::Path::new(&folder).join("alert.png"), &shot.png).unwrap();
    }
    // The words along the bottom; the rest is black.
    assert!(white_between(&shot.png, 84, 100), "the alert's words show");
    assert!(!white_between(&shot.png, 0, 80), "the slide stays blanked");

    core.dispatch(HideAlert {}).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let hidden = core.ask(TakeScreenshot::default()).await.unwrap();
    assert!(!has_picture(&hidden.png));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_styled_alert_scrolls_across_the_top() {
    use opal_api::{AlertPosition, SetAlertStyle, ShowAlert};

    let outputs = HeadlessOutputs::new((960, 540));
    let core = CoreBuilder::new()
        .output_port(Arc::new(outputs.clone()))
        .spawn();
    tokio::spawn(outputs.clone().run(core.clone()));
    core.dispatch(LoadSlides {
        slides: vec!["Amazing grace, how sweet the sound".into()],
    })
    .await
    .unwrap();
    core.dispatch(SetAlertStyle {
        position: Some(AlertPosition::Top),
        text_colour: Some("#FFFFFF".into()),
        background: Some("#8A1C1C".into()),
        background_opacity: Some(95.0),
        font: None,
        size: Some(7.0),
        scroll: Some(true),
        repeat: Some(2),
        seconds: None,
    })
    .await
    .unwrap();
    core.dispatch(ShowAlert {
        text: "Parents of <> to the nursery".into(),
        seconds: None,
        alert: None,
        value: Some("42".into()),
    })
    .await
    .unwrap();
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(live.alert.as_deref(), Some("Parents of 42 to the nursery"));
    if !outputs.can_render() {
        println!("SKIPPED: screenshots need a GPU adapter and none was found");
        return;
    }
    // Words come in from the right and move left.
    let left_edge = |png: &[u8]| {
        let image = opal_render::RgbaImage::from_png(png).unwrap();
        let band = image.height * 154 / 1000;
        (0..image.width)
            .find(|&x| (0..band).any(|y| image.pixel(x, y)[..3].iter().all(|&c| c > 220)))
    };
    tokio::time::sleep(Duration::from_millis(2500)).await;
    let first = core.ask(TakeScreenshot::default()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let second = core.ask(TakeScreenshot::default()).await.unwrap();
    if let Some(folder) = std::env::var_os("OPAL_THEME_RENDERS") {
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            std::path::Path::new(&folder).join("alert-scrolling.png"),
            &second.png,
        )
        .unwrap();
    }
    let (a, b) = (left_edge(&first.png), left_edge(&second.png));
    assert!(a.is_some() && b.is_some(), "the words show in the top band");
    assert!(b < a, "the words moved left: {a:?} then {b:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_countdown_counts_down_live() {
    let dir = std::env::temp_dir().join(format!("opal-output-countdown-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("countdown.opal");
    std::fs::write(
        &path,
        serde_json::json!({
            "format": "opal-item", "version": 1,
            "id": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a31",
            "kind": "countdown", "title": "Five minutes",
            "content": {"seconds": 300, "heading": "We begin in", "finished": "Welcome"}
        })
        .to_string(),
    )
    .unwrap();
    let outputs = HeadlessOutputs::new((640, 360));
    let core = CoreBuilder::new()
        .output_port(Arc::new(outputs.clone()))
        .spawn();
    tokio::spawn(outputs.clone().run(core.clone()));
    core.dispatch(LoadItem {
        path: path.to_string_lossy().into_owned(),
        variation: None,
        languages: None,
    })
    .await
    .unwrap();
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(live.slides, ["We begin in\n5:00"]);
    if !outputs.can_render() {
        println!("SKIPPED: screenshots need a GPU adapter and none was found");
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    let first = core.ask(TakeScreenshot::default()).await.unwrap();
    assert!(has_picture(&first.png), "the countdown shows");
    if let Some(folder) = std::env::var_os("OPAL_THEME_RENDERS") {
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            std::path::Path::new(&folder).join("countdown.png"),
            &first.png,
        )
        .unwrap();
    }
    // A second later the time has moved on.
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let later = core.ask(TakeScreenshot::default()).await.unwrap();
    assert_ne!(first.png, later.png, "the time moves on");
    let _ = std::fs::remove_dir_all(&dir);
}

/// With no logo chosen, blanking to the logo shows Opal's on any shape of
/// screen: its mark in the middle and its colours to the corners, never
/// black bars.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn blanks_to_opals_logo_on_any_screen() {
    use opal_api::BlankMode;

    // 16:9, 4:3 and 21:9.
    for size in [(640, 360), (640, 480), (840, 360)] {
        let outputs = HeadlessOutputs::new(size);
        if !outputs.can_render() {
            println!("SKIPPED: screenshots need a GPU adapter and none was found");
            return;
        }
        let core = CoreBuilder::new()
            .output_port(Arc::new(outputs.clone()))
            .spawn();
        tokio::spawn(outputs.clone().run(core.clone()));
        core.dispatch(Blank {
            mode: BlankMode::Logo,
        })
        .await
        .unwrap();
        tokio::time::sleep(Duration::from_millis(150)).await;
        let png = core.ask(TakeScreenshot::default()).await.unwrap().png;
        assert!(
            white_between(&png, 30, 70),
            "{size:?}: the mark in the middle"
        );
        let image = RgbaImage::from_png(&png).unwrap();
        let (width, height) = (image.width as usize, image.height as usize);
        for at in [0, width - 1, (height - 1) * width, height * width - 1] {
            let [r, g, b, _]: [u8; 4] = image.pixels[at * 4..at * 4 + 4].try_into().unwrap();
            assert!(b > r && b > g && b > 30, "{size:?}: corner is {r},{g},{b}");
        }
    }
}
