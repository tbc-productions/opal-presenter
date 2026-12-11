//! The words box's layout, with the bundled Inter font so results don't
//! depend on the computer's fonts.

use super::*;

fn layout() -> WordsLayout {
    WordsLayout::new(Fonts::only(opal_render::fonts::BUNDLED[0].data))
}

const SETUP: Setup = Setup {
    width: 300.0,
    size: 16.0,
    scale: 2.0,
};

fn surface() -> Surface {
    Surface {
        background: Rgb::from_rgb8(0x1b, 0x1c, 0x21),
        selection: (Rgb::from_rgb8(0x60, 0xcd, 0xff), 0.22),
        text: Rgb::from_rgb8(255, 255, 255),
    }
}

fn look(f: impl FnOnce(&mut Look)) -> Look {
    let mut look = Look::default();
    f(&mut look);
    look
}

/// Made-up words with every kind of formatting, one line wrapping.
const TEXT: &str = "Verse 1\nLanterns on the harbour glow\nEvery window painted gold\n\nFerry lights and H2O on the 1st sand\nA long line of made-up filler words that keeps going on and on so it wraps across the edge with bold words carried over the wrap";

fn at(word: &str) -> Range<usize> {
    let start = TEXT.find(word).unwrap();
    start..start + word.len()
}

fn spans() -> Vec<Span> {
    let span = |word: &str, f: fn(&mut Look)| Span {
        range: at(word),
        look: look(f),
    };
    vec![
        span("harbour", |l| l.bold = true),
        span("window", |l| l.italic = true),
        span("gold", |l| {
            l.bold = true;
            l.italic = true;
            l.underline = true;
        }),
        span("Ferry", |l| l.caps = Caps::Small),
        span("lights", |l| l.caps = Caps::All),
        Span {
            range: at("H2O").start + 1..at("H2O").start + 2,
            look: look(|l| l.script = Script::Sub),
        },
        Span {
            range: at("1st").start + 1..at("1st").end,
            look: look(|l| l.script = Script::Super),
        },
        span("sand", |l| {
            l.strikethrough = true;
            l.colour = Some(Rgb::from_rgb8(0x1a, 0x2a, 0x80));
            l.highlight = Some((Rgb::from_rgb8(0xf5, 0xe0, 0x30), 1.0));
        }),
        span("bold words carried over the wrap", |l| l.bold = true),
    ]
}

fn laid_out() -> WordsLayout {
    let mut words = layout();
    words.set(TEXT, &spans(), None, SETUP, surface());
    words
}

fn boundaries(text: &str) -> Vec<usize> {
    text.char_indices()
        .map(|(i, _)| i)
        .chain([text.len()])
        .collect()
}

#[test]
fn every_character_boundary_is_found_again_under_its_caret() {
    let words = laid_out();
    for offset in boundaries(TEXT) {
        for upstream in [false, true] {
            let caret = words.caret(offset, upstream);
            let (found, _) = words.hit(caret.x, caret.y + caret.height / 2.0);
            assert_eq!(
                found, offset,
                "the caret at {offset} ({upstream}) is at {caret:?}"
            );
        }
    }
}

#[test]
fn carets_move_right_along_each_line() {
    let words = laid_out();
    let mut last: Option<Rect> = None;
    for offset in boundaries(TEXT) {
        let caret = words.caret(offset, false);
        if let Some(last) = last
            && (last.y - caret.y).abs() < 0.01
        {
            assert!(caret.x > last.x, "{offset}: {caret:?} after {last:?}");
        }
        last = Some(caret);
    }
}

#[test]
fn bold_words_are_wider_and_wrap_sooner() {
    let mut plain = layout();
    plain.set(TEXT, &[], None, SETUP, surface());
    let words = laid_out();
    let gold = at("gold");
    let width = |w: &WordsLayout| w.caret(gold.end, false).x - w.caret(gold.start, false).x;
    assert!(
        width(&words) > width(&plain) * 1.02,
        "{} vs {}",
        width(&words),
        width(&plain)
    );
    assert!(words.height() >= plain.height());
}

