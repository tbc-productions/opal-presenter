# Contributing to Opal Presenter

Read [the architecture](docs/architecture.md) before changing anything
structural, and [the library item format](docs/format/library-item.md) before
changing files Opal reads or writes.

## Checks

- While editing, check only your crate: `cargo check -p <crate>` and
  `cargo test -p <crate> <filter>`.
- Before a pull request, run `cargo xtask ci --changed`.
- New dependencies must pass `cargo deny check`.

## Interface and words

- Follow [the interface design](docs/design/interface.md) and
  [the writing guide](docs/design/writing.md).
- Every string shown to users goes in `i18n/`, in sentence case, spelled
  the way the existing strings are.

## Pull requests

- One piece of work per pull request, described by what changes for people
  using Opal.
