CREATE TABLE registered_configs (
    id INTEGER PRIMARY KEY,
    app_id TEXT NOT NULL REFERENCES apps(id),
    path TEXT NOT NULL,
    UNIQUE(app_id, path)
);
CREATE TABLE snapshots (
    id INTEGER PRIMARY KEY,
    app_id TEXT NOT NULL REFERENCES apps(id),
    label TEXT NOT NULL,
    created_at TEXT NOT NULL,
    installed_version TEXT,
    commit_hash TEXT
);
CREATE INDEX snapshots_app ON snapshots(app_id, id DESC);
CREATE TABLE snapshot_files (
    snapshot_id INTEGER NOT NULL REFERENCES snapshots(id),
    path TEXT NOT NULL,
    object_hash TEXT,
    mode INTEGER,
    CHECK ((object_hash IS NULL AND mode IS NULL) OR (object_hash IS NOT NULL AND mode IS NOT NULL)),
    PRIMARY KEY(snapshot_id, path)
);
PRAGMA user_version = 2;
