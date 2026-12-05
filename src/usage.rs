use std::{collections::HashMap, sync::Mutex, time::Duration};

use rusqlite::params;

use crate::{
    error::Result,
    model::{self, Usage},
    store::Store,
};

#[derive(Clone, Copy)]
pub(crate) enum Signal {
    Access,
    Use,
    Recall,
}

#[derive(Default)]
pub(crate) struct Accumulator(Mutex<HashMap<String, Usage>>);

impl Accumulator {
    pub fn record<'a>(&self, ids: impl IntoIterator<Item = &'a str>, signal: Signal) {
        let now = model::timestamp(model::now());
        let mut pending = self.0.lock().unwrap();
        for id in ids {
            let usage = pending.entry(id.to_owned()).or_default();
            let (count, time) = match signal {
                Signal::Access => (&mut usage.access_count, &mut usage.last_accessed_at),
                Signal::Use => (&mut usage.use_count, &mut usage.last_used_at),
                Signal::Recall => (&mut usage.recall_count, &mut usage.last_recalled_at),
            };
            *count += 1;
            *time = Some(now.clone());
        }
    }

    pub async fn flush(&self, store: &Store) -> Result<()> {
        let pending = std::mem::take(&mut *self.0.lock().unwrap());
        let mut rows: Vec<_> = pending.into_iter().collect();
        while !rows.is_empty() {
            let from = rows.len().saturating_sub(1000);
            let batch = rows[from..].to_vec();
            let result = store.write(move |tx, _| {
                let mut stmt = tx.prepare_cached("UPDATE memories SET
                    access_count=access_count+?2,last_accessed_at=COALESCE(NULLIF(max(COALESCE(last_accessed_at,''),COALESCE(?3,'')),''),last_accessed_at),
                    use_count=use_count+?4,last_used_at=COALESCE(NULLIF(max(COALESCE(last_used_at,''),COALESCE(?5,'')),''),last_used_at),
                    recall_count=recall_count+?6,last_recalled_at=COALESCE(NULLIF(max(COALESCE(last_recalled_at,''),COALESCE(?7,'')),''),last_recalled_at)
                    WHERE public_id=?1")?;
                for (id, usage) in batch {
                    stmt.execute(params![id,usage.access_count,usage.last_accessed_at,usage.use_count,usage.last_used_at,usage.recall_count,usage.last_recalled_at])?;
                }
                Ok(())
            }).await;
            if let Err(error) = result {
                let mut pending = self.0.lock().unwrap();
                for (id, usage) in rows {
                    let entry = pending.entry(id).or_default();
                    entry.access_count += usage.access_count;
                    entry.use_count += usage.use_count;
                    entry.recall_count += usage.recall_count;
                    entry.last_accessed_at =
                        entry.last_accessed_at.take().max(usage.last_accessed_at);
                    entry.last_used_at = entry.last_used_at.take().max(usage.last_used_at);
                    entry.last_recalled_at =
                        entry.last_recalled_at.take().max(usage.last_recalled_at);
                }
                return Err(error);
            }
            rows.truncate(from);
        }
        Ok(())
    }
}

pub(crate) fn interval() -> Duration {
    scaled(Duration::from_secs(2))
}

pub(crate) fn scaled(duration: Duration) -> Duration {
    #[cfg(feature = "test-hooks")]
    if let Ok(scale) = std::env::var("MEMI_TEST_SCALE")
        && let Ok(scale) = scale.parse::<f64>()
        && scale > 0.0
        && scale <= 1.0
    {
        return Duration::from_secs_f64((duration.as_secs_f64() * scale).max(0.001));
    }
    duration
}
