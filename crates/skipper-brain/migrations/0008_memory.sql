-- What he knows. `kind` is you, project, or view (an opinion of his own).
-- `used` is when it last went into something he said.
CREATE TABLE memories (
    id   INTEGER PRIMARY KEY AUTOINCREMENT,
    kind TEXT NOT NULL,
    text TEXT NOT NULL,
    at   INTEGER NOT NULL,
    used INTEGER NOT NULL DEFAULT 0
);
-- The words in them, for searching. "Mornings" also finds "morning".
CREATE VIRTUAL TABLE memory_words USING fts5(
    text, content = 'memories', content_rowid = 'id', tokenize = 'porter unicode61'
);
CREATE TRIGGER memory_added AFTER INSERT ON memories BEGIN
    INSERT INTO memory_words (rowid, text) VALUES (new.id, new.text);
END;
CREATE TRIGGER memory_removed AFTER DELETE ON memories BEGIN
    INSERT INTO memory_words (memory_words, rowid, text) VALUES ('delete', old.id, old.text);
END;
CREATE TRIGGER memory_edited AFTER UPDATE OF text ON memories BEGIN
    INSERT INTO memory_words (memory_words, rowid, text) VALUES ('delete', old.id, old.text);
    INSERT INTO memory_words (rowid, text) VALUES (new.id, new.text);
END;
-- One entry a day, by local date such as 2026-12-25.
CREATE TABLE diary (
    day  TEXT PRIMARY KEY,
    text TEXT NOT NULL
);
-- Its words came from mail, so they never leave the laptop.
ALTER TABLE tasks ADD COLUMN from_mail INTEGER NOT NULL DEFAULT 0;
-- Which older tasks came from mail wasn't kept. If any could have, all count.
UPDATE tasks SET from_mail = 1 WHERE EXISTS (SELECT 1 FROM found WHERE settled = 1);
