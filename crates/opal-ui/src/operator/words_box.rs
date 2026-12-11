//! The words box of the editor window (`WordsBox`, `ui/words-box.slint`):
//! the sheet on show laid out with its formatting ([`crate::words`]), the
//! moves worked out on that layout, and what the box draws.
//!
//! Only one sheet of the editor is on show at a time (the words, an
//! arrangement's words or a translation, each on its own page), so the
//! editor has one layout: the sheet that last said it was shown has it.
//! The Import song window has a words box of its own (sheet
//! [`IMPORT_SHEET`]), with its own layout.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use opal_model::style::{StyleSources, resolve_marks};
use opal_model::{Run, StyleId};
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use super::Operator;
use crate::editing::draft::SheetOf;
use crate::words::colour::{Rgb, Surface};
use crate::words::layout::{Fonts, Look, Rect, Script, Setup, Span, WordsLayout};
use crate::words::navigate::{self, Clicks, Modifiers, Move};
use crate::{FluentTheme, WordsBand, WordsBox, WordsPiece, WordsPlace, WordsRect};

/// What a sheet's formatting is worked out from.
#[derive(PartialEq)]
struct SpansKey {
    of: SheetOf,
    text: String,
    revision: u64,
    background: [u8; 3],
}

/// The words box's state.
pub(super) struct WordsView {
    /// Made when a sheet is first shown: finding the computer's fonts takes
    /// a moment.
    layout: Option<WordsLayout>,
    /// The sheet laid out (`Sheet.where`), or -1.
    pub(super) place: i32,
    setup: Setup,
    dark: bool,
    /// Text being composed with an input method.
    composing: String,
    /// The selection: anchor and cursor.
    selection: (usize, usize),
    /// The cursor's place when it is shown at the end of a wrapped line
    /// rather than the start of the next.
    upstream: Option<usize>,
    /// The column a move up or down keeps, while the cursor is where that
    /// move put it.
    goal: Option<(usize, f32)>,
    clicks: Clicks,
    /// Clicks of the press being dragged: 1 moves the cursor, 2 by words,
    /// 3 by lines.
    dragging: u8,
    /// The words sheet's section headings: line, section type, step, and
    /// whether its label was guessed.
    pub(super) bands: Vec<(usize, i32, i32, bool)>,
    /// The formatting last worked out, and what it was worked out from.
    spans: Option<(SpansKey, Vec<Span>)>,
    pieces: Rc<VecModel<WordsPiece>>,
    highlights: Rc<VecModel<WordsRect>>,
    lines: Rc<VecModel<WordsRect>>,
    selected: Rc<VecModel<WordsRect>>,
    misspelt: Rc<VecModel<WordsRect>>,
    band_rows: Rc<VecModel<WordsBand>>,
}

impl Default for WordsView {
    fn default() -> Self {
        Self {
            layout: None,
            place: -1,
            setup: Setup {
                width: 0.0,
                size: 16.0,
                scale: 1.0,
            },
            dark: false,
            composing: String::new(),
            selection: (0, 0),
            upstream: None,
            goal: None,
            clicks: Clicks::default(),
            dragging: 0,
            bands: Vec::new(),
            spans: None,
            pieces: Rc::default(),
            highlights: Rc::default(),
            lines: Rc::default(),
            selected: Rc::default(),
            misspelt: Rc::default(),
            band_rows: Rc::default(),
        }
    }
}

/// Makes `model` hold `rows`, changing only the rows that differ, so the
/// box's `Text`s for unchanged lines are kept as they are.
fn sync<T: Clone + PartialEq + 'static>(model: &VecModel<T>, rows: &[T]) {
    let old = model.row_count();
    let new = rows.len();
    let same = |i: usize, row: &T| model.row_data(i).as_ref() == Some(row);
    let prefix = (0..old.min(new)).take_while(|&i| same(i, &rows[i])).count();
    let suffix = (0..old.min(new) - prefix)
        .take_while(|&k| same(old - 1 - k, &rows[new - 1 - k]))
        .count();
    let (old_middle, new_middle) = (old - prefix - suffix, new - prefix - suffix);
    for k in 0..old_middle.min(new_middle) {
        let i = prefix + k;
        if !same(i, &rows[i]) {
            model.set_row_data(i, rows[i].clone());
        }
    }
    for k in old_middle..new_middle {
        model.insert(prefix + k, rows[prefix + k].clone());
    }
    for _ in new_middle..old_middle {
        model.remove(prefix + new_middle);
    }
}

