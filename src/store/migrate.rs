//! Versioned store migrations (design D21).
//!
//! A fresh store is created at the current schema from `schema.sql`. An older store is first
//! copied beside itself with `VACUUM INTO`, then every step from its version to the current one
//! runs in one immediate transaction; any error rolls the whole migration back.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, Transaction, TransactionBehavior, params};

use super::SCHEMA;
use crate::error::{Error, Result};

/// Counts reported in the migration log.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Report {
    pub relations_moved: usize,
    pub relations_dropped: usize,
    pub entity_terms: usize,
    pub entities_created: usize,
    pub strings_unresolved: usize,
}

type Step = fn(&Transaction<'_>, &mut Report) -> Result<()>;

/// Steps by the version they produce. Later bumps append a step.
const STEPS: &[(u32, Step)] = &[(2, to_2), (3, to_3), (4, to_4)];

pub(crate) fn create(conn: &mut Connection) -> Result<()> {
    conn.pragma_update(None, "foreign_keys", "OFF")?;
    let created = create_in(conn);
    conn.pragma_update(None, "foreign_keys", "ON")?;
    created?;
    tracing::info!(schema = SCHEMA, "store created");
    Ok(())
}

fn create_in(conn: &mut Connection) -> Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(include_str!("schema.sql"))?;
    to_3(&tx, &mut Report::default())?;
    to_4(&tx, &mut Report::default())?;
    tx.execute(
        "INSERT INTO meta (key,value) VALUES ('store_id',?1), ('creator_version',?2)",
        (uuid::Uuid::now_v7().to_string(), crate::VERSION),
    )?;
    tx.pragma_update(None, "user_version", SCHEMA)?;
    tx.commit()?;
    Ok(())
}

/// Migrates a store at `from` (1 <= from < SCHEMA) to `SCHEMA`, after a backup copy.
pub(crate) fn upgrade(conn: &mut Connection, path: &Path, from: u32) -> Result<(PathBuf, Report)> {
    let backup = backup(conn, path, from)?;
    tracing::info!(backup = %backup.display(), from, to = SCHEMA, "store backed up before migration");
    let failed = |error: Error| {
        Error::new(
            "store_unavailable",
            format!(
                "store migration from schema {from} to {SCHEMA} failed and was rolled back; \
                 the store is unchanged, and a copy is at {}: {}",
                backup.display(),
                error.message
            ),
        )
    };
    let report = run_steps(conn, from).map_err(failed)?;
    tracing::info!(
        from,
        to = SCHEMA,
        relations_moved = report.relations_moved,
        relations_dropped = report.relations_dropped,
        entity_terms = report.entity_terms,
        entities_created = report.entities_created,
        strings_unresolved = report.strings_unresolved,
        "store migrated"
    );
    Ok((backup, report))
}

fn run_steps(conn: &mut Connection, from: u32) -> Result<Report> {
    // Schema 4 rebuilds `memories`; foreign keys cannot be switched inside a transaction.
    conn.pragma_update(None, "foreign_keys", "OFF")?;
    let done = run_steps_in(conn, from);
    conn.pragma_update(None, "foreign_keys", "ON")?;
    done
}

fn run_steps_in(conn: &mut Connection, from: u32) -> Result<Report> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut report = Report::default();
    for (version, step) in STEPS {
        if *version > from {
            step(&tx, &mut report)?;
            fault(*version)?;
        }
    }
    let broken: i64 = tx.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
        r.get(0)
    })?;
    if broken > 0 {
        return Err(Error::new(
            "store_unavailable",
            format!("{broken} foreign key violation(s) after conversion"),
        ));
    }
    tx.pragma_update(None, "user_version", SCHEMA)?;
    tx.commit()?;
    Ok(report)
}

#[cfg(feature = "test-hooks")]
fn fault(version: u32) -> Result<()> {
    if std::env::var("MEMI_TEST_FAULT").as_deref() == Ok(&format!("fail_migration:{version}")) {
        return Err(Error::new("store_unavailable", "injected migration fault"));
    }
    Ok(())
}

