-- Schema 2 tables (design D1, D2, D22). Fresh stores get them from schema.sql; the 1 -> 2
-- migration step creates them from this file. `store::tests` keeps both identical.
CREATE TABLE vocabularies (name TEXT PRIMARY KEY, description TEXT NOT NULL,
  version INTEGER NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
CREATE TABLE vocab_types (name TEXT PRIMARY KEY, vocabulary TEXT NOT NULL REFERENCES vocabularies(name),
  pattern TEXT, case_rule TEXT NOT NULL CHECK (case_rule IN ('lower','exact')),
  description TEXT NOT NULL, examples_json TEXT NOT NULL DEFAULT '[]', added_in INTEGER NOT NULL);
CREATE INDEX vocab_types_vocabulary ON vocab_types(vocabulary);
CREATE TABLE vocab_relations (name TEXT PRIMARY KEY, vocabulary TEXT NOT NULL REFERENCES vocabularies(name),
  from_json TEXT NOT NULL, to_json TEXT NOT NULL, roles_json TEXT NOT NULL DEFAULT '[]', inverse TEXT,
  description TEXT NOT NULL, added_in INTEGER NOT NULL);
CREATE INDEX vocab_relations_vocabulary ON vocab_relations(vocabulary);
CREATE TABLE vocab_bindings (vocabulary TEXT NOT NULL REFERENCES vocabularies(name),
  pattern TEXT NOT NULL, created_at TEXT NOT NULL, PRIMARY KEY (vocabulary, pattern));
CREATE TABLE vocab_changes (vocabulary TEXT NOT NULL, seq INTEGER NOT NULL, version INTEGER NOT NULL,
  action TEXT NOT NULL, detail_json TEXT NOT NULL, at TEXT NOT NULL, PRIMARY KEY (vocabulary, seq));

CREATE TABLE entities (id INTEGER PRIMARY KEY, public_id TEXT NOT NULL UNIQUE, type TEXT NOT NULL,
  key TEXT NOT NULL, name TEXT, description TEXT, metadata_json TEXT NOT NULL DEFAULT '{}',
  curated INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
  UNIQUE (type, key));
CREATE TABLE entity_aliases (entity_id INTEGER NOT NULL REFERENCES entities(id) ON DELETE CASCADE,
  type TEXT NOT NULL, alias TEXT NOT NULL, UNIQUE (type, alias));
CREATE INDEX entity_aliases_entity ON entity_aliases(entity_id);
CREATE TABLE memory_entities (memory_id INTEGER NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
  entity_id INTEGER NOT NULL REFERENCES entities(id), PRIMARY KEY (memory_id, entity_id));
CREATE INDEX memory_entities_entity ON memory_entities(entity_id, memory_id);

-- Relation ends are public IDs without foreign keys, so derived_from stays readable after a
-- source is purged. Memory-to-memory links are relations of kind memory at both ends.
CREATE TABLE relations (id INTEGER PRIMARY KEY,
  from_kind TEXT NOT NULL CHECK (from_kind IN ('memory','entity')), from_id TEXT NOT NULL,
  to_kind TEXT NOT NULL CHECK (to_kind IN ('memory','entity')), to_id TEXT NOT NULL,
  relation TEXT NOT NULL, role TEXT NOT NULL DEFAULT '',
  scope_id INTEGER NOT NULL REFERENCES scopes(id), since TEXT, until TEXT, evidence_id TEXT,
  created_at TEXT NOT NULL,
  UNIQUE (from_kind, from_id, to_kind, to_id, relation, role, scope_id));
CREATE INDEX relations_to ON relations(to_kind, to_id, relation);
CREATE INDEX relations_evidence ON relations(evidence_id) WHERE evidence_id IS NOT NULL;
CREATE INDEX relations_scope ON relations(scope_id);
