# Writing for Opal Presenter

This guide covers every string in Opal Presenter: labels, menus, dialogs,
errors, notifications, tips and accessible names, and the documentation.
It follows Apple’s Human Interface Guidelines and the Microsoft Writing
Style Guide where they agree.

## House style

- Australian English (colour, licence as a noun, organise, centre).
- Sentence case for everything shown: menus, buttons, titles, tabs,
  tooltips, headings. Capitalise only the first word and proper nouns.
- Curly apostrophes and quotation marks (’ “ ”), and “…” rather than three
  full stops.
- Contractions: can’t, isn’t, doesn’t.
- No “please”, no “oops”, no exclamation marks, no “successfully”.
- Address the person as “you” when you must address them at all. The app
  never speaks as “I” or “we”, or as a character (“Opal thinks…”).

## The short version

1. **Say less.** Write it, then cut it in half. Then check whether it needs
   to be there at all.
2. **Use the words people already know.** Text, aspect ratio, error,
   default, file, folder.
3. **Say what to do, not how it works.** Leave out the mechanism, the
   reason and the exceptions unless the person can’t act without them.
4. **One idea per string.** If a string needs “and”, “so”, “because” or a
   semicolon to hold together, it’s probably two strings, or one too many.

## Common mistakes

| Pattern | Example | Write instead |
|---|---|---|
| Explaining the mechanism | “Words in braces fill in each service’s date and time” | Put the codes in the help tip; the label is “Service name” |
| A cause chain (“…, so…”, “because…”) | “This item isn’t in the library any more, so it can’t be shown.” | “Item not in library” |
| Paraphrasing a standard term | “the words”, “shape of screen”, “a problem it didn’t expect” | text, aspect ratio, unexpected error |
| Listing every exception | “Bible passages still use the Bible theme, and an entry given its own theme in a service keeps it.” | Drop it, or one short help tip |
| “such as” examples | “a short message, such as a call for a child’s parents” | Cut the example unless the format is unclear |
| Opal as a character | “Opal hit a problem it didn’t expect.” | Say what failed: “Couldn’t save the service.” |
| Reassurance | “nothing leaves this computer”, “Undo puts it back” | Only where privacy or data loss is the real question |
| Restating the label | Label “Sound”, tip “The live audio device is what the audience hears” | No tip |
| Long lists of formats or options | “OSIS, Zefania, OpenSong, USX, USFM, JSON, CSV…” | The file dialog filters; at most a tooltip |
| Scene-setting | “matters even in a church’s back room”, “on a busy Sunday” | State the fact |
| Second sentence that starts “Until then”, “Otherwise”, “If not” | | Cut it |

## Length budgets

These are ceilings, not targets.

| Element | Ceiling | Form |
|---|---|---|
| Menu item, button, tab, ribbon label | 3 words | Verb first for actions (“Import song…”); noun for places and toggles |
| Window or dialog title | 4 words | The action or object; question form only for confirmations |
| Setting label | 4 words | Describes the on state (“Show chords”), never “Don’t…” |
| Tooltip on an icon button | 3 words | The action’s name, then the shortcut |
| Toast or status | 4 words | Object + past tense, no full stop, numerals: “Service saved”, “1 song imported” |
| Empty-state heading | 4 words, no full stop | “No items yet” |
| Placeholder | 3 words | The format or the search scope, never an instruction |
| Inline error or warning | 12 words | What’s wrong. What to do. |
| Help tip | 2 sentences, 25 words | The one thing someone couldn’t guess |
| Command description | 1 sentence, 15 words | What it does, in the active voice, no examples |
| Confirmation body | 2 sentences | What’s lost; whether it can be undone |

A string over its ceiling needs a `# Long: …` comment above it saying why.

## Enforcement

`crates/opal-i18n/tests/style.rs` checks every string in `i18n/en-AU`:
Australian spelling, sentence case, curly apostrophes, “…”, no “please”,
15 words at most for a command’s `.description` and 25 for anything else,
and none of the banned phrases (“successfully”, “Opal’s own”, “custom
slides”, “screen shape” and others).

