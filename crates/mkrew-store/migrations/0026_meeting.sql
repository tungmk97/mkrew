-- SPEC §5, ADR 0132. Never edit: schema changes go in a new numbered migration.
CREATE TABLE meeting (
  id         TEXT PRIMARY KEY,              -- ulid
  project_id TEXT NOT NULL REFERENCES project(id),
  title      TEXT NOT NULL,
  started_at INTEGER NOT NULL,              -- unix ms
  ended_at   INTEGER,                       -- NULL while live
  state      TEXT NOT NULL,                 -- live | ended | interrupted
  notes      TEXT NOT NULL DEFAULT ''
);
CREATE INDEX meeting_project ON meeting(project_id, started_at);
CREATE TABLE meeting_segment (
  meeting_id  TEXT NOT NULL REFERENCES meeting(id) ON DELETE CASCADE,
  seq         INTEGER NOT NULL,
  kind        TEXT NOT NULL,                -- speech | gap | speakers_reset
  source      TEXT NOT NULL,                -- client | me
  speaker     TEXT,
  start_ms    INTEGER NOT NULL,             -- from the start of the meeting
  end_ms      INTEGER NOT NULL,
  text        TEXT NOT NULL,
  translation TEXT,
  PRIMARY KEY (meeting_id, seq)
);
CREATE TABLE glossary (
  project_id  TEXT PRIMARY KEY REFERENCES project(id),
  description TEXT NOT NULL DEFAULT ''
);
CREATE TABLE glossary_term (
  project_id TEXT NOT NULL REFERENCES project(id),
  position   INTEGER NOT NULL,
  source     TEXT NOT NULL COLLATE NOCASE,
  target     TEXT,                          -- NULL = keep the English word
  PRIMARY KEY (project_id, source)
);
