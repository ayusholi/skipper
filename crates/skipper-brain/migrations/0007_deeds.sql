-- What he did and why, in plain words, for the control panel. Kept for 30 days.
CREATE TABLE deeds (
    at   INTEGER NOT NULL,
    what TEXT NOT NULL,
    why  TEXT NOT NULL
);
CREATE INDEX deeds_at ON deeds (at);
