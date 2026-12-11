-- A synthetic OpenLP songs database: the schema observed in OpenLP's data
-- folder, with public-domain hymns and invented test text.
CREATE TABLE authors (id INTEGER NOT NULL, first_name VARCHAR(128), last_name VARCHAR(128), display_name VARCHAR(255) NOT NULL, PRIMARY KEY (id));
CREATE TABLE song_books (id INTEGER NOT NULL, name VARCHAR(128) NOT NULL, publisher VARCHAR(128), PRIMARY KEY (id));
CREATE TABLE songs (id INTEGER NOT NULL, title VARCHAR(255) NOT NULL, alternate_title VARCHAR(255), lyrics TEXT NOT NULL, verse_order VARCHAR(128), copyright VARCHAR(255), comments TEXT, ccli_number VARCHAR(64), theme_name VARCHAR(128), search_title VARCHAR(255) NOT NULL, search_lyrics TEXT NOT NULL, create_date DATETIME, last_modified DATETIME, "temporary" BOOLEAN, is_favourite BOOLEAN, PRIMARY KEY (id));
CREATE TABLE topics (id INTEGER NOT NULL, name VARCHAR(128) NOT NULL, PRIMARY KEY (id));
CREATE TABLE songs_topics (song_id INTEGER NOT NULL, topic_id INTEGER NOT NULL, PRIMARY KEY (song_id, topic_id));
CREATE TABLE authors_songs (author_id INTEGER NOT NULL, song_id INTEGER NOT NULL, author_type VARCHAR(255) DEFAULT "" NOT NULL, PRIMARY KEY (author_id, song_id, author_type));
CREATE TABLE media_files (id INTEGER NOT NULL, song_id INTEGER, file_path VARCHAR NOT NULL, file_hash VARCHAR(128) NOT NULL, type VARCHAR(64) NOT NULL, weight INTEGER, PRIMARY KEY (id));
CREATE TABLE songs_songbooks (songbook_id INTEGER NOT NULL, song_id INTEGER NOT NULL, entry VARCHAR(255) NOT NULL, PRIMARY KEY (songbook_id, song_id, entry));
CREATE TABLE metadata ("key" VARCHAR(64) NOT NULL, value TEXT, PRIMARY KEY ("key"));
INSERT INTO metadata VALUES ('version', '9');

INSERT INTO authors VALUES (1, 'Reginald', 'Heber', 'Reginald Heber');
INSERT INTO authors VALUES (2, 'John Bacchus', 'Dykes', 'John Bacchus Dykes');
INSERT INTO authors VALUES (3, 'Test', 'Translator', '');
INSERT INTO authors VALUES (4, 'Augustus', 'Toplady', 'Augustus Toplady');
INSERT INTO song_books VALUES (1, 'Test Hymnal', 'Test Publisher');
INSERT INTO song_books VALUES (2, 'Second Book', NULL);
INSERT INTO topics VALUES (1, 'Trinity'), (2, 'Worship'), (3, 'Morning');

-- 1: every field, chords, a media file that exists and one that does not.
INSERT INTO songs VALUES (1, 'Holy, Holy, Holy', 'Nicaea',
'<?xml version=''1.0'' encoding=''UTF-8''?>
<song version="1.0"><lyrics><verse type="v" label="1"><![CDATA[[D]Holy, holy, [Bm]holy! Lord God Almighty!
Early in the morning our song shall rise to thee;
[---]
Holy, holy, holy, merciful and mighty!]]></verse><verse type="v" label="2"><![CDATA[Holy, holy, holy! all the saints adore thee,
Casting down their golden crowns around the glassy sea;]]></verse><verse type="e" label="1"><![CDATA[God in three persons, blessed Trinity!]]></verse></lyrics></song>',
'v1 v2 v1 e1', 'Public domain', 'Sung at the start of the service.', '1156', 'Test Theme', 'holy holy holy', 'holy holy holy', '2026-04-15 15:50:07', '2026-04-16 08:00:00', 0, 1);
INSERT INTO authors_songs VALUES (1, 1, 'words'), (2, 1, 'music'), (3, 1, 'translation');
INSERT INTO songs_songbooks VALUES (1, 1, '1'), (2, 1, '7a');
INSERT INTO songs_topics VALUES (1, 1), (1, 2), (1, 3);
INSERT INTO media_files VALUES (1, 1, 'songs/audio/1/holy.mp3', '', 'audio', 1);
INSERT INTO media_files VALUES (2, 1, '{"__Path__": ["/", "nowhere", "gone.mp3"]}', '', 'audio', 2);

-- 2: word section types, an odd verse order, formatting tags and splits.
INSERT INTO songs VALUES (2, 'Rock of Ages', '',
'<?xml version=''1.0'' encoding=''UTF-8''?>
<song version="1.0"><lyrics><verse type="Verse" label="1"><![CDATA[{st}Rock of ages{/st}, cleft for me,
Let me {r}hide {it}myself{/it}{/r} in thee;
[--}{--]
{tt}Let the water and the blood,{/tt}]]></verse><verse label="1" type="Chorus"><![CDATA[A test chorus line{br}broken in two]]></verse><verse type="Refrain" label="2"><![CDATA[An unknown section type]]></verse></lyrics></song>',
'V1, C v1 c2 x9', '', '', 'CCLI 12', NULL, 'rock of ages', 'rock of ages', NULL, NULL, 0, 0);
INSERT INTO authors_songs VALUES (4, 2, 'words+music');

-- 3: translations by verse language.
INSERT INTO songs VALUES (3, 'Test Song in Two Languages', NULL,
'<?xml version=''1.0'' encoding=''UTF-8''?>
<song version="1.0"><lyrics language="en"><verse type="v" label="1" lang="en"><![CDATA[First English line]]></verse><verse type="v" label="1" lang="de"><![CDATA[Erste Testzeile]]></verse><verse type="c" label="1" lang="de"><![CDATA[Nur auf Deutsch]]></verse></lyrics></song>',
'', NULL, NULL, '', NULL, 'x', 'x', NULL, NULL, 0, 0);

-- 4: a temporary song, left out.
INSERT INTO songs VALUES (4, 'Temporary Test Song', '', '<song version="1.0"><lyrics><verse type="v" label="1"><![CDATA[Only for a service]]></verse></lyrics></song>', '', '', '', '', '', 'x', 'x', NULL, NULL, 1, 0);

-- 5: lyrics that are not valid XML.
INSERT INTO songs VALUES (5, 'Broken Test Song', '', '<song version="1.0"><lyrics><verse type="v" label="1">Never closed', '', '', '', '', '', 'x', 'x', NULL, NULL, 0, 0);

-- 6: plain-text lyrics from a very old database, and no lyrics at all.
INSERT INTO songs VALUES (6, 'Plain Text Test Song', '', 'First plain verse
second line

Second plain verse', '', '', '', '', '', 'x', 'x', NULL, NULL, 0, 0);
INSERT INTO songs VALUES (7, 'Empty Test Song', '', '<song version="1.0"><lyrics></lyrics></song>', '', '', '', '', '', 'x', 'x', NULL, NULL, 0, 0);
