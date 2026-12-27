-- Pull requests (ADR 0139). Tokens are in the OS keyring, never here.
CREATE TABLE forge_account (
  id         TEXT PRIMARY KEY,
  kind       TEXT NOT NULL,              -- 'github' | 'gitlab'
  base_url   TEXT NOT NULL,
  login      TEXT NOT NULL,
  version    TEXT,
  source     TEXT NOT NULL,              -- 'keyring' | 'gh'
  created_at INTEGER NOT NULL,
  UNIQUE (base_url, login)
);
CREATE TABLE forge_repo (
  project_id TEXT NOT NULL REFERENCES project(id),
  repo       TEXT NOT NULL DEFAULT '',   -- '' = the project folder, else a child folder
  remote     TEXT,                       -- NULL = chosen by rule
  account_id TEXT REFERENCES forge_account(id) ON DELETE SET NULL,
  PRIMARY KEY (project_id, repo)
);
CREATE TABLE pr_cache (
  account_id    TEXT NOT NULL REFERENCES forge_account(id) ON DELETE CASCADE,
  path          TEXT NOT NULL,
  number        INTEGER NOT NULL,        -- 0 = the list of the repository
  json          TEXT,                    -- PrDetail, or PrSummary[] for the list
  loaded_at     INTEGER NOT NULL,
  reviewed_head TEXT,
  checkout_task TEXT REFERENCES task(id) ON DELETE SET NULL,
  PRIMARY KEY (account_id, path, number)
);
CREATE TABLE pr_review (
  account_id        TEXT NOT NULL REFERENCES forge_account(id) ON DELETE CASCADE,
  path              TEXT NOT NULL,
  number            INTEGER NOT NULL,
  summary           TEXT NOT NULL DEFAULT '',
  verdict           TEXT NOT NULL DEFAULT 'comment',
  state             TEXT NOT NULL DEFAULT 'draft', -- draft | sending | unknown | partial
  message           TEXT,
  head              TEXT NOT NULL DEFAULT '',
  started_at        INTEGER NOT NULL DEFAULT 0,
  summary_server_id TEXT,
  -- How far a send got, and what it was sent against.
  phase             TEXT NOT NULL DEFAULT 'staging', -- staging | publishing | withdrawing
  base_sha          TEXT NOT NULL DEFAULT '',
  start_sha         TEXT NOT NULL DEFAULT '',
  lost_at           INTEGER,                         -- when an answer was lost
  PRIMARY KEY (account_id, path, number)
);
CREATE TABLE pr_draft (
  id         TEXT PRIMARY KEY,
  account_id TEXT NOT NULL,
  path       TEXT NOT NULL,
  number     INTEGER NOT NULL,
  json       TEXT NOT NULL,              -- PrDraft
  server_id  TEXT,
  created_at INTEGER NOT NULL,
  FOREIGN KEY (account_id, path, number)
    REFERENCES pr_review(account_id, path, number) ON DELETE CASCADE
);
CREATE INDEX pr_draft_review ON pr_draft(account_id, path, number, created_at);
