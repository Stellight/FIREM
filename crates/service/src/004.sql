CREATE TABLE change_plans (
  id TEXT PRIMARY KEY,
  project_id TEXT NOT NULL,
  created INTEGER NOT NULL DEFAULT (unixepoch()),
  status TEXT NOT NULL,
  plan TEXT NOT NULL,
  result TEXT NOT NULL DEFAULT '{}'
);
CREATE INDEX plans_by_project ON change_plans(project_id, created);
PRAGMA user_version = 4;
