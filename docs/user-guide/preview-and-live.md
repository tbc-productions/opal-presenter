# Preview and Live

**Preview** shows what’s coming next. **Live** shows what the audience
sees. They sit side by side.

Each shows, from top to bottom, the item’s title, its slides as a table
(each slide’s words, with its section, V1, C1, B1…, beside it in the
section’s colour), a row of buttons, and a picture of the slide. With
nothing loaded the table is empty and the buttons are dimmed. Live’s
picture matches the audience screen, transitions and video included. A red
**Live** badge sits beside its title. The badge turns amber while the
screen is blanked, and says what the audience sees: **Blanked to black**, **Blanked to theme**, **Blanked to
logo** or **Blanked to desktop**. A playing video’s controls, an alert and
anything else going on show in a card over the bottom of the picture.

A picture, a video or a presentation shows each slide’s picture beside its
number in the list. Where the panel is wide
enough, a presentation’s slides show as a grid of larger pictures with
each number beneath, the current one ringed; the arrow keys, Enter and
Space work as they do in the list.

A PowerPoint presentation’s speaker notes show beside each slide’s picture, in Preview, Live and the service’s slides. A presentation with notes stays a list, so there is room to read them. Rest the pointer on notes that are cut short to see the rest. A stage display shows the live slide’s notes beside the slide.

As you move through the slides, each list scrolls to keep the current
slide and the one after it in view.
**Opal Presenter › Settings… › Service › Preview and Live › When the slide
changes** chooses otherwise: keep only the current slide in view, scroll it
to the top or the middle, or leave the list where you put it.

## Going live

1. Click a service entry or a song. It appears in **Preview**.
2. Click the slide to start on.
3. Choose **Go live**. Live shows it, starting at that slide.

