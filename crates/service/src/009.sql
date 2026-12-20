CREATE TABLE automation (
 workspace TEXT PRIMARY KEY,
 revision TEXT NOT NULL,
 settings TEXT NOT NULL,
 worker TEXT, heartbeat INTEGER, watching INTEGER NOT NULL DEFAULT 0,
 warning TEXT
);
CREATE TABLE schedules (
 workspace TEXT NOT NULL, rule TEXT NOT NULL, due INTEGER NOT NULL,
 PRIMARY KEY(workspace,rule)
);
CREATE TABLE jobs (
 id INTEGER PRIMARY KEY AUTOINCREMENT,
 workspace TEXT NOT NULL, rule TEXT NOT NULL, label TEXT NOT NULL,
 project TEXT NOT NULL, directory TEXT NOT NULL, trigger_kind TEXT NOT NULL,
 state TEXT NOT NULL DEFAULT 'queued', created INTEGER NOT NULL DEFAULT(unixepoch()),
 started INTEGER, finished INTEGER, note TEXT
);
CREATE INDEX jobs_history ON jobs(workspace,id);
CREATE UNIQUE INDEX jobs_pending ON jobs(workspace,rule,project,directory) WHERE state='queued';
CREATE TABLE fingerprints(
 project TEXT NOT NULL, directory TEXT NOT NULL, digest TEXT NOT NULL,
 PRIMARY KEY(project,directory),
 FOREIGN KEY(project,directory) REFERENCES components(project_id,directory) ON DELETE CASCADE
);
CREATE TRIGGER invalidate_fingerprint AFTER DELETE ON environments
BEGIN
 DELETE FROM fingerprints WHERE project=OLD.project_id AND directory=OLD.directory;
END;
CREATE TABLE activity(
 project TEXT PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
 observed INTEGER NOT NULL DEFAULT(unixepoch())
);
PRAGMA user_version=9;
