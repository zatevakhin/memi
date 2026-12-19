-- The store schema (user_version 4). A fresh store is created from this file alone. Some
-- names are quoted because existing stores reached this schema through table renames; the
-- text matches theirs so fresh and existing stores have identical sqlite_schema rows.
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE scopes (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE,
                     created_at TEXT NOT NULL, updated_at TEXT NOT NULL, description TEXT);

CREATE TABLE "memories" (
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

CREATE TABLE memory_terms (
  memory_id INTEGER NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
  field TEXT NOT NULL CHECK (field IN ('topic','entity')),
  value TEXT NOT NULL, normalized TEXT NOT NULL);
CREATE INDEX memory_terms_lookup ON memory_terms(field, normalized);
CREATE TABLE memory_versions (memory_id INTEGER NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
  version INTEGER NOT NULL, snapshot_json TEXT NOT NULL, replaced_at TEXT NOT NULL,
  PRIMARY KEY (memory_id, version));
CREATE TABLE near_duplicates (a_id TEXT NOT NULL, b_id TEXT NOT NULL,
  similarity REAL NOT NULL, detected_at TEXT NOT NULL, PRIMARY KEY (a_id, b_id));

CREATE VIRTUAL TABLE memories_fts USING fts5(summary, text, topics, entities, source,
  content='', contentless_delete=1, tokenize='porter unicode61 remove_diacritics 2');

CREATE TABLE memory_embeddings (
  memory_id INTEGER PRIMARY KEY REFERENCES memories(id) ON DELETE CASCADE,
  state TEXT NOT NULL CHECK (state IN ('pending','embedded','failed')),
  input_fingerprint TEXT, chunk_chars INTEGER, chunks INTEGER, truncated INTEGER NOT NULL DEFAULT 0,
  attempts INTEGER NOT NULL DEFAULT 0, next_attempt_at TEXT,
  error_code TEXT, error_message TEXT, updated_at TEXT NOT NULL);
CREATE INDEX memory_embeddings_due ON memory_embeddings(state, next_attempt_at);

CREATE TABLE events (seq INTEGER PRIMARY KEY AUTOINCREMENT, time TEXT NOT NULL, kind TEXT NOT NULL,
  scope_id INTEGER, ids_json TEXT NOT NULL, data_json TEXT NOT NULL);
CREATE TABLE sources (name TEXT NOT NULL, layer TEXT NOT NULL, scope_id INTEGER NOT NULL,
  root TEXT, last_synced_at TEXT, PRIMARY KEY (name, layer, scope_id));

CREATE TABLE "packages" (name TEXT PRIMARY KEY, description TEXT NOT NULL,
  version INTEGER NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
CREATE TABLE "package_entities" (name TEXT PRIMARY KEY, package TEXT NOT NULL REFERENCES "packages"(name),
  pattern TEXT, case_rule TEXT NOT NULL CHECK (case_rule IN ('lower','exact')),
  description TEXT NOT NULL, examples_json TEXT NOT NULL DEFAULT '[]', added_in INTEGER NOT NULL);
CREATE INDEX package_entities_package ON package_entities(package);
CREATE TABLE "package_relations" (name TEXT PRIMARY KEY, package TEXT NOT NULL REFERENCES "packages"(name),
  from_json TEXT NOT NULL, to_json TEXT NOT NULL, roles_json TEXT NOT NULL DEFAULT '[]', inverse TEXT,
  description TEXT NOT NULL, added_in INTEGER NOT NULL);
CREATE INDEX package_relations_package ON package_relations(package);
CREATE TABLE "package_bindings" (package TEXT NOT NULL REFERENCES "packages"(name),
  pattern TEXT NOT NULL, created_at TEXT NOT NULL, PRIMARY KEY (package, pattern));
CREATE TABLE "package_changes" (package TEXT NOT NULL, seq INTEGER NOT NULL, version INTEGER NOT NULL,
  action TEXT NOT NULL, detail_json TEXT NOT NULL, at TEXT NOT NULL, PRIMARY KEY (package, seq));
CREATE TABLE package_kinds (name TEXT PRIMARY KEY, package TEXT NOT NULL REFERENCES packages(name),
  description TEXT NOT NULL, added_in INTEGER NOT NULL);
CREATE TABLE package_types (name TEXT PRIMARY KEY, package TEXT NOT NULL REFERENCES packages(name),
  definition_json TEXT NOT NULL, added_in INTEGER NOT NULL);
CREATE TABLE package_views (package TEXT NOT NULL REFERENCES packages(name), name TEXT NOT NULL,
  definition_json TEXT NOT NULL, PRIMARY KEY (package, name));
-- Local saved views belong to one literal scope.
CREATE TABLE saved_views (scope_id INTEGER NOT NULL REFERENCES scopes(id), name TEXT NOT NULL,
  definition_json TEXT NOT NULL, revision INTEGER NOT NULL, created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL, PRIMARY KEY (scope_id, name));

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
  created_at TEXT NOT NULL, source_version INTEGER,
  UNIQUE (from_kind, from_id, to_kind, to_id, relation, role, scope_id));
CREATE INDEX relations_to ON relations(to_kind, to_id, relation);
CREATE INDEX relations_evidence ON relations(evidence_id) WHERE evidence_id IS NOT NULL;
CREATE INDEX relations_scope ON relations(scope_id);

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

-- Relations derived from entity fields of live typed memories, one row per supporting memory.
CREATE TABLE memory_projections (
  memory_id INTEGER NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
  relation TEXT NOT NULL,
  from_entity INTEGER NOT NULL REFERENCES entities(id),
  to_entity INTEGER NOT NULL REFERENCES entities(id),
  PRIMARY KEY (memory_id, relation, from_entity, to_entity));
CREATE INDEX memory_projections_from ON memory_projections(from_entity, relation);
CREATE INDEX memory_projections_to ON memory_projections(to_entity, relation);
