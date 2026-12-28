# What works in PowerPoint files

Opal shows a PowerPoint file in one of three ways. This page says what each keeps. See [Media and presentations](media-and-presentations.md#presentations) for adding files. To choose, open the presentation’s **Item details** and set **Show in**.

- **Opal**: Opal reads the file and draws each slide itself, on every screen. No other app is needed. This is how `.pptx` and `.ppsx` files show unless you choose otherwise.
- **PowerPoint**: PowerPoint runs the slide show on the audience screen, and Opal moves through it. On a Mac, Keynote can show the file when PowerPoint isn’t installed.
- **Still pictures**: PowerPoint, Keynote or LibreOffice makes a picture of each slide once, and Opal shows the pictures. Where none of those apps can make them, Opal draws a `.pptx` file’s pictures itself, each slide as it looks once its animations have played.

Older `.ppt` and `.pps` files can’t be shown in Opal. Save them as `.pptx` in PowerPoint first, or show them in PowerPoint or as pictures.

| In the file | Opal | PowerPoint | Still pictures |
|---|---|---|---|
| Text, fonts and layout | Yes, with outlined, hollow and gradient-filled letters. WordArt is stretched and bent into PowerPoint’s shapes (fade, slant, cascade, triangle, chevron, inflate, deflate, wave, can, curve, stop, arch, circle, button and ring). See [Fonts](#fonts) | Yes | Yes, as PowerPoint drew them |
| Pictures and tables | Yes, with their frames, edges and transparency. Pictures recoloured in greys, two colours or black and white, made brighter or washed out, or with a colour made clear show that way. So do artistic effects and corrections such as sharpen, saturation and colour tone, which PowerPoint keeps in the file as a finished picture | Yes | Yes |
| Shapes | All of PowerPoint’s shapes, with solid, gradient, picture and pattern fills, dashed lines and arrowheads | Yes | Yes |
| Graphs | Column, bar, line, area, pie, doughnut, scatter, bubble, radar, stock and surface graphs, with their heading, key, axes and values. Opal lays them out itself, so sizes and spacing differ a little from PowerPoint. A pie with a second pie or bar beside it has both, joined by two lines. A surface graph is shown from above, in bands of colour, whichever way the file draws it | Yes | Yes |
| Diagrams | Yes, as PowerPoint last drew them, when the file keeps that drawing (PowerPoint’s own files do) | Yes | Yes |
| Shadows (behind and inside a shape), glows, soft edges and reflections | Yes, a little softer or harder than PowerPoint draws them | Yes | Yes |
| Blur | A shape in one colour and a picture, nearly as PowerPoint draws them, though a picture’s blur doesn’t spread past its edge. A shape filled another way has only its edge softened | Yes | Yes |
| Bevels and 3D | A shape’s or a picture’s raised edge, its depth and the way its camera turns it, more simply than PowerPoint: lit from one side, each side of its depth lighter or darker as it faces the light, and its nearer parts larger under a perspective camera. Materials, contours, a bevel’s style and 3D text aren’t drawn | Yes | Yes |
| Transitions between slides | The file’s own, as the nearest of Opal’s. See [Transitions and timings](#transitions-and-timings) | The file’s own | The file’s own, as in Opal |
| Animations | A click at a time: **Next** brings in or takes out what each click does, then moves on, and **Previous** undoes them. Most effects play as they do in PowerPoint; the rest come in at once. See [Animations](#animations) | Yes, a click at a time | No: each slide shows as it ends up |
| Videos and sound | Yes. See [Videos and sound](#videos-and-sound) | Yes | No |
| Slides that advance by themselves | Yes | Yes, when the slides’ own timings are turned on | Yes |
| Speaker notes | Yes, beside each slide in Preview, Live and the service, and on stage displays | Yes, the same | Yes, the same |
| Hidden slides | Left out | Left out | Left out |
| Stage displays | Yes | Each slide’s picture, without its animations | Yes |
| Needs an app on this computer | No | PowerPoint (or Keynote), every time | PowerPoint, Keynote or LibreOffice, once |

## Slides Opal can’t draw in full

Opal marks a slide that has something it doesn’t draw yet, in Preview, Live and the service. Point at the mark to see what.

- A circled **i** means the slide shows as a picture made by PowerPoint, Keynote or LibreOffice, so nothing is missing from it. Opal makes these pictures when the file is added, if one of those apps is installed.
- A yellow warning means no app could make a picture, so Opal draws the rest of the slide without that part.

If a presentation relies on something Opal doesn’t show, show it in **PowerPoint** or as **Still pictures** instead.

## Fonts

Shown in Opal, a presentation uses the fonts kept in the file, then the fonts installed on this computer. Where Microsoft Office is installed, that includes the fonts Office keeps for itself, such as Aptos: Opal uses them where they are and never copies them, so on a computer without Office the presentation needs the font some other way.

Calibri, Cambria, Arial, Times New Roman and Courier New are covered on every computer: where one isn’t installed, Opal uses a font of its own with the same letter widths (Carlito, Caladea and the Liberation fonts), so lines break in the same places. These never open **Missing fonts**.

When you add a presentation that uses a font this computer doesn’t have, **Missing fonts** opens. For each font:

- **Locate…** chooses the font’s file. Opal keeps a copy with the presentation, so it shows the same on every computer.
- **Replace with** chooses another font to use instead, with the closest listed first.

You can close **Missing fonts** without choosing. Opal then uses its closest font, and marks the presentation with a warning after its title in the library and the service, and beside its title in Preview and Live, until the fonts are dealt with. Point at the mark to see which fonts are missing. The presentation can still go live.

To deal with them or change a choice later, choose **Presentation › Fonts…** from the presentation’s menu in the library, **Fonts…** from its menu in the service, or from **Item properties**. **Reset** takes a choice back.

Some fonts’ makers don’t allow their files to be embedded. When you save a presentation as an Opal file and a font you located for it is one of those, Opal names it and asks before saving, so you can check its licence first.

Shown as pictures, the pictures are made on the computer that adds the file, so a font has to be installed there to look right. Once made, they look the same on every computer. Shown in PowerPoint, the fonts have to be on the computer running the service.

## Transitions and timings

Shown in Opal or as pictures, each slide comes in with the transition the file gives it, for as long as the file says. PowerPoint’s transitions play as Opal’s own transitions of those kinds, the same ones themes and the service offer: cut, fade, push, wipe, split, reveal, cover, uncover, shape (circle, diamond, plus and box), clock, wedge, wheel, blinds, checkerboard, random bars, strips, comb, newsflash, dissolve, flash, ripple, honeycomb, glitter, shred, window, zoom, cube, flip, doors, pan, ferris wheel, conveyor, gallery and fly through, each going the way the file says. Opal draws its own version of each, so the detail differs a little from PowerPoint’s: a wheel always has four spokes, glitter always uses diamonds, and shred always uses strips. Rotate, box and orbit play as a cube, and switch as a flip. Curtains and drape play as a window, wind as a wipe, peel off and page curl as an uncover, and fall over as a flip. Any other (such as vortex, origami or fracture) plays as a fade. A slide with no transition comes in at once.

Shown in Opal, a slide with the Morph transition morphs from the slide before it: a shape or picture both slides have moves, turns and changes size from one to the other; what only the new slide has fades in, and what only the old one had fades out. A plain or gradient fill, a line, and the colour and size of a shape’s words blend from one slide’s to the other’s. Where the file sets Morph to work by words or by letters and a shape’s words change, each word or letter both slides have moves from its old place and size to its new, those only the old slide had fade out, and new ones fade in; a word counts as the same only when it is spelt and capitalised the same. Otherwise changes to the words themselves show at once, as do changes to a picture fill and a gradient with a different number of colours. Words bent into a shape, and words in a shape with a great many of them, move as one. Opal takes two shapes to be the same one when they have the same name; where a file names its shapes afresh on every slide, when they are the same picture, have the same words, or are the same drawn shape without words. Shown as pictures, Morph plays as a fade.

A transition chosen for the service entry replaces the file’s, for every slide.

A slide the file times moves on by itself after that time, and the last slide stays. Its thumbnail has a clock with the time in its top right corner, and on the live slide the clock counts down. While **Auto-advance** is on in Live, its time is used instead of the file’s.

Timings can be turned off in three places, and the most specific wins:

- **Settings › Presentations › Advance on slide timings** is for every presentation. It starts on.
- **Slide timings** in a presentation’s properties says **On** or **Off** for that presentation, or **Default** to follow Settings.
- The clock button in Live, beside **Previous** and **Next**, starts or stops them for what is live, until the next item goes live. Turning them on gives the live slide its whole time again.

While timings are off the slides wait for you and the clocks are hidden.

To try a presentation’s timings before it goes live, choose the clock button in Preview’s toolbar. Preview then moves through the slides at the file’s times, counting down on the chosen slide, and stops on the last. As in Live, a slide’s time starts after its last click. Choose the button again to stop. Nothing goes live, and it works whether or not timings are turned on.

## Animations

Shown in Opal, a slide with animations comes up as it starts: what an animation brings in is not there yet. Each **Next** plays one click’s worth, as in PowerPoint: it brings in or takes out the shapes or paragraphs that click does, along with anything set to follow them. After the last, **Next** moves to the next slide.

**Previous** undoes them one at a time, each click’s effects playing backwards, then goes back to the slide before with everything on it. Choosing a slide in the list shows it from its start.

A slide the file times starts counting once all of it is showing. While **Auto-advance** is on, or in a loop, each slide shows with everything on it.

Each click’s effects play for as long as the file says, with its delays, so what follows by itself comes in when it should. Pressing **Next** again while they play finishes them and starts the next click.

Animations that start with the slide, before any click, play once the slide’s transition has finished. A slide the file times waits for them to finish before it moves on.

These play as they do in PowerPoint:

- Coming in and going out: fade, fly in, wipe, zoom, float, split, blinds, box, circle, diamond, plus, checkerboard, dissolve, random bars, strips, wedge and wheel.
- Emphasis: pulse, grow or shrink, spin, transparency, and fill, line and font colour, changed to another colour or made lighter, darker, duller or a different hue. A shape stays grown, turned, see-through or in its new colour afterwards.
- Motion paths. A shape stays where its path ends.

Words set to come in or go out by letter or by word do, one after another at the file’s pace; each letter or word appears or goes at once, whatever the effect. Words emphasised that way are emphasised all together.

An effect set to repeat plays that many times, and one set to auto-reverse plays back to where it began each time. One set to repeat until the next click or the end of the slide goes on for up to a minute.

Any other effect that brings a shape in or takes it out does so at once.

Thumbnails show a slide as it ends up, after every click.

A slide with animations has a pointer in the top right corner of its thumbnail, with how many clicks it takes. On the live slide, and the slide chosen in Preview, the number counts down as they play.

Preview plays a presentation as Live does, so you can try it first. With Preview in use, the next and previous slide keys play the chosen slide’s clicks one at a time, then move to the next slide, which comes in by its transition. A slide you click in Preview starts before its first click. **Go live** sends the slide from its start, wherever Preview had reached.

A stage display showing notes shows the slide as it is after each click, without the movement.

Animations the file starts when a shape is clicked play on further clicks, after the slide’s own, in the file’s order: nothing can be clicked on an output. Clicking a video to pause it is left out.

## Videos and sound

Shown in Opal, a video or sound plays when its slide goes live, or on its click when the file starts it in the slide’s click sequence. It stops when the slide changes or the outputs are blanked. One set to start when it is clicked itself plays with the slide, as there is nothing to click. Where a slide has more of those, the first video (and the first sound beside it) plays with the slide, and each of the others starts on a click of its own, after the slide’s own clicks. A click the file sets to pause it does: the video or sound pauses on that click, and carries on from the same place on the next one set to. A click the file sets to stop it does that too, and the slide shows the video’s picture again. A sound set to play across slides carries on for as many slides as the file says, or until a slide with a sound of its own. It keeps playing beneath a video on one of those slides. A slide with a video and a sound plays both.

A slide with several sounds plays them all, each with the slide or on its own click. Each one set to play across slides carries on like the first: for as many slides as the file says, or until a slide with a sound of its own. A slide with several videos plays them all, each in its place, with the one started last on top where they overlap. Preview plays one of them: the one started last. Go straight to a slide in the middle of its run and it plays from its start.

A video or sound the file only links to is copied into the library when you add the presentation, so it plays on any computer. Opal looks where the link says, then beside the presentation. If it finds nothing, the slide has a yellow warning; put the file beside the presentation and add it again. A video plays in its place on the slide, under anything the slide has on top of it. It starts where the file trims it, loops if the file says so, and plays as loud as the file says.

In Preview, choose a slide with a video or sound and its bar appears under the slides, as for a video from the library: it waits at its start until you play it, and is heard through the preview sound output. A video plays in its place on the slide, over anything the slide has on top of it. The slide’s other sounds play, pause and start again with it. It stops when you choose another slide or the presentation goes live.

A stage display plays the slide’s video too: on the whole slide, or on the smaller slide beside its notes. A loop on a stage display shows only where the loop is.

A video or sound the file links to on the web plays from there when its link is to the file itself, such as one ending in `.mp4` or `.mp3`. Nothing is downloaded when you add the presentation: Opal fetches it when its slide goes live or you choose the slide in Preview, so the computer needs the internet then, and a slow connection can make it stall. A trim at its end is left out, and whether it can start part-way or loop depends on the website.

Two things don’t play, and their slides have a yellow warning:

- An online video, such as one from YouTube. Its link is to a web page, not a file. Download the video and insert it from the computer instead.
- A MIDI sound. In PowerPoint, replace it with a recording, such as an MP3 or WAV file.

## Speaker notes

Opal reads the notes from the file itself, so they show whether or not PowerPoint is installed. They are read from `.pptx` and `.ppsx` files; older `.ppt` and `.pps` files show without notes. To get them, open the file in PowerPoint and save it as `.pptx`.

Notes keep their bold, italic, underlined and struck-through words, and their bullets and numbers, in Preview, Live and on stage displays. Their fonts, sizes and colours are left behind, so they read the same as the rest of Opal. The service’s slides show them on one line, without the formatting.

A slide’s row shows three lines of its notes. Longer notes end in “…”: rest the pointer on the row to read all of them, with their formatting.

To see more slides at once, hide the notes: choose the notes button in Preview’s or Live’s toolbar. The slides then sit in a grid, where the panel is wide enough, and a slide that has notes keeps a small notes mark under it. Rest the pointer on the mark to read the notes. Choose the button again to bring the notes back. The button is there only for a presentation with notes, and it lasts until another item takes its place.

To choose for good:

- **Settings › Presentations › Show speaker notes** is for every presentation. It starts on.
- **Speaker notes** in a presentation’s properties says **On** or **Off** for that presentation, or **Default** to follow Settings.

Stage displays show notes either way.

A slide marked with a sparkle has animations that wait for a click, so it takes more than one press of **Next** when shown in PowerPoint.

On a stage display, a presentation with notes shows the live slide with the next slide under it, and the live slide’s notes beside them. Long notes shrink to fit. A presentation without notes fills the stage display with the slide.

## Editing a presentation

Right-click a presentation in the library or the service and choose **Edit in PowerPoint** (**Open to edit** where another app opens it). The library’s own copy opens in the app. The file you added it from is not changed.

When you save, Opal reads the file again: the presentation’s thumbnails are drawn afresh (each keeps its old picture, dimmed under a ring, until its new one is ready), and Preview shows the new slides if the presentation is in it. A presentation that is live stays as it was until you put it live again.

## Other presentation files

PDFs always show as pictures, one page a slide. Keynote and Impress files show as pictures or in their own app; Opal doesn’t draw them itself or read their notes.
