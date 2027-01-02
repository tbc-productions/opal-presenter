# Packaging

Packaging lives in this repository, next to the code it ships.
`cargo xtask dist` builds the installers for the platform it runs on into
`dist/`, and the release workflow runs it on each CI runner.

| Platform | Output | Folder |
|---|---|---|
| macOS (Apple Silicon) | `Opal Presenter.app` in a `.dmg`, with a trimmed GStreamer framework and pdfium in `Contents/Frameworks` | `macos/` |
| Windows 10/11 x64 | A `Setup.exe` (Inno Setup) that installs for the current user without administrator rights, and the same program as a portable `.zip` | `windows/` |
| Linux | A Flatpak bundle, `net.tbcproductions.OpalPresenter`, on the Freedesktop runtime | `linux/` |

`icons/` holds the app icon in each platform's format, and
`release-body.md` the description each release starts with.

## The app icon

The icon is three white beams of light fanning out from the bottom-left
corner of a blue-to-violet tile, like a projector. From 48 px up, a soft
opal shimmer shows through the tile.

`icons/opal-presenter.svg` is the master. The Linux PNGs and the 48 px and
larger images in the Windows `.ico` come from it:

```bash
cd packaging/icons && for s in 128 256 512; do rsvg-convert -w $s opal-presenter.svg -o opal-presenter-$s.png; done
```

The master is hard to read at 32 px and below, so `icons/small/` has a
drawing for each small size. At 16 and 24 px it is drawn on the pixel grid,
with the lens and the shimmer left out. Edit those by hand too when the
master changes. The `.ico` takes them for 16, 24 and 32 px:

```bash
cd packaging/icons && mkdir -p /tmp/opal-ico && for s in 16 24 32; do rsvg-convert -w $s small/opal-presenter-$s.svg -o /tmp/opal-ico/$s.png; done && for s in 48 64 128 256; do rsvg-convert -w $s opal-presenter.svg -o /tmp/opal-ico/$s.png; done && magick /tmp/opal-ico/{16,24,32,48,64,128,256}.png opal-presenter.ico
```

Title bars show `icons/opal-presenter-mono.svg`: the beams in one colour,
drawn on a 16 px grid. Its two PNGs are in the title bar text's colours for
light and dark title bars. Windows' taskbar keeps the colour icon.

```bash
cd packaging/icons && for pair in 212121:on-light ffffff:on-dark; do sed -e "s/currentColor/#${pair%%:*}/" opal-presenter-mono.svg | rsvg-convert -w 64 -h 64 -o opal-presenter-mono-${pair##*:}.png; done
```

macOS puts the tile on a squircle plate:

- `icons/opal-presenter.icon` is the Icon Composer document for macOS 26 and
  later. The plate is the tile's gradient. On it sit the shimmer, a
  pre-blurred PNG because Icon Composer ignores SVG blur, and the beams in
  glass. Dark mode has its own settings: a deeper gradient, a fainter
  shimmer and beams kept white (left to itself, macOS fills them with the
  tile colour). Clear and tinted hide the shimmer. Edit it in Icon Composer
  (it comes with Xcode), then compile it into `icons/Assets.car`:

  ```bash
  xcrun actool --compile /tmp/opal-icon --platform macosx --minimum-deployment-target 12.0 --app-icon opal-presenter --output-partial-info-plist /tmp/opal-icon/info.plist "$PWD/packaging/icons/opal-presenter.icon" && cp /tmp/opal-icon/Assets.car packaging/icons/
  ```

  To see every appearance without installing the app, render it with the
  `ictool` inside Icon Composer (`--rendition` takes Default, Dark,
  TintedLight, TintedDark, ClearLight or ClearDark):

  ```bash
  "/Applications/Xcode.app/Contents/Applications/Icon Composer.app/Contents/Executables/ictool" packaging/icons/opal-presenter.icon --export-image --output-file /tmp/dark.png --platform macOS --rendition Dark --width 512 --height 512 --scale 1
  ```

