# Stream tools

An example Opal plugin with no code. It shows each part a plugin can
declare:

- commands that run Opal’s own commands, filled in from its settings
  (`{{settings.message}}`);
- a menu entry in each place: Tools, File › Import, File › Export and View;
- a layout, listed in View › Layout;
- a settings page, drawn from `contributes.settings`.

To try it, zip the folder’s contents (not the folder) as
`stream-tools.opalplugin`, then choose **Add plugin…** in Settings ›
Integrations.