fn colour(rgb: Rgb) -> slint::Color {
    let [r, g, b] = rgb.to_rgb8();
    slint::Color::from_rgb_u8(r, g, b)
}

fn rgb(colour: slint::Color) -> (Rgb, f32) {
    (
        Rgb::from_rgb8(colour.red(), colour.green(), colour.blue()),
        f32::from(colour.alpha()) / 255.0,
    )
}

fn rect(r: Rect, fill: Rgb) -> WordsRect {
    WordsRect {
        x: r.x,
        y: r.y,
        width: r.width,
        height: r.height,
        colour: colour(fill),
    }
}

fn to_int(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

fn to_offset(n: i32) -> usize {
    usize::try_from(n).unwrap_or(0)
}

/// How the box shows words with `marks` (after their style): what
/// shows, kept legible later. A colour with transparency is drawn over
/// the box.
fn look_of(marks: &opal_model::Marks, background: Rgb) -> Look {
    let parse = |text: &Option<String>| text.as_deref().and_then(Rgb::parse);
    Look {
        bold: marks.b == Some(true),
        italic: marks.i == Some(true),
        underline: marks.u == Some(true),
        strikethrough: marks.s == Some(true),
        script: match (marks.sup, marks.sub) {
            (Some(true), _) => Script::Super,
            (_, Some(true)) => Script::Sub,
            _ => Script::Normal,
        },
        caps: match marks.caps {
            Some(opal_model::text::Caps::All) => opal_render::Caps::All,
            Some(opal_model::text::Caps::Small) => opal_render::Caps::Small,
            _ => opal_render::Caps::Normal,
        },
        colour: parse(&marks.color).map(|(fill, alpha)| fill.over(background, alpha)),
        highlight: parse(&marks.highlight),
    }
}

/// How long the box's own caret shows, and then doesn't: the system's
/// usual time (Windows 530 ms, GNOME 600 ms).
/// The Import song window's sheet, as `Sheet.where` numbers it.
pub(super) const IMPORT_SHEET: i32 = 10;

fn blink() -> Duration {
    Duration::from_millis(if cfg!(windows) { 530 } else { 600 })
}

impl Operator {
    /// The state of the words box sheet `place` is in.
    fn words_view(&self, place: i32) -> &RefCell<WordsView> {
        if place == IMPORT_SHEET {
            &self.import_words
        } else {
            &self.words
        }
    }

    /// Runs `f` with the words box sheet `place` is in, its window's theme
    /// and its window's scale.
    fn with_words_box(&self, place: i32, f: impl FnOnce(&WordsBox<'_>, &FluentTheme<'_>, f32)) {
        if place == IMPORT_SHEET {
            let window = self
                .import_song
                .borrow()
                .as_ref()
                .map(super::import_song::ImportSongView::window);
            if let Some(window) = window {
                f(
                    &window.global::<WordsBox<'_>>(),
                    &window.global::<FluentTheme<'_>>(),
                    window.window().scale_factor(),
                );
            }
        } else {
            f(
                &self.editor_window.global::<WordsBox<'_>>(),
                &self.editor_window.global::<FluentTheme<'_>>(),
                self.editor_window.window().scale_factor(),
            );
        }
    }

    /// Connects a words box's callbacks: the editor's, or a new Import
    /// song window's (`import`).
    pub(super) fn connect_words(&self, global: &WordsBox<'_>, import: bool) {
        {
            let view = self
                .words_view(if import { IMPORT_SHEET } else { 0 })
                .borrow();
            global.set_pieces(ModelRc::from(view.pieces.clone()));
            global.set_highlights(ModelRc::from(view.highlights.clone()));
            global.set_lines(ModelRc::from(view.lines.clone()));
            global.set_selection(ModelRc::from(view.selected.clone()));
            global.set_misspelt(ModelRc::from(view.misspelt.clone()));
            global.set_bands(ModelRc::from(view.band_rows.clone()));
        }
        // The box draws its caret itself on every system: the hidden
        // `TextInput`'s own is as see-through as its words.
        global.set_own_caret(true);
        global.set_blink(i64::try_from(blink().as_millis()).unwrap_or(0));
        let weak = self.this.clone();
        global.on_shown(move |place, width, size, dark| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    // Lines break at the window's scale, as the interface's
                    // own text does.
                    let mut scale = 1.0;
                    operator.with_words_box(place, |_, _, s| scale = s);
                    operator.words_shown(place, Setup { width, size, scale }, dark);
                }
            });
        });
        let weak = self.this.clone();
        global.on_composing(move |place, text| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    let changed = {
                        let mut view = operator.words_view(place).borrow_mut();
                        let changed = view.composing != text.as_str();
                        view.composing = text.to_string();
                        changed
                    };
                    if changed {
                        operator.words_lay_out(place);
                    }
                }
            });
        });
        let weak = self.this.clone();
        global.on_moved(move |place, anchor, cursor| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.words_moved(place, to_offset(anchor), to_offset(cursor));
                }
            });
        });
        let weak = self.this.clone();
        global.on_key(
            move |place, text, shift, control, alt, meta, anchor, cursor, page| {
                opal_crash::guard(|| {
                    let modifiers = Modifiers {
                        shift,
                        control,
                        alt,
                        meta,
                    };
                    weak.upgrade().map_or_else(WordsPlace::default, |operator| {
                        operator.words_key(
                            place,
                            &text,
                            modifiers,
                            (to_offset(anchor), to_offset(cursor)),
                            page,
                        )
                    })
                })
            },
        );
        let weak = self.this.clone();
        global.on_pointer(move |place, kind, x, y, shift, anchor, cursor| {
            opal_crash::guard(|| {
                weak.upgrade().map_or_else(WordsPlace::default, |operator| {
                    operator.words_pointer(
                        place,
                        kind,
                        (x, y),
                        shift,
                        (to_offset(anchor), to_offset(cursor)),
                    )
                })
            })
        });
        let weak = self.this.clone();
        global.on_hit(move |place, x, y| {
            opal_crash::guard(|| {
                weak.upgrade().map_or(-1, |operator| {
                    let view = operator.words_view(place).borrow();
                    match &view.layout {
                        Some(layout) if view.place == place => to_int(layout.hit(x, y).0),
                        _ => -1,
                    }
                })
            })
        });
    }

    /// Sheet `place` is on show with `setup`: it has the layout now.
    fn words_shown(&self, place: i32, setup: Setup, dark: bool) {
        {
            let mut view = self.words_view(place).borrow_mut();
            if view.place != place {
                view.composing.clear();
                view.upstream = None;
                view.goal = None;
            }
            view.place = place;
            view.setup = setup;
            view.dark = dark;
        }
        self.with_words_box(place, |global, _, _| global.set_where(place));
        self.words_lay_out(place);
    }

    /// Sheet `place`'s section headings changed (`show_sheet_lines`, or
    /// typing in Import song).
    pub(super) fn words_bands(&self, place: i32, bands: Vec<(usize, i32, i32, bool)>) {
        self.words_view(place).borrow_mut().bands = bands;
        self.words_lay_out(place);
    }

    /// Lays sheet `place` out again, if it is on show, and shows it: after
    /// its text, its formatting, the styles or the box changed. Lines that
    /// haven't changed are kept.
    pub(super) fn words_lay_out(&self, place: i32) {
        if self.words_view(place).borrow().place != place || place < 0 {
            return;
        }
        let text = self.sheet_text(place);
        let surface = self.words_surface(place);
        let spans = self.words_spans(place, &text, surface.background);
        let misspelt = self.misspelt(place, &text);
        let height = self.words_draw(place, &text, &spans, &misspelt, surface);
        self.with_words_box(place, |global, _, _| global.set_height(height));
        self.words_show_selection(place);
    }

    /// Lays out and shows `text`: returns its height.
    fn words_draw(
        &self,
        place: i32,
        text: &str,
        spans: &[Span],
        misspelt: &[Range<usize>],
        surface: Surface,
    ) -> f32 {
        let fields = self.words_fields();
        let mut view = self.words_view(place).borrow_mut();
        let view = &mut *view;
        let layout = view
            .layout
            .get_or_insert_with(|| WordsLayout::new(Fonts::system()));
        layout.set_fields(fields);
        let at = view.selection.1.min(text.len());
        let composing = (!view.composing.is_empty()).then_some((at, view.composing.as_str()));
        layout.set(text, spans, composing, view.setup, surface);
        let rows: Vec<WordsPiece> = layout
            .pieces()
            .map(|(_, piece)| WordsPiece {
                x: piece.rect.x,
                y: piece.rect.y,
                width: piece.rect.width,
                height: piece.rect.height,
                text: piece.text.as_str().into(),
                size: piece.size,
                weight: i32::from(piece.weight),
                italic: piece.italic,
                colour: colour(piece.colour),
            })
            .collect();
        sync(&view.pieces, &rows);
        let highlights: Vec<WordsRect> = layout
            .highlights()
            .map(|f| rect(f.rect, f.colour))
            .collect();
        sync(&view.highlights, &highlights);
        let lines: Vec<WordsRect> = layout.lines().map(|f| rect(f.rect, f.colour)).collect();
        sync(&view.lines, &lines);
        let marks: Vec<WordsRect> = misspelt
            .iter()
            .flat_map(|range| layout.cover(range.clone(), false))
            .map(|r| rect(r, surface.text))
            .collect();
        sync(&view.misspelt, &marks);
        let bands: Vec<WordsBand> = if place == 0 || place == IMPORT_SHEET {
            view.bands
                .iter()
                .filter_map(|&(line, colour, step, guessed)| {
                    let r = layout.paragraph(line)?;
                    Some(WordsBand {
                        y: r.y,
                        height: r.height,
                        colour,
                        step,
                        guessed,
                    })
                })
                .collect()
        } else {
            Vec::new()
        };
        sync(&view.band_rows, &bands);
        layout.height()
    }

    /// What each date field shows in the words: the service's date in each
    /// format (as [`crate::editing::lines::field_char`] numbers them), or
    /// "Date" while it isn't known.
    fn words_fields(&self) -> Vec<String> {
        use opal_model::text::{DATE_FIELD, DATE_FORMATS};
        let view = self.editor.borrow();
        DATE_FORMATS
            .iter()
            .map(|f| Some(*f))
            .chain([None])
            .map(|format| match view.fields.text(DATE_FIELD, format) {
                "" => self.text.text("editor-date"),
                text => text.to_owned(),
            })
            .collect()
    }

    /// What is behind the words: the box, and the selection over it; and
    /// the interface's text colour.
    fn words_surface(&self, place: i32) -> Surface {
        let black = Rgb::from_rgb8(0, 0, 0);
        let mut surface = Surface {
            background: Rgb::from_rgb8(255, 255, 255),
            selection: (black, 0.0),
            text: black,
        };
        self.with_words_box(place, |global, theme, _| {
            let (background, _) = rgb(global.get_background());
            let (selection, alpha) = rgb(theme.get_drop_fill().color());
            let (text, text_alpha) = rgb(theme.get_text().color());
            surface = Surface {
                background,
                selection: (selection, alpha),
                text: text.over(background, text_alpha),
            };
        });
        surface
    }

    /// The formatting that shows in sheet `place`'s `text`, after styles.
    fn words_spans(&self, place: i32, text: &str, background: Rgb) -> Vec<Span> {
        let Some(of) = self.sheet_of(place) else {
            return Vec::new();
        };
        let view = self.editor.borrow();
        let Some(draft) = &view.draft else {
            return Vec::new();
        };
        // The same words, draft and box as last time: the same spans.
        let key = SpansKey {
            of: of.clone(),
            text: text.to_owned(),
            revision: draft.revision(),
            background: background.to_rgb8(),
        };
        if let Some((cached, spans)) = &self.words.borrow().spans
            && *cached == key
        {
            return spans.clone();
        }
        let overrides: BTreeMap<StyleId, opal_model::Marks> = BTreeMap::new();
        let sources = StyleSources {
            theme_overrides: &overrides,
            library: &view.styles,
            fallbacks: &draft.item().style_fallbacks,
            palette: None,
        };
        let spans: Vec<Span> = draft
            .sheet_formatting(&of, &view.names, text)
            .into_iter()
            .filter_map(|found| {
                let run = Run {
                    style: found.style,
                    marks: found.marks,
                    ..Run::text("")
                };
                let look = look_of(&resolve_marks(&run, &sources).marks, background);
                (look != Look::default()).then_some(Span {
                    range: found.range,
                    look,
                })
            })
            .collect();
        self.words.borrow_mut().spans = Some((key, spans.clone()));
        spans
    }

    /// The library's styles changed: the words' looks may have.
    pub(super) fn words_styles_changed(&self) {
        self.words.borrow_mut().spans = None;
        self.forget_slide_picture();
    }

    /// The selection moved in sheet `place`.
    fn words_moved(&self, place: i32, anchor: usize, cursor: usize) {
        {
            let mut view = self.words_view(place).borrow_mut();
            if view.place != place {
                return;
            }
            view.selection = (anchor, cursor);
            if view.upstream != Some(cursor) {
                view.upstream = None;
            }
        }
        self.words_show_selection(place);
    }

    /// Shows the caret and the selection where they are now.
    fn words_show_selection(&self, place: i32) {
        let (caret, rects) = {
            let view = self.words_view(place).borrow();
            let Some(layout) = &view.layout else { return };
            let (anchor, cursor) = view.selection;
            let caret = layout.caret(cursor, view.upstream == Some(cursor));
            let rects: Vec<WordsRect> = layout
                .cover(anchor.min(cursor)..anchor.max(cursor), true)
                .into_iter()
                .map(|r| rect(r, Rgb::from_rgb8(0, 0, 0)))
                .collect();
            (caret, rects)
        };
        sync(&self.words_view(place).borrow().selected, &rects);
        self.with_words_box(place, |global, _, _| {
            global.set_caret_x(caret.x);
            global.set_caret_y(caret.y);
            global.set_caret_height(caret.height);
        });
    }

    /// A key in sheet `place`, before its `TextInput` has it: where a move
    /// by what is on screen puts the selection.
    fn words_key(
        &self,
        place: i32,
        key: &str,
        modifiers: Modifiers,
        (anchor, cursor): (usize, usize),
        page: f32,
    ) -> WordsPlace {
        let none = WordsPlace::default();
        // Undo and Redo are the editor's, which knows of every change to
        // the item, not the `TextInput`'s (its typing only). Command on a
        // Mac is `control` here. Import song's are its `TextInput`'s.
        if place != IMPORT_SHEET && modifiers.control && !modifiers.alt && !modifiers.meta {
            let redo = match key.to_lowercase().as_str() {
                "z" => Some(modifiers.shift),
                "y" if !cfg!(target_vendor = "apple") => Some(true),
                _ => None,
            };
            if let Some(redo) = redo {
                let (anchor, cursor) = self
                    .editor_history(redo)
                    .map_or((anchor, cursor), |undone| undone.selection);
                return WordsPlace {
                    handled: true,
                    anchor: to_int(anchor),
                    cursor: to_int(cursor),
                    delete: false,
                };
            }
        }
        let Some(step) = navigate::shortcut(key, modifiers, cfg!(target_vendor = "apple")) else {
            return none;
        };
        let read_only = place != IMPORT_SHEET
            && self
                .editor
                .borrow()
                .draft
                .as_ref()
                .is_none_or(crate::editing::draft::Draft::is_read_only);
        let mut view = self.words_view(place).borrow_mut();
        let view = &mut *view;
        let Some(layout) = view.layout.as_ref().filter(|_| view.place == place) else {
            return none;
        };
        let upstream = view.upstream == Some(cursor);
        let caret = layout.caret(cursor, upstream);
        let goal = view
            .goal
            .filter(|(at, _)| *at == cursor)
            .map_or(caret.x, |(_, x)| x);
        let line = caret.height;
        let ((to, to_upstream), keeps_goal) = match step {
            Move::LineUp => (layout.vertical(cursor, upstream, goal, -line), true),
            Move::LineDown => (layout.vertical(cursor, upstream, goal, line), true),
            Move::PageUp => (
                layout.vertical(cursor, upstream, goal, -(page - line).max(line)),
                true,
            ),
            Move::PageDown => (
                layout.vertical(cursor, upstream, goal, (page - line).max(line)),
                true,
            ),
            Move::LineStart => (layout.line_bounds(cursor, upstream).0, false),
            Move::LineEnd => (layout.line_bounds(cursor, upstream).1, false),
            Move::DeleteToLineStart => {
                if read_only || anchor != cursor {
                    return none;
                }
                let (start, _) = layout.line_bounds(cursor, upstream).0;
                return WordsPlace {
                    handled: true,
                    anchor: to_int(start),
                    cursor: to_int(cursor),
                    // Nothing before the cursor on its line: nothing to
                    // delete.
                    delete: start != cursor,
                };
            }
        };
        view.upstream = to_upstream.then_some(to);
        view.goal = keeps_goal.then_some((to, goal));
        WordsPlace {
            handled: true,
            anchor: to_int(if modifiers.shift { anchor } else { to }),
            cursor: to_int(to),
            delete: false,
        }
    }

    /// The pointer in sheet `place`: pressed (0), dragged (1) or let go (2)
    /// at `point` in the text.
    fn words_pointer(
        &self,
        place: i32,
        kind: i32,
        (x, y): (f32, f32),
        shift: bool,
        (anchor, _): (usize, usize),
    ) -> WordsPlace {
        let none = WordsPlace::default();
        let mut view = self.words_view(place).borrow_mut();
        let view = &mut *view;
        let Some(layout) = view.layout.as_ref().filter(|_| view.place == place) else {
            return none;
        };
        let (at, upstream) = layout.hit(x, y);
        let text = layout.text();
        let count = match kind {
            0 => {
                let count =
                    view.clicks
                        .press(Instant::now(), (x, y), navigate::double_click_time());
                view.dragging = count;
                count
            }
            1 if view.dragging > 0 => view.dragging,
            _ => {
                view.dragging = 0;
                return none;
            }
        };
        // A press starts from where it is, unless Shift keeps the anchor;
        // a drag keeps the anchor.
        let from = if kind == 0 && !shift { at } else { anchor };
        let (anchor, cursor) = match count {
            1 => (from, at),
            2 => navigate::words(text, from, at),
            _ => navigate::lines(text, from, at),
        };
        view.goal = None;
        view.upstream = (count == 1 && upstream).then_some(cursor);
        WordsPlace {
            handled: true,
            anchor: to_int(anchor),
            cursor: to_int(cursor),
            delete: false,
        }
    }
}

/// The misspelt words' ranges, for sheets the spelling checks.
impl Operator {
    fn misspelt(&self, place: i32, text: &str) -> Vec<Range<usize>> {
        let field = match place {
            0 | 1 => to_offset(place),
            IMPORT_SHEET => super::spelling::IMPORT_FIELD,
            _ => return Vec::new(),
        };
        self.spelling_marks(field, text)
    }
}
