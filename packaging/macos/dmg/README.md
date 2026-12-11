# The disk image's Finder window

`cargo xtask dist` copies these into the disk image:

- `background.tiff` becomes `.background.tiff`, Opal's artwork behind the
  window (530 × 360 points).
- `DS_Store` becomes `.DS_Store`, Finder's layout: the window's size, no
  toolbar or sidebar, 128-point icons, Opal Presenter at (130, 110) and
  Applications at (400, 110), and the background.

The layout names the background on a volume called “Opal Presenter”, so the
disk image keeps that volume name. Building the layout needs Finder or a tool
that writes `.DS_Store` files, which the macOS runner can't run, so it is made
once on a Mac and kept here. To change it, build any disk image with the new
layout (for example with `dmgbuild`), mount it, and copy its `.DS_Store`.
