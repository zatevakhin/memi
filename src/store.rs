use std::{path::Path, sync::OnceLock, thread, time::Duration};

use rusqlite::{Connection, OpenFlags, Transaction, TransactionBehavior, auto_extension};
use tokio::sync::{Mutex, broadcast, mpsc, oneshot};

pub(crate) mod entities;
pub mod events;
pub(crate) mod records;
use events::{Event, Outbox};

use crate::error::{Error, Result};

pub const SCHEMA: u32 = 4;
const READERS: usize = 4;
type Job = Box<dyn FnOnce(&mut Connection) + Send>;

pub struct Store {
    writer: mpsc::UnboundedSender<Job>,
    thread: thread::JoinHandle<()>,
    readers: Mutex<mpsc::UnboundedReceiver<Connection>>,
    return_reader: mpsc::UnboundedSender<Connection>,
    events: broadcast::Sender<Event>,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        register_vec()?;
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let mut writer = Connection::open_with_flags(path, flags)?;
        writer.busy_timeout(Duration::from_secs(5))?;
        let version: u32 = writer.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version != 0 && version != SCHEMA {
            return Err(Error::new(
                "schema_unsupported",
                format!("unsupported store schema {version}; this memi uses schema {SCHEMA}"),
            ));
        }
        setup(&writer)?;
        if version == 0 {
            create(&mut writer)?;
        }
        // Local proof for OKF adoption is not portable. Existing schema-4 stores
        // without proof must never infer authorship from a missing managed key.
        writer.execute_batch(
            "CREATE TABLE IF NOT EXISTS local_references (
                memory_id INTEGER PRIMARY KEY REFERENCES memories(id) ON DELETE CASCADE)",
        )?;
        // An additive schema-4 table: absence means normal, including in older stores.
        writer.execute_batch(
            "CREATE TABLE IF NOT EXISTS scope_privacy (
                scope_id INTEGER PRIMARY KEY REFERENCES scopes(id) ON DELETE CASCADE,
                privacy TEXT NOT NULL CHECK (privacy IN ('private', 'confidential')))",
        )?;
        writer.execute_batch(
            "CREATE TABLE IF NOT EXISTS memory_retention (
                memory_id INTEGER PRIMARY KEY REFERENCES memories(id) ON DELETE CASCADE,
                 expires_at_source TEXT NOT NULL CHECK(expires_at_source IN ('manual','type')));
             CREATE TABLE IF NOT EXISTS memory_cleanup (
                memory_id INTEGER PRIMARY KEY REFERENCES memories(id) ON DELETE CASCADE,
                started_at TEXT, due_at TEXT, requires_link INTEGER NOT NULL DEFAULT 0,
                forgotten_by_type INTEGER NOT NULL DEFAULT 0,
                 embedding_dropped INTEGER NOT NULL DEFAULT 0,
                 identity_released INTEGER NOT NULL DEFAULT 0);
             CREATE INDEX IF NOT EXISTS memory_cleanup_due ON memory_cleanup(due_at, memory_id)
                WHERE due_at IS NOT NULL",
        )?;
        // Do not change the on-disk journal mode before the schema is known.
        writer.pragma_update(None, "journal_mode", "WAL")?;
        let (return_reader, readers) = mpsc::unbounded_channel();
        for _ in 0..READERS {
            let reader = Connection::open_with_flags(
                path,
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )?;
            setup(&reader)?;
            reader.pragma_update(None, "query_only", true)?;
            return_reader.send(reader).map_err(|_| closed())?;
        }
        let (sender, mut receiver) = mpsc::unbounded_channel::<Job>();
        let thread = thread::Builder::new()
            .name("memi-writer".into())
            .spawn(move || {
                while let Some(job) = receiver.blocking_recv() {
                    job(&mut writer);
                }
                if writer
                    .execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")
                    .is_err()
                {
                    tracing::warn!("WAL checkpoint failed");
                }
            })
            .map_err(|error| {
                Error::new("store_unavailable", format!("cannot start writer: {error}"))
            })?;
        Ok(Self {
            writer: sender,
            thread,
            readers: Mutex::new(readers),
            return_reader,
            events: broadcast::channel(256).0,
        })
    }

    pub async fn read<T: Send + 'static>(
        &self,
        query: impl FnOnce(&Connection) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let reader = self.readers.lock().await.recv().await.ok_or_else(closed)?;
        let reader = Reader {
            reader: Some(reader),
            pool: self.return_reader.clone(),
        };
        tokio::task::spawn_blocking(move || {
            query(reader.reader.as_ref().expect("reader checked out"))
        })
        .await
        .map_err(|_| closed())?
    }

    pub async fn write<T: Send + 'static>(
        &self,
        action: impl FnOnce(&Transaction<'_>, &mut Outbox) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        self.transaction(true, action).await
    }

    #[cfg(feature = "lua")]
    pub(crate) async fn script_write<T: Send + 'static>(
        &self,
        commit: bool,
        action: impl FnOnce(&Transaction<'_>, &mut Outbox) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        self.transaction(commit, action).await
    }

    pub(crate) async fn transaction<T: Send + 'static>(
        &self,
        commit: bool,
        action: impl FnOnce(&Transaction<'_>, &mut Outbox) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let feed = self.events.clone();
        self.submit(move |writer, cancelled| {
            let tx = writer.transaction_with_behavior(TransactionBehavior::Immediate)?;
            if cancelled() {
                return Err(crate::protocol::deadline_error());
            }
            let mut outbox = Outbox::default();
            let result = action(&tx, &mut outbox)?;
            if cancelled() {
                return Err(crate::protocol::deadline_error());
            }
            if !commit {
                tx.rollback()?;
                return Ok(result);
            }
            tx.commit()?;
            for event in outbox.0 {
                let _ = feed.send(event);
            }
            Ok(result)
        })
        .await
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    pub async fn on_writer<T: Send + 'static>(
        &self,
        action: impl FnOnce(&mut Connection) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        self.submit(move |writer, _| action(writer)).await
    }

    async fn submit<T: Send + 'static>(
        &self,
        action: impl FnOnce(&mut Connection, &dyn Fn() -> bool) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (reply, result) = oneshot::channel();
        self.writer
            .send(Box::new(move |writer| {
                if !reply.is_closed() {
                    let output = action(writer, &|| reply.is_closed());
                    let _ = reply.send(output);
                }
            }))
            .map_err(|_| closed())?;
        result.await.map_err(|_| closed())?
    }

    pub async fn close(self) -> Result<()> {
        let Self {
            writer,
            thread,
            readers,
            return_reader,
            events: _,
        } = self;
        drop(readers);
        drop(return_reader);
        drop(writer);
        tokio::task::spawn_blocking(move || thread.join().map_err(|_| closed()))
            .await
            .map_err(|_| closed())?
    }
}

