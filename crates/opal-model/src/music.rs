//! Notes, keys and chords, and transposing chords between keys.
//!
//! Chords are written the way lead sheets write them: a root (`A` to `G`,
//! with `#` or `b`), any suffix (`m`, `7`, `sus4`, `maj7`, `m7b5`, `6/9`),
//! and an optional bass note after `/` (`D/F#`). `♯` and `♭` are read as
//! `#` and `b`; Opal always writes the ASCII forms.
//!
//! Transposed chords are spelled for the target key: sharps in sharp keys
//! (G, D, A, E, B, F#, C# and their relative minors), flats in flat keys
//! (F, Bb, Eb, Ab, Db, Gb, Cb and theirs), and in C major and A minor the
//! usual lead-sheet mix of C#, Eb, F#, Ab and Bb. A chord on the key's own
//! tonic is always spelled as the key is.

use std::fmt;
use std::str::FromStr;

/// A note letter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[allow(missing_docs)]
pub enum Letter {
    C,
    D,
    E,
    F,
    G,
    A,
    B,
}

impl Letter {
    const fn from_byte(byte: u8) -> Option<Self> {
        Some(match byte {
            b'C' => Self::C,
            b'D' => Self::D,
            b'E' => Self::E,
            b'F' => Self::F,
            b'G' => Self::G,
            b'A' => Self::A,
            b'B' => Self::B,
            _ => return None,
        })
    }

    const fn pitch_class(self) -> u8 {
        match self {
            Self::C => 0,
            Self::D => 2,
            Self::E => 4,
            Self::F => 5,
            Self::G => 7,
            Self::A => 9,
            Self::B => 11,
        }
    }

    /// Position on the circle of fifths, with C at 0.
    const fn fifths(self) -> i32 {
        match self {
            Self::F => -1,
            Self::C => 0,
            Self::G => 1,
            Self::D => 2,
            Self::A => 3,
            Self::E => 4,
            Self::B => 5,
        }
    }

    const fn as_char(self) -> char {
        match self {
            Self::C => 'C',
            Self::D => 'D',
            Self::E => 'E',
            Self::F => 'F',
            Self::G => 'G',
            Self::A => 'A',
            Self::B => 'B',
        }
    }
}

/// A sharp, a flat or neither.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Accidental {
    /// No accidental.
    Natural,
    /// `#`
    Sharp,
    /// `b`
    Flat,
}

/// A spelled note, such as `F#` or `Bb`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Note {
    /// The letter.
    pub letter: Letter,
    /// The accidental.
    pub accidental: Accidental,
}

impl Note {
    /// A note.
    #[must_use]
    pub const fn new(letter: Letter, accidental: Accidental) -> Self {
        Self { letter, accidental }
    }

    /// The pitch class, 0 (C) to 11 (B).
    #[must_use]
    pub const fn pitch_class(self) -> u8 {
        let base = self.letter.pitch_class();
        match self.accidental {
            Accidental::Natural => base,
            Accidental::Sharp => (base + 1) % 12,
            Accidental::Flat => (base + 11) % 12,
        }
    }

    const fn fifths(self) -> i32 {
        let base = self.letter.fifths();
        match self.accidental {
            Accidental::Natural => base,
            Accidental::Sharp => base + 7,
            Accidental::Flat => base - 7,
        }
    }

    /// Reads a note from the start of `text`, returning it and the bytes it
    /// used.
    fn parse_prefix(text: &str) -> Option<(Self, usize)> {
        let letter = Letter::from_byte(*text.as_bytes().first()?)?;
        let (accidental, len) = accidental_prefix(&text[1..]);
        Some((Self::new(letter, accidental), 1 + len))
    }
}

impl fmt::Display for Note {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use fmt::Write as _;
        f.write_char(self.letter.as_char())?;
        match self.accidental {
            Accidental::Natural => Ok(()),
            Accidental::Sharp => f.write_char('#'),
            Accidental::Flat => f.write_char('b'),
        }
    }
}

