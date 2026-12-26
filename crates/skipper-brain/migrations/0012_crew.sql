-- Who jobs can be given to, besides Skipper himself.
CREATE TABLE crew (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE,
    -- This and the next: JSON, in the protocol's words.
    paint TEXT NOT NULL,
    takes TEXT NOT NULL,
    -- The user's own words, sent with each of their jobs.
    orders TEXT NOT NULL DEFAULT '',
    -- JSON: the repositories they may work on. NULL: all of them.
    repos TEXT,
    -- The most a day of their jobs may cost.
    dollars REAL NOT NULL DEFAULT 2.0
);
INSERT INTO crew (name, paint, takes) VALUES
    ('Scout', '"blue"', '["research"]'),
    ('Ledger', '"green"', '["catch_up"]'),
    ('Wrench', '"red"', '["fix"]');

-- The one a job was given to by name. Empty: whoever is free.
ALTER TABLE jobs ADD COLUMN asked TEXT NOT NULL DEFAULT '';

-- What each job cost, for the limits. While that isn't known, or never will be, as with one
-- that was stopped, it is the most it could have. Outlives the job.
CREATE TABLE job_costs (
    job INTEGER PRIMARY KEY,
    worker TEXT NOT NULL COLLATE NOCASE,
    at INTEGER NOT NULL,
    dollars REAL NOT NULL
);
INSERT INTO job_costs SELECT id, worker, started, dollars FROM jobs
    WHERE started IS NOT NULL AND dollars IS NOT NULL;
