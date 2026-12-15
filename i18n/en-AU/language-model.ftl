# The optional language model, and Import song.

## The instructions the language model is given. { $language } is the
## language spelling changes follow; Opal writes {language} in the text
## people edit.

language-model-instructions =
    Polish each line of the lyrics so it reads well on a screen:
    - Start the line with a capital letter.
    - Capitalise names, such as Jesus, and words that name God, such as God, Lord and Father. Every other word stays in lower case.
    - Correct misspelt words, using { $language } spelling.
    - Add a comma where the line has a natural pause.
    - Keep every word, in the same order. Never add, remove or replace a word.
language-model-language = Australian English

## Settings › Language model

settings-page-language-model = Language model
language-model-use = Use language model
language-model-use-help = Fixes punctuation and spelling in imported songs. Runs on this computer.
language-model-model = Model
language-model-custom = Custom model…
language-model-download = Download
language-model-downloading = { $done } of { $total }
language-model-cancel = Cancel
language-model-remove = Delete
language-model-choose = Choose…
language-model-clear = Clear
language-model-same-as = Same as { $model }
language-model-choose-title = Choose a model file
language-model-file-kind = GGUF model
language-model-import-song = Import song
language-model-instructions-label = Instructions
language-model-reset = Reset to default
language-model-reset-heading = Reset the instructions to their default?
language-model-spelling = Spelling
language-model-spelling-help = Follows Opal’s language.
language-model-separator = Copyright holder separator
language-model-separator-as-written = As written
language-model-separator-bar = Vertical bar ( | )
language-model-ready = Downloaded ({ $size })
language-model-ready-same-as = Downloaded ({ $size }), same as { $model }
language-model-to-download = Not downloaded ({ $size })
language-model-runner-download = Needs llama.cpp ({ $size })
language-model-no-file = Choose a GGUF model file.
language-model-file-problem = Can’t use this file: { $problem }. Choose another.
language-model-problem = Can’t use the language model: { $problem }.

## Import song

import-song-title = Import song
import-song-paste = Lyrics
import-song-choose-file = Choose file…
import-song-original = Original text
import-song-empty = No song yet
import-song-unused =
    { $count ->
        [one] 1 line wasn’t used.
       *[other] { $count } lines weren’t used.
    }
import-song-field-title = Title
import-song-authors = Authors
import-song-ccli = CCLI number
import-song-key = Key
import-song-copyright = Copyright
import-song-publisher = Publisher
import-song-topics = Topics
import-song-verse-order = Verse order
import-song-words = Words
import-song-polishing = Polishing…
import-song-reading = Reading…
import-song-add = Add song
import-song-replace = Use song
import-song-stop = Stop
import-song-change-label = Auto-generated
import-song-editor-gone = Song editor closed. Open the song, then try again.
import-song-model-problem = Couldn’t polish the song: { $problem }.
import-song-no-words = No lyrics found. Paste the whole song.
import-song-unreadable = Couldn’t read { $file }: { $problem }.
import-song-choose-title = Choose a song file
import-song-file-kind = Song documents
import-song-added = “{ $title }” added
import-song-replaced = Song replaced. Save to keep it.
# The song editor's Tidy words: the same window, for the song's words only.
tidy-words-title = Tidy words
tidy-words-tip = Fix line breaks and find the sections with the language model
tidy-words-original = Now
tidy-words-use = Use these words
tidy-words-done = Words tidied. Save to keep them.
menu-import-song = From text…
editor-import-copied-song = Import song…

## Sizes of downloads

size-megabytes = { $size } MB
size-gigabytes = { $size } GB
size-kilobytes = { $size } KB
