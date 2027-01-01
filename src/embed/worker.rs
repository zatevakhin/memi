use std::{collections::BTreeMap, sync::Arc, time::Duration};

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde_json::json;
use tokio::sync::Notify;

use crate::{error::Result, model, server::Server, store::Store};

use super::{EmbedClient, EmbedResult, Failure, Settings, fingerprint, queue};

const MIN_CHARS: usize = 200;

#[derive(Default)]
pub(crate) struct Worker {
    pub wake: Notify,
    state: std::sync::atomic::AtomicU8,
}

#[derive(Clone, Copy)]
enum State {
    Idle,
    Running,
    Backoff,
}

impl Worker {
    fn set_state(&self, state: State) {
        self.state
            .store(state as u8, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn state(&self) -> &'static str {
        match self.state.load(std::sync::atomic::Ordering::Relaxed) {
            n if n == State::Running as u8 => "running",
            n if n == State::Backoff as u8 => "backoff",
            _ => "idle",
        }
    }
}

#[derive(Clone)]
struct Job {
    rowid: i64,
    scope: i64,
    id: String,
    text: String,
    title: Option<String>,
    hash: Option<String>,
    size: usize,
    attempts: i64,
}

struct Output {
    vectors: Vec<Vec<f32>>,
    hash: String,
    size: usize,
    truncated: bool,
}

type Finished = Vec<(Job, EmbedResult<Output>)>;

pub(crate) async fn run(server: &Server, client: &EmbedClient) {
    let mut probed = false;
    loop {
        let pending = server
            .store
            .read({
                let max = client.settings.batch_size as i64;
                let size = client.settings.chunk_chars;
                move |conn| ready(conn, max, size)
            })
            .await;
        match pending {
            Ok((jobs, generation, _)) if !jobs.is_empty() => {
                server.embedding_worker.set_state(State::Running);
                let result =
                    batch(&server.store, client, jobs, &mut probed, generation.clone()).await;
                let result = match result {
                    Ok(result) => {
                        duplicates(
                            &server.store,
                            generation.clone(),
                            result,
                            server.near_duplicate_threshold,
                        )
                        .await
                    }
                    Err(error) => Err(error),
                };
                match result {
                    Ok((result, candidates)) => {
                        if let Err(error) = complete(
                            &server.store,
                            client.settings.model.clone(),
                            generation,
                            result,
                            candidates,
                            i64::from(client.settings.max_attempts),
                        )
                        .await
                        {
                            tracing::warn!(code = error.code, "could not commit embedding batch");
                            tokio::time::sleep(Duration::from_secs(5)).await;
                        }
                    }
                    Err(error) => {
                        tracing::warn!(code = error.code, "could not prepare embedding batch");
                        tokio::time::sleep(Duration::from_secs(5)).await;
                    }
                }
            }
            other => {
                let mut delay = crate::usage::scaled(Duration::from_secs(5));
                let state = match other {
                    Ok((_, _, Some(next))) => {
                        delay = delay.min((next - chrono::Utc::now()).to_std().unwrap_or_default());
                        State::Backoff
                    }
                    Ok(_) => State::Idle,
                    Err(error) => {
                        tracing::warn!(code = error.code, "could not read embedding queue");
                        State::Backoff
                    }
                };
                server.embedding_worker.set_state(state);
                tokio::select! {
                    _ = server.embedding_worker.wake.notified() => {},
                    _ = tokio::time::sleep(delay) => {},
                }
            }
        }
    }
}

type Ready = (
    Vec<Job>,
    Option<String>,
    Option<chrono::DateTime<chrono::Utc>>,
);

fn ready(conn: &Connection, max: i64, size: usize) -> Result<Ready> {
    // Read the generation and work in one snapshot so a concurrent reindex cannot mix them.
    let tx = conn.unchecked_transaction()?;
    let generation = meta(&tx, "embedding.generation")?;
    let mut stmt = tx.prepare("SELECT m.id,m.scope_id,m.public_id,COALESCE(m.rendered_text,m.text),
        CASE WHEN NOT m.summary_defaulted THEN m.summary END,e.input_fingerprint,e.chunk_chars,e.attempts
        FROM memory_embeddings e JOIN memories m ON m.id=e.memory_id
        WHERE e.state='pending' AND (e.next_attempt_at IS NULL OR e.next_attempt_at<=?1)
        ORDER BY m.id LIMIT ?2")?;
    let now = model::timestamp(chrono::Utc::now());
    let jobs = stmt
        .query_map(params![now, max], |r| {
            Ok(Job {
                rowid: r.get(0)?,
                scope: r.get(1)?,
                id: r.get(2)?,
                text: r.get(3)?,
                title: r.get(4)?,
                hash: r.get(5)?,
                size: r.get::<_, Option<i64>>(6)?.map_or(size, |n| n as usize),
                attempts: r.get(7)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let next = if jobs.is_empty() {
        tx.query_row(
            "SELECT min(next_attempt_at) FROM memory_embeddings WHERE state='pending'",
            [],
            |r| r.get::<_, Option<String>>(0),
        )?
        .and_then(|time| time.parse().ok())
    } else {
        None
    };
    Ok((jobs, generation, next))
}

async fn batch(
    store: &Store,
    client: &EmbedClient,
    jobs: Vec<Job>,
    probed: &mut bool,
    generation: Option<String>,
) -> Result<Finished> {
    let dims = store
        .read(|conn| Ok(meta(conn, "embedding.dims")?.and_then(|d| d.parse::<usize>().ok())))
        .await?;
    let dims = if let Some(dims) = dims.filter(|_| *probed) {
        dims
    } else {
        let probe = client.probe_dimension(client.settings.dims.or(dims)).await;
        client.record(&probe);
        match probe {
            Ok(native) => {
                let dims = client.settings.dims.unwrap_or(dims.unwrap_or(native));
                if !store.read(queue::table_exists).await? {
                    let probe_generation = generation.clone();
                    let current = store
                        .write(move |tx, _| {
                            if meta(tx, "embedding.generation")? != probe_generation {
                                return Ok(false);
                            }
                            create_table(tx, dims)?;
                            Ok(true)
                        })
                        .await?;
                    if !current {
                        return Ok(Vec::new());
                    }
                }
                *probed = true;
                dims
            }
            Err(error) => {
                return Ok(jobs
                    .into_iter()
                    .map(|job| (job, Err(error.clone())))
                    .collect());
            }
        }
    };
    if !current_generation(store, &generation).await? {
        return Ok(Vec::new());
    }
    let prepared: Vec<_> = jobs
        .iter()
        .map(|job| job_inputs(&client.settings, job, job.size))
        .collect();
    let items = prepared
        .iter()
        .flat_map(|input| input.items.iter().cloned())
        .collect::<Vec<_>>();
    let mut output = Vec::with_capacity(jobs.len());
    match request(client, &items, dims).await {
        Ok(vectors) => {
            let mut vectors = vectors.into_iter();
            for (job, input) in jobs.into_iter().zip(prepared) {
                let size = job.size;
                let vectors = vectors.by_ref().take(input.items.len()).collect();
                output.push((job, Ok(make_output(input, size, vectors))));
            }
        }
        Err(error) if error.code == "input_too_large" => {
            // Isolate an oversized input from the other memories in the batch.
            let single = items.len() == 1;
            for job in jobs {
                if !current_generation(store, &generation).await? {
                    return Ok(Vec::new());
                }
                let result = resize(client, &job, dims, single).await;
                output.push((job, result));
            }
        }
        Err(error) => output.extend(jobs.into_iter().map(|job| (job, Err(error.clone())))),
    }
    Ok(output)
}

async fn current_generation(store: &Store, generation: &Option<String>) -> Result<bool> {
    let actual = store
        .read(|conn| meta(conn, "embedding.generation"))
        .await?;
    Ok(&actual == generation)
}

fn job_inputs(settings: &Settings, job: &Job, size: usize) -> queue::Inputs {
    queue::inputs(settings, &job.text, job.title.as_deref(), size)
}

fn make_output(input: queue::Inputs, size: usize, vectors: Vec<Vec<f32>>) -> Output {
    Output {
        vectors,
        hash: fingerprint(&input.items),
        size,
        truncated: input.truncated,
    }
}

async fn request(
    client: &EmbedClient,
    items: &[String],
    dims: usize,
) -> EmbedResult<Vec<Vec<f32>>> {
    let mut vectors = Vec::new();
    for batch in items.chunks(client.settings.batch_size) {
        vectors.extend(client.vectors(batch, dims).await?);
    }
    Ok(vectors)
}

async fn resize(
    client: &EmbedClient,
    job: &Job,
    dims: usize,
    already_rejected: bool,
) -> EmbedResult<Output> {
    let mut size = if already_rejected {
        job.size / 2
    } else {
        job.size
    };
    while size >= MIN_CHARS || (!already_rejected && size == job.size) {
        let input = job_inputs(&client.settings, job, size);
        // If a server rejects a combined request, single inputs distinguish its aggregate limit.
        let mut vectors = Vec::new();
        let mut too_large = false;
        for item in &input.items {
            match request(client, std::slice::from_ref(item), dims).await {
                Ok(batch) => vectors.extend(batch),
                Err(error) if error.code == "input_too_large" => {
                    too_large = true;
                    break;
                }
                Err(error) => return Err(error),
            }
        }
        if !too_large {
            return Ok(make_output(input, size, vectors));
        }
        size /= 2;
    }
    Err(Failure::new(
        "input_too_large",
        "embedding input remains too large after splitting",
        false,
    ))
}

type Candidates = std::collections::HashMap<i64, Vec<(String, f64)>>;

/// Runs near-duplicate KNN on a reader before the batch commits (D10: not in the writer).
async fn duplicates(
    store: &Store,
    generation: Option<String>,
    jobs: Finished,
    threshold: f64,
) -> Result<(Finished, Candidates)> {
    let now = model::timestamp(chrono::Utc::now());
    store
        .read(move |conn| {
            let tx = conn.unchecked_transaction()?;
            let batch = jobs
                .iter()
                .filter_map(|(job, result)| {
                    let output = result.as_ref().ok()?;
                    Some(crate::retrieval::similar::Embedded {
                        rowid: job.rowid,
                        scope: job.scope,
                        vectors: &output.vectors,
                        id: &job.id,
                    })
                })
                .collect::<Vec<_>>();
            let candidates = crate::retrieval::similar::duplicate_candidates(
                &tx,
                &now,
                &generation,
                threshold,
                &batch,
            )?;
            drop(batch);
            Ok((jobs, candidates))
        })
        .await
}

async fn complete(
    store: &Store,
    model: String,
    generation: Option<String>,
    jobs: Finished,
    mut candidates: Candidates,
    max_attempts: i64,
) -> Result<()> {
    let wall_time = chrono::Utc::now();
    let now = model::timestamp(wall_time);
    store.write(move |tx, outbox| {
        if meta(tx, "embedding.generation")? != generation {
            return Ok(());
        }
        let mut embedded = BTreeMap::<i64, Vec<String>>::new();
        let mut scan = Vec::new();
        for (job, result) in jobs {
            let attempts = job.attempts + 1;
            if tx.execute("UPDATE memory_embeddings SET attempts=?3,updated_at=?4
                WHERE memory_id=?1 AND input_fingerprint IS ?2 AND state='pending' AND attempts=?5
                  AND EXISTS(SELECT 1 FROM memories WHERE id=?1 AND public_id=?6)",
                params![job.rowid, job.hash, attempts, now, job.attempts, job.id])? == 0 {
                continue;
            }
            match result {
                Ok(output) => {
                    queue::delete_vectors(tx, job.rowid)?;
                    let mut insert = tx.prepare_cached("INSERT INTO memory_vectors(scope_id,embedding,memory_id,chunk) VALUES (?1,?2,?3,?4)")?;
                    for (chunk, vector) in output.vectors.iter().enumerate() {
                        insert.execute(params![job.scope, vector_blob(vector), job.rowid, chunk as i64])?;
                    }
                    tx.execute("UPDATE memory_embeddings SET state='embedded',input_fingerprint=?2,chunk_chars=?3,
                        chunks=?4,truncated=?5,next_attempt_at=NULL,error_code=NULL,error_message=NULL WHERE memory_id=?1",
                        params![job.rowid, output.hash, output.size as i64, output.vectors.len() as i64, output.truncated])?;
                    embedded.entry(job.scope).or_default().push(job.id.clone());
                    scan.push(job);
                }
                Err(error) => {
                    let retry = error.transient && attempts < max_attempts;
                    let next = retry.then(|| {
                        let delay = backoff(attempts, error.retry_after);
                        let time = chrono::Duration::from_std(delay).ok().and_then(|d| wall_time.checked_add_signed(d)).unwrap_or(chrono::DateTime::<chrono::Utc>::MAX_UTC);
                        model::timestamp(time)
                    });
                    tx.execute("UPDATE memory_embeddings SET state=?2,next_attempt_at=?3,error_code=?4,error_message=?5 WHERE memory_id=?1",
                        params![job.rowid, if retry { "pending" } else { "failed" }, next, error.code, error.message])?;
                    if !retry {
                        outbox.append(tx, &now, "embedding.failed", Some(job.scope), vec![job.id], json!({"model":model, "error":{"code":error.code,"message":error.message}}))?;
                    }
                }
            }
        }
        for job in scan {
            if let Some(found) = candidates.remove(&job.rowid) {
                crate::retrieval::similar::record_duplicates(tx, outbox, &now, (job.rowid, job.scope, &job.id), found)?;
            }
        }
        for (scope, ids) in embedded {
            outbox.append(tx, &now, "embedding.completed", Some(scope), ids, json!({"model":model}))?;
        }
        tx.execute("UPDATE meta SET value='false' WHERE key='embedding.reembedding' AND value='true'
            AND NOT EXISTS(SELECT 1 FROM memory_embeddings WHERE state='pending')", [])?;
        Ok(())
    }).await
}

fn backoff(attempts: i64, retry_after: Option<Duration>) -> Duration {
    // UUIDv7 includes random low bits; use them for independent per-memory jitter.
    let value = uuid::Uuid::now_v7().as_u128() as u16;
    let jitter = 0.8 + f64::from(value) / f64::from(u16::MAX) * 0.4;
    let delay = Duration::from_secs_f64(((2_f64.powi(attempts as i32)) * jitter).min(600.0));
    let delay = crate::usage::scaled(delay);
    delay.max(retry_after.unwrap_or_default())
}

pub(crate) fn meta(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row("SELECT value FROM meta WHERE key=?1", [key], |r| r.get(0))
        .optional()?)
}

pub(crate) fn set_meta(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute("INSERT INTO meta(key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", (key, value))?;
    Ok(())
}

pub(crate) async fn configure(store: &Store, client: Option<Arc<EmbedClient>>) -> Result<()> {
    let now = model::timestamp(model::now());
    let changed = store
        .write(move |tx, _| {
            set_meta(
                tx,
                "embedding.enabled",
                if client.is_some() { "true" } else { "false" },
            )?;
            let Some(client) = client else {
                return Ok(false);
            };
            let settings = &client.settings;
            let identity = fingerprint(&[
                settings.model.clone(),
                settings.dims.map(|d| d.to_string()).unwrap_or_default(),
                settings.query_template.clone(),
                settings.document_template.clone(),
                "l2".into(),
            ]);
            let changed = meta(tx, "embedding.fingerprint")?.as_deref() != Some(identity.as_str());
            if changed {
                reset(tx, settings.dims, &now)?;
                set_meta(tx, "embedding.fingerprint", &identity)?;
                set_meta(tx, "embedding.model", &settings.model)?;
                set_meta(tx, "embedding.query_template", &settings.query_template)?;
                set_meta(
                    tx,
                    "embedding.document_template",
                    &settings.document_template,
                )?;
            } else {
                queue_missing(tx, &now)?;
            }
            Ok(changed)
        })
        .await?;
    if changed {
        tracing::info!("embedding configuration changed; live memories queued");
    }
    Ok(())
}

pub(crate) fn reset(tx: &Transaction<'_>, dims: Option<usize>, now: &str) -> Result<usize> {
    tx.execute_batch("DROP TABLE IF EXISTS memory_vectors; DELETE FROM near_duplicates; DELETE FROM memory_embeddings;
        DELETE FROM meta WHERE key='embedding.dims';")?;
    if let Some(dims) = dims {
        create_table(tx, dims)?;
    }
    set_meta(
        tx,
        "embedding.generation",
        &uuid::Uuid::now_v7().to_string(),
    )?;
    let queued = queue_missing(tx, now)?;
    set_meta(
        tx,
        "embedding.reembedding",
        if queued > 0 { "true" } else { "false" },
    )?;
    Ok(queued)
}

fn queue_missing(tx: &Transaction<'_>, now: &str) -> Result<usize> {
    Ok(tx.execute(
        concat!(
            "INSERT OR IGNORE INTO memory_embeddings(memory_id,state,updated_at)
         SELECT m.id,'pending',?1 FROM memories m JOIN scopes s ON s.id=m.scope_id
         WHERE ",
            crate::store::records::live_at_sql!("m", "?1"),
            " AND NOT ",
            queue::type_excluded_sql!()
        ),
        [now],
    )?)
}

fn create_table(tx: &Transaction<'_>, dims: usize) -> Result<()> {
    tx.execute_batch(&format!(
        "CREATE VIRTUAL TABLE IF NOT EXISTS memory_vectors USING vec0(
        scope_id INTEGER PARTITION KEY, embedding FLOAT[{dims}] distance_metric=cosine,
        +memory_id INTEGER, +chunk INTEGER)"
    ))?;
    set_meta(tx, "embedding.dims", &dims.to_string())
}

pub(crate) fn vector_blob(vector: &[f32]) -> Vec<u8> {
    vector.iter().flat_map(|x| x.to_ne_bytes()).collect()
}