impl FromStr for Note {
    type Err = InvalidMusic;
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match Self::parse_prefix(text) {
            Some((note, len)) if len == text.len() => Ok(note),
            _ => Err(InvalidMusic::Note(text.to_owned())),
        }
    }
}

/// A musical key: a tonic and whether it is minor. Written `G`, `F#m`, `Bb`
/// or `Ebm`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Key {
    /// The tonic.
    pub tonic: Note,
    /// Minor rather than major.
    pub minor: bool,
}

/// How a key spells notes that are a semitone between two letters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spelling {
    /// C major and A minor: C#, Eb, F#, Ab, Bb.
    Natural,
    /// Sharp keys: C#, D#, F#, G#, A#.
    Sharps,
    /// Flat keys: Db, Eb, Gb, Ab, Bb.
    Flats,
}

impl Key {
    /// A key.
    #[must_use]
    pub const fn new(tonic: Note, minor: bool) -> Self {
        Self { tonic, minor }
    }

    /// Reads a key as the format writes it: a note, then `m` for minor.
    pub fn parse(text: &str) -> Result<Self, InvalidMusic> {
        let invalid = || InvalidMusic::Key(text.to_owned());
        let (tonic, len) = Note::parse_prefix(text).ok_or_else(invalid)?;
        // The format only uses ASCII accidentals in keys.
        if text[1..len].contains(['♯', '♭']) {
            return Err(invalid());
        }
        match &text[len..] {
            "" => Ok(Self::new(tonic, false)),
            "m" => Ok(Self::new(tonic, true)),
            _ => Err(invalid()),
        }
    }

    /// Sharps or flats on the circle of fifths: positive for sharps,
    /// negative for flats (D major and B minor are 2, Bb major is -2).
    #[must_use]
    pub const fn signature(self) -> i32 {
        let fifths = self.tonic.fifths();
        if self.minor { fifths - 3 } else { fifths }
    }

    /// How this key spells accidentals.
    #[must_use]
    pub const fn spelling(self) -> Spelling {
        match self.signature() {
            0 => Spelling::Natural,
            n if n > 0 => Spelling::Sharps,
            _ => Spelling::Flats,
        }
    }

    /// The name of pitch class `pitch_class` (0 to 11) in this key.
    #[must_use]
    pub fn spell(self, pitch_class: u8) -> Note {
        use Accidental::{Flat, Natural, Sharp};
        use Letter::{A, B, C, D, E, F, G};
        let pitch_class = pitch_class % 12;
        if pitch_class == self.tonic.pitch_class() {
            return self.tonic;
        }
        let table: [Note; 12] = match self.spelling() {
            Spelling::Natural => [
                Note::new(C, Natural),
                Note::new(C, Sharp),
                Note::new(D, Natural),
                Note::new(E, Flat),
                Note::new(E, Natural),
                Note::new(F, Natural),
                Note::new(F, Sharp),
                Note::new(G, Natural),
                Note::new(A, Flat),
                Note::new(A, Natural),
                Note::new(B, Flat),
                Note::new(B, Natural),
            ],
            Spelling::Sharps => [
                Note::new(C, Natural),
                Note::new(C, Sharp),
                Note::new(D, Natural),
                Note::new(D, Sharp),
                Note::new(E, Natural),
                Note::new(F, Natural),
                Note::new(F, Sharp),
                Note::new(G, Natural),
                Note::new(G, Sharp),
                Note::new(A, Natural),
                Note::new(A, Sharp),
                Note::new(B, Natural),
            ],
            Spelling::Flats => [
                Note::new(C, Natural),
                Note::new(D, Flat),
                Note::new(D, Natural),
                Note::new(E, Flat),
                Note::new(E, Natural),
                Note::new(F, Natural),
                Note::new(G, Flat),
                Note::new(G, Natural),
                Note::new(A, Flat),
                Note::new(A, Natural),
                Note::new(B, Flat),
                Note::new(B, Natural),
            ],
        };
        table[usize::from(pitch_class)]
    }
}

