use rusqlite::{Connection, OptionalExtension, Row, Transaction, params, types::Type};
use serde::de::DeserializeOwned;

use crate::{
    error::Result,
    model::{
        self, Attribution, ChangeReason, Embedding, Kind, Managed, Memory, Origin, Reference, Usage,
    },
    text::{extract_keywords, normalize_entity, normalize_term, stem_keywords},
};

macro_rules! identity_released_sql {
    () => {
        $crate::store::records::identity_released_sql!("m")
    };
    ($memory:literal) => {
        concat!(
            "EXISTS(SELECT 1 FROM memory_cleanup ic WHERE ic.memory_id=",
            $memory,
            ".id AND ic.identity_released)"
        )
    };
}
pub(crate) use identity_released_sql;

macro_rules! live_at_sql {
    ($memory:literal, $now:literal) => {
        concat!(
            $memory,
            ".status='live' AND (",
            $memory,
            ".expires_at IS NULL OR ",
            $memory,
            ".expires_at>",
            $now,
            ") AND NOT ",
            $crate::store::records::identity_released_sql!($memory)
        )
    };
}
pub(crate) use live_at_sql;

pub(crate) const LIVE: &str = live_at_sql!("m", "?");
pub(crate) const EXPIRED: &str = concat!(
    "m.status='live' AND (m.expires_at<=? OR ",
    identity_released_sql!(),
    ")"
);

