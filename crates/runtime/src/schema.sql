PRAGMA application_id = 1213355057;
PRAGMA user_version = 1;
CREATE TABLE identity (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    instance TEXT NOT NULL CHECK (length(instance) BETWEEN 1 AND 1024)
) STRICT;
CREATE TABLE runs (
    id TEXT PRIMARY KEY CHECK (length(id) = 32),
    proposal TEXT NOT NULL CHECK (length(proposal) BETWEEN 1 AND 2048),
    digest TEXT NOT NULL CHECK (length(digest) = 64),
    body BLOB NOT NULL CHECK (length(body) BETWEEN 1 AND 65536)
) STRICT;
CREATE TABLE events (
    id TEXT NOT NULL REFERENCES runs(id),
    seq INTEGER NOT NULL CHECK (seq BETWEEN 1 AND 4),
    record TEXT NOT NULL CHECK (length(record) BETWEEN 1 AND 2048),
    PRIMARY KEY(id, seq)
) STRICT;
-- An independent projection catches accidental truncation of an otherwise valid prefix.
-- This does not protect against a writer able to rewrite the whole database.
CREATE TABLE heads (
    id TEXT PRIMARY KEY REFERENCES runs(id),
    seq INTEGER NOT NULL CHECK (seq BETWEEN 1 AND 4),
    tip TEXT NOT NULL CHECK (length(tip) = 64)
) STRICT;
CREATE TRIGGER lock_run_update BEFORE UPDATE ON runs BEGIN SELECT RAISE(ABORT,'immutable run'); END;
CREATE TRIGGER lock_run_delete BEFORE DELETE ON runs BEGIN SELECT RAISE(ABORT,'immutable run'); END;
CREATE TRIGGER lock_event_update BEFORE UPDATE ON events BEGIN SELECT RAISE(ABORT,'immutable event'); END;
CREATE TRIGGER lock_event_delete BEFORE DELETE ON events BEGIN SELECT RAISE(ABORT,'immutable event'); END;
CREATE TRIGGER lock_id_update BEFORE UPDATE ON identity BEGIN SELECT RAISE(ABORT,'immutable identity'); END;
CREATE TRIGGER lock_id_delete BEFORE DELETE ON identity BEGIN SELECT RAISE(ABORT,'immutable identity'); END;
