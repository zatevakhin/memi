ALTER TABLE scopes ADD COLUMN description TEXT;
ALTER TABLE memories ADD COLUMN recorded_by TEXT;
ALTER TABLE memories ADD COLUMN origin TEXT CHECK (origin IN ('user','observed','inferred','imported'));
ALTER TABLE memories ADD COLUMN observed_at TEXT;
ALTER TABLE memories ADD COLUMN change_reason TEXT CHECK (change_reason IN ('changed','correction','refinement'));
ALTER TABLE relations ADD COLUMN source_version INTEGER;

CREATE TABLE scope_references (
  id INTEGER PRIMARY KEY,
  scope_id INTEGER NOT NULL REFERENCES scopes(id),
  locator TEXT NOT NULL,
  UNIQUE (scope_id, locator));
CREATE TABLE memory_attachments (
  memory_id INTEGER NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
  position INTEGER NOT NULL,
  reference_id INTEGER NOT NULL REFERENCES scope_references(id),
  description TEXT,
  PRIMARY KEY (memory_id, position));
CREATE INDEX memory_attachments_reference ON memory_attachments(reference_id, memory_id);
