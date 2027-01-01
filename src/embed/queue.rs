use rusqlite::{Connection, OptionalExtension, Transaction, params};

use crate::{
    error::Result,
    model::{Embedding, Memory},
};

use super::{Settings, chunk, fingerprint};

// Refer to the memory and scope as m and s in callers. Prefix bindings are literal,
// including embedded wildcard characters (only the final star is special).
macro_rules! type_excluded_sql {
    () => {
        "EXISTS(SELECT 1 FROM package_types pt JOIN package_bindings pb ON pb.package=pt.package
           WHERE pt.name=m.type AND json_type(pt.definition_json,'$.embed')='false'
           AND (CASE WHEN substr(pb.pattern,-1)='*'
             THEN substr(s.name,1,length(pb.pattern)-1)=substr(pb.pattern,1,length(pb.pattern)-1)
             ELSE s.name=pb.pattern END))"
    };
}
pub(crate) use type_excluded_sql;

pub(crate) fn type_excluded(conn: &Connection, rowid: i64) -> Result<bool> {
    Ok(conn.query_row(
        concat!(
            "SELECT ",
            type_excluded_sql!(),
            " FROM memories m JOIN scopes s ON s.id=m.scope_id WHERE m.id=?1"
        ),
        [rowid],
        |r| r.get(0),
    )?)
}

pub(crate) fn drop_work(tx: &Transaction<'_>, rowid: i64, id: &str) -> Result<()> {
    let state = tx
        .query_row(
            "DELETE FROM memory_embeddings WHERE memory_id=?1 RETURNING state",
            [rowid],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    if state.as_deref() == Some("embedded") {
        delete_vectors(tx, rowid)?;
    }
    tx.execute("DELETE FROM near_duplicates WHERE a_id=?1 OR b_id=?1", [id])?;
    if state.as_deref() == Some("pending") {
        // A later enqueue may have exactly the same content and attempts as this job.
        super::worker::set_meta(
            tx,
            "embedding.generation",
            &uuid::Uuid::now_v7().to_string(),
        )?;
    }
    Ok(())
}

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
    if type_excluded(tx, rowid)? {
        memory.embedding = Embedding {
            state: "disabled".into(),
            reason: Some("type".into()),
            ..Default::default()
        };
        return Ok(());
    }
    if memory.state == "forgotten" {
        return Ok(());
    }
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
