-- SPEC §5, ADR 0139: the tab's group as JSON {id, name, color, collapsed}; NULL = no group.
ALTER TABLE terminal_tab ADD COLUMN tab_group TEXT;
