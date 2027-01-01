use chrono::{DateTime, SecondsFormat, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    config::parse_duration,
    error::{Error, Result},
};

pub const MAX_TEXT_BYTES: usize = 256 * 1024;

pub fn validate_scope(scope: &str) -> Result<()> {
    if scope.is_empty() || scope.len() > 512 || scope.chars().any(char::is_control) {
        return Err(Error::usage(
            "scope must contain 1 to 512 UTF-8 bytes with no control characters",
        ));
    }
    Ok(())
}

/// Whether a scope argument is a pattern: `*`, or a value ending in `*`.
pub(crate) fn is_scope_pattern(value: &str) -> bool {
    value.ends_with('*')
}

/// Validates a scope or a scope pattern: `*` is valid, and any other pattern is valid when the
/// text before its trailing `*` is a valid scope.
pub(crate) fn validate_scope_pattern(pattern: &str) -> Result<()> {
    match pattern.strip_suffix('*') {
        Some("") => Ok(()),
        Some(prefix) => validate_scope(prefix),
        None => validate_scope(pattern),
    }
}

/// Whether `scope` matches `pattern`: a trailing `*` matches any rest; otherwise exact.
pub(crate) fn scope_matches(pattern: &str, scope: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(prefix) => scope.starts_with(prefix),
        None => scope == pattern,
    }
}

/// A memory kind. Core defines note, fact, preference, procedure, event and insight; packages
/// add more, so the value is validated against the kinds active in the write scope.
#[derive(
    Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(transparent)]
pub struct Kind(String);

impl Kind {
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    pub fn note() -> Self {
        Self::new("note")
    }

    pub fn insight() -> Self {
        Self::new("insight")
    }

    pub fn is_insight(&self) -> bool {
        self.0 == "insight"
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Importance {
    Score(f64),
    Level(String),
}

fn deserialize_write_importance<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<Importance>, D::Error> {
    // A JSON decimal buffered by `flatten` is a serde_json number token, not
    // an f64. The write parser escapes user keys before this token is decoded.
    #[derive(Deserialize)]
    #[serde(untagged, rename = "Importance")]
    enum Input {
        Score(serde_json::Number),
        Level(String),
    }

    Ok(match Option::<Input>::deserialize(deserializer)? {
        Some(Input::Score(n)) => Some(Importance::Score(n.as_f64().ok_or_else(|| {
            serde::de::Error::custom("data did not match any variant of untagged enum Importance")
        })?)),
        Some(Input::Level(level)) => Some(Importance::Level(level)),
        None => None,
    })
}

impl Importance {
    // Named levels adapted from the upstream agent memory normalization.
    pub fn score(&self) -> Result<f64> {
        let score = match self {
            Self::Score(n) => Some(*n),
            Self::Level(name) => match name.trim().to_ascii_lowercase().as_str() {
                "trivial" | "lowest" => Some(0.1),
                "low" | "minor" => Some(0.3),
                "normal" | "medium" | "moderate" => Some(0.5),
                "high" | "major" => Some(0.8),
                "critical" | "highest" | "urgent" => Some(1.0),
                value => value.parse().ok(),
            },
        };
        score
            .filter(|n| (0.0..=1.0).contains(n))
            .ok_or_else(|| Error::usage("importance must be a named level or number from 0 to 1"))
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, clap::ValueEnum,
)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    User,
    Observed,
    Inferred,
    Imported,
}

impl Origin {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Observed => "observed",
            Self::Inferred => "inferred",
            Self::Imported => "imported",
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, clap::ValueEnum,
)]
#[serde(rename_all = "snake_case")]
pub enum ChangeReason {
    Changed,
    Correction,
    Refinement,
}

impl ChangeReason {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Changed => "changed",
            Self::Correction => "correction",
            Self::Refinement => "refinement",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, clap::Args)]
pub struct Attribution {
    /// Opaque recorder of the assertion (not an authenticated identity).
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recorded_by: Option<String>,
    /// How the assertion was obtained.
    #[arg(long, value_enum)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
    /// When this was observed, in RFC 3339 (not when it was stored).
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub observed_at: Option<String>,
}