#[cfg(not(feature = "test-hooks"))]
fn fault(_version: u32) -> Result<()> {
    Ok(())
}

/// Writes `<store>.schema<from>-<UTC time>.bak` beside the store with `VACUUM INTO`.
fn backup(conn: &Connection, path: &Path, from: u32) -> Result<PathBuf> {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "memi.db".into());
    let time = crate::model::now().format("%Y%m%dT%H%M%SZ").to_string();
    let mut target = path.with_file_name(format!("{name}.schema{from}-{time}.bak"));
    let mut attempt = 1;
    while target.exists() {
        target = path.with_file_name(format!("{name}.schema{from}-{time}-{attempt}.bak"));
        attempt += 1;
    }
    let text = target.to_str().ok_or_else(|| {
        Error::new(
            "store_unavailable",
            "store path is not valid UTF-8; cannot write the backup",
        )
    })?;
    let failed = |error: &dyn std::fmt::Display| {
        let _ = std::fs::remove_file(&target);
        Error::new(
            "store_unavailable",
            format!(
                "cannot write the backup {} before migrating; the store is unchanged: {error}",
                target.display()
            ),
        )
    };
    #[cfg(feature = "test-hooks")]
    if std::env::var("MEMI_TEST_FAULT").as_deref() == Ok("fail_migration_backup") {
        return Err(failed(&"injected backup fault"));
    }
    conn.execute("VACUUM INTO ?1", [text])
        .map_err(|error| failed(&error))?;
    // The backup must be on disk before the migration commits: sync the file and its directory.
    std::fs::File::open(&target)
        .and_then(|file| file.sync_all())
        .map_err(|error| failed(&error))?;
    if let Some(dir) = target.parent() {
        std::fs::File::open(dir)
            .and_then(|dir| dir.sync_all())
            .map_err(|error| failed(&error))?;
    }
    Ok(target)
}

