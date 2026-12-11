//! All of this crate's integration tests, as one test program.
//!
//! Each test program is linked on its own, and linking is slow on
//! Windows, so the files under `tests/` are modules of this one
//! program rather than programs of their own.

mod actor;
mod app_settings;
mod bible_display;
mod chords;
mod crash_reports;
mod folders;
mod layout_outputs;
mod libraries;
mod library;
mod live_behaviour;
mod loop_commands;
mod loops;
mod no_theme;
mod passage_text;
mod plugins;
mod presentations;
mod service_entries;
mod service_files;
mod service_panel;
mod show_in_folder;
mod slide_properties;
mod slides_export;
mod song_options;
mod spelling;
mod theme_level;
mod theme_management;
mod thumbnails;
mod tour;
mod user_guide;
mod versions;
mod words_flow;
