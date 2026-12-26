//! `opal-cli render`: slides to PNG files.
//!
//! Two forms:
//!
//! - `render ITEM.opal --out DIR` draws a song or slides item's slides, with
//!   its formatting and styles, one PNG per slide.
//! - `render --text TEXT OUT.png` draws one slide of plain text (the M1
//!   form, kept for quick checks).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use opal_model::style::StyleLookup;
use opal_model::{
    Item, LanguageChoice, LanguageTag, ResolvedVariation, StyleDefinition, StyleId, VariationId,
};
use std::sync::Arc;
use std::time::Duration;

use opal_model::theme::ThemeSource;
use opal_render::{
    AssetSource, ChordDisplay, DeckSource, FolderAssets, HeadlessRenderer, ItemStyles, NoAssets,
    Picture, Pipeline, SizeGroup, Slide, SlideLook, SlideStyle, TestPattern, ThemeSpec, Transition,
    TransitionKind, VideoFrames, build_deck,
};

pub const HELP: &str = "\
Render options:
  ITEM.opal          a song or slides item to render
  --out DIR          the folder for the PNGs (created if needed); files are
                     named by slide number and section, such as 01-v1.png
  --variation ID     the variation to show (default: the item's first)
  --languages A[,B]  one language, or two shown together (default: the
                     variation's own)
  --slide N          render only slide N, counting from 1
  --all              render every slide (the default)
  --theme FILE      draw the slides with this theme item (layers,
                     background, footer); slides split at optional breaks
                     before their text shrinks
  --library DIR      the library folder whose assets (images, fonts) the
                     theme uses
  --licence NUMBER   the church's CCLI licence number, for the footer
  --styles DIR       a folder of style items to use as the library's styles;
                     without it, the item's own fallback copies are used
  --chords           draw chords above the lyrics, as on a stage display
  --font FILE        make a font file available (repeatable)
  --size WxH         output size in pixels (default 1920x1080)
  --same-size        give every slide the same text size (the size at which
                     the fullest slide fits)
  --no-balance       break lines as late as possible instead of evening
                     out their lengths
  --min-size PERCENT the smallest text size, as a percentage of the output
                     height (default 2); slides that would need smaller text
                     are reported
  --font-report      list the fonts each slide was drawn with
  --vello-cpu        draw with vello's CPU pipeline instead of the GPU's
  --transition NAME  instead of each slide, draw frames of the transition into
                     it from the slide before: cut, fade, blur-in, drop-in,
                     rise, film-dissolve, fade-and-scale, split-out, split-in,
                     slide-left (-right, -up, -down), cover- or uncover-
                     with a direction, or another kind and its way (such as
                     clock, circle-out or blinds-vertical)
  --frames N         how many frames of each transition (default 5)
  --test-pattern     put a moving test pattern behind the slides, as a
                     shared video background

  --text TEXT        render one slide of plain text instead; use \\n for a
                     line break, and give the PNG's path instead of an item
  --text-file PATH   read that slide's text from a file
";

#[derive(Debug, Default, PartialEq)]
struct Options {
    input: Option<PathBuf>,
    out: Option<PathBuf>,
    variation: Option<String>,
    languages: Option<Vec<String>>,
    slide: Option<usize>,
    styles: Option<PathBuf>,
    theme: Option<PathBuf>,
    assets: Option<PathBuf>,
    licence: Option<String>,
    chords: bool,
    fonts: Vec<PathBuf>,
    size: (u32, u32),
    cpu: bool,
    text: Option<String>,
    fitting: Fitting,
    font_report: bool,
    transition: Option<TransitionFrames>,
}

/// How text is fitted, from `--same-size`, `--no-balance` and `--min-size`.
#[derive(Debug, Default, PartialEq)]
struct Fitting {
    same_size: bool,
    no_balance: bool,
    min_size: Option<f32>,
}

/// `--transition`, `--frames` and `--test-pattern`.
#[derive(Debug, PartialEq)]
struct TransitionFrames {
    kind: TransitionKind,
    frames: u16,
    test_pattern: bool,
}

impl Options {
    fn transition_frames(&mut self) -> &mut TransitionFrames {
        self.transition.get_or_insert(TransitionFrames {
            kind: TransitionKind::Fade,
            frames: 5,
            test_pattern: false,
        })
    }
}

fn parse(args: &[String]) -> Result<Options, String> {
    let mut options = Options {
        size: (1920, 1080),
        ..Options::default()
    };
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = || {
            it.next()
                .cloned()
                .ok_or_else(|| format!("{arg} needs a value"))
        };
        match arg.as_str() {
            "--out" => options.out = Some(value()?.into()),
            "--variation" => options.variation = Some(value()?),
            "--languages" => {
                let list: Vec<String> = value()?
                    .split(',')
                    .map(str::trim)
                    .filter(|tag| !tag.is_empty())
                    .map(str::to_owned)
                    .collect();
                if list.is_empty() || list.len() > 2 {
                    return Err("--languages takes one or two language tags, such as en,es".into());
                }
                options.languages = Some(list);
            }
            "--slide" => {
                let text = value()?;
                let n = text
                    .parse::<usize>()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or_else(|| format!("--slide `{text}` should be a slide number from 1"))?;
                options.slide = Some(n);
            }
            "--all" => options.slide = None,
            "--styles" => options.styles = Some(value()?.into()),
            "--theme" => options.theme = Some(value()?.into()),
            "--library" => options.assets = Some(value()?.into()),
            "--licence" => options.licence = Some(value()?),
            "--chords" => options.chords = true,
            "--font" => options.fonts.push(value()?.into()),
            "--size" => options.size = parse_size(&value()?)?,
            "--vello-cpu" => options.cpu = true,
            "--same-size" => options.fitting.same_size = true,
            "--no-balance" => options.fitting.no_balance = true,
            "--font-report" => options.font_report = true,
            "--min-size" => {
                let text = value()?;
                let percent = text
                    .trim_end_matches('%')
                    .parse::<f32>()
                    .ok()
                    .filter(|p| p.is_finite() && *p > 0.0 && *p < 100.0)
                    .ok_or_else(|| {
                        format!("--min-size `{text}` should be a percentage, such as 4")
                    })?;
                options.fitting.min_size = Some(percent / 100.0);
            }
            "--transition" => {
                let name = value()?;
                let kind = TransitionKind::from_name(&name)
                    .ok_or_else(|| format!("--transition `{name}` is not a transition"))?;
                options.transition_frames().kind = kind;
            }
            "--frames" => {
                let text = value()?;
                let frames = text
                    .parse::<u16>()
                    .ok()
                    .filter(|n| (2..=600).contains(n))
                    .ok_or_else(|| format!("--frames `{text}` should be from 2 to 600"))?;
                options.transition_frames().frames = frames;
            }
            "--test-pattern" => options.transition_frames().test_pattern = true,
            "--text" => options.text = Some(value()?.replace("\\n", "\n")),
            "--text-file" => {
                let path = value()?;
                options.text =
                    Some(std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?);
            }
            other if other.starts_with('-') => return Err(format!("unknown option `{other}`")),
            path => {
                if options.input.is_some() {
                    return Err(format!("unexpected argument `{path}`"));
                }
                options.input = Some(path.into());
            }
        }
    }
    Ok(options)
}

/// Runs `opal-cli render`.
pub fn run(args: &[String]) -> Result<(), String> {
    let options = parse(args)?;
    let mut renderer = renderer(&options)?;
    if let Some(text) = &options.text {
        let out = options
            .input
            .as_ref()
            .ok_or("render --text needs an output path, for example slide.png")?;
        let mut slide = Slide::from_text(text);
        apply_fit(&options, &mut slide.style);
        write_png(&mut renderer, &slide, options.size, out)?;
        report(&mut renderer, &options, "the slide", &slide);
        return Ok(());
    }
    let input = options
        .input
        .as_ref()
        .ok_or("render needs an item, for example `render song.opal --out slides`")?;
    let out = options
        .out
        .as_ref()
        .ok_or("render needs --out, the folder to write the PNGs into")?;

    let (item, resolved) = resolve_item(&options, input)?;

    let library = match &options.styles {
        Some(folder) => load_styles(folder)?,
        None => BTreeMap::new(),
    };
    let mut look = SlideLook {
        chords: if options.chords {
            ChordDisplay::Above
        } else {
            ChordDisplay::Hidden
        },
        ..SlideLook::default()
    };
    apply_fit(&options, &mut look.style);
    let slides = build_slides(&options, &mut renderer, &item, &resolved, &library, &look)?;
    // A theme's slides may be split, so each names its own section.
    let sections: Vec<String> = slides
        .iter()
        .zip(
            resolved
                .slides
                .iter()
                .map(Some)
                .chain(std::iter::repeat(None)),
        )
        .map(|(slide, resolved_slide)| {
            slide
                .theme
                .as_ref()
                .and_then(|theme| theme.target.section.as_ref())
                .or(resolved_slide.map(|r| &r.section))
                .map_or_else(String::new, |section| section.as_str().to_owned())
        })
        .collect();
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    for (index, (section, slide)) in sections.iter().zip(&slides).enumerate() {
        if options.slide.is_some_and(|n| n != index + 1) {
            continue;
        }
        let name = format!("{:02}-{}", index + 1, file_safe(section));
        if let Some(transition) = &options.transition {
            let before = index.checked_sub(1).map(|i| slides[i].clone());
            write_transition(
                &mut renderer,
                transition,
                before,
                slide.clone(),
                options.size,
                &out.join(name),
            )?;
            continue;
        }
        write_png(
            &mut renderer,
            slide,
            options.size,
            &out.join(format!("{name}.png")),
        )?;
        report(
            &mut renderer,
            &options,
            &format!("slide {}", index + 1),
            slide,
        );
    }
    Ok(())
}

/// The item's slides: with `--theme`, theme slides (split at optional
/// breaks where needed); otherwise the plain look.
fn build_slides(
    options: &Options,
    renderer: &mut HeadlessRenderer,
    item: &Item,
    resolved: &ResolvedVariation,
    library: &BTreeMap<StyleId, StyleDefinition>,
    look: &SlideLook,
) -> Result<Vec<Slide>, String> {
    let styles = ItemStyles::for_item(item);
    let sources = styles.sources(library as &dyn StyleLookup);
    Ok(if let Some(theme) = &options.theme {
        let theme = load_theme(theme, options.assets.as_deref())?;
        renderer.text(|text| {
            build_deck(
                Some(text),
                &theme,
                &DeckSource {
                    item,
                    slides: &resolved.slides,
                    library,
                    licence: options.licence.as_deref(),
                    footer: None,
                    look,
                    safe: opal_model::theme::SafeArea::NONE,
                    clock: None,
                },
                &[options.size],
            )
        })
    } else {
        let mut slides: Vec<Slide> = resolved
            .slides
            .iter()
            .map(|resolved_slide| Slide::from_resolved(resolved_slide, &sources, look))
            .collect();
        if options.fitting.same_size {
            SizeGroup::share(&mut slides);
        }
        slides
    })
}

/// Reads a theme item, with its images and fonts from `library`'s assets.
fn load_theme(path: &Path, library: Option<&Path>) -> Result<Arc<ThemeSpec>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let item = Item::from_slice(&bytes)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .item;
    let assets: Arc<dyn AssetSource> = match library {
        Some(folder) => Arc::new(FolderAssets::new(folder)),
        None => Arc::new(NoAssets),
    };
    ThemeSpec::from_item(&item, ThemeSource::Direct, assets)
        .ok_or_else(|| format!("{} is not a theme", path.display()))
}

