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
        fingerprint(
            &inputs(
                settings,
                memory.rendered_text.as_deref().unwrap_or(&memory.text),
                title,
                size,
            )
            .items,
        )
    };
    let size = current
        .as_ref()
        .and_then(|(_, size)| size.and_then(|size| usize::try_from(size).ok()))
        .unwrap_or(settings.chunk_chars);
    let hash = fingerprint_at(size);
    if current.as_ref().and_then(|(prior, _)| prior.as_deref()) == Some(hash.as_str()) {
        return Ok(());
    }
    let hash = if size == settings.chunk_chars {
        hash
    } else {
        fingerprint_at(settings.chunk_chars)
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
        params![rowid, hash, settings.chunk_chars as i64, memory.updated_at],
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