/// Schema 1 -> 2: vocabulary, entity and relation tables; links move into relations (D2);
/// entity filter terms are lowercased instead of stemmed (D4).
fn to_2(tx: &Transaction<'_>, report: &mut Report) -> Result<()> {
    tx.execute_batch(include_str!("schema_v2.sql"))?;
    let links = tx.query_row("SELECT count(*) FROM links", [], |r| r.get::<_, i64>(0))? as usize;
    report.relations_moved += tx.execute(
        "INSERT INTO relations (from_kind,from_id,to_kind,to_id,relation,role,scope_id,created_at)
        SELECT 'memory',l.from_id,'memory',l.to_id,l.relation,'',COALESCE(a.scope_id,b.scope_id),l.created_at
        FROM links l LEFT JOIN memories a ON a.public_id=l.from_id
        LEFT JOIN memories b ON b.public_id=l.to_id
        WHERE COALESCE(a.scope_id,b.scope_id) IS NOT NULL ORDER BY l.rowid",
        [],
    )?;
    report.relations_dropped += links - report.relations_moved;
    tx.execute_batch("DROP TABLE links")?;
    let terms = {
        let mut select =
            tx.prepare("SELECT rowid,value FROM memory_terms WHERE field='entity' ORDER BY rowid")?;
        select
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let mut update = tx.prepare("UPDATE memory_terms SET normalized=?2 WHERE rowid=?1")?;
    for (rowid, value) in terms {
        update.execute(params![rowid, crate::text::normalize_entity(&value)])?;
        report.entity_terms += 1;
    }
    // D21: resolve the stored strings under core (no vocabulary exists yet), in the same
    // transaction.
    let entities = super::entities::reindex(tx)?;
    report.entities_created += entities.entities_created;
    report.strings_unresolved += entities.strings_unresolved;
    Ok(())
}

/// Schema 2 -> 3: leave the old values in place and add nullable evidence fields.
fn to_3(tx: &Transaction<'_>, _: &mut Report) -> Result<()> {
    tx.execute_batch(include_str!("schema_v3.sql"))?;
    Ok(())
}

/// Schema 3 -> 4: packages replace vocabularies, memories gain optional typed columns and
/// an open kind. No record is typed and no vector is touched. Every converted vocabulary must
/// pass the package checks, or the whole migration rolls back.
fn to_4(tx: &Transaction<'_>, _: &mut Report) -> Result<()> {
    tx.execute_batch(include_str!("schema_v4.sql"))?;
    let catalog = crate::vocab::Catalog::load(tx)?;
    // The first entry is the embedded core; the rest are the stored vocabularies.
    for stored in catalog.vocabularies.iter().skip(1) {
        let name = &stored.definition.name;
        catalog
            .without(name)
            .validate(&stored.definition)
            .map_err(|error| {
                Error::new(
                    "store_unavailable",
                    format!(
                        "cannot convert vocabulary `{name}` into a package: {}",
                        error.message
                    ),
                )
            })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn objects(conn: &Connection) -> Vec<(String, String, String)> {
        let mut statement = conn
            .prepare(
                "SELECT type,name,sql FROM sqlite_master WHERE sql IS NOT NULL
                AND name NOT LIKE 'memory_vectors%' ORDER BY type,name",
            )
            .unwrap();
        statement
            .query_map([], |r| {
                let sql: String = r.get(2)?;
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    sql.split_whitespace().collect::<Vec<_>>().join(" "),
                ))
            })
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    #[test]
    fn migrated_schema_equals_fresh_schema() {
        super::super::register_vec().unwrap();
        let home = tempfile::tempdir().unwrap();
        let mut fresh = Connection::open(home.path().join("fresh.db")).unwrap();
        create(&mut fresh).unwrap();
        let schema_3 = format!(
            "{}\n{}",
            include_str!("schema.sql"),
            include_str!("schema_v3.sql")
        );
        let schemas = [
            include_str!("../../tests/support/schema_v1.sql"),
            include_str!("schema.sql"),
            schema_3.as_str(),
        ];
        for (from, schema) in (1..=3).zip(schemas) {
            let path = home.path().join(format!("old-{from}.db"));
            let mut old = Connection::open(&path).unwrap();
            old.execute_batch(schema).unwrap();
            old.pragma_update(None, "user_version", from).unwrap();
            let (backup, report) = upgrade(&mut old, &path, from).unwrap();
            assert!(backup.exists());
            assert_eq!(report, Report::default());
            assert_eq!(objects(&old), objects(&fresh));
            let version: u32 = old
                .pragma_query_value(None, "user_version", |r| r.get(0))
                .unwrap();
            assert_eq!(version, SCHEMA);
        }
    }

    /// A larger schema 1 store (10 000 memories with FTS rows, entity terms, vectors and
    /// links) migrates in one transaction; FTS and vectors stay usable, only links with both
    /// ends unknown are dropped, dangling `derived_from` sources stay, `entities_json` is kept.
    #[test]
    fn large_store_migrates_and_stays_searchable() {
        const N: usize = 10_000;
        super::super::register_vec().unwrap();
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("memi.db");
        let mut conn = Connection::open(&path).unwrap();
        conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        conn.execute_batch(include_str!("../../tests/support/schema_v1.sql"))
            .unwrap();
        conn.execute_batch(
            "CREATE VIRTUAL TABLE memory_vectors USING vec0(scope_id INTEGER PARTITION KEY,
            embedding FLOAT[4] distance_metric=cosine, +memory_id INTEGER, +chunk INTEGER);
            INSERT INTO scopes (id,name,created_at,updated_at) VALUES (1,'s','t','t');",
        )
        .unwrap();
        let id = |i: usize| format!("01900000-0000-7000-8000-{i:012}");
        {
            let tx = conn.transaction().unwrap();
            for i in 0..N {
                let text = format!("memory number {i} about Configurations");
                tx.execute(
                    "INSERT INTO memories (id,public_id,scope_id,kind,summary,text,text_hash,source,
                    entities_json,created_at,updated_at) VALUES (?1,?2,1,'note',?3,?3,'h','test',?4,'t','t')",
                    params![i as i64 + 1, id(i), text, format!("[\"Person:Alex{i}\"]")],
                )
                .unwrap();
                tx.execute(
                    "INSERT INTO memory_terms (memory_id,field,value,normalized) VALUES (?1,'entity',?2,?3)",
                    params![i as i64 + 1, format!("Person:Alex{i}"), crate::text::normalize_term(&format!("Person:Alex{i}"))],
                )
                .unwrap();
                tx.execute(
                    "INSERT INTO memory_terms (memory_id,field,value,normalized) VALUES (?1,'topic','Configurations','configur')",
                    [i as i64 + 1],
                )
                .unwrap();
                tx.execute(
                    "INSERT INTO memories_fts(rowid,summary,text,topics,entities,source) VALUES (?1,?2,?2,'',?3,'test')",
                    params![i as i64 + 1, text, format!("Person:Alex{i}")],
                )
                .unwrap();
                let vector: Vec<u8> = [1.0f32, i as f32, 0.5, 0.25]
                    .iter()
                    .flat_map(|x| x.to_ne_bytes())
                    .collect();
                tx.execute(
                    "INSERT INTO memory_vectors(scope_id,embedding,memory_id,chunk) VALUES (1,?1,?2,0)",
                    params![vector, i as i64 + 1],
                )
                .unwrap();
                if i > 0 {
                    tx.execute(
                        "INSERT INTO links VALUES (?1,?2,'related','t')",
                        params![id(i), id(i - 1)],
                    )
                    .unwrap();
                }
            }
            let gone = "01900000-0000-7000-8000-ffffffffffff";
            for (from, to, relation) in [
                (id(0), gone.to_owned(), "derived_from"),
                (gone.to_owned(), id(1), "related"),
                (
                    gone.to_owned(),
                    "01900000-0000-7000-8000-fffffffffffe".to_owned(),
                    "related",
                ),
            ] {
                tx.execute(
                    "INSERT INTO links VALUES (?1,?2,?3,'t')",
                    params![from, to, relation],
                )
                .unwrap();
            }
            tx.commit().unwrap();
        }
        conn.pragma_update(None, "user_version", 1).unwrap();
        let started = std::time::Instant::now();
        let (_, report) = upgrade(&mut conn, &path, 1).unwrap();
        let elapsed = started.elapsed();
        eprintln!("migrated {N} memories in {elapsed:?}");
        assert!(elapsed < std::time::Duration::from_secs(60), "{elapsed:?}");
        assert_eq!(report.relations_moved, N - 1 + 2);
        assert_eq!(report.relations_dropped, 1);
        assert_eq!(report.entity_terms, N);
        // D21: every `Person:AlexN` resolves under core to its own entity `person:alexn`.
        assert_eq!(report.entities_created, N);
        assert_eq!(report.strings_unresolved, 0);
        let one = |sql: &str| -> i64 { conn.query_row(sql, [], |r| r.get(0)).unwrap() };
        assert_eq!(
            one(
                "SELECT count(*) FROM relations WHERE relation='derived_from' AND to_id LIKE '%ffff'"
            ),
            1
        );
        assert_eq!(
            one("SELECT count(*) FROM relations WHERE scope_id IS NULL OR role<>''"),
            0
        );
        assert_eq!(
            one(
                "SELECT count(*) FROM memory_terms WHERE field='entity' AND normalized=lower(value)"
            ),
            N as i64
        );
        assert_eq!(
            one("SELECT count(*) FROM memory_terms WHERE field='topic' AND normalized='configur'"),
            N as i64
        );
        assert_eq!(
            one("SELECT count(*) FROM memories WHERE entities_json LIKE '[\"Person:Alex%'"),
            N as i64
        );
        assert_eq!(
            one("SELECT count(*) FROM memories_fts WHERE memories_fts MATCH 'configuration'"),
            N as i64
        );
        let query: Vec<u8> = [1.0f32, 7.0, 0.5, 0.25]
            .iter()
            .flat_map(|x| x.to_ne_bytes())
            .collect();
        let nearest: i64 = conn
            .query_row(
                "SELECT memory_id FROM memory_vectors WHERE embedding MATCH ?1 AND scope_id=1
                AND k=1 ORDER BY distance",
                [query],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(nearest, 8);
    }
}