impl Key {
    /// The usual key on `pitch_class` (0 C to 11 B): for majors C, Db, D,
    /// Eb, E, F, F#, G, Ab, A, Bb and B; for minors Cm, C#m, Dm, Ebm, Em,
    /// Fm, F#m, Gm, G#m, Am, Bbm and Bm. These are the spellings with the
    /// fewest sharps or flats (F# and Ebm where both have six).
    #[must_use]
    pub const fn standard(pitch_class: u8, minor: bool) -> Self {
        use Accidental::{Flat, Natural, Sharp};
        use Letter::{A, B, C, D, E, F, G};
        let (letter, accidental) = match (pitch_class % 12, minor) {
            (0, _) => (C, Natural),
            (1, false) => (D, Flat),
            (1, true) => (C, Sharp),
            (2, _) => (D, Natural),
            (3, _) => (E, Flat),
            (4, _) => (E, Natural),
            (5, _) => (F, Natural),
            (6, _) => (F, Sharp),
            (7, _) => (G, Natural),
            (8, false) => (A, Flat),
            (8, true) => (G, Sharp),
            (9, _) => (A, Natural),
            (10, _) => (B, Flat),
            _ => (B, Natural),
        };
        Self::new(Note::new(letter, accidental), minor)
    }

    /// The key `semitones` higher (or lower, when negative), spelled as
    /// [`Key::standard`] spells it.
    #[must_use]
    pub const fn shifted(self, semitones: i32) -> Self {
        let pitch = (self.tonic.pitch_class() as i32 + semitones).rem_euclid(12);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "rem_euclid(12) is 0 to 11"
        )]
        Self::standard(pitch as u8, self.minor)
    }

    /// The key a chord suggests when it is a song's first: its root, minor
    /// when the chord is (`Am7`, `Emin`, `E-7`), major otherwise (`Cmaj7`).
    #[must_use]
    pub fn of_chord(chord: &Chord) -> Self {
        let suffix = chord.suffix.as_str();
        let minor =
            (suffix.starts_with('m') && !suffix.starts_with("maj")) || suffix.starts_with('-');
        Self::new(chord.root, minor)
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.tonic, if self.minor { "m" } else { "" })
    }
}

impl FromStr for Key {
    type Err = InvalidMusic;
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

/// A chord: a root, a suffix and an optional bass note.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Chord {
    /// The root, such as `F#` in `F#m7`.
    pub root: Note,
    /// Everything between the root and the bass, such as `m7`. May be empty.
    pub suffix: String,
    /// The bass note of a slash chord, such as `F#` in `D/F#`.
    pub bass: Option<Note>,
}

impl Chord {
    /// Reads a chord. Text that is not a chord (`N.C.`, `x2`, a lowercase
    /// root, anything with spaces or brackets) is an error; callers keep
    /// such text as it is.
    pub fn parse(text: &str) -> Result<Self, InvalidMusic> {
        Self::parse_with(text, Note::parse_prefix)
    }

    /// Reads a chord whose notes `note` reads (a prefix reader returning
    /// the note and the bytes it used).
    fn parse_with(
        text: &str,
        note: impl Fn(&str) -> Option<(Note, usize)>,
    ) -> Result<Self, InvalidMusic> {
        let invalid = || InvalidMusic::Chord(text.to_owned());
        let (root, len) = note(text).ok_or_else(invalid)?;
        let rest = &text[len..];
        if rest.contains(|c: char| c.is_whitespace() || matches!(c, '[' | ']' | '\\')) {
            return Err(invalid());
        }
        // A bass note is whatever follows the last `/`, if it is a note:
        // `C6/9` keeps `6/9` as its suffix.
        if let Some(slash) = rest.rfind('/')
            && let Some(bass) = note(&rest[slash + 1..])
                .filter(|(_, used)| *used == rest.len() - slash - 1)
                .map(|(bass, _)| bass)
        {
            return Ok(Self {
                root,
                suffix: rest[..slash].to_owned(),
                bass: Some(bass),
            });
        }
        Ok(Self {
            root,
            suffix: rest.to_owned(),
            bass: None,
        })
    }