/// Reads the item and resolves the variation and languages asked for.
fn resolve_item(options: &Options, input: &Path) -> Result<(Item, ResolvedVariation), String> {
    let bytes = std::fs::read(input).map_err(|e| format!("{}: {e}", input.display()))?;
    let loaded = Item::from_slice(&bytes).map_err(|e| format!("{}: {e}", input.display()))?;
    let item = loaded.item;
    let variation = options.variation.as_deref().map(VariationId::from);
    let languages = options.languages.as_ref().map(|list| LanguageChoice {
        primary: LanguageTag::from(list[0].as_str()),
        secondary: list.get(1).map(|tag| LanguageTag::from(tag.as_str())),
    });
    let resolved = item
        .resolve(variation.as_ref(), languages.as_ref())
        .map_err(|e| format!("{}: {e}", input.display()))?;
    if resolved.slides.is_empty() {
        return Err(format!("{} has no slides to render", input.display()));
    }
    if let Some(n) = options.slide
        && n > resolved.slides.len()
    {
        return Err(format!(
            "there is no slide {n}; {} has {} slides",
            input.display(),
            resolved.slides.len()
        ));
    }
    Ok((item, resolved))
}

fn apply_fit(options: &Options, style: &mut SlideStyle) {
    if options.fitting.no_balance {
        style.fit.balance = false;
    }
    if let Some(min) = options.fitting.min_size {
        style.fit.min_size = min;
    }
}

