# Importing songs and slides from other programs and file formats.
# Australian English.
#
# Variables are named after the fields of the Rust types in
# crates/opal-import (Notice, SkipReason and ImportError). Values from the
# source file (keys, names, tags) are shown as written.

## Warnings: the item was imported, with this change

# $encoding is the name of a text encoding, such as Windows-1252.
import-warning-encoding-guessed = Read as { $encoding }. Check accented letters and punctuation.
import-warning-invalid-key = “{ $value }” isn’t a valid key. Kept in the song’s details.
import-warning-invalid-ccli = “{ $value }” isn’t a CCLI song number. It was kept in the song’s details.
import-warning-invalid-tempo = “{ $value }” isn’t a tempo in beats per minute. It was kept in the song’s details.
import-warning-invalid-language = “{ $value }” isn’t a language code. Its lyrics were left out.
import-warning-unknown-section-in-order = “{ $section }” isn’t in the song. Removed from the verse order.
import-warning-unknown-section-type = Unknown section type “{ $value }” imported as Other.
import-warning-duplicate-section = Duplicate section “{ $section }” renamed “{ $renamed }”.
import-warning-unknown-formatting-tag = Unknown formatting tag “{ $tag }”. Its text was kept unformatted.
import-warning-unknown-directive = Unknown ChordPro directive “{ $directive }” left out.
# $marker is the character at the start of the lines, such as ;
import-warning-unknown-line-marker = Unknown line marker “{ $marker }”. Check those lines.
# $block is a ChordPro block name: tab, grid, abc, ly, svg or textblock.
import-warning-skipped-block = “{ $block }” block left out.
import-warning-chorus-recall-without-chorus = A chorus repeat before the first chorus was left out.
import-warning-unknown-chord-structure = Unknown chord “{ $structure }” kept as written.
# $language and $script are language codes, such as he and en.
import-warning-transliteration-skipped = The { $language } lyrics written out in { $script } were left out.
import-warning-translation-without-original = Section “{ $section }” is only in { $language }. Added as its own section.
import-warning-media-missing = Media file “{ $path }” not found. It was left out.
import-warning-part-unreadable = Part of the file couldn’t be read. Check the song against the original.
import-warning-slide-theme-not-imported = This song’s own theme wasn’t imported.
# $what is one of the values below; $count is how many. Written as a label
# and a number so it reads well for any count.
import-warning-not-imported = { $what ->
    [themes] Themes not imported: { $count }
    [bibles] Bibles not imported: { $count }
    [images] Images not imported: { $count }
    [media] Media items not imported: { $count }
    [presentations] Presentations not imported: { $count }
    [alerts] Alerts not imported: { $count }
    [song-usage] Song usage records not imported: { $count }
    [services] Service files not imported: { $count }
    [temporary-songs] Service-only songs not imported: { $count }
    [settings] Settings files not imported: { $count }
    [library-sync] Sync files not imported: { $count }
   *[other] Not imported ({ $what }): { $count }
}
# $font is a font family, such as Arial.
import-warning-theme-font-not-included = Font “{ $font }” isn’t included. Computers without it use the default font.
# $part is one of the values below.
import-warning-theme-part-not-imported = { $part ->
    [stream-background] Live stream backgrounds can’t be imported. The border colour is used instead.
    [video-background] Background video not found. Add it in the theme editor.
    [image-background] Background image not found. Add it in the theme editor.
    [transition] The theme’s 3D transition was imported as a push.
    [positions] Text areas placed for 1920 × 1080. Check them in the theme editor.
   *[other] Part of the theme ({ $part }) couldn’t be imported exactly.
}
import-warning-added-from-service = “{ $title }” added to the library from the service file.
import-warning-service-item-split = “{ $title }” became { $count } items, one per image.
import-warning-service-theme-missing = Theme “{ $theme }” not found. The default theme is used.
import-warning-passage-as-slides = “{ $title }” imported as slides. Import its Bible to show it as a passage.

## Skipped: the item wasn’t imported

import-skip-unreadable = It couldn’t be read: { $problem }
import-skip-invalid-xml = XML error: { $problem }
# $expected is a format name, such as OpenLyrics.
import-skip-wrong-format = It isn’t a { $expected } file.
import-skip-no-content = It has no lyrics or slides.
import-skip-invalid-item = Not a valid item: { $problem }
import-skip-unknown-format = Unsupported format.
import-skip-file-missing = File “{ $path }” not found. Restore it, then import again.
import-skip-not-a-file = “{ $path }” is a disc or stream, not a file.
# $kind is the OpenLP plugin that made the service item, such as alerts.
import-skip-unsupported-entry = “{ $kind }” service items can’t be imported.
import-skip-not-in-library = Not in the library or the service file. Import it, then the service again.

## Errors: the import couldn’t start

import-error-unreadable = “{ $path }” couldn’t be read: { $problem }
import-error-unknown-format = “{ $path }” is in an unsupported format.
import-error-database = The database “{ $path }” couldn’t be read: { $problem }
# $format is what the folder was chosen as.
import-error-wrong-folder = { $format ->
    [easyworship] “{ $path }” isn’t an EasyWorship library. Choose the folder that holds the Databases folder.
    [easyworship-2009] EasyWorship 2009 isn’t supported. Open “{ $path }” in EasyWorship 6 or 7 first.
   *[other] “{ $path }” isn’t an OpenLP data folder. In OpenLP, Tools › Open data folder… shows it.
}
import-error-stopped = Import stopped

## Summary in the interface (after an import)

# $count is how many items, Bibles included.
import-imported-count = { $count ->
    [one] 1 item imported
   *[other] { $count } items imported
}
import-count-song = Songs: { $count }
import-count-slides = Slides: { $count }
import-count-theme = Themes: { $count }
import-count-bible = Bibles: { $count }
import-count-media = Media: { $count }
import-count-presentation = Presentations: { $count }
import-count-service = Services: { $count }
import-count-other = Other items: { $count }
import-left-out = { $count ->
    [one] 1 item not imported:
   *[other] { $count } items not imported:
}
# $name is the item or file; $reason says why.
import-left-out-item = { $name }: { $reason }
import-left-out-more = …and { $count } more.

## Summary (opal-cli import)

# $folder is where the files were written.
import-summary = Imported into { $folder }. Items: { $items }. Files: { $assets }.
import-summary-problems = Warnings: { $warnings }. Skipped: { $skipped }.
import-label-warning = Warning
import-label-skipped = Skipped
