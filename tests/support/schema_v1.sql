CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE scopes (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE,
                     created_at TEXT NOT NULL, updated_at TEXT NOT NULL);

CREATE TABLE memories (
  id INTEGER PRIMARY KEY,
  public_id TEXT NOT NULL UNIQUE,
  scope_id INTEGER NOT NULL REFERENCES scopes(id),
  kind TEXT NOT NULL CHECK (kind IN ('note','fact','preference','procedure','event','insight')),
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
  recall_count INTEGER NOT NULL DEFAULT 0, last_recalled_at TEXT
);
CREATE UNIQUE INDEX memories_idem ON memories(scope_id, idempotency_key) WHERE idempotency_key IS NOT NULL;
CREATE UNIQUE INDEX memories_managed ON memories(scope_id, managed_key) WHERE managed_key IS NOT NULL;
CREATE INDEX memories_scope_status ON memories(scope_id, status, created_at);
CREATE INDEX memories_dup ON memories(scope_id, text_hash) WHERE status = 'live';
CREATE INDEX memories_unconsolidated ON memories(scope_id, created_at)
  WHERE consolidated_at IS NULL AND status = 'live';

CREATE TABLE memory_terms (
  memory_id INTEGER NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
  field TEXT NOT NULL CHECK (field IN ('topic','entity')),
  value TEXT NOT NULL, normalized TEXT NOT NULL);
CREATE INDEX memory_terms_lookup ON memory_terms(field, normalized);

CREATE TABLE memory_versions (memory_id INTEGER NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
  version INTEGER NOT NULL, snapshot_json TEXT NOT NULL, replaced_at TEXT NOT NULL,
  PRIMARY KEY (memory_id, version));

-- Link ends are public IDs so derived_from stays readable after a source is purged.
CREATE TABLE links (from_id TEXT NOT NULL, to_id TEXT NOT NULL, relation TEXT NOT NULL,
  created_at TEXT NOT NULL, PRIMARY KEY (from_id, to_id, relation));
CREATE INDEX links_to ON links(to_id, relation);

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