#[test]
fn each_piece_starts_where_its_first_character_is() {
    let words = laid_out();
    let pieces: Vec<Piece> = words.pieces().map(|(_, piece)| piece).collect();
    assert!(
        pieces
            .iter()
            .any(|p| p.weight == BOLD && p.text.contains("harbour"))
    );
    assert!(pieces.iter().any(|p| p.italic && p.text == "window"));
    // Capitals are drawn; the words keep their letters.
    assert!(pieces.iter().any(|p| p.text == "LIGHTS"));
    let small = pieces.iter().find(|p| p.text == "ERRY").unwrap();
    assert!(small.size < 16.0 * 0.8);
    // Superscript and subscript are smaller.
    let sub = pieces.iter().find(|p| p.text == "2").unwrap();
    assert!((sub.size - 16.0 * SCRIPT_SIZE).abs() < 0.01);
    let plain = pieces.iter().find(|p| p.text.starts_with("Every")).unwrap();
    assert!(sub.rect.y > plain.rect.y - 30.0);
    // Each piece starts at its first character's caret.
    for (word, shown) in [
        ("harbour", "harbour"),
        ("window", "window"),
        ("gold", "gold"),
        ("sand", "sand"),
        ("lights", "LIGHTS"),
    ] {
        let piece = pieces.iter().find(|p| p.text == shown).unwrap();
        let caret = words.caret(at(word).start, false);
        assert!(
            (caret.x - piece.rect.x).abs() < 0.01,
            "{piece:?} at {caret:?}"
        );
    }
}

#[test]
fn highlights_and_lines_go_with_their_words() {
    let words = laid_out();
    let sand = at("sand");
    let start = words.caret(sand.start, false);
    let end = words.caret(sand.end, false);
    let highlight = words.highlights().next().unwrap();
    assert!((highlight.rect.x - start.x).abs() < 0.01);
    assert!((highlight.rect.x + highlight.rect.width - end.x).abs() < 0.01);
    // "gold" underlined, "sand" struck through.
    assert_eq!(words.lines().count(), 2);
}

#[test]
fn lines_stay_even() {
    let words = laid_out();
    let heights: Vec<f32> = boundaries(TEXT)
        .into_iter()
        .map(|offset| words.caret(offset, false).height)
        .collect();
    let first = heights[0];
    assert!(
        heights.iter().all(|h| (h - first).abs() < 0.01),
        "{heights:?}"
    );
}

#[test]
fn moving_up_and_down_keeps_the_column() {
    let words = laid_out();
    let start = at("painted").start;
    let caret = words.caret(start, false);
    let (up, _) = words.vertical(start, false, caret.x, -caret.height);
    assert!(
        (words.caret(up, false).x - caret.x).abs() < 8.0,
        "{:?}",
        &TEXT[..up]
    );
    assert!(words.caret(up, false).y < caret.y);
    let (down, _) = words.vertical(up, false, caret.x, caret.height);
    assert_eq!(down, start);
    // Past the first line: the start; past the last: the end.
    assert_eq!(words.vertical(3, false, 0.0, -caret.height).0, 0);
    assert_eq!(
        words.vertical(TEXT.len() - 2, false, 0.0, caret.height).0,
        TEXT.len()
    );
    // Down from the start of a wrapped line reaches its second line.
    let long = at("A long").start;
    let (next, _) = words.vertical(long, false, 0.0, caret.height);
    assert!(next > long && next < TEXT.len(), "{next}");
    assert!(words.caret(next, false).y > words.caret(long, false).y);
}

#[test]
fn a_wrapped_line_has_its_own_start_and_end() {
    let words = laid_out();
    let long = at("A long").start;
    let ((start, _), (end, upstream)) = words.line_bounds(long + 2, false);
    assert_eq!(start, long);
    assert!(upstream, "a wrapped line ends upstream");
    assert!(end < TEXT.len());
    // Its end shows at the end of the line, not at the next one's start.
    assert!(words.caret(end, true).y < words.caret(end, false).y);
    let ((next, _), (last, _)) = words.line_bounds(end, false);
    assert_eq!(next, end);
    assert!(last > next);
    // The last line of a paragraph ends at its line break.
    let ((_, _), (end, upstream)) = words.line_bounds(at("Lanterns").start, false);
    assert_eq!(end, at("glow").end);
    assert!(!upstream);
}

#[test]
fn a_selection_covers_its_lines_and_the_breaks_between() {
    let words = laid_out();
    let rects = words.cover(at("harbour").start..at("painted").start, true);
    // The rest of the first line, its line break, and the second line up
    // to "painted".
    assert_eq!(rects.len(), 3, "{rects:?}");
    assert!(rects[2].y > rects[0].y);
    assert_eq!(words.cover(5..5, true), []);
}

