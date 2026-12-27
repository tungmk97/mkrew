-- SPEC §5, §20Q, ADR 0137. Never edit: schema changes go in a new numbered migration.
CREATE TABLE security_finding (
  id                 TEXT PRIMARY KEY,       -- ulid
  project_id         TEXT NOT NULL REFERENCES project(id),
  fingerprint        TEXT NOT NULL,
  workspace          INTEGER NOT NULL,       -- 0: only seen in a task's worktree so far
  detail             TEXT NOT NULL,          -- JSON, never source text or a secret
  severity           TEXT NOT NULL,          -- low | medium | high | critical
  rated              INTEGER NOT NULL,
  impact             TEXT NOT NULL,          -- JSON
  handling           TEXT NOT NULL,          -- open | fixed | ignored
  ignore_reason      TEXT,
  ignored_advisories TEXT NOT NULL DEFAULT '[]',
  confidence         TEXT NOT NULL,          -- suspected | confirmed | likely_false_positive
  code               TEXT,                   -- hash of the matched lines
  path               TEXT NOT NULL,
  start_line         INTEGER NOT NULL,
  end_line           INTEGER NOT NULL,
  is_new             INTEGER,                -- NULL = no base
  first_seen         INTEGER NOT NULL,
  last_seen          INTEGER NOT NULL,
  UNIQUE (project_id, fingerprint)
);
CREATE TABLE security_scan (
  id         TEXT PRIMARY KEY,               -- ulid
  project_id TEXT NOT NULL REFERENCES project(id),
  task_id    TEXT,                           -- no FK: tasks are deleted on their own
  started_at INTEGER NOT NULL,
  detail     TEXT NOT NULL                   -- JSON
);
CREATE INDEX security_scan_project ON security_scan(project_id, task_id, started_at);
-- Findings of a task's worktree. Those of the workspace have their place in security_finding.
CREATE TABLE security_occurrence (
  scan_id    TEXT NOT NULL REFERENCES security_scan(id) ON DELETE CASCADE,
  finding_id TEXT NOT NULL REFERENCES security_finding(id),
  path       TEXT NOT NULL,
  start_line INTEGER NOT NULL,
  end_line   INTEGER NOT NULL,
  is_new     INTEGER,
  PRIMARY KEY (scan_id, finding_id)
);
CREATE TABLE security_base (
  project_id   TEXT NOT NULL REFERENCES project(id),
  key          TEXT NOT NULL,                -- repo, commit, scanner version and rules hash
  fingerprints TEXT NOT NULL,                -- JSON
  used_at      INTEGER NOT NULL,
  PRIMARY KEY (project_id, key)
);
