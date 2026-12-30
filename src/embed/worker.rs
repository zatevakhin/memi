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
    pub reused: Notify,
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
        match prepare_replacement(&server.store, client).await {
            Ok(Preparation::Unchanged) => {}
            Ok(Preparation::Reused) => server.embedding_worker.reused.notify_waiters(),
            Ok(Preparation::Activated) => {
                server.query_cache.clear();
                probed = true;
                tracing::info!("embedding configuration changed; live memories queued");
            }
            Ok(Preparation::Failed) | Err(_) => {
                server.embedding_worker.set_state(State::Backoff);
                tokio::time::sleep(crate::usage::scaled(Duration::from_secs(5))).await;
                continue;
            }
        }
        let pending = server
            .store
            .read({
                let max = client.background_batch_size() as i64;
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
                if let Some(idle) = client.unload_idle() {
                    delay = delay.min(idle);
                }
                tokio::select! {
                    _ = server.embedding_worker.wake.notified() => {},
                    _ = client.model_activity() => {},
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
                    let current = store
                        .write(move |tx, _| {
                            if meta(tx, "embedding.generation")? != generation {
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
    let prepared: Vec<_> = jobs
        .iter()
        .map(|job| job_inputs(&client.settings, job, job.size))
        .collect();
    let items = prepared
        .iter()
        .flat_map(|input| input.items.iter().cloned())
        .collect::<Vec<_>>();
    let mut output = Vec::with_capacity(jobs.len());
    let overheads: Vec<_> = if client.settings.endpoint.is_none() {
        jobs.iter()
            .map(|job| client.settings.document(job.title.as_deref(), ""))
            .collect()
    } else {
        Vec::new()
    };
    match request(client, &items, dims, &overheads).await {
        Ok(vectors) => {
            let mut vectors = vectors.into_iter();
            for (job, input) in jobs.into_iter().zip(prepared) {
                let size = job.size;
                let vectors = vectors.by_ref().take(input.items.len()).collect();
                let result = make_output(client, &job, input, size, vectors);
                output.push((job, Ok(result)));
            }
        }
        Err(error) if error.code == "input_too_large" => {
            // Isolate an oversized input from the other memories in the batch.
            let single = items.len() == 1;
            for job in jobs {
                let result = resize(client, &job, dims, single).await;
                output.push((job, result));
            }
        }
        Err(error) => output.extend(jobs.into_iter().map(|job| (job, Err(error.clone())))),
    }
    Ok(output)
}

fn job_inputs(settings: &Settings, job: &Job, size: usize) -> queue::Inputs {
    queue::inputs(settings, &job.text, job.title.as_deref(), size)
}

fn make_output(
    client: &EmbedClient,
    job: &Job,
    input: queue::Inputs,
    size: usize,
    vectors: Vec<Vec<f32>>,
) -> Output {
    Output {
        vectors,
        hash: input.hash(&client.settings, job.title.as_deref()),
        size,
        truncated: input.truncated,
    }
}

async fn request(
    client: &EmbedClient,
    items: &[String],
    dims: usize,
    mut overheads: &[String],
) -> EmbedResult<Vec<Vec<f32>>> {
    let mut vectors = Vec::new();
    for batch in items.chunks(client.background_batch_size()) {
        vectors.extend(client.vectors(batch, dims, overheads).await?);
        overheads = &[];
    }
    Ok(vectors)
}

async fn resize(
    client: &EmbedClient,
    job: &Job,
    dims: usize,
    already_rejected: bool,
) -> EmbedResult<Output> {
    #[cfg(feature = "llama")]
    if let super::Backend::Local(engine) = &client.backend {
        let input = engine
            .split_document(&client.settings, &job.text, job.title.as_deref(), job.size)
            .await?;
        let vectors = request(client, &input.items, dims, &[]).await?;
        return Ok(Output {
            vectors,
            // With a matching tokenizer and space, these source inputs determine the
            // final split. Writes and imports can verify them without running the tokenizer.
            hash: job_inputs(&client.settings, job, job.size)
                .hash(&client.settings, job.title.as_deref()),
            size: job.size,
            truncated: input.truncated,
        });
    }
    let mut size = if already_rejected {
        job.size / 2
    } else {
        job.size
    };
    while size >= MIN_CHARS || (!already_rejected && size == job.size) {
        let input = job_inputs(&client.settings, job, size);
        // If an HTTP server rejects a combined request, single inputs distinguish its aggregate limit.
        let mut vectors = Vec::new();
        let mut too_large = false;
        for item in &input.items {
            match request(client, std::slice::from_ref(item), dims, &[]).await {
                Ok(batch) => vectors.extend(batch),
                Err(error) if error.code == "input_too_large" => {
                    too_large = true;
                    break;
                }
                Err(error) => return Err(error),
            }
        }
        if !too_large {
            return Ok(make_output(client, job, input, size, vectors));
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
                set_meta(tx, "embedding.replacement", "false")?;
                return Ok(false);
            };
            let settings = &client.settings;
            if settings.endpoint.is_none() {
                // The selected files, tokenizer and effective limits are unresolved at startup.
                set_meta(tx, "embedding.replacement", "true")?;
                return Ok(false);
            }
            let identity = http_identity(settings);
            let prior = meta(tx, "embedding.fingerprint")?;
            if prior.as_deref() == Some(identity.as_str()) {
                record_selection(tx, settings)?;
                set_meta(tx, "embedding.replacement", "false")?;
                queue_missing(tx, &now)?;
                Ok(false)
            } else if prior.is_some() {
                // Writes remain enabled, but all readers must exclude the prior space.
                set_meta(tx, "embedding.replacement", "true")?;
                Ok(false)
            } else {
                activate(tx, settings, &identity, settings.dims, &now)?;
                Ok(true)
            }
        })
        .await?;
    if changed {
        tracing::info!("embedding configuration changed; live memories queued");
    }
    Ok(())
}

fn http_identity(settings: &Settings) -> String {
    fingerprint(&[
        "http".into(),
        settings
            .endpoint
            .as_ref()
            .map(|url| crate::config::redacted_url(url.as_str()))
            .unwrap_or_default(),
        settings.model.clone(),
        settings.dims.map(|d| d.to_string()).unwrap_or_default(),
        settings.query_template.clone(),
        settings.document_template.clone(),
        settings.chunk_chars.to_string(),
        "l2".into(),
    ])
}

pub(crate) fn replacing(conn: &Connection) -> Result<bool> {
    Ok(meta(conn, "embedding.replacement")?.as_deref() == Some("true"))
}

pub(crate) fn vectors_active(conn: &Connection) -> Result<bool> {
    Ok(meta(conn, "embedding.enabled")?.as_deref() == Some("true") && !replacing(conn)?)
}

// This describes the retained index, not the configuration still being prepared.
fn record_selection(tx: &Transaction<'_>, settings: &Settings) -> Result<()> {
    set_meta(tx, "embedding.model", &settings.model)?;
    if let Some(file) = &settings.local_file {
        set_meta(tx, "embedding.provider", "local")?;
        set_meta(tx, "embedding.file", file)?;
    } else {
        set_meta(tx, "embedding.provider", "http")?;
        tx.execute("DELETE FROM meta WHERE key='embedding.file'", [])?;
    }
    Ok(())
}

fn activate(
    tx: &Transaction<'_>,
    settings: &Settings,
    identity: &str,
    dims: Option<usize>,
    now: &str,
) -> Result<()> {
    reset(tx, dims, now)?;
    set_meta(tx, "embedding.fingerprint", identity)?;
    record_selection(tx, settings)?;
    set_meta(tx, "embedding.query_template", &settings.query_template)?;
    set_meta(
        tx,
        "embedding.document_template",
        &settings.document_template,
    )?;
    set_meta(tx, "embedding.replacement", "false")
}

enum Preparation {
    Unchanged,
    Reused,
    Failed,
    Activated,
}

async fn prepare_replacement(store: &Store, client: &EmbedClient) -> Result<Preparation> {
    if client.local_needs_activation() {
        store
            .write(|tx, _| set_meta(tx, "embedding.replacement", "true"))
            .await?;
    }
    if !store.read(replacing).await? {
        return Ok(Preparation::Unchanged);
    }
    let Ok(native) = client.probe().await else {
        return Ok(Preparation::Failed);
    };
    let settings = client.settings.clone();
    let local = client.local_execution();
    if local.is_none() && settings.endpoint.is_none() {
        return Ok(Preparation::Failed);
    }
    let identity = local
        .as_ref()
        .map_or_else(|| http_identity(&settings), |local| local.identity.clone());
    let now = model::timestamp(model::now());
    let dims = settings.dims.unwrap_or(native);
    let device_name = local.as_ref().and_then(|local| local.device_name.clone());
    #[cfg(feature = "llama")]
    let verified = if let super::Backend::Local(engine) = &client.backend {
        let prior = store
            .read(|conn| {
                let tx = conn.unchecked_transaction()?;
                Ok((
                    meta(&tx, "embedding.fingerprint")?,
                    meta(&tx, "embedding.device_name")?,
                ))
            })
            .await?;
        let comparison = match prior.0.as_deref() {
            Some(prior_identity) if prior_identity != identity || prior.1 != device_name => {
                compare_backend(store, engine, &settings, dims, prior_identity).await?
            }
            _ => None,
        };
        if engine.execution() != local {
            // A runtime error during the comparison can itself trigger a fallback.
            return Ok(Preparation::Failed);
        }
        comparison.map(|(sample, min_dot)| (prior, sample, min_dot))
    } else {
        None
    };
    let stored_device = device_name.clone();
    let preparation = store
        .write(move |tx, _| {
            let prior_identity = meta(tx, "embedding.fingerprint")?;
            let prior_device = meta(tx, "embedding.device_name")?;
            let reuse =
                prior_identity.as_deref() == Some(&identity) && prior_device == stored_device;
            #[cfg(feature = "llama")]
            let reuse = if let Some((prior, sample, min_dot)) = verified
                && (prior_identity, prior_device) == prior
                && switch_sample(tx, &now, sample.iter().map(|s| s.rowid))? == sample
            {
                tracing::info!(
                    min_dot,
                    "embedding backend comparison passed; keeping index"
                );
                true
            } else {
                reuse
            };
            if let Some(device) = &stored_device {
                set_meta(tx, "embedding.device_name", device)?;
            } else {
                tx.execute("DELETE FROM meta WHERE key='embedding.device_name'", [])?;
            }
            if reuse {
                set_meta(tx, "embedding.fingerprint", &identity)?;
                record_selection(tx, &settings)?;
                set_meta(tx, "embedding.replacement", "false")?;
                queue_missing(tx, &now)?;
                return Ok(Preparation::Reused);
            }
            activate(tx, &settings, &identity, Some(dims), &now)?;
            Ok(Preparation::Activated)
        })
        .await?;
    if let Some(execution) = local {
        client.activate_local(execution);
    }
    Ok(preparation)
}

#[cfg(feature = "llama")]
#[derive(PartialEq, Eq)]
struct SwitchSample {
    rowid: i64,
    text: String,
    title: Option<String>,
    size: usize,
    hash: String,
    vectors: Vec<(i64, Vec<u8>)>,
}

#[cfg(feature = "llama")]
fn sample_ids(
    conn: &Connection,
    now: &str,
    settings: &Settings,
    chunker: &super::local::DocumentChunker,
) -> Result<Vec<i64>> {
    // Rank model inputs, not source records. Replay token boundaries only for
    // split documents that could enter the sample, outside the write transaction.
    let mut records = conn.prepare(
        "SELECT m.id,COALESCE(m.rendered_text,m.text),
        CASE WHEN NOT m.summary_defaulted THEN m.summary END,e.chunk_chars,e.chunks
        FROM memories m JOIN memory_embeddings e ON e.memory_id=m.id
        WHERE e.state='embedded' AND m.status='live' AND (m.expires_at IS NULL OR m.expires_at>?1)
        ORDER BY m.id",
    )?;
    let mut records = records.query([now])?;
    let copies = settings.document_template.matches("{text}").count();
    let mut best = Vec::<(usize, i64)>::new();
    while let Some(row) = records.next()? {
        let Some(size) = row
            .get::<_, Option<i64>>(3)?
            .and_then(|n| usize::try_from(n).ok())
            .filter(|&n| n > 0)
        else {
            return Ok(Vec::new());
        };
        let text: String = row.get(1)?;
        let title: Option<String> = row.get(2)?;
        let title = title.as_deref();
        let length = |body: &str| settings.document(title, body).chars().count();
        let upper = length("") + copies * text.chars().take(size).count();
        if best.len() == 3 && upper <= best[2].0 {
            continue;
        }
        let longest = if row.get::<_, Option<i64>>(4)? == Some(1) {
            upper
        } else {
            let Ok(chunks) = chunker.document_chunks(settings, &text, title, size) else {
                return Ok(Vec::new());
            };
            chunks.parts.into_iter().map(length).max().unwrap_or(0)
        };
        best.push((longest, row.get(0)?));
        best.sort_by_key(|&(len, _)| std::cmp::Reverse(len));
        best.truncate(3);
    }
    Ok(best.into_iter().map(|(_, id)| id).collect())
}

#[cfg(feature = "llama")]
fn switch_sample(
    conn: &Connection,
    now: &str,
    ids: impl Iterator<Item = i64>,
) -> Result<Vec<SwitchSample>> {
    let mut records = conn.prepare(
        "SELECT m.id,COALESCE(m.rendered_text,m.text),
        CASE WHEN NOT m.summary_defaulted THEN m.summary END,e.chunk_chars,e.input_fingerprint
        FROM memories m JOIN memory_embeddings e ON e.memory_id=m.id
        WHERE e.state='embedded' AND m.status='live' AND (m.expires_at IS NULL OR m.expires_at>?1)
        AND m.id=?2",
    )?;
    let mut vectors = conn.prepare(
        "SELECT chunk,embedding FROM memory_vectors
        WHERE memory_id=?1 ORDER BY chunk",
    )?;
    let mut sample = Vec::new();
    for id in ids {
        let mut rows = records.query(params![now, id])?;
        let Some(row) = rows.next()? else {
            return Ok(Vec::new());
        };
        let (Some(size), Some(hash)) = (
            row.get::<_, Option<i64>>(3)?
                .and_then(|n| usize::try_from(n).ok())
                .filter(|&n| n > 0),
            row.get(4)?,
        ) else {
            return Ok(Vec::new());
        };
        let rowid: i64 = row.get(0)?;
        sample.push(SwitchSample {
            rowid,
            text: row.get(1)?,
            title: row.get(2)?,
            size,
            hash,
            vectors: vectors
                .query_map([rowid], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?,
        });
    }
    Ok(sample)
}

#[cfg(feature = "llama")]
async fn compare_backend(
    store: &Store,
    engine: &super::local::Engine,
    settings: &Settings,
    dims: usize,
    prior: &str,
) -> Result<Option<(Vec<SwitchSample>, f64)>> {
    let Some(chunker) = engine.comparison_chunker(prior) else {
        return Ok(None);
    };
    let rules = settings.clone();
    let sample = store
        .read(move |conn| {
            let tx = conn.unchecked_transaction()?;
            if meta(&tx, "embedding.dims")?.and_then(|d| d.parse().ok()) != Some(dims)
                || !queue::table_exists(&tx)?
            {
                return Ok(Vec::new());
            }
            let now = model::timestamp(model::now());
            let ids = sample_ids(&tx, &now, &rules, &chunker)?;
            switch_sample(&tx, &now, ids.into_iter())
        })
        .await?;
    if sample.is_empty() {
        tracing::info!("embedding backend comparison unavailable; rebuilding index");
        return Ok(None);
    }
    let mut min_dot = f64::INFINITY;
    for input in &sample {
        if queue::inputs(settings, &input.text, input.title.as_deref(), input.size)
            .hash(settings, input.title.as_deref())
            != input.hash
        {
            tracing::info!("embedding backend comparison unavailable; rebuilding index");
            return Ok(None);
        }
        let Some(dot) = compare_input(engine, settings, input, dims).await else {
            tracing::info!("embedding backend comparison unavailable; rebuilding index");
            return Ok(None);
        };
        min_dot = min_dot.min(dot);
        if !backend_sample_matches(min_dot) {
            // This measured pair alone proves the sample would fail.
            tracing::info!(
                min_dot,
                "embedding backend comparison failed; rebuilding index"
            );
            return Ok(None);
        }
    }
    Ok(Some((sample, min_dot)))
}

#[cfg(feature = "llama")]
async fn compare_input(
    engine: &super::local::Engine,
    settings: &Settings,
    sample: &SwitchSample,
    dims: usize,
) -> Option<f64> {
    let input = engine
        .split_document(settings, &sample.text, sample.title.as_deref(), sample.size)
        .await
        .ok()?;
    if input.items.len() != sample.vectors.len() {
        return None;
    }
    let (chunk, longest) = input
        .items
        .into_iter()
        .enumerate()
        .max_by_key(|(_, text)| text.chars().count())?;
    let (ordinal, old) = &sample.vectors[chunk];
    if *ordinal != chunk as i64 || old.len() != dims * size_of::<f32>() {
        return None;
    }
    let mut current = engine
        .request(settings, &[longest], super::local::Demand::Probe, &[])
        .await
        .ok()?;
    let current = settings.normalize(current.pop()?, dims).ok()?;
    backend_vector_dot(old, &current)
}

#[cfg(feature = "llama")]
fn backend_vector_dot(stored: &[u8], current: &[f32]) -> Option<f64> {
    let dot: f64 = stored
        .as_chunks::<4>()
        .0
        .iter()
        .zip(current)
        .map(|(&old, &new)| f64::from(f32::from_le_bytes(old)) * f64::from(new))
        .sum();
    dot.is_finite().then_some(dot)
}

#[cfg(feature = "llama")]
fn backend_sample_matches(dot: f64) -> bool {
    dot >= 0.999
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
    Ok(tx.execute("INSERT OR IGNORE INTO memory_embeddings(memory_id,state,updated_at)
        SELECT id,'pending',?1 FROM memories WHERE status='live' AND (expires_at IS NULL OR expires_at>?1)", [now])?)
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

#[cfg(all(test, feature = "llama"))]
mod tests {
    use super::{backend_sample_matches, backend_vector_dot};

    #[test]
    fn backend_dot_accepts_just_above_threshold_without_component_cutoff() {
        let dot = 0.999_001_f32;
        let other = (1.0 - dot * dot).sqrt();
        assert!(other > 0.001);
        let stored = [1.0_f32, 0.0].map(f32::to_le_bytes).concat();
        assert!(backend_sample_matches(
            backend_vector_dot(&stored, &[dot, other]).unwrap()
        ));
        assert!(backend_sample_matches(0.999));
    }

    #[test]
    fn backend_dot_rejects_just_below_threshold() {
        let dot = 0.998_999_f32;
        let other = (1.0 - dot * dot).sqrt();
        let stored = [1.0_f32, 0.0].map(f32::to_le_bytes).concat();
        assert!(!backend_sample_matches(
            backend_vector_dot(&stored, &[dot, other]).unwrap()
        ));
    }
}
