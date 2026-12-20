CREATE TABLE environments (
    id INTEGER PRIMARY KEY,
    project_id TEXT NOT NULL,
    directory TEXT NOT NULL,
    checked_at INTEGER NOT NULL,
    details TEXT NOT NULL,
    FOREIGN KEY(project_id,directory) REFERENCES components(project_id,directory) ON DELETE CASCADE
);
CREATE INDEX environments_by_project ON environments(project_id,directory);
CREATE TABLE dependencies (
    environment_id INTEGER NOT NULL REFERENCES environments(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    declared TEXT,
    locked TEXT,
    installed TEXT,
    status TEXT NOT NULL,
    evidence TEXT NOT NULL,
    PRIMARY KEY(environment_id,name)
);
CREATE INDEX dependencies_by_name ON dependencies(name,installed);
PRAGMA user_version = 3;
