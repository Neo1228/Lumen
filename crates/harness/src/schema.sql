PRAGMA application_id=1213354802;
PRAGMA user_version=1;
CREATE TABLE queue (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    id TEXT NOT NULL CHECK (length(id) = 32),
    watermark INTEGER NOT NULL CHECK (watermark >= 0)
) STRICT;
CREATE TABLE heads (
    job TEXT PRIMARY KEY CHECK (length(job) = 32),
    seq INTEGER NOT NULL CHECK (seq BETWEEN 1 AND 7),
    tip TEXT NOT NULL CHECK (length(tip) = 64)
) STRICT;
CREATE TABLE events (
    job TEXT NOT NULL REFERENCES heads(job),
    seq INTEGER NOT NULL CHECK (seq BETWEEN 1 AND 7),
    record TEXT NOT NULL CHECK (length(record) BETWEEN 1 AND 1024),
    PRIMARY KEY(job, seq)
) STRICT;
CREATE TRIGGER freeze_entry BEFORE UPDATE ON events BEGIN SELECT RAISE(ABORT,'immutable entry'); END;
CREATE TRIGGER retain_entry BEFORE DELETE ON events BEGIN SELECT RAISE(ABORT,'immutable entry'); END;
CREATE TRIGGER retain_head BEFORE DELETE ON heads BEGIN SELECT RAISE(ABORT,'immutable job'); END;
CREATE TRIGGER freeze_id BEFORE UPDATE OF id ON queue BEGIN SELECT RAISE(ABORT,'immutable queue'); END;
CREATE TRIGGER retain_queue BEFORE DELETE ON queue BEGIN SELECT RAISE(ABORT,'immutable queue'); END;