    /// The chord moved by `transposition`, spelled for its target key.
    #[must_use]
    pub fn transposed(&self, transposition: &Transposition) -> Self {
        let shift = |note: Note| {
            transposition
                .to
                .spell(note.pitch_class() + transposition.semitones)
        };
        Self {
            root: shift(self.root),
            suffix: self.suffix.clone(),
            bass: self.bass.map(shift),
        }
    }
}

impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.root, self.suffix)?;
        if let Some(bass) = self.bass {
            write!(f, "/{bass}")?;
        }
        Ok(())
    }
}

impl FromStr for Chord {
    type Err = InvalidMusic;
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

/// How people read and write chord names. Files always hold English names
/// (`Bb`, `B`, `F#m`); a notation only changes how chords are shown and
/// how typed chords are read.
///
/// - **English**: `C D E F G A B`, with `#` and `b`.
/// - **German**: as English, except that B natural is `H` and B flat is
///   `B` (`Hm7`, `B/D`). `Bb` is read as B flat too.
/// - **Neo-Latin** (French, Italian, Spanish, Portuguese): `Do Re Mi Fa
///   Sol La Si`, with `#` and `b` (`Lam`, `Re/Fa#`, `Sib`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Notation {
    /// `C D E F G A B`.
    #[default]
    English,
    /// `C D E F G A H`, with `B` for B flat.
    German,
    /// `Do Re Mi Fa Sol La Si`.
    NeoLatin,
}

/// Neo-Latin note names, by letter.
const NEO_LATIN: [(&str, Letter); 7] = [
    ("Sol", Letter::G),
    ("Do", Letter::C),
    ("Re", Letter::D),
    ("Mi", Letter::E),
    ("Fa", Letter::F),
    ("La", Letter::A),
    ("Si", Letter::B),
];

impl Notation {
    /// A note's name in this notation, such as `H`, `Sib` or `F#`.
    #[must_use]
    pub fn note_name(self, note: Note) -> String {
        let accidental = match note.accidental {
            Accidental::Natural => "",
            Accidental::Sharp => "#",
            Accidental::Flat => "b",
        };
        match self {
            Self::German if note.letter == Letter::B => match note.accidental {
                Accidental::Flat => "B".to_owned(),
                _ => format!("H{accidental}"),
            },
            Self::English | Self::German => note.to_string(),
            Self::NeoLatin => {
                let name = NEO_LATIN
                    .iter()
                    .find(|(_, letter)| *letter == note.letter)
                    .map_or("", |(name, _)| *name);
                format!("{name}{accidental}")
            }
        }
    }

    /// A chord's name in this notation: `Hm7/F#` in German, `Lam/Do` in
    /// neo-Latin. Suffixes are kept as written.
    #[must_use]
    pub fn chord_name(self, chord: &Chord) -> String {
        let mut name = self.note_name(chord.root);
        name.push_str(&chord.suffix);
        if let Some(bass) = chord.bass {
            name.push('/');
            name.push_str(&self.note_name(bass));
        }
        name
    }

    /// A key's name in this notation, such as `H`, `Hm` or `Solm`.
    #[must_use]
    pub fn key_name(self, key: Key) -> String {
        format!(
            "{}{}",
            self.note_name(key.tonic),
            if key.minor { "m" } else { "" }
        )
    }

