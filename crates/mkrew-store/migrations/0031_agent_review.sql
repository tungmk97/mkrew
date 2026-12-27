-- Agent Review (spec 2026-12-26). Facts are counts, times, turn numbers and file names.
CREATE TABLE agent_review_file (
  path     TEXT PRIMARY KEY,
  bytes    INTEGER NOT NULL,
  modified INTEGER NOT NULL, -- unix ms
  rules    INTEGER NOT NULL, -- mkrew_core::agent_review::RULES_VERSION
  format   TEXT NOT NULL,
  session  TEXT NOT NULL,    -- the main transcript's file stem
  agent    TEXT,             -- the subagent; NULL = the main transcript
  end_at   INTEGER NOT NULL, -- last activity, unix ms
  facts    TEXT NOT NULL     -- JSON
);
CREATE TABLE agent_review_scan (
  id   INTEGER PRIMARY KEY CHECK (id = 1),
  info TEXT NOT NULL         -- JSON of the last finished scan
);
CREATE TABLE agent_review_finding (
  kind       TEXT NOT NULL,
  scope      TEXT NOT NULL,
  state      TEXT NOT NULL,
  applied_at INTEGER,
  file       TEXT,           -- heavy files: the document when it was applied
  answer     TEXT,           -- JSON of the agent's answer
  PRIMARY KEY (kind, scope)
);
CREATE TABLE agent_review_project (
  folder   TEXT PRIMARY KEY,
  excerpts INTEGER NOT NULL DEFAULT 0,
  verify   TEXT NOT NULL DEFAULT '[]'
);
