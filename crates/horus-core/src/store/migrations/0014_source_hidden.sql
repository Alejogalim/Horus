-- One switch per connector source: while set, nothing from that source leaves
-- the vault through the door. The calendar and mail tools read only sources
-- where this is 0.
ALTER TABLE sources ADD COLUMN hidden_from_apps INTEGER NOT NULL DEFAULT 0;
