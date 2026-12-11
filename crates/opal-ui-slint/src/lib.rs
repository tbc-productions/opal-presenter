//! The operator interface's Slint files, compiled to Rust.
//!
//! The Slint files live in `ui/`; `ui/opal-ui.slint` lists what they export
//! to Rust. This crate holds nothing else: the interface's logic lives in
//! `opal-ui`, which re-exports everything here. Keeping the generated code in
//! a crate of its own means a change to that logic doesn't compile it again.

#![allow(missing_docs, clippy::all, clippy::pedantic)]

slint::include_modules!();
