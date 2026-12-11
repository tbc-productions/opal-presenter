//! Undo and redo.
//!
//! Only edits are recorded: commands whose metadata says `undoable`. Live
//! navigation and blanking are not. An operator pressing undo mid-song wants
//! their last edit back, not to jump the audience to a previous slide, and
//! an assistant stepping through slides must not fill the history with page
//! turns.
//!
//! Each entry stores the state before and after the change (a memento), so
//! undo and redo are exact regardless of what happened in between.

use std::collections::VecDeque;

use opal_api::Event;
use opal_library::Edits;

use crate::items::DeckItem;

/// The loaded slides and which one is live.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Deck {
    pub slides: Vec<String>,
    pub index: Option<usize>,
    /// The item the slides came from, with their formatting.
    pub item: DeckItem,
}

/// A reversible change.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Change {
    /// The slides were replaced.
    ReplaceSlides { before: Deck, after: Deck },
    /// Files in a library were written or moved to the trash. Undone and
    /// redone by the library lane, which does the IO.
    Library(Edits),
    /// The open service's entries changed.
    Service {
        before: Box<opal_model::Item>,
        after: Box<opal_model::Item>,
    },
}

impl Change {
    /// The library edits, if this change is one.
    pub fn library(&self) -> Option<&Edits> {
        match self {
            Self::Library(edits) => Some(edits),
            Self::ReplaceSlides { .. } | Self::Service { .. } => None,
        }
    }
}

/// A recorded change and the command that made it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Entry {
    pub command: &'static str,
    pub change: Change,
}

/// The undo and redo stacks.
#[derive(Debug)]
pub(crate) struct History {
    undo: VecDeque<Entry>,
    redo: Vec<Entry>,
    limit: usize,
}

impl History {
    /// A history that keeps at most `limit` undo steps.
    pub fn new(limit: usize) -> Self {
        Self {
            undo: VecDeque::new(),
            redo: Vec::new(),
            limit,
        }
    }

    /// Records a new change, which clears anything that could be redone.
    pub fn record(&mut self, entry: Entry) {
        self.redo.clear();
        self.push_undo(entry);
    }

    /// Takes the change undo would reverse.
    pub fn take_undo(&mut self) -> Option<Entry> {
        self.undo.pop_back()
    }

    /// Takes the change redo would repeat.
    pub fn take_redo(&mut self) -> Option<Entry> {
        self.redo.pop()
    }

    /// Puts an undone change where redo will find it.
    pub fn push_redo(&mut self, entry: Entry) {
        self.redo.push(entry);
    }

    /// Puts a redone change back where undo will find it, without clearing
    /// the rest of the redo stack.
    pub fn push_undo(&mut self, entry: Entry) {
        if self.limit == 0 {
            return;
        }
        while self.undo.len() >= self.limit {
            self.undo.pop_front();
        }
        self.undo.push_back(entry);
    }

    /// The change undo would reverse.
    pub fn next_undo(&self) -> Option<&Entry> {
        self.undo.back()
    }

    /// The change redo would repeat.
    pub fn next_redo(&self) -> Option<&Entry> {
        self.redo.last()
    }

    /// Forgets library changes made in any library but `keep`, which can
    /// no longer be undone once another library is open.
    pub fn retain_library(&mut self, keep: Option<opal_model::ItemId>) -> bool {
        let keeps = |entry: &Entry| {
            entry
                .change
                .library()
                .is_none_or(|edits| Some(edits.library) == keep)
        };
        let before = self.undo.len() + self.redo.len();
        self.undo.retain(keeps);
        self.redo.retain(keeps);
        before != self.undo.len() + self.redo.len()
    }

    /// How many steps can be undone.
    #[cfg(test)]
    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    /// The event announcing what undo and redo would do now.
    pub fn event(&self) -> Event {
        Event::HistoryChanged {
            undo: self.undo.back().map(|entry| entry.command.to_owned()),
            redo: self.redo.last().map(|entry| entry.command.to_owned()),
        }
    }
}
