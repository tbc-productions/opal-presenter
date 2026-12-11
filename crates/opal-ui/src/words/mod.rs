//! The words box of the song and slides editor, which shows the words'
//! formatting as they are typed.
//!
//! Slint's `TextInput` draws its text in one look, so the box draws the
//! words itself and keeps a hidden `TextInput` for what only it can do:
//! typing, input methods, the clipboard, undo and screen readers.
//!
//! - [`layout`] lays the words out with parley, as the interface lays out
//!   its own text, each stretch in its formatting; the box draws each
//!   piece of text with a Slint `Text` placed from that layout, so the
//!   words are drawn as crisply as the rest of the interface, and the
//!   caret, the selection, highlights, underlines and spelling marks come
//!   from the same layout.
//! - [`navigate`] works out, on that layout, the moves that depend on what
//!   is on screen: lines up and down, pages, the ends of a line, clicks
//!   and drags.
//! - [`colour`] keeps every colour legible against what is behind it.

pub mod colour;
pub mod layout;
pub mod navigate;
