-- SPEC §5, ADR 0133. Never edit: schema changes go in a new numbered migration.
ALTER TABLE meeting ADD COLUMN summary TEXT;    -- Markdown; NULL = none was written
ALTER TABLE meeting ADD COLUMN recording TEXT;  -- full path of the WAV; NULL = not recorded
