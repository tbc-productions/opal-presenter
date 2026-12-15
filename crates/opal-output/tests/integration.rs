//! All of this crate's integration tests, as one test program.
//!
//! Each test program is linked on its own, and linking is slow on
//! Windows, so the files under `tests/` are modules of this one
//! program rather than programs of their own.

mod headless_link;
mod slides_file;
mod stream;