    /// Reads a chord written in this notation.
    pub fn parse_chord(self, text: &str) -> Result<Chord, InvalidMusic> {
        match self {
            Self::English => Chord::parse(text),
            Self::German => Chord::parse_with(text, german_note),
            Self::NeoLatin => Chord::parse_with(text, neo_latin_note),
        }
    }

    /// Chord text from a file (English) as this notation shows it. Text
    /// that is not a chord (`N.C.`), and every chord in English, is shown
    /// as written.
    #[must_use]
    pub fn show(self, stored: &str) -> String {
        if self == Self::English {
            return stored.to_owned();
        }
        Chord::parse(stored).map_or_else(|_| stored.to_owned(), |chord| self.chord_name(&chord))
    }

    /// Chord text typed in this notation as a file holds it (English).
    /// Text that is not a chord in this notation, and every chord typed in
    /// English, is kept as typed.
    #[must_use]
    pub fn read(self, typed: &str) -> String {
        if self == Self::English {
            return typed.to_owned();
        }
        self.parse_chord(typed)
            .map_or_else(|_| typed.to_owned(), |chord| chord.to_string())
    }
}

/// An accidental at the start of `text`, and the bytes it uses.
fn accidental_prefix(text: &str) -> (Accidental, usize) {
    if text.starts_with('#') {
        (Accidental::Sharp, 1)
    } else if text.starts_with('b') {
        (Accidental::Flat, 1)
    } else if text.starts_with('♯') {
        (Accidental::Sharp, '♯'.len_utf8())
    } else if text.starts_with('♭') {
        (Accidental::Flat, '♭'.len_utf8())
    } else {
        (Accidental::Natural, 0)
    }
}

/// A German note at the start of `text`: `H` is B natural, `B` (or `Bb`)
/// B flat.
fn german_note(text: &str) -> Option<(Note, usize)> {
    match text.as_bytes().first()? {
        b'H' => {
            let (accidental, len) = accidental_prefix(&text[1..]);
            Some((Note::new(Letter::B, accidental), 1 + len))
        }
        b'B' => match accidental_prefix(&text[1..]) {
            (Accidental::Sharp, _) => None,
            (Accidental::Flat, len) => Some((Note::new(Letter::B, Accidental::Flat), 1 + len)),
            (Accidental::Natural, _) => Some((Note::new(Letter::B, Accidental::Flat), 1)),
        },
        _ => Note::parse_prefix(text),
    }
}

/// A neo-Latin note at the start of `text`, such as `Sol#` or `Sib`. The
/// name's first letter is a capital; the rest may be either (`SOL`).
fn neo_latin_note(text: &str) -> Option<(Note, usize)> {
    let (name, letter) = NEO_LATIN.iter().find(|(name, _)| {
        text.get(..name.len()).is_some_and(|start| {
            start.starts_with(&name[..1]) && start[1..].eq_ignore_ascii_case(&name[1..])
        })
    })?;
    let (accidental, len) = accidental_prefix(&text[name.len()..]);
    Some((Note::new(*letter, accidental), name.len() + len))
}

/// Moving chords from one key to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transposition {
    /// Semitones up, 0 to 11.
    pub semitones: u8,
    /// The key chords are spelled for.
    pub to: Key,
}

impl Transposition {
    /// From `from` to `to`. The interval is between the tonics; a major key
    /// to a minor one is allowed (validation warns about it).
    #[must_use]
    pub const fn between(from: Key, to: Key) -> Self {
        Self {
            semitones: (to.tonic.pitch_class() + 12 - from.tonic.pitch_class()) % 12,
            to,
        }
    }

    /// Transposes chord text. Text that is not a chord comes back unchanged.
    #[must_use]
    pub fn chord_text(&self, text: &str) -> String {
        Chord::parse(text).map_or_else(
            |_| text.to_owned(),
            |chord| chord.transposed(self).to_string(),
        )
    }
}

