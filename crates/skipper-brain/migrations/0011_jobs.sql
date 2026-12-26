-- Work he does by himself. AUTOINCREMENT: a number names a branch, so none is used twice.
CREATE TABLE jobs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    worker TEXT NOT NULL DEFAULT 'Skipper',
    kind TEXT NOT NULL,
    -- As typed. Empty for a catch-up.
    what TEXT NOT NULL,
    -- The folder's name. Empty for research.
    repo TEXT NOT NULL,
    state TEXT NOT NULL DEFAULT 'waiting',
    at INTEGER NOT NULL,
    started INTEGER,
    ended INTEGER,
    -- NULL: not known.
    dollars REAL,
    report TEXT NOT NULL DEFAULT '',
    diff TEXT NOT NULL DEFAULT '',
    -- The change as a git bundle, until the user keeps it or throws it away.
    bundle BLOB,
    -- The user has heard how it went.
    told INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE job_steps (
    job INTEGER NOT NULL,
    at INTEGER NOT NULL,
    text TEXT NOT NULL
);
CREATE INDEX job_steps_job ON job_steps (job);