- `icons/opal-presenter-macos.svg` is the same icon drawn flat on Apple's
  1024 px grid (an 824 px plate with Apple's shadow). It makes
  `icons/opal-presenter.icns`, which macOS 12 to 15 show:

  ```bash
  mkdir -p /tmp/opal.iconset && for s in 16 32 128 256 512; do rsvg-convert -w $s packaging/icons/opal-presenter-macos.svg -o /tmp/opal.iconset/icon_${s}x${s}.png; rsvg-convert -w $((s*2)) packaging/icons/opal-presenter-macos.svg -o /tmp/opal.iconset/icon_${s}x${s}@2x.png; done && iconutil -c icns /tmp/opal.iconset -o packaging/icons/opal-presenter.icns
  ```

`cargo xtask dist` copies both into the app, so building it needs neither
Xcode nor Icon Composer.

## What goes in

- **GStreamer** plays video and sound. macOS and Windows use the official
  GStreamer packages; the Flatpak uses the runtime's GStreamer and its
  codecs-extra extension (H.264 and the like). The installers leave out
  plugins Opal never uses (`LEFT_OUT_PLUGINS` in `xtask/src/dist.rs`), and on
  macOS whole parts of GStreamer such as GTK, Python and the developer tools.
- **pdfium** draws PDFs. Opal finds it in `Contents/Frameworks` (macOS), next
  to the program (Windows) or in `/app/lib` (Flatpak).
- **The Visual C++ runtime** goes next to the program on Windows.
- `opal-mcp-stdio`, the bridge for assistants, goes beside the app.
- **Licences** go in a folder of their own (`Contents/Resources/Licences` on
  macOS, `licences` on Windows, `/app/share/licenses/<app id>` in the
  Flatpak): Opal's, pdfium's, and `Third-party licences.txt`, which lists the
  fonts, icons, Bibles, bundled libraries and every Rust crate in the two
  programs with their licence texts. `cargo xtask notices` writes it (see
  `xtask/src/dist/notices.rs`). Standard texts for crates that carry none,
  and the LGPL for GStreamer, are in `packaging/licences`.

Everything `dist` downloads is pinned to a version and checked against its
SHA-256: GStreamer 1.28.9, pdfium chromium/8125 (matching the bindings'
`pdfium_8125` feature) and Inno Setup 6.7.4. Downloads and unpacked copies
are kept in `~/.cache/opal-dist` (or `OPAL_DIST_CACHE`) for later builds. To move to a new version, change the address and checksum
together, in `xtask/src/dist/` and the Flatpak manifest.

## Building

```bash
cargo xtask dist
```

- **macOS** needs only the Xcode command line tools. GStreamer's framework
  is unpacked into the cache, not installed.
- **Windows** must run in a Visual Studio developer shell (for the linker and
  the Visual C++ runtime). GStreamer and Inno Setup are unpacked into the
  cache for the current user, without administrator rights.
- **Linux** needs `flatpak` and `flatpak-builder`, able to run their sandbox
  (in a container, a privileged one). The build fetches crates and the
  pinned Rust toolchain over the network, so the manifest suits our own
  releases but not Flathub, which builds offline.

## Releasing

1. Set the version in the root `Cargo.toml` (for example `0.1.0-alpha.1`),
   and merge it.
2. Tag that commit `v<version>` and push the tag.

The release workflow checks that the tag matches the version, makes a draft
release, builds on macOS, Windows and Linux, uploads the installers,
and publishes the release once all three have built. A version with a
pre-release part is marked as a pre-release. Pushing the same tag again
replaces the installers. Pull requests that change packaging build the
installers without releasing them.

## Signing the macOS app

`cargo xtask dist` signs the app with a Developer ID certificate, has Apple
notarise the app and the `.dmg`, and staples the tickets to both, so Opal
opens without a warning, offline too. It does so when these are set; without
them the app gets an ad-hoc signature, which runs only after Open Anyway:

| Variable | What it is |
|---|---|
| `OPAL_SIGN_IDENTITY` | The certificate: `Developer ID Application` |
| `OPAL_SIGN_KEYCHAIN` | Its keychain, if not one macOS searches |
| `OPAL_NOTARY_PROFILE` | A profile saved with `xcrun notarytool store-credentials` |
| `OPAL_NOTARY_KEY`, `OPAL_NOTARY_KEY_ID`, `OPAL_NOTARY_ISSUER` | Instead of a profile: an App Store Connect API key's `.p8` file, its ID and its issuer |

The release workflow takes them from these secrets. A release fails without
them, Run workflow builds an unsigned app, and pull requests never see them:

| Secret | What it is |
|---|---|
| `MACOS_CERTIFICATE` | The Developer ID Application certificate and its private key, as a `.p12` in Base64 |
| `MACOS_CERTIFICATE_PASSWORD` | The `.p12`'s password |
| `MACOS_NOTARY_KEY` | The text of the API key's `.p8` file |
| `MACOS_NOTARY_KEY_ID` | The key's ID |
| `MACOS_NOTARY_ISSUER` | The team's issuer ID |

Notarising needs the hardened runtime, which stops a program doing certain
things unless `macos/entitlements.plist` allows them:

| Entitlement | Why Opal needs it |
|---|---|
| `automation.apple-events` | Controls Keynote and PowerPoint |
| `cs.allow-unsigned-executable-memory` | Plugins' code, and GStreamer's picture and sound conversions, are compiled as they are used. macOS closes Opal without it |
| `cs.disable-library-validation` | Loads the NDI runtime, which its own makers sign |
| `device.audio-input`, `device.camera` | Live feeds |

The Windows installers are not signed yet. Authenticode for the program and
Setup slots into `cargo xtask dist` later.

## Releases and the update check

Help › Check for updates…, and the check at start, ask GitHub's API for
the latest release of `https://github.com/tbc-productions/opal-presenter`
(`REPOSITORY` in `crates/opal-core/src/updates.rs`) and compare its tag
(`v1.2.0` or `1.2.0`, optionally with a pre-release such as `-beta.1`) with
the version in `Cargo.toml`. Nothing is downloaded: Opal opens the release's
page in the browser. GitHub's latest release skips drafts and pre-releases,
and the release workflow doesn't publish to GitHub yet, so the check says
nothing about these releases yet. To try the check against another repository, set
`OPAL_UPDATES_REPOSITORY` to its address.
