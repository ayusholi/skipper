-- Small steps under a task, in order. The first one without `done` is the next.
CREATE TABLE steps (
    id   INTEGER PRIMARY KEY AUTOINCREMENT,
    task INTEGER NOT NULL,
    text TEXT NOT NULL,
    done INTEGER
);
-- How the user says a day went, 1 to 10, by local date such as 2026-12-25.
CREATE TABLE scores (
    day   TEXT PRIMARY KEY,
    score INTEGER NOT NULL
);
-- When each nudge was taken up or not. `nudges` holds only the totals.
CREATE TABLE nudge_log (
    at       INTEGER NOT NULL,
    kind     TEXT NOT NULL,
    accepted INTEGER NOT NULL
);