#[test]
fn composed_text_shows_at_the_caret_and_moves_what_follows() {
    let mut words = layout();
    let glow = at("glow").start;
    words.set(TEXT, &[], None, SETUP, surface());
    let caret = words.caret(glow, false);
    let after = words.caret(glow + 1, false);
    words.set(TEXT, &[], Some((glow, "é")), SETUP, surface());
    assert!((words.caret(glow, false).x - caret.x).abs() < 0.01);
    assert!(words.caret(glow + 1, false).x > after.x);
    // Composed text is underlined.
    assert_eq!(words.lines().count(), 1);
}

#[test]
fn unchanged_lines_are_kept_when_one_changes() {
    let mut words = laid_out();
    let before: Vec<Piece> = words.pieces().map(|(_, p)| p).collect();
    let glow = at("glow").start;
    let changed = TEXT.replacen("glow", "glows", 1);
    let mut spans = spans();
    for span in &mut spans {
        if span.range.start > glow {
            span.range = span.range.start + 1..span.range.end + 1;
        }
    }
    words.set(&changed, &spans, None, SETUP, surface());
    let after: Vec<Piece> = words.pieces().map(|(_, p)| p).collect();
    assert_eq!(before.len(), after.len());
    assert_eq!(before[0], after[0]);
    assert_eq!(before.last(), after.last());
}

#[test]
#[ignore = "prints the computer's interface font metrics"]
fn system_metrics() {
    let mut fonts = Fonts::system();
    for (w, i) in [(400, false), (700, false), (400, true)] {
        eprintln!("ratio {w} {i}: {}", fonts.ratio(w, i));
    }
    let mut words = WordsLayout::new(Fonts::system());
    let setup = Setup {
        width: 300.0,
        size: 16.0,
        scale: 2.0,
    };
    words.set("Ag\nAg", &[], None, setup, surface());
    eprintln!(
        "caret {:?} {:?}",
        words.caret(0, false),
        words.caret(3, false)
    );
    let (b, h) = words.fonts.baseline("Ag", 16.0, (400, false), 2.0);
    eprintln!("baseline {b} height {h}");
}

#[test]
fn a_long_song_types_quickly() {
    let mut words = layout();
    let mut text = String::new();
    let mut spans = Vec::new();
    for i in 0..200 {
        let start = text.len();
        text.push_str("Made-up filler words for line ");
        text.push_str(&i.to_string());
        text.push_str(" with some bold and red ones\n");
        spans.push(Span {
            range: start + 8..start + 14,
            look: look(|l| l.bold = true),
        });
        spans.push(Span {
            range: start + 15..start + 20,
            look: look(|l| l.colour = Some(Rgb::from_rgb8(0xe0, 0x20, 0x20))),
        });
    }
    words.set(&text, &spans, None, SETUP, surface());
    let started = std::time::Instant::now();
    let typed = text.replacen("line 100 ", "line 100 x", 1);
    for span in &mut spans {
        if span.range.start > text.find("line 100 ").unwrap() {
            span.range = span.range.start + 1..span.range.end + 1;
        }
    }
    words.set(&typed, &spans, None, SETUP, surface());
    let took = started.elapsed();
    eprintln!("a letter typed in a 200-line song: {took:?}");
    assert!(took < std::time::Duration::from_millis(250), "{took:?}");
}

#[test]
fn a_date_field_shows_its_date_shaded_as_one_character() {
    let date = crate::editing::lines::field_char("date", None).unwrap();
    let text = format!("On {date} at");
    let mut layout = layout();
    let mut fields = vec![String::new(); 7];
    fields[6] = "Sunday 7 December".to_owned();
    layout.set_fields(fields);
    layout.set(&text, &[], None, SETUP, surface());
    let shown: String = layout.pieces().map(|(_, p)| p.text).collect();
    assert!(shown.contains("Sunday 7 December"), "{shown}");
    assert_eq!(layout.highlights().count(), 1);
    // The cursor steps over it in one go: the caret after it is beyond
    // the whole date.
    let before = layout.caret(3, false);
    let after = layout.caret(3 + date.len_utf8(), false);
    assert!(after.x - before.x > 60.0);
}
