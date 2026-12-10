CREATE TABLE config_transactions (
    id TEXT PRIMARY KEY,
    status TEXT NOT NULL CHECK(status IN ('prepared', 'applying', 'committed', 'rolled_back')),
    created_at TEXT NOT NULL
);
CREATE TABLE config_transaction_files (
    transaction_id TEXT NOT NULL REFERENCES config_transactions(id) ON DELETE CASCADE,
    path TEXT NOT NULL,
    old_hash TEXT,
    old_mode INTEGER,
    new_hash TEXT NOT NULL,
    new_mode INTEGER NOT NULL,
    PRIMARY KEY(transaction_id, path)
);
PRAGMA user_version = 3;