/// Warns about text below its minimum size, and lists fonts if asked.
fn report(renderer: &mut HeadlessRenderer, options: &Options, what: &str, slide: &Slide) {
    let (width, height) = options.size;
    let (fit, fonts) = renderer.text(|text| {
        let laid_out = text.lay_out(slide, width, height);
        let fonts = options
            .font_report
            .then(|| text.font_report(slide, &laid_out));
        (laid_out.fit(), fonts)
    });
    if fit.below_min {
        eprintln!(
            "warning: {what} needs text at {:.1} % of the height to fit at {width} × {height}, \
             below its minimum of {:.1} %; it overflows its box",
            fit.fits_at * 100.0,
            slide.style.fit.min_size * 100.0
        );
    }
    if let Some(fonts) = fonts {
        for font in &fonts.used {
            eprintln!("{what}: drawn with {} ({:?})", font.family, font.origin);
        }
        for family in &fonts.missing {
            eprintln!("{what}: {family} is not available; another font was used");
        }
    }
}

fn renderer(options: &Options) -> Result<HeadlessRenderer, String> {
    let gpu = opal_render::Gpu::new().map_err(|e| e.to_string())?;
    let pipeline = if options.cpu {
        Pipeline::Cpu
    } else {
        Pipeline::Gpu
    };
    let mut renderer = HeadlessRenderer::with_gpu(gpu, pipeline).map_err(|e| e.to_string())?;
    for path in &options.fonts {
        let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        if renderer.register_font(data).is_empty() {
            return Err(format!("{}: no fonts found in this file", path.display()));
        }
    }
    Ok(renderer)
}

