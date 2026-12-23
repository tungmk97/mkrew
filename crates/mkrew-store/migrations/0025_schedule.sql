-- SPEC §5, §8, ADR 0127. Never edit: schema changes go in a new numbered migration.
CREATE TABLE schedule (
  id            TEXT PRIMARY KEY,           -- ulid
  project_id    TEXT NOT NULL REFERENCES project(id),
  name          TEXT NOT NULL,
  enabled       INTEGER NOT NULL DEFAULT 1,
  action        TEXT NOT NULL,              -- agent | command
  agent_profile TEXT,                       -- NULL = the project's default_agent
  prompt        TEXT NOT NULL DEFAULT '',
  command       TEXT NOT NULL DEFAULT '',
  target        TEXT NOT NULL DEFAULT 'session', -- session | task
  worktree      INTEGER NOT NULL DEFAULT 0,
  run_at        INTEGER,                    -- once: unix ms
  cron          TEXT,                       -- repeat: 5-field cron, local time
  grace_min     INTEGER NOT NULL DEFAULT 60,
  next_run_at   INTEGER,
  created_at    INTEGER NOT NULL,
  updated_at    INTEGER NOT NULL,
  CHECK ((run_at IS NULL) <> (cron IS NULL))
);
CREATE INDEX schedule_project ON schedule(project_id);
CREATE TABLE schedule_run (
  id          TEXT PRIMARY KEY,             -- ulid
  schedule_id TEXT NOT NULL REFERENCES schedule(id),
  due_at      INTEGER NOT NULL,
  at          INTEGER NOT NULL,
  status      TEXT NOT NULL,                -- started | missed | skipped_busy | failed
  manual      INTEGER NOT NULL DEFAULT 0,
  session_id  TEXT,                         -- no FK: tasks are deleted on their own
  task_id     TEXT,
  error       TEXT
);
CREATE INDEX schedule_run_schedule ON schedule_run(schedule_id, at);
