CREATE TABLE profiles (
    id INTEGER PRIMARY KEY,
    app_id TEXT NOT NULL REFERENCES apps(id),
    name TEXT NOT NULL,
    snapshot_id INTEGER NOT NULL REFERENCES snapshots(id),
    created_at TEXT NOT NULL,
    UNIQUE(app_id, name)
);
CREATE INDEX profiles_app ON profiles(app_id, id);
CREATE TABLE profile_files (
    profile_id INTEGER NOT NULL REFERENCES profiles(id),
    path TEXT NOT NULL,
    object_hash TEXT,
    mode INTEGER,
    CHECK ((object_hash IS NULL AND mode IS NULL) OR (object_hash IS NOT NULL AND mode IS NOT NULL)),
    PRIMARY KEY(profile_id, path)
);
PRAGMA user_version = 4;
