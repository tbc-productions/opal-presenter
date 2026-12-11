# Packing, signing and updates

## Packing

A `.opalplugin` file is a zip with `manifest.json` at the top:

```
manifest.json         required
plugin.wasm           the code, if it has any
i18n/en-AU/*.ftl      strings, a folder for each language
icons/*.svg           icons, in one colour
assets/…              anything else the code reads, from /plugin
publisher.pub         if signed: the public key
signature.minisig     if signed: the signature
```

`cargo opal-plugin pack` checks the plugin and packs its folder, leaving
out the Rust project, its build and hidden files:

```bash
cargo opal-plugin pack stand-by
```

Without the tool, zip the folder's contents, not the folder:

```bash
cd stand-by
zip -r ../stand-by-1.0.0.opalplugin . -x '.*'
```

On Windows, in PowerShell:

```powershell
Compress-Archive -Path stand-by\* -DestinationPath stand-by-1.0.0.zip
Rename-Item stand-by-1.0.0.zip stand-by-1.0.0.opalplugin
```

Opal refuses a file with:

- no `manifest.json` at the top, or one over 1 MiB;
- more than 4,096 files, or more than 256 MiB unpacked;
- a name that leaves the plugin's folder (`../`), or a link.

## Signing

Signing is optional. A signed plugin shows **Signed** and a short
fingerprint of its key in the install dialog, beside the author's name.
Opal remembers the key, and warns when an update is signed with another
key, or isn't signed. An unsigned plugin says **Not signed**.

A signature proves that updates come from whoever made the first version.
It doesn't prove who that is, so keep your secret key safe and use the
same key for every version.

Plugins are signed with [minisign](https://jedisct1.github.io/minisign/)
(version 0.10 or later). A signature signs the plugin's **digest**: one
line for each file except `publisher.pub` and `signature.minisig`, in the
form `sha256  name` (the SHA-256 in lowercase hex, two spaces, and the
file's path in the plugin with `/` between folders), sorted by name, each
line ending in a line feed.

With `cargo opal-plugin`, make a key once, then pack with it:

```bash
cargo opal-plugin keygen stand-by
cargo opal-plugin pack stand-by --key stand-by.key
```

`cargo opal-plugin sign stand-by-1.0.0.opalplugin --key stand-by.key`
signs a file already packed. Set `OPAL_PLUGIN_KEY_PASSWORD` when making
the key to encrypt it with that password, and again when signing.

With `minisign` itself:

1. Make a key once:

   ```bash
   minisign -G -p stand-by.pub -s stand-by.key
   ```

2. Before each pack, write the digest of the plugin's folder and sign it:

   ```bash
   cd stand-by
   rm -f publisher.pub signature.minisig
   find . -type f ! -name '.*' | sed 's|^\./||' | LC_ALL=C sort |
     while read -r file; do
       printf '%s  %s\n' "$(shasum -a 256 "$file" | cut -d' ' -f1)" "$file"
     done > ../digest.txt
   minisign -S -s ../stand-by.key -m ../digest.txt -x signature.minisig
   cp ../stand-by.pub publisher.pub
   ```

3. Pack the folder as above, with `publisher.pub` and `signature.minisig`
   in it.

A signature that doesn't match the files makes Opal treat the plugin as
damaged, not unsigned: anything changed after signing, even a strings
file, means signing again.

## Updates

A plugin can name an `updates` file in its manifest: an HTTPS address of
a JSON file you host, listing its versions.

```json
{
  "format": "opal.plugin.updates",
  "formatVersion": 1,
  "versions": [
    {
      "version": "1.1.0",
      "opal": ">=0.2, <2",
      "url": "https://example.org/opal/stand-by-1.1.0.opalplugin",
      "sha256": "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
      "notes": "Choose how long the message stays."
    }
  ]
}
```

| Field | What it holds |
|---|---|
| `version` | The version, higher than the one before. |
| `opal` | The Opal versions it works with, as in the manifest. Empty for any. |
| `url` | Where the `.opalplugin` file is, over HTTPS. |
| `sha256` | The file's SHA-256, in hex (`shasum -a 256 file`). |
| `notes` | What is new, in a sentence. Optional. |

Opal offers the newest version that is newer than the installed one and
works with this Opal. It checks when someone chooses **Check for updates**
on the Integrations page, and once a day if they turn that on. It
downloads the file, checks its SHA-256, and shows it in the install dialog
like any other plugin file, with any new permissions. Nothing installs on
its own.

To release a version: raise `version` in the manifest, pack (and sign) it,
upload the file, and add it to the updates file. Keep older versions in
the list, so people on an older Opal can still find the newest one that
works for them.

## Before you share it

- [ ] The `id` is yours (a domain you control, reversed) and won't change.
- [ ] `version` is higher than the last one you shared.
- [ ] `opal` names the Opal versions you tested with.
- [ ] `permissions` asks for the least that works.
- [ ] Every title is in sentence case and short, and every error says what
      to do next.
- [ ] Every setting has a `default`.
- [ ] Strings are in `i18n/`, with `en-AU` at least.
- [ ] `author`, `website` and `licence` are filled in.
- [ ] It works on a computer that has never had it: add it, run each
      command, change each setting, turn it off and on, and remove it.
- [ ] Signed with the same key as before, if you sign.
- [ ] The updates file lists the new version with the right SHA-256.