pub(crate) const SELECT_MEMORY: &str = concat!(
    "SELECT m.id, m.public_id, s.name, m.kind, m.summary, m.text, m.source,
    m.entities_json, m.topics_json, m.connections_json, m.importance, m.pinned, m.status,
    m.status_reason, m.version, m.metadata_json, m.managed_source, m.managed_layer, m.managed_key,
    COALESCE(e.state, 'disabled'), m.created_at, m.updated_at, m.consolidated_at, m.expires_at,
    m.invalidated_at, m.forgotten_at, m.access_count, m.last_accessed_at, m.use_count,
    m.last_used_at, m.recall_count, m.last_recalled_at,
    e.chunks, CASE WHEN e.chunks IS NOT NULL THEN e.truncated END,
    e.attempts, e.error_code, e.error_message,
    m.recorded_by, m.origin, m.observed_at, m.change_reason,
    m.type AS type_name, m.fields_json, m.issues_json, m.rendered_text, m.type_revision,
    m.authority, m.authority_locator,
    (SELECT json_group_array(json_object('locator', r.locator, 'description', a.description) ORDER BY a.position)
        FROM memory_attachments a JOIN scope_references r ON r.id=a.reference_id AND r.scope_id=m.scope_id
        WHERE a.memory_id=m.id) AS references_json, ", crate::embed::queue::type_excluded_sql!(), " AS type_excluded,
      COALESCE((SELECT expires_at_source FROM memory_retention WHERE memory_id=m.id),
               CASE WHEN m.expires_at IS NOT NULL THEN 'manual' END) AS expires_at_source,
      CASE WHEN m.status='forgotten' THEN CASE WHEN cleanup.forgotten_by_type THEN 'type' ELSE 'manual' END END AS forgotten_by,
      COALESCE(cleanup.embedding_dropped,0) AS embedding_dropped,
      COALESCE(cleanup.identity_released,0) AS identity_released
    FROM memories m JOIN scopes s ON s.id=m.scope_id
    LEFT JOIN memory_cleanup cleanup ON cleanup.memory_id=m.id
    LEFT JOIN memory_embeddings e ON e.memory_id=m.id
        AND (SELECT value FROM meta WHERE key='embedding.enabled')='true'");

pub(crate) fn record_state(
    status: &str,
    expires_at: Option<&str>,
    now: &str,
    identity_released: bool,
) -> String {
    if status == "live" && identity_released {
        "expired".into()
    } else {
        model::effective_state(status, expires_at, now)
    }
}

pub(crate) struct Stored {
    pub memory: Memory,
}

impl Stored {
    pub fn from_row(row: &Row<'_>, now: &str) -> rusqlite::Result<Self> {
        let kind = Kind::new(row.get_ref(3)?.as_str()?);
        let expires_at: Option<String> = row.get(23)?;
        let state = record_state(
            row.get_ref(12)?.as_str()?,
            expires_at.as_deref(),
            now,
            row.get("identity_released")?,
        );
        let managed = match row.get::<_, Option<String>>(16)? {
            Some(source) => Some(Managed {
                source,
                layer: row.get(17)?,
                key: row.get(18)?,
            }),
            None => None,
        };
        Ok(Self {
            memory: Memory {
                id: row.get(1)?,
                scope: row.get(2)?,
                kind,
                summary: row.get(4)?,
                text: row.get(5)?,
                source: row.get(6)?,
                attribution: Attribution {
                    recorded_by: row.get("recorded_by")?,
                    origin: enum_column(row, "origin")?,
                    observed_at: row.get("observed_at")?,
                },
                change_reason: enum_column(row, "change_reason")?,
                references: json_column(row, row.as_ref().column_index("references_json")?)?,
                entities: json_column(row, 7)?,
                topics: json_column(row, 8)?,
                connections: json_column(row, 9)?,
                importance: row.get(10)?,
                pinned: row.get(11)?,
                state,
                status_reason: row.get(13)?,
                version: row.get(14)?,
                metadata: json_column::<crate::package_file::JsonValue>(row, 15)?.0,
                managed,
                embedding: if row.get::<_, bool>("type_excluded")? {
                    Embedding {
                        state: "disabled".into(),
                        reason: Some("type".into()),
                        ..Default::default()
                    }
                } else if row.get::<_, bool>("embedding_dropped")? {
                    Embedding {
                        state: "disabled".into(),
                        reason: Some("forgotten".into()),
                        ..Default::default()
                    }
                } else {
                    Embedding {
                        state: row.get(19)?,
                        reason: None,
                        chunks: row.get(32)?,
                        truncated: row.get(33)?,
                        attempts: row.get(34)?,
                        error: match row.get::<_, Option<String>>(35)? {
                            Some(code) => Some(model::EmbeddingError {
                                code,
                                message: row.get(36)?,
                            }),
                            None => None,
                        },
                    }
                },
                created_at: row.get(20)?,
                updated_at: row.get(21)?,
                consolidated_at: row.get(22)?,
                expires_at,
                expires_at_source: enum_column(row, "expires_at_source")?,
                snapshot_summary_defaulted: None,
                invalidated_at: row.get(24)?,
                forgotten_at: row.get(25)?,
                forgotten_by: enum_column(row, "forgotten_by")?,
                forget_wait: None,
                forget_wait_detail: None,
                type_name: row.get("type_name")?,
                fields: json_column::<
                    std::collections::BTreeMap<String, crate::package_file::JsonValue>,
                >(row, row.as_ref().column_index("fields_json")?)?
                .into_iter()
                .map(|(key, value)| (key, value.0))
                .collect(),
                validation: {
                    let issues: Vec<model::Issue> =
                        json_column(row, row.as_ref().column_index("issues_json")?)?;
                    if row.get::<_, Option<String>>("type_name")?.is_none() {
                        model::Validation::untyped()
                    } else {
                        model::Validation::of(issues)
                    }
                },
                rendered_text: row.get("rendered_text")?,
                definition_revision: row.get("type_revision")?,
                authority: row.get("authority")?,
                authority_locator: row.get("authority_locator")?,
                usage: Usage {
                    access_count: row.get(26)?,
                    last_accessed_at: row.get(27)?,
                    use_count: row.get(28)?,
                    last_used_at: row.get(29)?,
                    recall_count: row.get(30)?,
                    last_recalled_at: row.get(31)?,
                },
            },
        })
    }
}

fn json_column<T: DeserializeOwned>(row: &Row<'_>, index: usize) -> rusqlite::Result<T> {
    serde_json::from_str(row.get_ref(index)?.as_str()?).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(index, Type::Text, Box::new(error))
    })
}

pub(crate) fn enum_column<T: DeserializeOwned>(
    row: &Row<'_>,
    name: &str,
) -> rusqlite::Result<Option<T>> {
    let index = row.as_ref().column_index(name)?;
    row.get::<_, Option<String>>(index)?
        .map(|value| {
            serde_json::from_value(serde_json::Value::String(value)).map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(index, Type::Text, Box::new(error))
            })
        })
        .transpose()
}

