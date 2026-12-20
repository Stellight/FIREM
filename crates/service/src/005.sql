CREATE TABLE snapshots (
  id TEXT PRIMARY KEY,
  project TEXT NOT NULL,
  directory TEXT NOT NULL,
  scope TEXT NOT NULL,
  label TEXT NOT NULL,
  kind TEXT NOT NULL,
  created INTEGER NOT NULL DEFAULT (unixepoch()),
  digest TEXT NOT NULL,
  summary TEXT NOT NULL,
  manifest TEXT NOT NULL
);
CREATE INDEX snapshots_history ON snapshots(project,directory,scope,created);
CREATE TABLE snapshot_refs (
  snapshot TEXT NOT NULL REFERENCES snapshots(id) ON DELETE CASCADE,
  hash TEXT NOT NULL,
  PRIMARY KEY(snapshot,hash)
);
CREATE INDEX snapshots_by_hash ON snapshot_refs(hash);
CREATE TABLE profiles (
  id TEXT PRIMARY KEY,
  project TEXT NOT NULL,
  directory TEXT NOT NULL,
  scope TEXT NOT NULL,
  name TEXT NOT NULL COLLATE NOCASE,
  head TEXT NOT NULL REFERENCES snapshots(id),
  active INTEGER NOT NULL DEFAULT 0,
  UNIQUE(project,directory,scope,name)
);
CREATE UNIQUE INDEX active_profile ON profiles(project,directory,scope) WHERE active=1;
CREATE TABLE snapshot_plans (
  id TEXT PRIMARY KEY,
  project TEXT NOT NULL,
  directory TEXT NOT NULL,
  scope TEXT NOT NULL,
  source TEXT NOT NULL,
  profile TEXT,
  baseline TEXT NOT NULL,
  status TEXT NOT NULL,
  checkpoint TEXT,
  created INTEGER NOT NULL DEFAULT(unixepoch())
);
CREATE TABLE snapshot_settings (
  project TEXT NOT NULL,
  directory TEXT NOT NULL,
  scope TEXT NOT NULL,
  enabled INTEGER NOT NULL,
  PRIMARY KEY(project,directory,scope)
);
PRAGMA user_version=5;