impl Attribution {
    pub(crate) fn validate(&self) -> Result<()> {
        if self.recorded_by.as_deref() == Some("") {
            return Err(Error::usage("recorded_by must not be empty"));
        }
        if self
            .observed_at
            .as_ref()
            .is_some_and(|s| DateTime::parse_from_rfc3339(s).is_err())
        {
            return Err(Error::usage("observed_at must be an RFC 3339 timestamp"));
        }
        Ok(())
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.recorded_by.is_none() && self.origin.is_none() && self.observed_at.is_none()
    }

    pub(crate) fn apply(&mut self, update: Self) {
        if update.recorded_by.is_some() {
            self.recorded_by = update.recorded_by;
        }
        if update.origin.is_some() {
            self.origin = update.origin;
        }
        if update.observed_at.is_some() {
            self.observed_at = update.observed_at;
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Reference {
    /// Exact, opaque locator. Memi does not resolve or fetch it.
    pub locator: String,
    /// Description of this attachment, not of the shared locator.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

pub(crate) fn validate_references(references: &[Reference]) -> Result<()> {
    if references
        .iter()
        .any(|reference| reference.locator.trim().is_empty())
    {
        return Err(Error::usage("reference locator must not be blank"));
    }
    Ok(())
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct Fields {
    /// Short display summary; derived from text on creation if omitted.
    pub summary: Option<String>,
    /// Free-form provenance label.
    pub source: Option<String>,
    #[serde(flatten)]
    pub attribution: Attribution,
    /// Ordered attachments; on update an empty array clears them.
    pub references: Option<Vec<Reference>>,
    /// Memory category; insight is reserved for consolidation.
    pub kind: Option<Kind>,
    /// Named entities for filtering; up to 32 entries.
    pub entities: Option<Vec<String>>,
    /// Topic labels for filtering; up to 32 entries.
    pub topics: Option<Vec<String>>,
    /// Free-form notes about related facts.
    pub connections: Option<Vec<String>>,
    /// Score from 0 to 1, or trivial, low, normal, high, or critical.
    #[serde(default, deserialize_with = "deserialize_write_importance")]
    pub importance: Option<Importance>,
    /// Prioritize this memory in context briefings.
    pub pinned: Option<bool>,
    /// Duration until expiry, with a unit; use instead of expires_at.
    pub ttl: Option<String>,
    /// RFC 3339 expiry; on update, use none to clear it.
    pub expires_at: Option<String>,
    /// Custom JSON object up to 16 KiB.
    pub metadata: Option<Value>,
}

/// One unresolved problem with a declared field. The rejected input stays here and never
/// becomes an authoritative value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Issue {
    pub field: String,
    /// `missing_required`, `invalid_value` or `unresolved_entity`.
    pub code: String,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rejected: Option<Value>,
}

/// `untyped`, `complete` or `incomplete`, with the open issues of an incomplete record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Validation {
    pub status: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<Issue>,
}

impl Validation {
    pub fn untyped() -> Self {
        Self {
            status: "untyped".into(),
            issues: Vec::new(),
        }
    }

    pub fn of(issues: Vec<Issue>) -> Self {
        Self {
            status: if issues.is_empty() {
                "complete"
            } else {
                "incomplete"
            }
            .into(),
            issues,
        }
    }
}

impl Default for Validation {
    fn default() -> Self {
        Self::untyped()
    }
}

fn local() -> String {
    "local".into()
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Memory {
    pub id: String,
    pub scope: String,
    pub kind: Kind,
    pub summary: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    pub source: String,
    #[serde(flatten)]
    pub attribution: Attribution,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub change_reason: Option<ChangeReason>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<Reference>,
    pub entities: Vec<String>,
    pub topics: Vec<String>,
    pub connections: Vec<String>,
    pub importance: f64,
    pub pinned: bool,
    pub state: String,
    pub status_reason: Option<String>,
    pub version: i64,
    pub metadata: Value,
    pub managed: Option<Managed>,
    pub embedding: Embedding,
    pub usage: Usage,
    pub created_at: String,
    pub updated_at: String,
    pub consolidated_at: Option<String>,
    pub expires_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at_source: Option<ExpirySource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) snapshot_summary_defaulted: Option<bool>,
    pub invalidated_at: Option<String>,
    pub forgotten_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forgotten_by: Option<ForgottenBy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forget_wait: Option<String>,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub forget_wait_detail: Option<&'static str>,
    /// The memory type, or null for an untyped record.
    #[serde(rename = "type", default)]
    pub type_name: Option<String>,
    /// Valid typed field values by name.
    #[serde(default)]
    pub fields: std::collections::BTreeMap<String, Value>,
    #[serde(default)]
    pub validation: Validation,
    /// Deterministic rendering of valid fields and the authored text; null when untyped.
    #[serde(default)]
    pub rendered_text: Option<String>,
    /// Revision of the owning package when the record was last written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition_revision: Option<i64>,
    /// `local` (default) or `external`.
    #[serde(default = "local")]
    pub authority: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authority_locator: Option<String>,
}

/// The stored flag is meaningful for citations only when the catalog supplies core `reference`.
pub(crate) fn reference_needs_review(memory: &Memory, has_core_reference: bool) -> bool {
    has_core_reference
        && memory.type_name.as_deref() == Some("reference")
        && memory.kind.as_str() == "reference"
        && memory.fields.get("outdated") == Some(&Value::Bool(true))
}

impl Memory {
    pub(crate) fn from_snapshot(text: &str) -> serde_json::Result<Self> {
        let crate::package_file::JsonValue::<false>(mut snapshot) = serde_json::from_str(text)?;
        let metadata = snapshot.get_mut("metadata").map(Value::take);
        let fields = snapshot
            .get_mut("fields")
            .and_then(Value::as_object_mut)
            .map(std::mem::take);
        let mut memory: Self = serde_json::from_value(snapshot)?;
        if let Some(metadata) = metadata {
            memory.metadata = metadata;
        }
        if let Some(fields) = fields {
            memory.fields = fields.into_iter().collect();
        }
        Ok(memory)
    }

    pub(crate) fn same_evidence(&self, other: &Self) -> bool {
        self.text == other.text
            && self.summary == other.summary
            && self.source == other.source
            && self.attribution == other.attribution
            && self.change_reason == other.change_reason
            && self.references == other.references
            && self.fields == other.fields
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Managed {
    pub source: String,
    pub layer: Option<String>,
    pub key: Option<String>,
}

/// How a record entered the reversible forgotten state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ForgottenBy {
    Manual,
    Type,
}

/// Whether an end (including an explicit no-end choice) came from the writer or the type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExpirySource {
    Manual,
    Type,
}

impl ExpirySource {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Type => "type",
        }
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Embedding {
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chunks: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attempts: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<EmbeddingError>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct EmbeddingError {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Usage {
    pub access_count: i64,
    pub last_accessed_at: Option<String>,
    pub use_count: i64,
    pub last_used_at: Option<String>,
    pub recall_count: i64,
    pub last_recalled_at: Option<String>,
}

impl Fields {
    pub fn validate(&self) -> Result<()> {
        self.attribution.validate()?;
        if let Some(references) = &self.references {
            validate_references(references)?;
        }
        self.importance
            .as_ref()
            .map(Importance::score)
            .transpose()?;
        for (field, values) in [("topics", &self.topics), ("entities", &self.entities)] {
            if values
                .as_ref()
                .is_some_and(|v| v.len() > 32 || v.iter().any(|s| s.chars().count() > 128))
            {
                return Err(Error::usage(format!(
                    "{field} allow up to 32 entries of at most 128 characters"
                )));
            }
        }
        if self
            .metadata
            .as_ref()
            .is_some_and(|m| !m.is_object() || m.to_string().len() > 16 * 1024)
        {
            return Err(Error::usage(
                "metadata must be a JSON object of at most 16 KiB",
            ));
        }
        if self.ttl.is_some() && self.expires_at.is_some() {
            return Err(Error::usage("specify ttl or expires_at, not both"));
        }
        Ok(())
    }

    pub fn expiry(&self, now: DateTime<Utc>) -> Result<Option<String>> {
        if self.expires_at.as_deref() == Some("none") {
            return Ok(None);
        }
        if let Some(ttl) = &self.ttl {
            let ttl = chrono::Duration::from_std(parse_duration(ttl)?)
                .map_err(|_| Error::usage("ttl is too large"))?;
            return now
                .checked_add_signed(ttl)
                .map(timestamp)
                .map(Some)
                .ok_or_else(|| Error::usage("ttl is too large"));
        }
        self.expires_at.as_deref().map(parse_timestamp).transpose()
    }

    pub fn differences(&self, prepared: &Memory, stored: &Memory) -> Value {
        let mut fields = serde_json::Map::new();
        macro_rules! field {
            ($($path:ident).+) => {
                if self.$($path).+.is_some() && prepared.$($path).+ != stored.$($path).+ {
                    let key = stringify!($($path).+).rsplit('.').next().unwrap();
                    fields.insert(key.to_owned(), json!({"stored":stored.$($path).+,"requested":prepared.$($path).+}));
                }
            };
        }
        field!(summary);
        field!(kind);
        field!(source);
        field!(attribution.recorded_by);
        field!(attribution.origin);
        field!(attribution.observed_at);
        field!(references);
        field!(topics);
        field!(entities);
        field!(connections);
        field!(importance);
        field!(pinned);
        field!(metadata);
        if (self.ttl.is_some() || self.expires_at.is_some())
            && prepared.expires_at != stored.expires_at
        {
            fields.insert(
                "expires_at".into(),
                json!({"stored":stored.expires_at,"requested":prepared.expires_at}),
            );
        }
        Value::Object(fields)
    }
}

pub fn validate_text(text: &str, max_bytes: usize) -> Result<()> {
    if text.trim().is_empty() || text.len() > max_bytes {
        return Err(Error::usage(format!(
            "text must be nonempty and at most {max_bytes} bytes"
        )));
    }
    Ok(())
}

pub fn text_hash(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.trim().as_bytes()))
}

pub fn default_summary(text: &str) -> String {
    let mut chars = text.chars();
    let mut summary = chars.by_ref().take(200).collect::<String>();
    if chars.next().is_some() {
        summary.push('\u{2026}');
    }
    summary
}

pub fn now() -> DateTime<Utc> {
    #[cfg(feature = "test-hooks")]
    if let Ok(value) = std::env::var("MEMI_TEST_NOW") {
        if let Ok(fixed) = DateTime::parse_from_rfc3339(&value) {
            return fixed.with_timezone(&Utc);
        }
        if let Some((sign, value)) = value.split_at_checked(1)
            && let Ok(offset) = parse_duration(value)
            && let Ok(offset) = chrono::Duration::from_std(offset)
        {
            let date = Utc::now();
            if sign == "+"
                && let Some(date) = date.checked_add_signed(offset)
            {
                return date;
            }
            if sign == "-"
                && let Some(date) = date.checked_sub_signed(offset)
            {
                return date;
            }
        }
    }
    Utc::now()
}

pub fn timestamp(date: DateTime<Utc>) -> String {
    date.to_rfc3339_opts(SecondsFormat::Micros, true)
}

pub fn parse_timestamp(value: &str) -> Result<String> {
    DateTime::parse_from_rfc3339(value)
        .map(|d| timestamp(d.with_timezone(&Utc)))
        .map_err(|_| Error::usage("expected an RFC 3339 timestamp"))
}

pub fn effective_state(status: &str, expires_at: Option<&str>, now: &str) -> String {
    if status == "live" && expires_at.is_some_and(|expires_at| expires_at <= now) {
        "expired".into()
    } else {
        status.to_owned()
    }
}
