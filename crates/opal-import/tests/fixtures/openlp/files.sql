-- A synthetic OpenLP plugin database, as images, media and presentations
-- each keep one: folders, and the files listed in them. `{data}` is
-- replaced with the data folder's path at test time, as OpenLP stores
-- absolute paths.
CREATE TABLE folder (name VARCHAR(255) NOT NULL, parent_id INTEGER, id INTEGER NOT NULL, PRIMARY KEY (id));
CREATE TABLE item (name VARCHAR(255) NOT NULL, file_path VARCHAR(255), file_hash VARCHAR(255), folder_id INTEGER, id INTEGER NOT NULL, PRIMARY KEY (id));
CREATE TABLE metadata ("key" VARCHAR(64) NOT NULL, value TEXT, PRIMARY KEY ("key"));
INSERT INTO metadata VALUES ('version', '4');
INSERT INTO folder VALUES ('Easter', NULL, 1), ('Banners', 1, 2);