/// Writes the frames of the transition from `before` (or nothing) into
/// `slide`, evenly spaced from start to end, as `PREFIX-t0.png` onwards.
fn write_transition(
    renderer: &mut HeadlessRenderer,
    options: &TransitionFrames,
    before: Option<Slide>,
    slide: Slide,
    (width, height): (u32, u32),
    prefix: &Path,
) -> Result<(), String> {
    let transition = Transition::new(options.kind, Duration::from_millis(500));
    let video = options
        .test_pattern
        .then(|| VideoFrames::new(renderer.gpu()));
    let mut pattern = TestPattern::new(width.min(1920), height.min(1080));
    let (from, to) = (before.map(Arc::new), Arc::new(slide));
    for frame in 0..options.frames {
        let t = f32::from(frame) / f32::from(options.frames - 1);
        if let Some(video) = &video {
            video.upload(&pattern.frame(t * transition.duration.as_secs_f32()));
        }
        let picture = Picture {
            from: from.clone(),
            mix: transition.easing.apply(t),
            transition,
            ..Picture::still(Some(to.clone()))
        };
        let png = renderer
            .render(&picture, video.as_ref(), width, height)
            .and_then(|image| Ok(image.to_png()?))
            .map_err(|e| e.to_string())?;
        let path = prefix.with_file_name(format!(
            "{}-t{frame}.png",
            prefix.file_name().unwrap_or_default().to_string_lossy()
        ));
        std::fs::write(&path, png).map_err(|e| format!("{}: {e}", path.display()))?;
        eprintln!("wrote {} ({width} × {height})", path.display());
    }
    Ok(())
}