struct Reader {
    reader: Option<Connection>,
    pool: mpsc::UnboundedSender<Connection>,
}

impl Drop for Reader {
    fn drop(&mut self) {
        if let Some(reader) = self.reader.take() {
            let _ = self.pool.send(reader);
        }
    }
}

/// Creates the current schema in an empty store, in one transaction.
pub(crate) fn create(conn: &mut Connection) -> Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(include_str!("store/schema.sql"))?;
    tx.execute(
        "INSERT INTO meta (key,value) VALUES ('store_id',?1), ('creator_version',?2)",
        (uuid::Uuid::now_v7().to_string(), crate::VERSION),
    )?;
    tx.pragma_update(None, "user_version", SCHEMA)?;
    tx.commit()?;
    tracing::info!(schema = SCHEMA, "store created");
    Ok(())
}

impl rusqlite::types::FromSql for crate::retrieval::Privacy {
    fn column_result(value: rusqlite::types::ValueRef<'_>) -> rusqlite::types::FromSqlResult<Self> {
        let value = value.as_str()?;
        Self::parse(value).ok_or_else(|| {
            rusqlite::types::FromSqlError::other(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "invalid stored scope privacy",
            ))
        })
    }
}

fn closed() -> Error {
    Error::new("store_unavailable", "store is closed")
}

fn setup(conn: &Connection) -> Result<()> {
    use rusqlite::functions::FunctionFlags;

    conn.busy_timeout(Duration::from_secs(5))?;
    // Link bounds retain the author's date or offset, so compare instants in SQL.
    conn.create_scalar_function(
        "memi_link_active",
        3,
        FunctionFlags::SQLITE_DETERMINISTIC | FunctionFlags::SQLITE_INNOCUOUS,
        |args| {
            let since = args.get::<Option<String>>(0)?;
            let until = args.get::<Option<String>>(1)?;
            let now = args.get::<String>(2)?;
            let parse = |value: &str| crate::ops::relation::validity(value, "link bound");
            let Ok(now) = parse(&now) else {
                return Ok(false);
            };
            Ok(since
                .as_deref()
                .is_none_or(|value| parse(value).is_ok_and(|time| time <= now))
                && until
                    .as_deref()
                    .is_none_or(|value| parse(value).is_ok_and(|time| now < time)))
        },
    )?;
    conn.execute_batch("PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON; PRAGMA temp_store=MEMORY; PRAGMA secure_delete=ON;")?;
    Ok(())
}

pub(crate) fn register_vec() -> Result<()> {
    static REGISTERED: OnceLock<Result<()>> = OnceLock::new();
    REGISTERED
        .get_or_init(|| {
            // sqlite-vec's Rust declaration omits parameters; the C entry point uses
            // SQLite's RawAutoExtension signature and does not open or close the DB.
            unsafe {
                let init = std::mem::transmute::<*const (), auto_extension::RawAutoExtension>(
                    sqlite_vec::sqlite3_vec_init as *const (),
                );
                auto_extension::register_auto_extension(init)?;
            }
            Ok(())
        })
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn rolled_back_write_leaves_no_event() {
        let home = tempfile::tempdir().unwrap();
        let store = Store::open(&home.path().join("memi.db")).unwrap();
        let mut feed = store.subscribe();
        let error = store
            .write::<()>(|tx, outbox| {
                tx.execute(
                    "INSERT INTO scopes (name,created_at,updated_at) VALUES ('s','now','now')",
                    [],
                )?;
                outbox.append(
                    tx,
                    "now",
                    "memory.created",
                    Some(tx.last_insert_rowid()),
                    vec!["public-id".into()],
                    json!({}),
                )?;
                Err(Error::usage("refused"))
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "invalid_argument");
        let counts = store.read(|conn| {
            Ok(conn.query_row("SELECT (SELECT count(*) FROM scopes), (SELECT count(*) FROM events), vec_version()", [], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?, row.get::<_, String>(2)?)))?)
        }).await.unwrap();
        assert_eq!((counts.0, counts.1), (0, 0));
        assert_eq!(counts.2, "v0.1.9");
        assert!(matches!(
            feed.try_recv(),
            Err(broadcast::error::TryRecvError::Empty)
        ));
        store.close().await.unwrap();
    }
}
