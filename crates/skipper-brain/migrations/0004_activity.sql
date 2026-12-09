CREATE TABLE activity_log (
    at INTEGER NOT NULL,
    activity TEXT NOT NULL,
    outcome TEXT NOT NULL
);
CREATE INDEX activity_log_at ON activity_log (at);
