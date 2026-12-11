# Service notes

An example Opal plugin with code, made with the `opal-plugin` SDK. It
shows a plugin's code:

- running an Opal query (`service.state`) and showing a message;
- keeping state between runs;
- asking for an event (`live_slide_changed`);
- reaching a host its manifest lists, and only that host.

Build and pack it with `cargo opal-plugin build` and
`cargo opal-plugin pack` in this folder.
