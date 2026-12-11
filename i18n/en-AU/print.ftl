# The printed running order (Opal Presenter › Print Service…), a PDF file.
# Australian English.

## What each entry is, beside its title.

print-kind-song = Song
print-kind-slides = Slides
print-kind-media = Media
print-kind-presentation = Presentation
print-kind-countdown = Countdown
print-kind-web = Web page
print-kind-camera = Live feed
print-kind-passage = Bible passage

## Under the service’s title.

# $time is the time of day, such as “10:00 am”.
print-starts = Starts { $time }
# $length is the planned length of the whole service, such as “1:05:00”.
print-planned = { $length } planned
# The service’s date. $weekday is mon to sun and $month jan to dec.
print-date = { $weekday ->
        [mon] Monday
        [tue] Tuesday
        [wed] Wednesday
        [thu] Thursday
        [fri] Friday
        [sat] Saturday
       *[sun] Sunday
    } { $day } { $month ->
        [jan] January
        [feb] February
        [mar] March
        [apr] April
        [may] May
        [jun] June
        [jul] July
        [aug] August
        [sep] September
        [oct] October
        [nov] November
       *[dec] December
    } { $year }

## In the order.

# At the foot of each page.
print-page = Page { $page } of { $count }

# A section’s name above its words, when it has no label of its own.
# $type is its type; $number is its number, or nothing for one without.
print-section = { $type ->
        [verse] Verse
        [chorus] Chorus
        [pre-chorus] Pre-chorus
        [bridge] Bridge
        [intro] Intro
        [ending] Ending
        [tag] Tag
        [instrumental] Instrumental
       *[other] Other
    } { $number }
