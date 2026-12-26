-- The crate: links and notes the user told him to keep. `fitted` is when one last came up
-- because a task shared its words.
CREATE TABLE kept (
    id     INTEGER PRIMARY KEY AUTOINCREMENT,
    text   TEXT NOT NULL,
    at     INTEGER NOT NULL,
    fitted INTEGER
);
