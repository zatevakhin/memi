use std::{collections::BTreeMap, time::Duration};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    error::{Error, Result},
    server::Server,
};

use super::{Metadata, Operation, Toolset, embeddings, read::read_meta};

#[derive(Deserialize, Serialize, JsonSchema)]
pub struct DoctorRequest {}

#[derive(Default, Deserialize, Serialize, JsonSchema)]
pub struct DoctorResult {
    pub checks: BTreeMap<String, Check>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<super::read::Warning>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
pub struct Check {
    status: CheckStatus,
    details: Value,
}

#[derive(PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum CheckStatus {
    Ok,
    Warn,
    Fail,
}

impl Check {
    pub(crate) fn ok(details: Value) -> Self {
        Self {
            status: CheckStatus::Ok,
            details,
        }
    }

    fn warn(code: &str, message: &str) -> Self {
        Self {
            status: CheckStatus::Warn,
            details: json!({"code":code,"message":message}),
        }
    }

    pub(crate) fn fail(error: Error) -> Self {
        Self {
            status: CheckStatus::Fail,
            details: json!(error),
        }
    }

    fn from_result(result: Result<Value>) -> Self {
        match result {
            Ok(value) => Self::ok(value),
            Err(error) => Self::fail(error),
        }
    }
}

impl DoctorResult {
    pub(crate) fn has_failures(&self) -> bool {
        self.checks
            .values()
            .any(|check| check.status == CheckStatus::Fail)
    }

    fn add(&mut self, name: &str, check: Check) {
        self.checks.insert(name.into(), check);
    }
}

impl Operation for DoctorRequest {
    type Output = DoctorResult;
    const META: Metadata = Metadata {
        toolset: Toolset::Admin,
        ..read_meta("doctor", &["doctor"], "memory_doctor")
    };
}

pub(crate) async fn doctor(server: &Server, _: DoctorRequest) -> DoctorResult {
    let (store, queue, probe) = tokio::join!(
        server.store.read(|conn| {
            let mut checks = DoctorResult::default();
            checks.add("store", Check::from_result((|| {
                let schema: u32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
                let id: String = conn.query_row("SELECT value FROM meta WHERE key='store_id'", [], |r| r.get(0))?;
                if schema != crate::store::SCHEMA || uuid::Uuid::parse_str(&id).is_err() {
                    return Err(Error::new("store_unavailable", "invalid store metadata"));
                }
                Ok(json!({"schema":schema}))
            })()));
            for (name, sql) in [("sqlite", "SELECT sqlite_version()"), ("sqlite_vec", "SELECT vec_version()")] {
                checks.add(name, Check::from_result((|| {
                    let version: String = conn.query_row(sql, [], |r| r.get(0))?;
                    Ok(json!({"version":version}))
                })()));
            }
            checks.add("fts5", Check::from_result(conn.query_row(
                "SELECT count(*) FROM memories_fts WHERE memories_fts MATCH '\"memi_doctor_probe\"'", [], |r| r.get::<_, i64>(0),
            ).map(|_| json!({"available":true})).map_err(Error::from)));
            Ok(checks)
        }),
        embeddings::status(server, embeddings::StatusRequest {}),
        async {
            if let Some(embed) = &server.embed {
                let input = [embed.settings.query("embedding dimension probe")];
                Some(match tokio::time::timeout(Duration::from_secs(5), embed.request(&input)).await {
                    Ok(result) => result.map_err(|error| Error::new(error.code, error.message)),
                    Err(_) => Err(Error::new("endpoint_timeout", "embedding probe exceeded 5 seconds")),
                })
            } else {
                None
            }
        },
    );
    let mut result = store.unwrap_or_else(|error| DoctorResult {
        checks: ["store", "sqlite", "fts5", "sqlite_vec"]
            .into_iter()
            .map(|name| (name.into(), Check::fail(error.clone())))
            .collect(),
        warnings: Vec::new(),
    });
    let mut queue = queue;
    if let Ok(queue) = &mut queue {
        result.warnings = std::mem::take(&mut queue.warnings);
    }
    let expected = queue.as_ref().ok().and_then(|queue| queue.dims);
    result.add(
        "embeddings",
        match queue {
            Ok(queue) if queue.worker == "disabled" => {
                Check::warn("not_configured", "embedding queue is disabled")
            }
            Ok(queue) if queue.failed != 0 => Check {
                status: CheckStatus::Warn,
                details: json!(queue),
            },
            Ok(queue) => Check::ok(json!(queue)),
            Err(error) => Check::fail(error),
        },
    );
    match probe {
        None => {
            for name in ["endpoint", "dimension"] {
                result.add(
                    name,
                    Check::warn("not_configured", "no embedding endpoint is configured"),
                );
            }
        }
        Some(Err(error)) => {
            result.add("endpoint", Check::fail(error));
            result.add(
                "dimension",
                Check::warn("not_checked", "embedding endpoint did not return a vector"),
            );
        }
        Some(Ok(mut vectors)) => {
            let embed = server
                .embed
                .as_ref()
                .expect("only a configured endpoint can respond");
            let vector = vectors.pop().expect("one input has one result");
            let received = vector.len();
            let expected = expected.or(embed.settings.dims).unwrap_or(received);
            let details = json!({"expected":expected,"received":received});
            result.add(
                "endpoint",
                Check::ok(
                    json!({"url":crate::config::redacted_url(embed.settings.endpoint.as_str())}),
                ),
            );
            result.add(
                "dimension",
                match embed.settings.normalize(vector, expected) {
                    Ok(_) => Check::ok(details),
                    Err(error) => {
                        Check::fail(Error::new(error.code, error.message).with_details(details))
                    }
                },
            );
        }
    }
    result
}