pub(crate) fn find(
    conn: &Connection,
    now: &str,
    clause: &str,
    params: impl rusqlite::Params,
) -> Result<Option<Stored>> {
    Ok(conn
        .query_row(&format!("{SELECT_MEMORY} {clause}"), params, |row| {
            Stored::from_row(row, now)
        })
        .optional()?)
}

pub(crate) fn by_id(conn: &Connection, id: &str, now: &str) -> Result<Option<Stored>> {
    find(conn, now, "WHERE m.public_id=?1", [id])
}

pub(crate) fn insert(
    tx: &Transaction<'_>,
    memory: &mut Memory,
    summary_defaulted: bool,
    key: Option<&str>,
    embed: Option<&crate::embed::EmbedClient>,
) -> Result<i64> {
    let now = &memory.created_at;
    let scope_id: i64 = tx.query_row(
        "INSERT INTO scopes (name,created_at,updated_at) VALUES (?1,?2,?2)
        ON CONFLICT(name) DO UPDATE SET updated_at=excluded.updated_at RETURNING id",
        params![memory.scope, now],
        |row| row.get(0),
    )?;
    tx.execute("INSERT INTO memories (public_id,scope_id,kind,summary,summary_defaulted,text,text_hash,source,
        entities_json,topics_json,connections_json,metadata_json,importance,pinned,idempotency_key,created_at,updated_at,expires_at,
        recorded_by,origin,observed_at,change_reason)
        VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?16,?17,?18,?19,?20,?21)", params![
        memory.id, scope_id, memory.kind.as_str(), memory.summary, summary_defaulted, memory.text, model::text_hash(&memory.text), memory.source,
        serde_json::json!(memory.entities).to_string(), serde_json::json!(memory.topics).to_string(),
        serde_json::json!(memory.connections).to_string(), memory.metadata.to_string(), memory.importance, memory.pinned,
        key, now, memory.expires_at, memory.attribution.recorded_by, memory.attribution.origin.map(Origin::as_str),
        memory.attribution.observed_at, memory.change_reason.map(ChangeReason::as_str)])?;
    let rowid = tx.last_insert_rowid();
    if memory.type_name.as_deref() == Some("reference") {
        tx.execute(
            "INSERT INTO local_references(memory_id) VALUES (?1)",
            [rowid],
        )?;
    }
    update_typed(tx, rowid, memory)?;
    save_expiry_source(tx, rowid, memory.expires_at_source)?;
    insert_references(tx, rowid, scope_id, &memory.references)?;
    write_index(tx, rowid, memory)?;
    if memory.type_name.is_some() && crate::embed::queue::type_excluded(tx, rowid)? {
        memory.embedding.reason = Some("type".into());
    } else if let Some(embed) = embed {
        crate::embed::queue::enqueue(tx, rowid, memory, summary_defaulted, &embed.settings)?;
    }
    Ok(scope_id)
}

pub(crate) fn save_expiry_source(
    tx: &Transaction<'_>,
    rowid: i64,
    source: Option<model::ExpirySource>,
) -> Result<()> {
    if let Some(source) = source {
        tx.execute(
            "INSERT INTO memory_retention(memory_id,expires_at_source) VALUES (?1,?2)
            ON CONFLICT(memory_id) DO UPDATE SET expires_at_source=excluded.expires_at_source",
            params![rowid, source.as_str()],
        )?;
    } else {
        tx.execute("DELETE FROM memory_retention WHERE memory_id=?1", [rowid])?;
    }
    Ok(())
}

pub(crate) fn insert_references(
    tx: &Transaction<'_>,
    rowid: i64,
    scope_id: i64,
    references: &[Reference],
) -> Result<()> {
    for (position, reference) in references.iter().enumerate() {
        tx.execute(
            "INSERT INTO scope_references(scope_id,locator) VALUES (?1,?2) ON CONFLICT DO NOTHING",
            params![scope_id, reference.locator],
        )?;
        tx.execute(
            "INSERT INTO memory_attachments(memory_id,position,reference_id,description)
             SELECT ?1,?2,id,?3 FROM scope_references WHERE scope_id=?4 AND locator=?5",
            params![
                rowid,
                position as i64,
                reference.description,
                scope_id,
                reference.locator
            ],
        )?;
    }
    Ok(())
}

