-- One row: the mood and when it was true (seconds since 1970).
CREATE TABLE mood (
    id         INTEGER PRIMARY KEY CHECK (id = 1),
    energy     REAL NOT NULL,
    irritation REAL NOT NULL,
    pride      REAL NOT NULL,
    concern    REAL NOT NULL,
    saved_at   INTEGER NOT NULL
);
CREATE TABLE muted (
    topic TEXT PRIMARY KEY,
    until INTEGER NOT NULL
);
CREATE TABLE nudges (
    kind      TEXT PRIMARY KEY,
    accepted  INTEGER NOT NULL DEFAULT 0,
    dismissed INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE reminders (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    due       INTEGER NOT NULL,
    text      TEXT NOT NULL,
    important INTEGER NOT NULL DEFAULT 0
);
