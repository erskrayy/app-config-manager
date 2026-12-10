CREATE TABLE apps (
    id TEXT PRIMARY KEY,
    record TEXT NOT NULL,
    present INTEGER NOT NULL CHECK (present IN (0, 1)),
    first_seen TEXT NOT NULL,
    last_seen TEXT NOT NULL
);
CREATE TABLE version_events (
    id INTEGER PRIMARY KEY,
    app_id TEXT NOT NULL REFERENCES apps(id),
    kind TEXT NOT NULL CHECK (kind IN ('first_seen', 'version_changed', 'removed', 'reappeared')),
    detected_at TEXT NOT NULL,
    installed_version TEXT,
    previous_version TEXT,
    commit_hash TEXT,
    previous_commit TEXT
);
CREATE INDEX version_events_app ON version_events(app_id, id DESC);
PRAGMA user_version = 1;
