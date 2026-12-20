CREATE TABLE ai_settings(
  project TEXT PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
  revision TEXT NOT NULL,
  config TEXT NOT NULL,
  credential BLOB NOT NULL
);
CREATE TABLE ai_audit(
  id TEXT PRIMARY KEY,
  project TEXT NOT NULL,
  revision TEXT NOT NULL,
  recipient TEXT NOT NULL,
  model TEXT NOT NULL,
  level INTEGER NOT NULL,
  source INTEGER NOT NULL,
  digest TEXT NOT NULL,
  status TEXT NOT NULL,
  tokens INTEGER,
  created INTEGER NOT NULL DEFAULT(unixepoch()),
  sent INTEGER
);
CREATE INDEX ai_by_project ON ai_audit(project,created);
PRAGMA user_version=7;
