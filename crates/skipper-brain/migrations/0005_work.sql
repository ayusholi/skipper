-- What the user means to get done. An open task stays until it's done or dropped.
CREATE TABLE tasks (
    id    INTEGER PRIMARY KEY AUTOINCREMENT,
    text  TEXT NOT NULL,
    main  INTEGER NOT NULL DEFAULT 0,
    added INTEGER NOT NULL,
    done  INTEGER
);
-- Focus sessions. The one without `finished` is under way, or waiting to be asked about.
CREATE TABLE focus (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    task     INTEGER,
    started  INTEGER NOT NULL,
    ends     INTEGER NOT NULL,
    finished INTEGER
);
