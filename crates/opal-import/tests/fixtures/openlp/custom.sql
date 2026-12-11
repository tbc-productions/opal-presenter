-- A synthetic OpenLP custom slides database.
CREATE TABLE custom_slide (id INTEGER NOT NULL, title VARCHAR(255) NOT NULL, text TEXT NOT NULL, credits TEXT, theme_name VARCHAR(128), PRIMARY KEY (id));
INSERT INTO custom_slide VALUES (1, 'Welcome',
'<?xml version=''1.0'' encoding=''utf-8''?>
<song version="1.0"><lyrics language="en"><verse type="custom" label="1"><![CDATA[{st}Welcome{/st}
Test announcement text]]></verse><verse type="custom" label="2"><![CDATA[Second slide
[---]
Third slide
[--}{--]
Fourth slide]]></verse></lyrics></song>', 'Test Church', 'Test Theme');
INSERT INTO custom_slide VALUES (2, 'Empty Test Slides', '<song version="1.0"><lyrics language="en"></lyrics></song>', '', '');
