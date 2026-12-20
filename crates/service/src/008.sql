CREATE TABLE mcp_clients(
 id TEXT PRIMARY KEY,
 workspace TEXT NOT NULL,
 label TEXT NOT NULL,
 digest TEXT NOT NULL UNIQUE,
 dependencies INTEGER NOT NULL,
 created INTEGER NOT NULL DEFAULT(unixepoch()),
 expires INTEGER NOT NULL,
 revoked INTEGER
);
CREATE TABLE mcp_grants(
 client TEXT NOT NULL REFERENCES mcp_clients(id) ON DELETE CASCADE,
 project TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
 PRIMARY KEY(client,project)
);
CREATE TABLE mcp_audit(
 id INTEGER PRIMARY KEY,
 workspace TEXT NOT NULL,
 client TEXT,
 operation TEXT NOT NULL,
 project TEXT,
 outcome TEXT NOT NULL,
 created INTEGER NOT NULL DEFAULT(unixepoch())
);
CREATE INDEX mcp_activity ON mcp_audit(workspace,id);
PRAGMA user_version=8;