fn write_png(
    renderer: &mut HeadlessRenderer,
    slide: &Slide,
    (width, height): (u32, u32),
    path: &Path,
) -> Result<(), String> {
    let png = renderer
        .render_slide_png(slide, width, height)
        .map_err(|e| e.to_string())?;
    std::fs::write(path, png).map_err(|e| format!("{}: {e}", path.display()))?;
    eprintln!("wrote {} ({width} × {height})", path.display());
    Ok(())
}

/// Every style item in `folder` (not its subfolders). Files that are not
/// items, or are items of another kind, are skipped.
fn load_styles(folder: &Path) -> Result<BTreeMap<StyleId, StyleDefinition>, String> {
    let entries = std::fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let mut styles = BTreeMap::new();
    for entry in entries {
        let path = entry
            .map_err(|e| format!("{}: {e}", folder.display()))?
            .path();
        if path.extension().is_none_or(|ext| ext != "opal") {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if let Some(style) = Item::from_slice(&bytes)
            .ok()
            .and_then(|loaded| StyleDefinition::from_item(&loaded.item))
        {
            styles.insert(style.id, style);
        }
    }
    Ok(styles)
}

/// A section id as part of a file name.
fn file_safe(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub fn parse_size(value: &str) -> Result<(u32, u32), String> {
    let (w, h) = value
        .split_once(['x', '×'])
        .ok_or_else(|| format!("size `{value}` should look like 1920x1080"))?;
    let parse = |s: &str| {
        s.trim()
            .parse::<u32>()
            .map_err(|_| format!("size `{value}` should look like 1920x1080"))
    };
    Ok((parse(w)?, parse(h)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn sizes_parse() {
        assert_eq!(parse_size("1920x1080"), Ok((1920, 1080)));
        assert_eq!(parse_size("1024×768"), Ok((1024, 768)));
        assert!(parse_size("1920").is_err());
        assert!(parse_size("ax1").is_err());
    }

    #[test]
    fn item_options_parse() {
        let options = parse(&args(&[
            "song.opal",
            "--variation",
            "youth",
            "--languages",
            "en, es",
            "--slide",
            "2",
            "--size",
            "1024x768",
            "--chords",
            "--out",
            "slides",
        ]))
        .unwrap();
        assert_eq!(options.input, Some("song.opal".into()));
        assert_eq!(options.out, Some("slides".into()));
        assert_eq!(options.variation.as_deref(), Some("youth"));
        assert_eq!(options.languages, Some(vec!["en".into(), "es".into()]));
        assert_eq!(options.slide, Some(2));
        assert_eq!(options.size, (1024, 768));
        assert!(options.chords);
        assert_eq!(
            parse(&args(&["a.opal", "--slide", "2", "--all"]))
                .unwrap()
                .slide,
            None
        );
    }

    #[test]
    fn bad_options_are_explained() {
        assert!(parse(&args(&["--slide", "0"])).is_err());
        assert!(parse(&args(&["--languages", "en,es,fr"])).is_err());
        assert!(parse(&args(&["a.opal", "b.opal"])).is_err());
        assert!(parse(&args(&["--frobnicate"])).is_err());
        assert!(parse(&args(&["--out"])).is_err());
    }

    #[test]
    fn section_ids_make_safe_file_names() {
        assert_eq!(file_safe("v1"), "v1");
        assert_eq!(file_safe("pre-chorus"), "pre-chorus");
        assert_eq!(file_safe("../x y"), "___x_y");
    }

    #[test]
    fn styles_load_from_a_folder() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas/examples");
        let styles = load_styles(&folder).unwrap();
        let names: Vec<_> = styles.values().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Emphasis", "Scripture reference"]);
    }
}
