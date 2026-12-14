-- Schema 3 -> 4: knowledge packages and typed memories. Runs with foreign keys off (see
-- migrate.rs) because `memories` is rebuilt to drop the closed `kind` CHECK; every column
-- keeps its value and rowid, so the rows that reference it stay valid.
CREATE TABLE memories_new (
  id INTEGER PRIMARY KEY,
  public_id TEXT NOT NULL UNIQUE,
  scope_id INTEGER NOT NULL REFERENCES scopes(id),
  kind TEXT NOT NULL,
  summary TEXT NOT NULL,
  summary_defaulted INTEGER NOT NULL DEFAULT 0,
  text TEXT NOT NULL,
  text_hash TEXT NOT NULL,
  source TEXT NOT NULL,
  entities_json TEXT NOT NULL DEFAULT '[]',
  topics_json TEXT NOT NULL DEFAULT '[]',
  connections_json TEXT NOT NULL DEFAULT '[]',
  metadata_json TEXT NOT NULL DEFAULT '{}',
  importance REAL NOT NULL DEFAULT 0.5 CHECK (importance BETWEEN 0 AND 1),
  pinned INTEGER NOT NULL DEFAULT 0,
  status TEXT NOT NULL DEFAULT 'live'
    CHECK (status IN ('live','superseded','invalidated','inactive','forgotten')),
  status_reason TEXT,
  status_before_forget TEXT,
  version INTEGER NOT NULL DEFAULT 1,
  idempotency_key TEXT,
  managed_source TEXT, managed_layer TEXT, managed_key TEXT, managed_fingerprint TEXT,
  created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
  consolidated_at TEXT, expires_at TEXT, invalidated_at TEXT, forgotten_at TEXT,
  access_count INTEGER NOT NULL DEFAULT 0, last_accessed_at TEXT,
  use_count INTEGER NOT NULL DEFAULT 0, last_used_at TEXT,
  recall_count INTEGER NOT NULL DEFAULT 0, last_recalled_at TEXT,
  recorded_by TEXT,
  origin TEXT CHECK (origin IN ('user','observed','inferred','imported')),
  observed_at TEXT,
  change_reason TEXT CHECK (change_reason IN ('changed','correction','refinement')),
  type TEXT,
  type_revision INTEGER,
  fields_json TEXT NOT NULL DEFAULT '{}',
  issues_json TEXT NOT NULL DEFAULT '[]',
  rendered_text TEXT,
  explicit_entities_json TEXT,
  identity_key TEXT,
  authority TEXT NOT NULL DEFAULT 'local' CHECK (authority IN ('local','external')),
  authority_locator TEXT
);
INSERT INTO memories_new (id,public_id,scope_id,kind,summary,summary_defaulted,text,text_hash,source,
  entities_json,topics_json,connections_json,metadata_json,importance,pinned,status,status_reason,
  status_before_forget,version,idempotency_key,managed_source,managed_layer,managed_key,
  managed_fingerprint,created_at,updated_at,consolidated_at,expires_at,invalidated_at,forgotten_at,
  access_count,last_accessed_at,use_count,last_used_at,recall_count,last_recalled_at,recorded_by,
  origin,observed_at,change_reason)
SELECT id,public_id,scope_id,kind,summary,summary_defaulted,text,text_hash,source,
  entities_json,topics_json,connections_json,metadata_json,importance,pinned,status,status_reason,
  status_before_forget,version,idempotency_key,managed_source,managed_layer,managed_key,
  managed_fingerprint,created_at,updated_at,consolidated_at,expires_at,invalidated_at,forgotten_at,
  access_count,last_accessed_at,use_count,last_used_at,recall_count,last_recalled_at,recorded_by,
  origin,observed_at,change_reason FROM memories;
DROP TABLE memories;
ALTER TABLE memories_new RENAME TO memories;
CREATE UNIQUE INDEX memories_idem ON memories(scope_id, idempotency_key) WHERE idempotency_key IS NOT NULL;
CREATE UNIQUE INDEX memories_managed ON memories(scope_id, managed_key) WHERE managed_key IS NOT NULL;
CREATE INDEX memories_scope_status ON memories(scope_id, status, created_at);
CREATE INDEX memories_dup ON memories(scope_id, text_hash) WHERE status = 'live';
CREATE INDEX memories_unconsolidated ON memories(scope_id, created_at)
  WHERE consolidated_at IS NULL AND status = 'live';
-- At most one live owner per current identity (literal scope, type and canonical key).
CREATE UNIQUE INDEX memories_identity ON memories(scope_id, type, identity_key)
  WHERE identity_key IS NOT NULL AND status = 'live';
CREATE INDEX memories_type ON memories(type, scope_id) WHERE type IS NOT NULL;

-- Vocabularies become packages: same rows, new names.
ALTER TABLE vocabularies RENAME TO packages;
ALTER TABLE vocab_types RENAME TO package_entities;
ALTER TABLE package_entities RENAME COLUMN vocabulary TO package;
ALTER TABLE vocab_relations RENAME TO package_relations;
ALTER TABLE package_relations RENAME COLUMN vocabulary TO package;
ALTER TABLE vocab_bindings RENAME TO package_bindings;
ALTER TABLE package_bindings RENAME COLUMN vocabulary TO package;
ALTER TABLE vocab_changes RENAME TO package_changes;
ALTER TABLE package_changes RENAME COLUMN vocabulary TO package;
DROP INDEX vocab_types_vocabulary;
DROP INDEX vocab_relations_vocabulary;
CREATE INDEX package_entities_package ON package_entities(package);
CREATE INDEX package_relations_package ON package_relations(package);

CREATE TABLE package_kinds (name TEXT PRIMARY KEY, package TEXT NOT NULL REFERENCES packages(name),
  description TEXT NOT NULL, added_in INTEGER NOT NULL);
CREATE TABLE package_types (name TEXT PRIMARY KEY, package TEXT NOT NULL REFERENCES packages(name),
  definition_json TEXT NOT NULL, added_in INTEGER NOT NULL);
CREATE TABLE package_views (package TEXT NOT NULL REFERENCES packages(name), name TEXT NOT NULL,
  definition_json TEXT NOT NULL, PRIMARY KEY (package, name));
-- Local saved views belong to one literal scope; change 2 defines their management.
CREATE TABLE saved_views (scope_id INTEGER NOT NULL REFERENCES scopes(id), name TEXT NOT NULL,
  definition_json TEXT NOT NULL, revision INTEGER NOT NULL, created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL, PRIMARY KEY (scope_id, name));

-- Relations derived from entity fields of live typed memories, one row per supporting memory.
CREATE TABLE memory_projections (
  memory_id INTEGER NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
  relation TEXT NOT NULL,
  from_entity INTEGER NOT NULL REFERENCES entities(id),
  to_entity INTEGER NOT NULL REFERENCES entities(id),
  PRIMARY KEY (memory_id, relation, from_entity, to_entity));
CREATE INDEX memory_projections_from ON memory_projections(from_entity, relation);
CREATE INDEX memory_projections_to ON memory_projections(to_entity, relation);
