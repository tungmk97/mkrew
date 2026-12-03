-- SPEC §5, §7, ADR 0123. Never edit: schema changes go in a new numbered migration.
CREATE TABLE db_connection (
  id         TEXT PRIMARY KEY,                         -- ulid
  project_id TEXT NOT NULL REFERENCES project(id),
  position   INTEGER NOT NULL,                         -- order inside the project, ascending; a new row goes last
  name       TEXT NOT NULL,                            -- unique per project
  kind       TEXT NOT NULL,                            -- 'sqlite' | 'postgres'
  path       TEXT,                                     -- sqlite: relative to the project folder or absolute
  host       TEXT,
  port       INTEGER,
  database   TEXT,
  user       TEXT,
  ssl        TEXT NOT NULL DEFAULT 'prefer',           -- 'disable' | 'prefer' | 'require'
  read_only  INTEGER NOT NULL DEFAULT 0,
  secret     TEXT NOT NULL DEFAULT 'none',             -- 'none' | 'keyring' | 'env_password' | 'env_url'
  env_file   TEXT,                                     -- relative to the project folder, e.g. '.env'
  env_key    TEXT,                                     -- e.g. 'PGPASSWORD' or 'DATABASE_URL'
  UNIQUE (project_id, name)
);
CREATE TABLE db_pane (
  id            TEXT PRIMARY KEY,                      -- the leaf's pane id
  connection_id TEXT NOT NULL REFERENCES db_connection(id),
  tabs          TEXT NOT NULL DEFAULT '[]',            -- JSON: SQL tabs
  active_tab    INTEGER NOT NULL DEFAULT 0,            -- index of the SQL tab in front
  browse        TEXT NOT NULL DEFAULT '{}'             -- JSON: table, filters, global filter, sort
);