/// Text that is not a note, key or chord.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InvalidMusic {
    /// Not a note.
    #[error("`{0}` is not a note")]
    Note(String),
    /// Not a key.
    #[error("`{0}` is not a key (such as G, F#m or Bb)")]
    Key(String),
    /// Not a chord.
    #[error("`{0}` is not a chord")]
    Chord(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(text: &str) -> Key {
        Key::parse(text).unwrap()
    }

    fn transpose(chord: &str, from: &str, to: &str) -> String {
        Transposition::between(key(from), key(to)).chord_text(chord)
    }

    #[test]
    fn keys() {
        assert_eq!(key("F#m").to_string(), "F#m");
        assert_eq!(key("Bb").signature(), -2);
        assert_eq!(key("Bm").signature(), 2);
        assert_eq!(key("Am").spelling(), Spelling::Natural);
        assert_eq!(key("Cm").spelling(), Spelling::Flats);
        for bad in ["", "H", "g", "G#m7", "Gmaj", "G♯", "Gbb"] {
            assert!(Key::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn chords_parse_and_print() {
        for text in [
            "G",
            "Am7",
            "D/F#",
            "F#m7b5/C#",
            "Bbsus2",
            "C6/9",
            "Ebmaj7",
            "G/B",
            "Csus4/G",
        ] {
            assert_eq!(Chord::parse(text).unwrap().to_string(), text);
        }
        let six_nine = Chord::parse("C6/9").unwrap();
        assert_eq!((six_nine.suffix.as_str(), six_nine.bass), ("6/9", None));
        assert_eq!(Chord::parse("F♯m").unwrap().to_string(), "F#m");
        for bad in ["N.C.", "x2", "am", "", "G (hold)", "[G]"] {
            assert!(Chord::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn transposition_spells_for_the_target_key() {
        assert_eq!(transpose("G", "G", "A"), "A");
        assert_eq!(transpose("D/F#", "G", "A"), "E/G#");
        assert_eq!(transpose("C", "G", "F"), "Bb");
        assert_eq!(transpose("Em7", "G", "Eb"), "Cm7");
        assert_eq!(transpose("D/F#", "G", "Eb"), "Bb/D");
        assert_eq!(transpose("F", "C", "D"), "G");
        assert_eq!(transpose("Bb", "C", "D"), "C");
        // Flats in C come out as the usual C-major mix.
        assert_eq!(transpose("Ab", "Eb", "G"), "C");
        assert_eq!(transpose("E", "D", "C"), "D");
        assert_eq!(transpose("C#m", "E", "C"), "Am");
        assert_eq!(transpose("A", "D", "C"), "G");
        assert_eq!(transpose("F#", "D", "C"), "E");
        assert_eq!(transpose("B", "A", "C"), "D");
        assert_eq!(transpose("G#", "E", "C"), "E");
        assert_eq!(transpose("D#dim", "E", "C"), "Bdim");
        // Minor keys use their relative major's signature.
        assert_eq!(transpose("Am", "Am", "Em"), "Em");
        assert_eq!(transpose("E7", "Am", "Dm"), "A7");
        assert_eq!(transpose("G", "Am", "Dm"), "C");
        assert_eq!(transpose("F", "Am", "Bm"), "G");
        assert_eq!(transpose("C", "Am", "Fm"), "Ab");
        assert_eq!(transpose("Dm", "Am", "Fm"), "Bbm");
        // The tonic is always spelled as the key is.
        assert_eq!(transpose("G", "G", "Gb"), "Gb");
        assert_eq!(transpose("G", "G", "F#"), "F#");
        assert_eq!(transpose("C", "G", "Gb"), "B");
        assert_eq!(transpose("G", "G", "Cb"), "Cb");
        assert_eq!(transpose("G", "G", "C#"), "C#");
        assert_eq!(transpose("G", "G", "Db"), "Db");
        // Text that is not a chord is left alone.
        assert_eq!(transpose("N.C.", "G", "A"), "N.C.");
    }
}
