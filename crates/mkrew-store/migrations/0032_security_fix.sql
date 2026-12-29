-- SPEC §20Q, ADR 0145. The newest task that was asked to fix a finding.
CREATE TABLE security_fix (
  finding_id TEXT PRIMARY KEY REFERENCES security_finding(id) ON DELETE CASCADE,
  task_id    TEXT NOT NULL,                  -- no FK: tasks are deleted on their own
  started_at INTEGER NOT NULL,               -- unix ms
  state      TEXT NOT NULL                   -- unchecked | still_there | fixed; set by scans only
);
CREATE INDEX security_fix_task ON security_fix(task_id);
