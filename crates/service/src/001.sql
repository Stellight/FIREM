CREATE TABLE projects (
    id TEXT PRIMARY KEY,
    workspace TEXT NOT NULL,
    directory TEXT NOT NULL,
    UNIQUE(workspace, directory)
);
CREATE TABLE components (
    project_id TEXT NOT NULL REFERENCES projects(id),
    directory TEXT NOT NULL,
    evidence TEXT NOT NULL,
    checked_at INTEGER NOT NULL DEFAULT (unixepoch()),
    PRIMARY KEY(project_id, directory)
);
PRAGMA user_version = 1;
