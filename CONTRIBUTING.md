# Contributing

Read the [contributor guidance](AGENTS.md) first: it covers house style and
how changes are checked.

## Licence of contributions

By opening a pull request, you agree that your contribution:

- is your own work, or work you have the right to submit, and is not copied,
  translated or closely paraphrased from another project whose licence
  doesn't allow it;
- is licensed under the [Mozilla Public Licence, version 2.0](LICENSE), like
  the rest of Opal.

If you can't agree to these terms, describe the change in an issue instead.

## Working on the interface

To see changes to `.slint` files without rebuilding, run the app with live
preview:

```sh
cargo run -p opal-presenter --features live-preview
```

The app reads the `.slint` files (Opal's and the shared Fluent controls)
when it starts and reloads them a few seconds after you save one. Errors
are printed in the terminal, and the last working interface stays up.
Changes to Rust code need a rebuild, as does renaming or removing a
property or callback that Rust code uses: the app stops when it reloads one.

Live preview starts more slowly, prints Slint's hints for every file, and is
never on in release builds or CI.
