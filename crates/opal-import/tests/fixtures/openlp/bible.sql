-- A synthetic OpenLP Bible database with two verses of the King James
-- Version (public domain).
CREATE TABLE metadata ("key" VARCHAR(255) NOT NULL, value VARCHAR(255), PRIMARY KEY ("key"));
CREATE TABLE book (id INTEGER NOT NULL, book_reference_id INTEGER, testament_reference_id INTEGER, name VARCHAR(50), PRIMARY KEY (id));
CREATE TABLE verse (id INTEGER NOT NULL, book_id INTEGER, chapter INTEGER, verse INTEGER, text TEXT, PRIMARY KEY (id));
INSERT INTO metadata VALUES ('name', 'Test King James (TKJ)'), ('copyright', 'Public domain');
INSERT INTO book VALUES (1, 43, 2, 'John');
INSERT INTO verse VALUES (1, 1, 3, 16, 'For God so loved the world, that he gave his only begotten Son, that whosoever believeth in him should not perish, but have everlasting life.');
INSERT INTO verse VALUES (2, 1, 3, 17, 'For God sent not his Son into the world to condemn the world; but that the world through him might be saved.');
