-- Time at the screen, by the hour (seconds since 1970) and app name. Never window titles.
CREATE TABLE usage (
    hour     INTEGER NOT NULL,
    app      TEXT NOT NULL,
    millis   INTEGER NOT NULL,
    switches INTEGER NOT NULL,
    PRIMARY KEY (hour, app)
) WITHOUT ROWID;
-- A local date such as 2026-12-25.
ALTER TABLE tasks ADD COLUMN due TEXT;
-- Things that look like tasks, waiting for the user's yes. `key` is the source's own id.
CREATE TABLE found (
    id     INTEGER PRIMARY KEY AUTOINCREMENT,
    source TEXT NOT NULL,
    key    TEXT NOT NULL,
    text   TEXT NOT NULL,
    at     INTEGER NOT NULL,
    asked  INTEGER NOT NULL DEFAULT 0,
    settled INTEGER NOT NULL DEFAULT 0,
    UNIQUE (source, key)
);