pub(crate) fn replace_references(
    tx: &Transaction<'_>,
    rowid: i64,
    scope_id: i64,
    references: &[Reference],
) -> Result<()> {
    let removed = tx.execute("DELETE FROM memory_attachments WHERE memory_id=?1", [rowid])?;
    insert_references(tx, rowid, scope_id, references)?;
    if removed > 0 {
        prune_references(tx, scope_id)?;
    }
    Ok(())
}

pub(crate) fn prune_references(tx: &Transaction<'_>, scope_id: i64) -> Result<()> {
    tx.execute(
        "DELETE FROM scope_references WHERE scope_id=?1 AND NOT EXISTS
         (SELECT 1 FROM memory_attachments WHERE reference_id=scope_references.id)",
        [scope_id],
    )?;
    Ok(())
}

pub(crate) fn write_index(tx: &Transaction<'_>, rowid: i64, memory: &Memory) -> Result<()> {
    write_text_index(tx, rowid, memory)?;
    super::entities::index(tx, rowid, memory)
}

pub(crate) fn write_text_index(tx: &Transaction<'_>, rowid: i64, memory: &Memory) -> Result<()> {
    tx.execute("DELETE FROM memory_terms WHERE memory_id=?1", [rowid])?;
    let mut statement = tx.prepare_cached(
        "INSERT INTO memory_terms (memory_id,field,value,normalized) VALUES (?1,?2,?3,?4)",
    )?;
    for value in &memory.topics {
        statement.execute(params![rowid, "topic", value, normalize_term(value)])?;
    }
    for value in &memory.entities {
        statement.execute(params![rowid, "entity", value, normalize_entity(value)])?;
    }
    tx.execute("DELETE FROM memories_fts WHERE rowid=?1", [rowid])?;
    tx.execute("INSERT INTO memories_fts(rowid,summary,text,topics,entities,source) VALUES (?1,?2,?3,?4,?5,?6)",
        params![rowid, fts_column(&memory.summary), fts_column(memory.rendered_text.as_deref().unwrap_or(&memory.text)), fts_column(&memory.topics.join(" ")), fts_column(&memory.entities.join(" ")), fts_column(&memory.source)])?;
    Ok(())
}

/// Adds a memory-to-memory relation (a link, design D2) in `scope_id`; returns whether it was new.
pub(crate) fn add_link(
    tx: &Transaction<'_>,
    from: &str,
    to: &str,
    relation: &str,
    scope_id: i64,
    created_at: &str,
) -> Result<bool> {
    Ok(tx.execute(
        "INSERT INTO relations (from_kind,from_id,to_kind,to_id,relation,role,scope_id,created_at)
        VALUES ('memory',?1,'memory',?2,?3,'',?4,?5) ON CONFLICT DO NOTHING",
        params![from, to, relation, scope_id, created_at],
    )? != 0)
}

fn fts_column(text: &str) -> std::borrow::Cow<'_, str> {
    let (words, language) = extract_keywords(text);
    if language.stopword_code == "en" || language.stemmer_algorithm.is_none() {
        return text.into();
    }
    // SQLite's porter tokenizer handles English; index extra stems for other languages.
    let stems = stem_keywords(&words, &language)
        .into_iter()
        .zip(&words)
        .filter_map(|(stem, word)| (stem != *word).then_some(stem))
        .collect::<std::collections::BTreeSet<_>>();
    if stems.is_empty() {
        return text.into();
    }
    let mut indexed = text.to_owned();
    for stem in stems {
        indexed.push(' ');
        indexed.push_str(&stem);
    }
    indexed.into()
}

/// Writes the typed columns of a memory: type, revision, valid fields, open issues, rendering
/// and authority. Untyped memories keep the column defaults.
pub(crate) fn update_typed(tx: &Transaction<'_>, rowid: i64, memory: &Memory) -> Result<()> {
    tx.execute(
        "UPDATE memories SET type=?2, type_revision=?3, fields_json=?4, issues_json=?5,
        rendered_text=?6, authority=?7, authority_locator=?8 WHERE id=?1",
        params![
            rowid,
            memory.type_name,
            memory.definition_revision,
            serde_json::json!(memory.fields).to_string(),
            serde_json::json!(memory.validation.issues).to_string(),
            memory.rendered_text,
            memory.authority,
            memory.authority_locator
        ],
    )?;
    Ok(())
}