## Elements

### Menus, buttons and commands

- Verb first: “Add to service”, “Export…”. Nouns for menus and panels:
  “File”, “Library”, “View”.
- Add “…” only when more input follows (a dialog or a file picker).
- One action, one name everywhere: palette, menu, ribbon, tooltip and
  shortcut list.
- A command’s description is one sentence: “Show the next slide.”

### Dialogs

- The title names the action or object: “Service properties”, “Delete
  song?”.
- Buttons: OK for details and settings, a verb for a single action, Close
  where nothing can be cancelled. Never Yes or No.
- No opening paragraph. Help for a field goes in a help tip beside it.

### Confirmations

- Title: the action and the object, as a question. “Delete ‘Amazing
  grace’?”
- Body: what’s lost and whether it can be undone. “It moves to the
  library’s trash for 30 days.”
- The main button repeats the verb: Delete, Remove, Don’t save.
- Unsaved changes: “‘{ $name }’ has changes that haven’t been saved.”

### Errors and warnings

Two parts: **what’s wrong**, then **what to do**. Leave out why it
happened unless the fix depends on it.

| Before | After |
|---|---|
| The library in { $path } can’t be opened. Check that the folder is still there and that this computer can read it. | Can’t open the library. Check that the folder still exists. |
| This item isn’t in the library any more, so it can’t be shown. Add it from the library again, or remove it from the service. | Item not in library. Remove it, or add it again. |
| Opal hit a problem it didn’t expect. Try that again; if it keeps happening, report what you were doing so it can be fixed. | Unexpected error. Try again, or report the problem. |

- Status labels on a list row are a noun phrase with no full stop: “File
  missing”. The fix goes in the row’s tooltip or menu.
- Never blame the person.
- Name the thing in quotes when there could be more than one: “Bible
  ‘{ $bible }’ not in library”.

### Settings

- The label says what the setting is or does when on. Add a hint only if
  the effect is surprising or hard to undo.
- A hint is one sentence describing the effect: “Shows chords on stage
  displays.”
- Choices in a list are one or two words: “Default”, “Window”, “Black”.
  A dash (–) stands for none.

### Help tips and tooltips

- A tooltip on an icon names the action. A help tip (the “?” beside a
  field) holds the one thing someone couldn’t guess: a format, the codes a
  template takes, or an effect elsewhere.
- Two sentences at most. More belongs in the user guide.
- Keyboard instructions belong in the user guide and the shortcuts list,
  not in accessible names or tips.

### Empty states

A grey icon and a short heading with no full stop (“No items yet”), plus
action rows where there’s something to do.

### Accessible names

- Name the control by its job, as short as a visible label: “Slide text
  boxes”.
- State, not instructions: “Preview is empty”.

### Documentation

- The same rules apply: say less, state facts, no scene-setting.
- Don’t explain why unless the reader needs it to act.

## Words

One word for each thing, the same everywhere.

| Use | Not |
|---|---|
| text | the words (except a song’s lyrics) |
| image | picture |
| aspect ratio | shape of screen, screen shape |
| audio device | sound output |
| screen | monitor, display |
| Reset | Restore |
| Default | usual, the app’s own |
| Restart, Repeat, Loop | start again, go round again, play again at the end |
| remove (out of a service, loop, list or collection) | take off, take out |
| delete (anything that goes, including to the trash) | remove |
| choose (in a list, dialog or file picker) | pick, select (except in keyboard text) |
| Remote access | remote control |
| – | Nothing, (not given), None |
| item (a row in a service) | entry |
| Slides | custom slides |
| Audience screen (the output) | output, the live output |
| Live | on air |
| theme | design, look |
| Opal file | Opal package |
| Download a Bible | Get a Bible |

## Before you commit a string

- Could you delete it? Would anyone miss it?
- Is it within its length budget?
- Does it explain how the app works? Cut that part.
- Does it use the same word as the rest of the app for the same thing?
