#![allow(dead_code)] // Integration test crates use different parts of the harness.

//! Schema 1 stores built from the frozen schema (`schema_v1.sql`), never from a real store.

use std::path::Path;

use rusqlite::{Connection, params};

pub const SCHEMA_V1: &str = include_str!("schema_v1.sql");

pub struct V1Memory<'a> {
    pub id: &'a str,
    pub scope: &'a str,
    pub text: &'a str,
    pub entities: &'a [&'a str],
}

pub struct V1Link<'a> {
    pub from: &'a str,
    pub to: &'a str,
    pub relation: &'a str,
    pub created_at: &'a str,
}

pub const CREATED: &str = "2026-01-02T03:04:05.000Z";

/// Writes a schema 1 store at `db` holding `memories` and `links`, in WAL mode as schema 1
/// memi left its stores, checkpointed so that the main file holds everything.
pub fn build(db: &Path, memories: &[V1Memory<'_>], links: &[V1Link<'_>]) {
    let conn = Connection::open(db).unwrap();
    conn.pragma_update(None, "journal_mode", "WAL").unwrap();
    conn.execute_batch(SCHEMA_V1).unwrap();
    conn.execute(
        "INSERT INTO meta (key,value) VALUES ('store_id','00000000-0000-7000-8000-000000000001'),
        ('creator_version','0.1.0')",
        [],
    )
    .unwrap();
    for memory in memories {
        let scope: i64 = conn
            .query_row(
                "INSERT INTO scopes (name,created_at,updated_at) VALUES (?1,?2,?2)
                ON CONFLICT(name) DO UPDATE SET updated_at=excluded.updated_at RETURNING id",
                params![memory.scope, CREATED],
                |r| r.get(0),
            )
            .unwrap();
        let entities = serde_json::to_string(memory.entities).unwrap();
        conn.execute(
            "INSERT INTO memories (public_id,scope_id,kind,summary,summary_defaulted,text,text_hash,
            source,entities_json,created_at,updated_at) VALUES (?1,?2,'note',?3,1,?3,?4,'test',?5,?6,?6)",
            params![
                memory.id,
                scope,
                memory.text,
                memi::model::text_hash(memory.text),
                entities,
                CREATED
            ],
        )
        .unwrap();
        let rowid = conn.last_insert_rowid();
        for entity in memory.entities {
            // Schema 1 stemmed the whole lowercased string.
            conn.execute(
                "INSERT INTO memory_terms (memory_id,field,value,normalized) VALUES (?1,'entity',?2,?3)",
                params![rowid, entity, memi::text::normalize_term(entity)],
            )
            .unwrap();
        }
        conn.execute(
            "INSERT INTO memories_fts(rowid,summary,text,topics,entities,source) VALUES (?1,?2,?2,'',?3,'test')",
            params![rowid, memory.text, memory.entities.join(" ")],
        )
        .unwrap();
    }
    for link in links {
        conn.execute(
            "INSERT INTO links (from_id,to_id,relation,created_at) VALUES (?1,?2,?3,?4)",
            params![link.from, link.to, link.relation, link.created_at],
        )
        .unwrap();
    }
    conn.pragma_update(None, "user_version", 1).unwrap();
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")
        .unwrap();
}

pub fn user_version(db: &Path) -> u32 {
    Connection::open(db)
        .unwrap()
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap()
}

/// Backup files written beside `db` by the migration.
pub fn backups(db: &Path) -> Vec<std::path::PathBuf> {
    let name = db.file_name().unwrap().to_string_lossy().into_owned();
    let mut found = std::fs::read_dir(db.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let file = path.file_name().unwrap().to_string_lossy();
            file.starts_with(&format!("{name}.schema1-")) && file.ends_with(".bak")
        })
        .collect::<Vec<_>>();
    found.sort();
    found
}
