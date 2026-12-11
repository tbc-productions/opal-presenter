//! This crate's integration tests that need no window, as one test program.
//!
//! Each test program is linked on its own, and linking is slow on
//! Windows, so the files under `tests/` are modules of this one
//! program rather than programs of their own. The interface tests are
//! in `tests/ui/`, a program of their own with its own runner.

mod coverage;
mod fluent_keys;