Double-click a service entry, or choose it and press <kbd>Return</kbd>, to
send it straight live without Preview. Double-clicking a slide in Preview
sends it live too; to make it add the item to the service instead, see
[settings](settings-and-shortcuts.md#service).

Under Preview’s slides, **Edit** opens the item in the editor, and **Add to
service** adds it to the running order.

When an item goes live, Opal can put the next service item in Preview.
Turn this on in **Opal Presenter › Settings… ›
Service**.

## Moving through slides

| Key | Does |
|---|---|
| <kbd>↓</kbd>, <kbd>Page Down</kbd>, <kbd>→</kbd> | Next slide |
| <kbd>↑</kbd>, <kbd>Page Up</kbd>, <kbd>←</kbd> | Previous slide |

The keys move through whichever of Preview and Live you clicked last
(anywhere in it, not only on a slide); its list has an accent-coloured
border. Clicking either one takes the keys back from the service list or a
text field. Click a slide in Live to show it. The **Previous** and **Next**
buttons under Live’s slides do the same as the keys. Presentation remotes that send Page Up and Page Down work too.

### Jumping to a section

While a song is live, type a section’s letter, and its number if it has
one, to jump straight to it: <kbd>V</kbd> <kbd>2</kbd> for verse 2,
<kbd>C</kbd> for the chorus. A number on its own is that verse.

| Letter | Section |
|---|---|
| <kbd>V</kbd> | Verse |
| <kbd>C</kbd> | Chorus |
| <kbd>P</kbd> | Pre-chorus |
| <kbd>B</kbd> | Bridge |
| <kbd>I</kbd> | Intro |
| <kbd>E</kbd> | Ending |
| <kbd>G</kbd> | Tag |
| <kbd>N</kbd> | Instrumental |
| <kbd>O</kbd> | Other |

A letter on its own goes to the next section of that kind, going round to
the start.

### At the end of an item

**Opal Presenter › Settings… › Service › At the last slide** chooses what
next does on the last slide:

- **Stay on the last slide**
- **Go round to the first slide**
- **Move on to the next service item**

Going back from the first slide works the same way in reverse.

### Slides that move on by themselves

An entry with **Next slide every … seconds** in its
[properties](services.md#an-entrys-properties) moves on by itself. While
it does, Live shows **Every 8 s** (or **Every 8 s, looping**) with **Stop** to go
back to moving on by hand. It pauses while the screen is blanked. Loops
move on by themselves too, with a time for each item (see
[Loops](#loops)).

## Loops

A [loop](services.md#looping-several-items) shows each slide’s time on the
right of its row in the slide list: “8 sec”, or **Until it ends** for a
video or countdown. Previous and next move to the item before or after,
and the loop carries on from there.

Where a video’s controls would be, a loop shows the **loop bar**:

- **Play** or **Pause**, **Start again**, and a seek bar for the item on
  screen, with the time played and the time left.
- **Repeat**, which changes only this showing. Off, the loop plays on to
  its last item and stays there. On, it goes back to the start after the
  last item and keeps going round.
- **Stop** (Live only), which goes back to moving on by hand.
- A second line, such as “2 of 8 · Round 1 of 3”, the volume when the item
  has sound, and the time left in the round.

Changing a loop while it is live, such as saving it in the library or
editing it for this service only, takes effect from the start of the next
round. To show the change at once, choose **Go live** on the loop again; it
starts again with the change.

The stage display shows only where the loop is, such as “3 of 8”.

## Blanking

The four blank buttons under Live’s slides (**Theme**, **Logo**, **Black**
and **Desktop**, in that order) hide the slide. Click the same button or
press the same key again (or press <kbd>Space</kbd>) to show it again. The button that’s lit is always what the audience sees. A
presentation showing in its own app is covered by the blank too.

**Theme** is only for what’s drawn with a theme: songs, custom slides,
Bible passages and countdowns. While a PDF, PowerPoint or Keynote
presentation, a picture, video, sound, web page or live feed is live, it’s
dimmed, and its tooltip says why. If the screens are blanked to the theme
when one of those goes live, they switch to the logo, and stay that way
when a song follows.

A blank comes on and goes off with the item transition: the live entry’s
own, or else the one in **Settings… › Service › Transitions**. With none
chosen, it uses the theme’s transition.

| Button | Key | The audience sees |
|---|---|---|
| **Black** | <kbd>.</kbd> (full stop) | A black screen |
| **Theme** | <kbd>T</kbd> | The theme’s background, without words |
| **Logo** | <kbd>L</kbd> | Your church’s logo, or Opal’s until you choose one |
| **Desktop** | <kbd>D</kbd> | The computer’s desktop: the audience screen steps aside |
| **Unblank** | <kbd>Space</kbd> | The slide again |

Choose the logo, whether it fills the screen, and the colour around it in
**Opal Presenter › Settings… › General › Logo**. The logo has to be a PNG
or JPEG picture. Until you choose one, the screens show the Opal
Presenter logo on its opal colours.

By default a blank stays, whatever goes live or is clicked, until you
unblank it. Change either in **Opal Presenter › Settings… › Service**: tick
**Unblank when something goes live** or **Unblank when a Live slide is
clicked**.

### Clearing Live

**Clear live** (the cross in Live’s toolbar, or <kbd>C</kbd>) takes what is
live off: Live is left empty, as it was before anything went live, its video
or sound stops, and a blank is lifted. **Undo** brings it back. The service
and Preview keep what they have.

## Alerts

An alert is a short message over the slides.

- **Quickly:** choose **Alert** (the megaphone in Live’s toolbar), type the
  message and press <kbd>Return</kbd>. **Hide** takes it off.
- **Saved alerts:** **Tools › Alerts…** (<kbd>F7</kbd>) keeps the messages
  you use often. Type one such as `Message for <>`, and save
  it with **+**. To show it, choose it, type the **Name or number** that
  goes where the `<>` is, and choose **Display** (or **Display and close**).

While an alert shows, the alert button in Live’s toolbar is lit in red;
choose it for **Hide**. Live’s picture shows the alert too.

If an alert is already showing and hides by itself, the next one waits its
turn; the Alerts window says how many are waiting. Choose where alerts sit,
their colours, font and size, whether the words scroll across the screen,
and how long they stay in **Opal Presenter › Settings… › Alerts** (or
**Alert style…** in the Alerts window).

## Videos and sound

While a video or sound is live, Live shows **Playing** and its title, with:

- **Pause** and **Play**
- **Start again**
- **Stop and go back to the start**: it stops, and the screen blanks to
  black until you play it again
- **Play again at the end**, to loop it
- a bar showing the time **Played** and **Left to play**; drag it to move
  through the file
- **Volume**

In Preview, a video plays in Preview’s picture with its own controls, and
is heard only through the **Preview audio device**, never on the audience’s
screens or speakers. It stops when it goes live. Choose the live and
preview audio devices in **Opal Presenter › Settings… › Media**.

## The audience screen

The screen button at the right of Live’s toolbar shows where the audience
output is (**Audience screen**). Choose it to pick another:

- a connected screen, such as a projector or TV, listed by number and size;
- **Window**, for setting up or practising on a laptop.

The audience output never covers Opal’s own window. The screen Opal’s
window is on is marked **(this window’s screen)**; choosing it opens the
output as an ordinary window you can move. If you move Opal’s window onto
the audience screen while it’s live, the output becomes a window; move
Opal’s window away again and the output goes back to full screen.

The output’s window shows only the slides, with no title bar. Drag it
anywhere to move it, or by an edge or corner to change its size. Press Esc
in it to hide it, as **View › Display output** does; press Ctrl+Space to
show it again.

**Identify** shows each screen’s number on it for a few seconds. If more than one sound output is connected, **Sound to**
chooses where live videos and sound play.

If the screen is unplugged, Live says so and the audience output comes back
when the screen does. The mouse pointer never shows on the audience screen.

Keep words away from edges a projector or TV cuts off with the **Safe
area** in **Opal Presenter › Settings… › Screens**.

### More from the command palette

These are in the [command palette](main-window.md#finding-any-command) for
now:

- **Make stage display**: shows the live slide with chords, the next slide
  and the time, for the people on stage.
- **Cover part of a screen**: for screens that drive part of an LED wall.
- **Fill and key**: for sending the words to a vision mixer.
- **Set output theme**: a theme of its own for a screen.

Running several audience screens at once isn’t described in this guide yet.
