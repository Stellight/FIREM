CREATE TABLE sleeping (
  project TEXT NOT NULL,
  directory TEXT NOT NULL,
  scope TEXT NOT NULL,
  snapshot TEXT NOT NULL REFERENCES snapshots(id),
  PRIMARY KEY(project,directory,scope),
  FOREIGN KEY(project,directory) REFERENCES components(project_id,directory)
);
CREATE TABLE resource_plans (
  id TEXT PRIMARY KEY,
  workspace TEXT NOT NULL,
  request TEXT NOT NULL,
  baseline TEXT NOT NULL,
  status TEXT NOT NULL,
  created INTEGER NOT NULL DEFAULT(unixepoch())
);
PRAGMA user_version=6;
