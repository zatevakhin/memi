use rusqlite::{Connection, OptionalExtension, Transaction, params};

use crate::{
    error::Result,
    model::{Embedding, Memory},
};

use super::{Settings, chunk, fingerprint};

pub(crate) struct Inputs {
    pub items: Vec<String>,
    pub truncated: bool,
}

impl Inputs {
    pub fn hash(&self, settings: &Settings, title: Option<&str>) -> String {
        let rendered = fingerprint(&self.items);
        if settings.endpoint.is_none() {
            local_hash(&settings.document_template, title, rendered, self.truncated)
        } else {
            rendered
        }
    }
}

// A local token split repeats the title. Equal rendered strings can have different
// title/body boundaries and therefore produce different windows.
// Appending past the final character window can change only the omission flag.
fn local_hash(template: &str, title: Option<&str>, rendered: String, truncated: bool) -> String {
    let mut fields = vec![rendered, truncated.to_string()];
    if template.contains("{title}") {
        fields.push(title.unwrap_or("none").to_owned());
    }
    fingerprint(&fields)
}

pub(crate) fn inputs(settings: &Settings, text: &str, title: Option<&str>, size: usize) -> Inputs {
    let chunks = chunk(text, size);
    Inputs {
        items: chunks
            .parts
            .into_iter()
            .map(|body| settings.document(title, body))
            .collect(),
        truncated: chunks.truncated,
    }
}

/// Keep the queue and the searchable vectors in sync with the committed text.
pub(crate) fn enqueue(
    tx: &Transaction<'_>,
    rowid: i64,
    memory: &mut Memory,
    summary_defaulted: bool,
    settings: &Settings,
) -> Result<()> {
    let current: Option<(Option<String>, Option<i64>)> = tx
        .query_row(
            "SELECT input_fingerprint,chunk_chars FROM memory_embeddings WHERE memory_id=?1",
            [rowid],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let title = (!summary_defaulted).then_some(memory.summary.as_str());
    let fingerprint_at = |size| {
        inputs(
            settings,
            memory.rendered_text.as_deref().unwrap_or(&memory.text),
            title,
            size,
        )
        .hash(settings, title)
    };
    let size = current
        .as_ref()
        .and_then(|(_, size)| size.and_then(|size| usize::try_from(size).ok()))
        .unwrap_or(settings.chunk_chars);
    let hash = fingerprint_at(size);
    // During preparation stored fingerprints still refer to the prior document template.
    let replacing = super::worker::replacing(tx)?;
    let prior_hash = if replacing
        && let Some(template) = super::worker::meta(tx, "embedding.document_template")?
    {
        let body = memory.rendered_text.as_deref().unwrap_or(&memory.text);
        let chunks = chunk(body, size);
        let rendered = fingerprint(
            &chunks
                .parts
                .into_iter()
                .map(|part| super::render(&template, title.unwrap_or("none"), part))
                .collect::<Vec<_>>(),
        );
        // The prior generation can be HTTP (rendered only) or local.
        if current.as_ref().and_then(|(prior, _)| prior.as_ref()) == Some(&rendered) {
            return Ok(());
        }
        local_hash(&template, title, rendered, chunks.truncated)
    } else {
        hash.clone()
    };
    if current.as_ref().and_then(|(prior, _)| prior.as_deref()) == Some(prior_hash.as_str()) {
        return Ok(());
    }
    // Like queue_missing, defer input selection until a generation is active.
    let (hash, chunk_chars) = if replacing {
        (None, None)
    } else {
        let hash = if size == settings.chunk_chars {
            hash
        } else {
            fingerprint_at(settings.chunk_chars)
        };
        (Some(hash), Some(settings.chunk_chars as i64))
    };
    if current.is_some() {
        delete_vectors(tx, rowid)?;
        tx.execute(
            "DELETE FROM near_duplicates WHERE a_id=?1 OR b_id=?1",
            [&memory.id],
        )?;
    }
    tx.execute(
        "INSERT INTO memory_embeddings (memory_id,state,input_fingerprint,chunk_chars,updated_at)
         VALUES (?1,'pending',?2,?3,?4)
         ON CONFLICT(memory_id) DO UPDATE SET state='pending',input_fingerprint=excluded.input_fingerprint,
           chunk_chars=excluded.chunk_chars,attempts=0,next_attempt_at=NULL,chunks=NULL,truncated=0,
           error_code=NULL,error_message=NULL,updated_at=excluded.updated_at",
        params![rowid, hash, chunk_chars, memory.updated_at],
    )?;
    memory.embedding = Embedding {
        state: "pending".into(),
        attempts: Some(0),
        ..Default::default()
    };
    Ok(())
}

pub(crate) fn table_exists(conn: &Connection) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='memory_vectors')",
        [],
        |row| row.get(0),
    )?)
}

pub(crate) fn delete_vectors(conn: &Connection, memory_id: i64) -> Result<()> {
    if table_exists(conn)? {
        // vec0 requires deletes by rowid; the auxiliary memory ID is not a primary key.
        let mut stmt = conn.prepare("SELECT rowid FROM memory_vectors WHERE memory_id=?1")?;
        let ids = stmt
            .query_map([memory_id], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut delete = conn.prepare_cached("DELETE FROM memory_vectors WHERE rowid=?1")?;
        for id in ids {
            delete.execute([id])?;
        }
    }
    Ok(())
}
