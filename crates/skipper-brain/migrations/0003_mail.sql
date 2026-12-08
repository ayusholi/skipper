-- Mail not yet told about. A row goes once he has said it.
CREATE TABLE mail (
    id      TEXT PRIMARY KEY,
    sender  TEXT NOT NULL,
    subject TEXT NOT NULL,
    arrived INTEGER NOT NULL
);
