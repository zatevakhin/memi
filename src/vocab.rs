//! Packages: entity types and relation types, the built-in `core`, bindings to scope
//! patterns, and the resolver that checks an entity string against the rules in effect
//! (design D4 to D7, D9, D10).

use std::collections::{BTreeMap, BTreeSet};

use regex::{Regex, RegexBuilder};
use rusqlite::Connection;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    error::{Error, Result},
    model,
};

/// The built-in package's name.
pub const CORE: &str = "core";
/// Relations no package may define: written by supersede, consolidate and import, or derived.
pub const RESERVED_RELATIONS: [&str; 4] =
    ["supersedes", "derived_from", "mentions", "near_duplicate"];
/// The end that matches any memory.
pub const MEMORY: &str = "memory";
/// The end that matches an entity of any type.
pub const ENTITY: &str = "entity";

const MAX_DESCRIPTION: usize = 500;
const MAX_PATTERN: usize = 256;
const MAX_EXAMPLES: usize = 5;
const MAX_ENTITY: usize = 128;
const REGEX_SIZE: usize = 1 << 20;

/// How a type's keys are cased before they are matched and stored.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CaseRule {
    /// Keys are lowercased.
    #[default]
    Lower,
    /// Keys are kept as written.
    Exact,
}

impl CaseRule {
    pub fn apply(self, key: &str) -> String {
        match self {
            Self::Lower => key.to_lowercase(),
            Self::Exact => key.to_owned(),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lower => "lower",
            Self::Exact => "exact",
        }
    }
}

/// An entity type: entities are written `<type>:<key>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TypeDef {
    /// Type name: lowercase letter, then lowercase letters, digits or `_`, at most 32 characters.
    pub name: String,
    /// Anchored regular expression (`^...$`) the cased key must match; omit for any key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    /// Case rule for keys: `lower` (default) or `exact`.
    #[serde(default)]
    pub case: CaseRule,
    /// What the type names, at most 500 characters.
    pub description: String,
    /// Up to 5 example keys, each passing the type's rules.
    #[serde(default)]
    pub examples: Vec<String>,
}

/// A relation type between memories and entities.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RelationDef {
    /// Relation name: lowercase snake_case, at most 64 characters.
    pub name: String,
    /// Allowed source ends: `memory`, `entity` (any type) or type names.
    pub from: Vec<String>,
    /// Allowed target ends: `memory`, `entity` (any type) or type names.
    pub to: Vec<String>,
    /// What the relation means, at most 500 characters.
    pub description: String,
    /// Optional label for the incoming direction, lowercase snake_case.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inverse: Option<String>,
    /// Optional closed list of roles; when empty, a relation carries no role.
    #[serde(default)]
    pub roles: Vec<String>,
}

/// A kind of memory: meaning only, no fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KindDef {
    /// What memories of this kind are, at most 500 characters.
    pub description: String,
}

/// A typed field of a memory type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FieldDef {
    /// `string`, `integer`, `number`, `boolean`, `enum`, `date`, `datetime` or `entity`.
    #[serde(rename = "type")]
    pub field_type: String,
    /// What the field holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// A missing value makes the record incomplete.
    #[serde(default, skip_serializing_if = "is_false")]
    pub required: bool,
    /// Applied to new records only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    /// Allowed values of an `enum` field.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<String>,
    /// Entity type alternatives of an `entity` field (names, not dependencies).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accepts: Vec<String>,
}

fn is_false(value: &bool) -> bool {
    !value
}

/// Deserializes a name-keyed map, refusing a name given twice instead of keeping the last.
fn unique_keys<'de, D, V>(deserializer: D) -> std::result::Result<BTreeMap<String, V>, D::Error>
where
    D: serde::Deserializer<'de>,
    V: Deserialize<'de>,
{
    struct Unique<V>(std::marker::PhantomData<V>);
    impl<'de, V: Deserialize<'de>> serde::de::Visitor<'de> for Unique<V> {
        type Value = BTreeMap<String, V>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("an object keyed by name")
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(
            self,
            mut map: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut out = BTreeMap::new();
            while let Some((name, value)) = map.next_entry::<String, V>()? {
                if out.contains_key(&name) {
                    return Err(serde::de::Error::custom(format!("duplicate name `{name}`")));
                }
                out.insert(name, value);
            }
            Ok(out)
        }
    }
    deserializer.deserialize_map(Unique(std::marker::PhantomData))
}

/// Projects `relation` between two entity fields of a live record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeriveRule {
    /// Entity field that supplies the source end.
    pub from: String,
    /// Declared relation to project; never an engine-managed one.
    pub relation: String,
    /// Entity field that supplies the target end.
    pub to: String,
}

/// Character thresholds for a single supplied string.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LengthLimit {
    /// Save a longer value with a warning.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warn_above: Option<usize>,
    /// Refuse a longer value without changing the store.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refuse_above: Option<usize>,
}

/// Separate limits for the record summary and for declared string fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TypeLimits {
    /// Limits for the record's own summary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<LengthLimit>,
    /// Limits by declared string field name.
    #[serde(
        default,
        deserialize_with = "unique_keys",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub fields: BTreeMap<String, LengthLimit>,
}

impl TypeLimits {
    fn validate(&self, path: &str, fields: &BTreeMap<String, FieldDef>) -> Result<()> {
        let check = |path: &str, limit: &LengthLimit| match (limit.warn_above, limit.refuse_above) {
            (None, None) => Err(Error::usage(format!(
                "{path}: set warn_above or refuse_above to a positive integer"
            ))),
            (Some(0), _) => Err(Error::usage(format!(
                "{path}.warn_above: use a positive integer"
            ))),
            (_, Some(0)) => Err(Error::usage(format!(
                "{path}.refuse_above: use a positive integer"
            ))),
            _ => Ok(()),
        };
        if self.summary.is_none() && self.fields.is_empty() {
            return Err(Error::usage(format!(
                "{path}: configure summary or a declared string field, or remove limits"
            )));
        }
        if let Some(limit) = &self.summary {
            check(&format!("{path}.summary"), limit)?;
        }
        for (field, limit) in &self.fields {
            let path = format!("{path}.fields.{field}");
            if fields
                .get(field)
                .is_none_or(|def| def.field_type != "string")
            {
                return Err(Error::usage(format!(
                    "{path}: choose a declared string field"
                )));
            }
            check(&path, limit)?;
        }
        Ok(())
    }
}

/// An optional lifetime for records whose resulting fields match every condition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TypeExpiry {
    /// A positive duration such as 7d.
    pub after: String,
    /// One scalar or a nonempty list of alternatives per declared field.
    #[serde(
        default,
        deserialize_with = "unique_keys",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub when: BTreeMap<String, Value>,
}

impl TypeExpiry {
    pub(crate) fn duration(after: &str, path: &str) -> Result<chrono::Duration> {
        crate::config::parse_duration(after)
            .ok()
            .and_then(|d| chrono::Duration::from_std(d).ok())
            .filter(|&d| {
                d > chrono::Duration::zero() && chrono::Utc::now().checked_add_signed(d).is_some()
            })
            .ok_or_else(|| Error::usage(format!("{path}: use a positive duration such as 7d")))
    }

    fn validate(&self, path: &str, fields: &BTreeMap<String, FieldDef>) -> Result<()> {
        Self::duration(&self.after, &format!("{path}.after"))?;
        for (name, value) in &self.when {
            let path = format!("{path}.when.{name}");
            let field = fields.get(name).ok_or_else(|| {
                Error::usage(format!(
                    "{path}: choose a declared field: {}",
                    fields
                        .keys()
                        .map(String::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
            })?;
            let alternatives = value
                .as_array()
                .map_or_else(|| std::slice::from_ref(value), Vec::as_slice);
            if alternatives.is_empty() {
                return Err(Error::usage(format!(
                    "{path}: supply a scalar or a nonempty list of alternatives"
                )));
            }
            for value in alternatives {
                crate::typed::check_value(field, value)
                    .map_err(|why| Error::usage(format!("{path}: {why}")))?;
            }
        }
        Ok(())
    }
}

/// Reversible clean-up, with optional embedding removal independent of the timer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TypeForget {
    /// A positive waiting period after expiry, such as 30d.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    /// Require a lasting record pointing to this one before automatically forgetting.
    #[serde(default, skip_serializing_if = "is_false")]
    pub only_if_linked: bool,
    /// Remove stored embeddings when a record is forgotten.
    #[serde(default, skip_serializing_if = "is_false")]
    pub drop_embedding: bool,
}

impl TypeForget {
    pub(crate) fn timing(&self) -> Option<(&str, bool)> {
        self.after
            .as_deref()
            .map(|delay| (delay, self.only_if_linked))
    }

    fn validate(&self, path: &str) -> Result<()> {
        if let Some(after) = &self.after {
            TypeExpiry::duration(after, &format!("{path}.after"))?;
        } else if self.only_if_linked || !self.drop_embedding {
            return Err(Error::usage(format!(
                "{path}.after: supply a positive delay for automatic forgetting, set drop_embedding=true alone, or omit forget"
            )));
        }
        Ok(())
    }
}

/// A memory type: a kind, a behavior and named fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MemoryType {
    /// Kind of the records of this type; defined by this or another package.
    pub kind: String,
    /// What the type records, at most 500 characters.
    pub description: String,
    /// `record`, `current` or `event`.
    pub behavior: String,
    /// Named scalar fields by name.
    #[serde(default, deserialize_with = "unique_keys")]
    pub fields: BTreeMap<String, FieldDef>,
    /// `current` only: the ordered required fields that name one live owner per scope.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub identity: Vec<String>,
    /// `current` only: `conflict` (default) or `patch`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_match: Option<String>,
    /// Relations projected between entity fields of live records.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub derive: Vec<DeriveRule>,
    /// Optional character thresholds for supplied text values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<TypeLimits>,
    /// Whether this type can enter the embedding pipeline (defaults to true).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embed: Option<bool>,
    /// End unpinned records of this type after the configured lifetime.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expire: Option<TypeExpiry>,
    /// Optional reversible clean-up for expired records.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forget: Option<TypeForget>,
}

/// Name the setting's full path before the generic request decoder handles field types.
pub(crate) fn check_settings_shape(definition: &Value) -> Result<()> {
    let Some(types) = definition["types"].as_object() else {
        return Ok(());
    };
    fn settings_object<'a>(
        value: &'a Value,
        path: &str,
        remedy: &str,
    ) -> Result<&'a serde_json::Map<String, Value>> {
        value
            .as_object()
            .ok_or_else(|| Error::usage(format!("{path}: {remedy}")))
    }
    fn threshold_shape(value: &Value, path: &str) -> Result<()> {
        for (name, threshold) in settings_object(
            value,
            path,
            "set warn_above or refuse_above to a positive integer",
        )? {
            let known = matches!(name.as_str(), "warn_above" | "refuse_above");
            if !known {
                return Err(Error::usage(format!(
                    "{path}.{name}: use warn_above or refuse_above"
                )));
            }
            if !threshold
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .is_some_and(|n| n > 0)
            {
                return Err(Error::usage(format!(
                    "{path}.{name}: use a positive integer"
                )));
            }
        }
        Ok(())
    }
    for (name, ty) in types {
        if let Some(value) = ty.get("expire") {
            let path = format!("types.{name}.expire");
            let expire = settings_object(
                value,
                &path,
                "set after to a positive duration or omit expire",
            )?;
            for key in expire.keys() {
                if key != "after" && key != "when" {
                    return Err(Error::usage(format!("{path}.{key}: use after or when")));
                }
            }
            let duration = expire
                .get("after")
                .and_then(Value::as_str)
                .unwrap_or_default();
            TypeExpiry::duration(duration, &format!("{path}.after"))?;
            if let Some(when) = expire.get("when")
                && settings_object(
                    when,
                    &format!("{path}.when"),
                    "use a map of declared fields",
                )?
                .is_empty()
            {
                return Err(Error::usage(format!(
                    "{path}.when: supply at least one field, or omit when"
                )));
            }
        }
        if let Some(value) = ty.get("forget") {
            let path = format!("types.{name}.forget");
            for (key, value) in
                settings_object(value, &path, "set after or drop_embedding, or omit forget")?
            {
                match key.as_str() {
                    "after" => {
                        TypeExpiry::duration(
                            value.as_str().unwrap_or_default(),
                            &format!("{path}.after"),
                        )?;
                    }
                    "only_if_linked" | "drop_embedding" if value.is_boolean() => {}
                    "only_if_linked" | "drop_embedding" => {
                        return Err(Error::usage(format!("{path}.{key}: use true or false")));
                    }
                    _ => {
                        return Err(Error::usage(format!(
                            "{path}.{key}: use after, only_if_linked or drop_embedding"
                        )));
                    }
                }
            }
        }
        if ty.get("embed").is_some_and(|value| !value.is_boolean()) {
            return Err(Error::usage(format!(
                "types.{name}.embed: use true or false, or omit embed"
            )));
        }
        if let Some(value) = ty.get("limits") {
            let path = format!("types.{name}.limits");
            for (key, value) in
                settings_object(value, &path, "set summary or fields, or omit limits")?
            {
                match key.as_str() {
                    "summary" => threshold_shape(value, &format!("{path}.summary"))?,
                    "fields" => {
                        let path = format!("{path}.fields");
                        for (name, limit) in
                            settings_object(value, &path, "use a map of declared string fields")?
                        {
                            threshold_shape(limit, &format!("{path}.{name}"))?;
                        }
                    }
                    _ => return Err(Error::usage(format!("{path}.{key}: use summary or fields"))),
                }
            }
        }
    }
    Ok(())
}

/// A package definition: the file `memi package apply` reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    /// Package name: lowercase letter, then lowercase letters, digits or `_`, at most 32 characters.
    pub name: String,
    /// What the package is for, at most 500 characters.
    pub description: String,
    /// Entity types the package defines.
    #[serde(default)]
    pub entities: Vec<TypeDef>,
    /// Relation types the package defines.
    #[serde(default)]
    pub relations: Vec<RelationDef>,
    /// Memory kinds by name.
    #[serde(default, deserialize_with = "unique_keys")]
    pub kinds: BTreeMap<String, KindDef>,
    /// Memory types by name.
    #[serde(default, deserialize_with = "unique_keys")]
    pub types: BTreeMap<String, MemoryType>,
    /// Named declarative queries.
    #[serde(default, deserialize_with = "unique_keys")]
    pub views: BTreeMap<String, Value>,
    // Stored and exported, but never supplied inline to package.apply.
    #[schemars(skip)]
    #[serde(
        default,
        deserialize_with = "unique_keys",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub operations: BTreeMap<String, Value>,
}

impl Definition {
    /// Sorts entities and relations by name, so that equal definitions compare equal.
    pub fn normalized(mut self) -> Self {
        self.entities.sort_by(|a, b| a.name.cmp(&b.name));
        self.relations.sort_by(|a, b| a.name.cmp(&b.name));
        self
    }

    pub(crate) fn without_limits(mut self) -> Self {
        for ty in self.types.values_mut() {
            ty.limits = None;
        }
        self
    }
}

pub(crate) fn slug(name: &str, what: &str) -> Result<()> {
    let mut chars = name.chars();
    let valid = name.len() <= 32
        && chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if !valid {
        return Err(Error::usage(format!(
            "{what} name `{name}` must be a lowercase letter followed by lowercase letters, digits or `_`, at most 32 characters"
        )));
    }
    Ok(())
}

fn description(text: &str, what: &str) -> Result<()> {
    if text.trim().is_empty() || text.chars().count() > MAX_DESCRIPTION {
        return Err(Error::usage(format!(
            "{what} needs a description of 1 to {MAX_DESCRIPTION} characters"
        )));
    }
    Ok(())
}

fn token(value: &str, what: &str) -> Result<()> {
    crate::ops::changes::validate_relation(value).map_err(|_| {
        Error::usage(format!(
            "{what} `{value}` must be a lowercase snake_case token of at most 64 characters"
        ))
    })
}

/// Compiles an anchored key pattern with a size limit (design D4).
pub fn compile(pattern: &str) -> Result<Regex> {
    if pattern.chars().count() > MAX_PATTERN || !pattern.starts_with('^') || !pattern.ends_with('$')
    {
        return Err(Error::usage(format!(
            "pattern `{pattern}` must be anchored with ^ and $ and at most {MAX_PATTERN} characters"
        )));
    }
    RegexBuilder::new(pattern)
        .size_limit(REGEX_SIZE)
        .dfa_size_limit(REGEX_SIZE)
        .build()
        .map_err(|_| {
            Error::usage(format!(
                "pattern `{pattern}` is not a valid regular expression"
            ))
        })
}

/// The built-in core package (design D6). It applies to every scope and is never stored. Its
/// definition is versioned data in the package file format, read by the same parser as a
/// local package file.
pub fn core() -> Definition {
    static CORE_DEFINITION: std::sync::LazyLock<Definition> = std::sync::LazyLock::new(|| {
        let value = crate::package_file::parse(
            crate::package_file::Format::Toml,
            include_str!("core.toml"),
        )
        .expect("the embedded core package parses");
        serde_json::from_value::<Definition>(value)
            .expect("the embedded core package is a definition")
            .normalized()
    });
    CORE_DEFINITION.clone()
}

/// A package with its stored state.
#[derive(Debug, Clone)]
pub struct Stored {
    pub definition: Definition,
    pub version: i64,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    pub bindings: Vec<String>,
}

/// Every package in the store, core first, with their bindings.
#[derive(Debug, Clone)]
pub struct Catalog {
    pub vocabularies: Vec<Stored>,
}

impl Catalog {
    pub fn load(conn: &Connection) -> Result<Self> {
        Self::load_packages(conn, None)
    }

    pub(crate) fn load_packages(
        conn: &Connection,
        selected: Option<&std::collections::HashSet<&str>>,
    ) -> Result<Self> {
        let mut vocabularies = vec![Stored {
            definition: core(),
            version: 1,
            created_at: None,
            updated_at: None,
            bindings: Vec::new(),
        }];
        // Before schema 4 (the 1 -> 2 conversion) the tables carry their old names and hold
        // nothing yet: only core is in effect.
        let upgraded: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type='table' AND name='packages')",
            [],
            |r| r.get(0),
        )?;
        if !upgraded {
            return Ok(Self { vocabularies });
        }
        let mut statement = conn.prepare_cached(
            "SELECT name,description,version,created_at,updated_at FROM packages ORDER BY name",
        )?;
        let rows = statement
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut types = conn.prepare_cached(
            "SELECT name,pattern,case_rule,description,examples_json FROM package_entities WHERE package=?1 ORDER BY name",
        )?;
        let mut relations = conn.prepare_cached(
            "SELECT name,from_json,to_json,roles_json,inverse,description FROM package_relations WHERE package=?1 ORDER BY name",
        )?;
        let mut bindings = conn.prepare_cached(
            "SELECT pattern FROM package_bindings WHERE package=?1 ORDER BY pattern",
        )?;
        let json = |text: String| -> rusqlite::Result<Vec<String>> {
            serde_json::from_str(&text).map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(
                    0,
                    rusqlite::types::Type::Text,
                    Box::new(error),
                )
            })
        };
        for (name, description, version, created_at, updated_at) in rows {
            if selected.is_some_and(|names| !names.contains(name.as_str())) {
                continue;
            }
            let types = types
                .query_map([&name], |r| {
                    Ok(TypeDef {
                        name: r.get(0)?,
                        pattern: r.get(1)?,
                        case: if r.get::<_, String>(2)? == "exact" {
                            CaseRule::Exact
                        } else {
                            CaseRule::Lower
                        },
                        description: r.get(3)?,
                        examples: json(r.get(4)?)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let relations = relations
                .query_map([&name], |r| {
                    Ok(RelationDef {
                        name: r.get(0)?,
                        from: json(r.get(1)?)?,
                        to: json(r.get(2)?)?,
                        roles: json(r.get(3)?)?,
                        inverse: r.get(4)?,
                        description: r.get(5)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let bound = bindings
                .query_map([&name], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let from_json = |text: String| -> rusqlite::Result<Value> {
                serde_json::from_str(&text).map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(
                        0,
                        rusqlite::types::Type::Text,
                        Box::new(error),
                    )
                })
            };
            let kinds = {
                let mut statement = conn.prepare_cached(
                    "SELECT name,description FROM package_kinds WHERE package=?1 ORDER BY name",
                )?;
                statement
                    .query_map([&name], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            KindDef {
                                description: r.get(1)?,
                            },
                        ))
                    })?
                    .collect::<rusqlite::Result<BTreeMap<_, _>>>()?
            };
            let memory_types = {
                let mut statement = conn.prepare_cached(
                    "SELECT name,definition_json FROM package_types WHERE package=?1 ORDER BY name",
                )?;
                let rows = statement
                    .query_map([&name], |r| {
                        Ok((r.get::<_, String>(0)?, from_json(r.get(1)?)?))
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                let mut map = BTreeMap::new();
                for (type_name, value) in rows {
                    map.insert(
                        type_name,
                        serde_json::from_value(value).map_err(|e| {
                            Error::new("store_unavailable", format!("invalid stored type: {e}"))
                        })?,
                    );
                }
                map
            };
            let views = {
                let mut statement = conn.prepare_cached(
                    "SELECT name,definition_json FROM package_views WHERE package=?1 ORDER BY name",
                )?;
                statement
                    .query_map([&name], |r| {
                        Ok((r.get::<_, String>(0)?, from_json(r.get(1)?)?))
                    })?
                    .collect::<rusqlite::Result<BTreeMap<_, _>>>()?
            };
            let (operations, views): (BTreeMap<_, _>, BTreeMap<_, _>) = views
                .into_iter()
                .partition(|(_, raw)| crate::views::is_operation(raw));
            let operations = operations
                .into_iter()
                .map(|(name, raw)| (name, crate::views::untag_operation(raw)))
                .collect();
            vocabularies.push(Stored {
                definition: Definition {
                    name,
                    description,
                    entities: types,
                    relations,
                    kinds,
                    types: memory_types,
                    views,
                    operations,
                },
                version,
                created_at: Some(created_at),
                updated_at: Some(updated_at),
                bindings: bound,
            });
        }
        let mut catalog = Self { vocabularies };
        if !catalog.reference_owners().is_empty() {
            let core = &mut catalog.vocabularies[0].definition;
            core.kinds.remove("reference");
            core.types.remove("reference");
        }
        Ok(catalog)
    }

    pub(crate) fn has_core_reference(&self) -> bool {
        self.vocabularies
            .iter()
            .any(|v| v.definition.name == CORE && v.definition.types.contains_key("reference"))
    }

    pub(crate) fn reference_owners(&self) -> BTreeSet<&str> {
        self.vocabularies
            .iter()
            .filter_map(|stored| {
                let def = &stored.definition;
                (def.name != CORE
                    && (def.kinds.contains_key("reference") || def.types.contains_key("reference")))
                .then_some(def.name.as_str())
            })
            .collect()
    }

    /// Reserve both names even when a legacy owner has suppressed the core entries.
    pub(crate) fn validate_install(&self, definition: &Definition) -> Result<()> {
        let existing = self.get(&definition.name).map(|stored| &stored.definition);
        for (part, defines, already_defined) in [
            (
                "kind",
                definition.kinds.contains_key("reference"),
                existing.is_some_and(|def| def.kinds.contains_key("reference")),
            ),
            (
                "type",
                definition.types.contains_key("reference"),
                existing.is_some_and(|def| def.types.contains_key("reference")),
            ),
        ] {
            if defines && !already_defined {
                return Err(duplicate(part, "reference", CORE));
            }
        }
        self.without(&definition.name).validate(definition)
    }

    /// Keeps only the bindings that can match a scope the policy allows (design D15): a
    /// binding to a disallowed scope or prefix would name it. The rules in effect for an
    /// allowed scope are unchanged, since every binding matching it is kept.
    /// The packages a caller may discover: core, unbound packages and those bound to at least
    /// one scope the policy allows, with only the bindings it may see. A package bound only
    /// elsewhere is not disclosed at all.
    pub(crate) fn discoverable(mut self, policy: &crate::server::ScopePolicy) -> Self {
        self.vocabularies.retain(|v| {
            v.definition.name == CORE
                || v.bindings.is_empty()
                || v.bindings.iter().any(|pattern| policy.may_match(pattern))
        });
        self.visible(policy)
    }

    pub(crate) fn visible(mut self, policy: &crate::server::ScopePolicy) -> Self {
        for stored in &mut self.vocabularies {
            stored.bindings.retain(|pattern| policy.may_match(pattern));
        }
        self
    }

    pub fn get(&self, name: &str) -> Option<&Stored> {
        self.vocabularies.iter().find(|v| v.definition.name == name)
    }

    /// The package that owns a type or relation name.
    pub fn owner(&self, name: &str, relation: bool) -> Option<&str> {
        self.vocabularies.iter().find_map(|v| {
            let found = if relation {
                v.definition.relations.iter().any(|r| r.name == name)
            } else {
                v.definition.entities.iter().any(|t| t.name == name)
            };
            found.then_some(v.definition.name.as_str())
        })
    }

    /// The names of the vocabularies in effect for `scope`: core, the bound ones, and `extra`.
    pub fn in_effect(&self, scope: &str, extra: Option<&str>) -> Vec<&Stored> {
        self.vocabularies
            .iter()
            .filter(|v| {
                v.definition.name == CORE
                    || extra == Some(v.definition.name.as_str())
                    || v.bindings
                        .iter()
                        .any(|pattern| model::scope_matches(pattern, scope))
            })
            .collect()
    }

    /// The memory type `name` in effect for `scope`, with its package.
    pub fn memory_type(&self, scope: &str, name: &str) -> Option<(&Stored, &MemoryType)> {
        self.in_effect(scope, None)
            .into_iter()
            .find_map(|v| v.definition.types.get(name).map(|ty| (v, ty)))
    }

    /// Whether `kind` is defined by a package in effect for `scope`.
    pub fn kind_active(&self, scope: &str, kind: &str) -> bool {
        self.in_effect(scope, None)
            .iter()
            .any(|v| v.definition.kinds.contains_key(kind))
    }

    /// Names of the kinds in effect for `scope`.
    pub fn kinds(&self, scope: &str) -> Vec<String> {
        let mut kinds = self
            .in_effect(scope, None)
            .iter()
            .flat_map(|v| v.definition.kinds.keys().cloned())
            .collect::<Vec<_>>();
        kinds.sort();
        kinds
    }

    /// The rules in effect for `scope` (design D7).
    pub fn rules(&self, scope: &str, extra: Option<&str>) -> Result<Rules> {
        Rules::new(self.in_effect(scope, extra))
    }

    /// Every type and relation in the store, bound or not: reads are not bound to a scope
    /// (design D14, entity filters).
    pub fn all_rules(&self) -> Result<Rules> {
        Rules::new(self.vocabularies.iter().collect())
    }

    /// Checks a definition against the other vocabularies (design D6). `self` must not hold it.
    pub fn validate(&self, definition: &Definition) -> Result<()> {
        slug(&definition.name, "package")?;
        if definition.name == CORE {
            return Err(core_is_built_in());
        }
        if definition.name == crate::views::LOCAL {
            return Err(Error::usage(
                "`local` is reserved for views saved in a scope and cannot name a package",
            ));
        }
        description(
            &definition.description,
            &format!("package `{}`", definition.name),
        )?;
        let mut types = BTreeSet::new();
        for ty in &definition.entities {
            if !types.insert(ty.name.as_str()) {
                return Err(Error::usage(format!("type `{}` is defined twice", ty.name)));
            }
            self.validate_type(&definition.name, ty)?;
        }
        let known = |name: &str| {
            name == MEMORY
                || name == ENTITY
                || types.contains(name)
                || self.owner(name, false).is_some()
        };
        let mut relations = BTreeSet::new();
        for relation in &definition.relations {
            if !relations.insert(relation.name.as_str()) {
                return Err(Error::usage(format!(
                    "relation `{}` is defined twice",
                    relation.name
                )));
            }
            self.validate_relation(&definition.name, relation, &known)?;
        }
        self.validate_parts(definition)
    }

    /// The owner of a memory kind or memory type name.
    pub fn owner_of(&self, name: &str, what: Part) -> Option<&str> {
        self.vocabularies.iter().find_map(|v| {
            let found = match what {
                Part::Kind => v.definition.kinds.contains_key(name),
                Part::MemoryType => v.definition.types.contains_key(name),
            };
            found.then_some(v.definition.name.as_str())
        })
    }

    /// Kinds, memory types and views of a package: names are unique per category across the
    /// store (a kind and a memory type may share a name).
    fn validate_parts(&self, definition: &Definition) -> Result<()> {
        let at = |path: String, reason: String| {
            Error::usage(format!("{path}: {reason}"))
                .with_details(json!({"path": path, "reason": reason}))
        };
        for (name, kind) in &definition.kinds {
            slug(name, "kind")?;
            if let Some(owner) = self.owner_of(name, Part::Kind) {
                return Err(duplicate("kind", name, owner));
            }
            description(&kind.description, &format!("kind `{name}`"))?;
        }
        let kind_known = |name: &str| {
            definition.kinds.contains_key(name) || self.owner_of(name, Part::Kind).is_some()
        };
        for (name, ty) in &definition.types {
            let path = format!("types.{name}");
            slug(name, "type")?;
            if let Some(owner) = self.owner_of(name, Part::MemoryType) {
                return Err(duplicate("type", name, owner));
            }
            description(&ty.description, &format!("type `{name}`"))?;
            if !kind_known(&ty.kind) {
                return Err(at(
                    format!("{path}.kind"),
                    format!(
                        "kind `{}` is not defined by this or another package",
                        ty.kind
                    ),
                ));
            }
            if ty.kind == "insight" {
                return Err(at(
                    format!("{path}.kind"),
                    "kind `insight` is reserved for consolidation".into(),
                ));
            }
            if !["record", "current", "event"].contains(&ty.behavior.as_str()) {
                return Err(at(
                    format!("{path}.behavior"),
                    format!(
                        "behavior `{}` must be record, current or event",
                        ty.behavior
                    ),
                ));
            }
            for (field, def) in &ty.fields {
                let path = format!("{path}.fields.{field}");
                slug(field, "field")?;
                validate_field(&path, def)?;
            }
            if let Some(limits) = &ty.limits {
                limits.validate(&format!("{path}.limits"), &ty.fields)?;
            }
            if let Some(expire) = &ty.expire {
                expire.validate(&format!("{path}.expire"), &ty.fields)?;
            }
            if let Some(forget) = &ty.forget {
                forget.validate(&format!("{path}.forget"))?;
            }
            if ty.behavior == "current" {
                if ty.identity.is_empty() {
                    return Err(at(
                        format!("{path}.identity"),
                        "a current type needs a nonempty identity".into(),
                    ));
                }
                let mut seen = BTreeSet::new();
                for component in &ty.identity {
                    let Some(def) = ty.fields.get(component) else {
                        return Err(at(
                            format!("{path}.identity"),
                            format!("identity names undeclared field `{component}`"),
                        ));
                    };
                    if !def.required {
                        return Err(at(
                            format!("{path}.identity"),
                            format!("identity field `{component}` must be required"),
                        ));
                    }
                    if !seen.insert(component) {
                        return Err(at(
                            format!("{path}.identity"),
                            format!("identity lists `{component}` twice"),
                        ));
                    }
                }
                if let Some(on_match) = &ty.on_match
                    && !["conflict", "patch"].contains(&on_match.as_str())
                {
                    return Err(at(
                        format!("{path}.on_match"),
                        format!("on_match `{on_match}` must be conflict or patch"),
                    ));
                }
            } else if !ty.identity.is_empty() || ty.on_match.is_some() {
                return Err(at(
                    path.clone(),
                    format!(
                        "only a current type may declare identity or on_match, not {}",
                        ty.behavior
                    ),
                ));
            }
            for (index, rule) in ty.derive.iter().enumerate() {
                let path = format!("{path}.derive[{index}]");
                let entity_field = |name: &str| {
                    ty.fields
                        .get(name)
                        .filter(|def| def.field_type == "entity")
                        .ok_or_else(|| {
                            at(
                                path.clone(),
                                format!("`{name}` is not an entity field of this type"),
                            )
                        })
                };
                let (from, to) = (entity_field(&rule.from)?, entity_field(&rule.to)?);
                if RESERVED_RELATIONS.contains(&rule.relation.as_str()) {
                    return Err(at(
                        path,
                        format!("relation `{}` is engine-managed", rule.relation),
                    ));
                }
                let relation = definition
                    .relations
                    .iter()
                    .find(|r| r.name == rule.relation)
                    .cloned()
                    .or_else(|| {
                        self.vocabularies
                            .iter()
                            .flat_map(|v| v.definition.relations.iter())
                            .find(|r| r.name == rule.relation)
                            .cloned()
                    });
                let Some(relation) = relation else {
                    return Err(at(
                        path,
                        format!("relation `{}` is not declared", rule.relation),
                    ));
                };
                let compatible = |ends: &[String], field: &FieldDef| {
                    ends.iter().any(|end| end == ENTITY)
                        || field.accepts.iter().any(|name| ends.contains(name))
                };
                if !compatible(&relation.from, from) || !compatible(&relation.to, to) {
                    return Err(at(
                        path,
                        format!(
                            "relation `{}` does not admit these field types",
                            rule.relation
                        ),
                    ));
                }
            }
        }
        let lookup = |name: &str| {
            definition.types.get(name).or_else(|| {
                self.vocabularies
                    .iter()
                    .find_map(|v| v.definition.types.get(name))
            })
        };
        for (name, view) in &definition.views {
            crate::views::name(name, "view")?;
            let path = format!("views.{name}");
            if view.get("lua").is_some() {
                crate::views::validate_program(&path, view)?;
            } else {
                let parsed = serde_json::from_value(view.clone())
                    .map_err(|error| at(path.clone(), format!("{error}")))?;
                crate::views::validate(&path, &parsed, &lookup)?;
            }
        }
        for (name, operation) in &definition.operations {
            crate::views::name(name, "operation")?;
            let path = format!("operations.{name}");
            if definition.views.contains_key(name) {
                return Err(at(path, "name already used by a view".into()));
            }
            crate::views::validate_program(&path, operation)?;
        }
        Ok(())
    }

    pub fn validate_type(&self, package: &str, ty: &TypeDef) -> Result<()> {
        slug(&ty.name, "type")?;
        if let Some(owner) = self.owner(&ty.name, false) {
            return Err(duplicate("type", &ty.name, owner));
        }
        description(&ty.description, &format!("type `{}`", ty.name))?;
        let rule = TypeRule::new(ty.clone(), package.to_owned())?;
        if ty.examples.len() > MAX_EXAMPLES {
            return Err(Error::usage(format!(
                "type `{}` has more than {MAX_EXAMPLES} examples",
                ty.name
            )));
        }
        for example in &ty.examples {
            if let Err(violation) = rule.resolve_key(example) {
                return Err(Error::usage(format!(
                    "example `{example}` of type `{}` breaks `{}`",
                    ty.name, violation.rule
                ))
                .with_details(
                    json!({"type": ty.name, "example": example, "rule": violation.rule}),
                ));
            }
        }
        Ok(())
    }

    pub fn validate_relation(
        &self,
        _vocabulary: &str,
        relation: &RelationDef,
        known: &dyn Fn(&str) -> bool,
    ) -> Result<()> {
        token(&relation.name, "relation")?;
        if RESERVED_RELATIONS.contains(&relation.name.as_str()) {
            return Err(Error::usage(format!(
                "relation `{}` is reserved",
                relation.name
            )));
        }
        if let Some(owner) = self.owner(&relation.name, true) {
            return Err(duplicate("relation", &relation.name, owner));
        }
        description(
            &relation.description,
            &format!("relation `{}`", relation.name),
        )?;
        for (side, ends) in [("from", &relation.from), ("to", &relation.to)] {
            if ends.is_empty() {
                return Err(Error::usage(format!(
                    "relation `{}` needs at least one `{side}` end",
                    relation.name
                )));
            }
            let mut seen = BTreeSet::new();
            for end in ends {
                if !seen.insert(end) {
                    return Err(Error::usage(format!(
                        "relation `{}` lists `{end}` twice in `{side}`",
                        relation.name
                    )));
                }
                if !known(end) {
                    return Err(Error::usage(format!(
                        "relation `{}` names unknown end `{end}`; use memory, entity or a defined type",
                        relation.name
                    )));
                }
            }
        }
        let mut seen = BTreeSet::new();
        for role in &relation.roles {
            token(role, "role")?;
            if !seen.insert(role) {
                return Err(Error::usage(format!(
                    "relation `{}` lists role `{role}` twice",
                    relation.name
                )));
            }
        }
        if let Some(inverse) = &relation.inverse {
            token(inverse, "inverse label")?;
        }
        Ok(())
    }

    /// Relations of other vocabularies that name one of `types` as an end.
    pub fn ends_using(
        &self,
        package: &str,
        types: &BTreeSet<&str>,
    ) -> Option<(String, String, String)> {
        self.vocabularies
            .iter()
            .filter(|v| v.definition.name != package)
            .flat_map(|v| v.definition.relations.iter().map(move |r| (v, r)))
            .find_map(|(v, r)| {
                r.from
                    .iter()
                    .chain(&r.to)
                    .find(|end| types.contains(end.as_str()))
                    .map(|end| (end.clone(), r.name.clone(), v.definition.name.clone()))
            })
    }

    /// Returns a copy with `definition` in place of (or added as) its package.
    pub fn with(&self, definition: Definition) -> Self {
        let mut copy = self.clone();
        match copy
            .vocabularies
            .iter_mut()
            .find(|v| v.definition.name == definition.name)
        {
            Some(stored) => stored.definition = definition,
            None => copy.vocabularies.push(Stored {
                definition,
                version: 1,
                created_at: None,
                updated_at: None,
                bindings: Vec::new(),
            }),
        }
        copy
    }

    /// Returns a copy without `definition`'s package.
    pub fn without(&self, name: &str) -> Self {
        let mut copy = self.clone();
        copy.vocabularies.retain(|v| v.definition.name != name);
        copy
    }
}

/// Which name category of a package a lookup concerns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Kind,
    MemoryType,
}

pub(crate) fn validate_field(path: &str, def: &FieldDef) -> Result<()> {
    let at = |reason: String| {
        Error::usage(format!("{path}: {reason}"))
            .with_details(json!({"path": path, "reason": reason}))
    };
    if let Some(text) = &def.description {
        description(text, "field")?;
    }
    match def.field_type.as_str() {
        "string" | "integer" | "number" | "boolean" | "date" | "datetime" => {
            if !def.values.is_empty() || !def.accepts.is_empty() {
                return Err(at(
                    "values and accepts apply to enum and entity fields only".into(),
                ));
            }
        }
        "enum" => {
            let unique = def.values.iter().collect::<BTreeSet<_>>();
            if def.values.is_empty() || unique.len() != def.values.len() || !def.accepts.is_empty()
            {
                return Err(at("an enum needs unique `values` and no `accepts`".into()));
            }
        }
        "entity" => {
            if def.accepts.is_empty() || !def.values.is_empty() {
                return Err(at("an entity field needs `accepts` and no `values`".into()));
            }
            for name in &def.accepts {
                slug(name, "accepted entity type")?;
            }
        }
        other => return Err(at(format!("unknown field type `{other}`"))),
    }
    if let Some(default) = &def.default {
        let probe = crate::typed::check_value(def, default);
        if probe.is_err() || def.field_type == "entity" {
            return Err(at("default does not match the field type".into()));
        }
    }
    Ok(())
}

pub fn core_is_built_in() -> Error {
    Error::usage("package `core` is built in and cannot be changed, bound or unbound")
}

fn duplicate(what: &str, name: &str, owner: &str) -> Error {
    Error::usage(format!(
        "{what} `{name}` already belongs to package `{owner}`"
    ))
    .with_details(json!({what: name, "package": owner}))
}

/// A type in effect, with its compiled pattern.
#[derive(Debug, Clone)]
pub struct TypeRule {
    pub def: TypeDef,
    pub package: String,
    regex: Option<Regex>,
}

impl TypeRule {
    pub fn new(def: TypeDef, package: String) -> Result<Self> {
        let regex = def.pattern.as_deref().map(compile).transpose()?;
        Ok(Self {
            def,
            package,
            regex,
        })
    }

    /// Applies the case rule and the pattern to a key, returning the canonical key.
    pub fn resolve_key(&self, key: &str) -> std::result::Result<String, Violation> {
        self.resolve_key_with(key, &|_, _| None)
    }

    /// As `resolve_key`, but a cased key that is an alias of the type (design D13) is replaced
    /// by its entity's canonical key before the pattern is checked.
    pub fn resolve_key_with(
        &self,
        key: &str,
        alias: &dyn Fn(&str, &str) -> Option<String>,
    ) -> std::result::Result<String, Violation> {
        let broken = |suggestion| Violation {
            rule: "entity_key_invalid",
            type_name: Some(self.def.name.clone()),
            package: Some(self.package.clone()),
            pattern: self.def.pattern.clone(),
            suggestion,
        };
        let total = self.def.name.chars().count() + 1 + key.chars().count();
        if key.is_empty()
            || key.chars().any(char::is_control)
            || key.trim() != key
            || total > MAX_ENTITY
        {
            return Err(broken(self.repair(key)));
        }
        let cased = self.def.case.apply(key);
        if let Some(canonical) = alias(&self.def.name, &cased) {
            return Ok(canonical);
        }
        if self
            .regex
            .as_ref()
            .is_some_and(|regex| !regex.is_match(&cased))
        {
            return Err(broken(self.repair(key)));
        }
        Ok(cased)
    }

    /// D5 rule 3: the key with the case rule applied and all whitespace removed, if it passes.
    fn repair(&self, key: &str) -> Option<String> {
        let repaired = self.def.case.apply(
            &key.chars()
                .filter(|c| !c.is_whitespace() && !c.is_control())
                .collect::<String>(),
        );
        let total = self.def.name.chars().count() + 1 + repaired.chars().count();
        if !repaired.is_empty()
            && total <= MAX_ENTITY
            && self
                .regex
                .as_ref()
                .is_none_or(|regex| regex.is_match(&repaired))
        {
            return Some(format!("{}:{repaired}", self.def.name));
        }
        // Recognize only a literal digit class with one exact width; never infer a
        // width from alternatives, ranges, examples, or entities in the store.
        let pattern = self.def.pattern.as_deref()?;
        let width = pattern
            .strip_prefix("^[0-9]{")
            .or_else(|| pattern.strip_prefix(r"^\d{"))?
            .strip_suffix("}$")?;
        if !width.bytes().all(|b| b.is_ascii_digit()) || key.is_empty() {
            return None;
        }
        let width = width.parse::<usize>().ok()?;
        let length = key.chars().count();
        if length >= width || width > MAX_ENTITY - self.def.name.chars().count() - 1 {
            return None;
        }
        let padded = format!("{}{key}", "0".repeat(width - length));
        self.regex
            .as_ref()?
            .is_match(&padded)
            .then(|| format!("{}:{padded}", self.def.name))
    }
}

/// A relation in effect.
#[derive(Debug, Clone)]
pub struct RelationRule {
    pub def: RelationDef,
    pub package: String,
}

/// One broken rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    pub rule: &'static str,
    pub type_name: Option<String>,
    pub package: Option<String>,
    pub pattern: Option<String>,
    pub suggestion: Option<String>,
}

impl Violation {
    fn new(rule: &'static str) -> Self {
        Self {
            rule,
            type_name: None,
            package: None,
            pattern: None,
            suggestion: None,
        }
    }
}

/// The rules in effect for one scope: a plain union, since names are unique (D6, D7).
#[derive(Debug, Clone, Default)]
pub struct Rules {
    pub types: BTreeMap<String, TypeRule>,
    pub relations: BTreeMap<String, RelationRule>,
}

impl Rules {
    fn new(vocabularies: Vec<&Stored>) -> Result<Self> {
        let mut rules = Self::default();
        for package in vocabularies {
            let name = &package.definition.name;
            for ty in &package.definition.entities {
                rules
                    .types
                    .insert(ty.name.clone(), TypeRule::new(ty.clone(), name.clone())?);
            }
            for relation in &package.definition.relations {
                rules.relations.insert(
                    relation.name.clone(),
                    RelationRule {
                        def: relation.clone(),
                        package: name.clone(),
                    },
                );
            }
        }
        Ok(rules)
    }

    /// Resolves an entity string to its canonical form (design D4, D5).
    pub fn resolve(&self, value: &str) -> std::result::Result<String, Violation> {
        self.resolve_with(value, &|_, _| None)
    }

    /// Resolves an entity string, replacing an alias (`alias(type, cased key)` returns the
    /// canonical key of its entity) by its entity's canonical key (design D4, D13).
    pub fn resolve_with(
        &self,
        value: &str,
        alias: &dyn Fn(&str, &str) -> Option<String>,
    ) -> std::result::Result<String, Violation> {
        let Some((ty, key)) = value
            .split_once(':')
            .filter(|(ty, _)| !ty.trim().is_empty())
        else {
            return Err(Violation::new("entity_untyped"));
        };
        let ty = ty.to_lowercase();
        let Some(rule) = self.types.get(&ty) else {
            let mut violation = Violation::new("entity_type_unknown");
            violation.type_name = Some(ty.clone());
            violation.suggestion = self.closest_type(&ty, key);
            return Err(violation);
        };
        rule.resolve_key_with(key, alias)
            .map(|key| format!("{ty}:{key}"))
    }

    /// D5 rule 2: a type in effect within edit distance 2 under which the key passes.
    fn closest_type(&self, ty: &str, key: &str) -> Option<String> {
        self.types
            .values()
            .filter_map(|rule| {
                let distance = edit_distance(ty, &rule.def.name);
                (distance <= 2).then_some((distance, rule))
            })
            .filter_map(|(distance, rule)| {
                rule.resolve_key(key)
                    .ok()
                    .map(|key| (distance, format!("{}:{key}", rule.def.name)))
            })
            .min()
            .map(|(_, form)| form)
    }

    /// Checks a stored relation's name, ends and role (design D9). Ends are `memory` or a type.
    pub fn check_relation(
        &self,
        relation: &str,
        from: &str,
        to: &str,
        role: &str,
    ) -> std::result::Result<(), Violation> {
        let Some(rule) = self.relations.get(relation) else {
            return Err(Violation::new("relation_unknown"));
        };
        let allowed = |ends: &[String], end: &str| {
            ends.iter()
                .any(|allowed| allowed == end || (allowed == ENTITY && end != MEMORY))
        };
        let with_rule = |name: &'static str| Violation {
            rule: name,
            type_name: None,
            package: Some(rule.package.clone()),
            pattern: None,
            suggestion: None,
        };
        if !allowed(&rule.def.from, from) || !allowed(&rule.def.to, to) {
            return Err(with_rule("relation_end_not_allowed"));
        }
        if !role.is_empty() && !rule.def.roles.iter().any(|r| r == role) {
            return Err(with_rule("relation_role_not_allowed"));
        }
        Ok(())
    }
}

fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut current = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            current.push(
                (previous[j] + usize::from(ca != *cb))
                    .min(previous[j + 1] + 1)
                    .min(current[j] + 1),
            );
        }
        previous = current;
    }
    previous[b.len()]
}

/// The JSON of a violation item, unset fields omitted.
pub fn violation_json(violation: &Violation) -> Value {
    let mut item = json!({"rule": violation.rule});
    if let Some(ty) = &violation.type_name {
        item["type"] = json!(ty);
    }
    if let Some(package) = &violation.package {
        item["package"] = json!(package);
    }
    if let Some(pattern) = &violation.pattern {
        item["pattern"] = json!(pattern);
    }
    if let Some(suggestion) = &violation.suggestion {
        item["suggestion"] = json!(suggestion);
    }
    item
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules() -> Rules {
        Rules::new(vec![&Stored {
            definition: core(),
            version: 1,
            created_at: None,
            updated_at: None,
            bindings: Vec::new(),
        }])
        .unwrap()
    }

    #[test]
    fn core_definition_is_valid() {
        let catalog = Catalog {
            vocabularies: Vec::new(),
        };
        let mut core = core();
        // The embedded data file holds seven kinds, seven entity types and twelve relations.
        assert_eq!(core.name, CORE);
        assert_eq!(core.kinds.len(), 7);
        assert_eq!(core.entities.len(), 7);
        assert_eq!(core.relations.len(), 12);
        assert_eq!(core.types.len(), 1);
        assert!(core.views.is_empty());
        core.name = "copy".into();
        // Reserved relations are core's own; every other part passes the user rules.
        core.relations
            .retain(|r| !RESERVED_RELATIONS.contains(&r.name.as_str()));
        catalog.validate(&core).unwrap();
    }

    #[test]
    fn resolver_follows_d4_and_d5() {
        let rules = rules();
        assert_eq!(rules.resolve("Person:Alex").unwrap(), "person:alex");
        assert_eq!(rules.resolve("Node1").unwrap_err().rule, "entity_untyped");
        let unknown = rules.resolve("thing:x").unwrap_err();
        assert_eq!(unknown.rule, "entity_type_unknown");
        assert_eq!(
            rules
                .resolve("hots:node1")
                .unwrap_err()
                .suggestion
                .as_deref(),
            Some("host:node1")
        );
        let broken = rules.resolve("person:Alex Smith").unwrap_err();
        assert_eq!(
            (broken.rule, broken.suggestion.as_deref()),
            ("entity_key_invalid", Some("person:alexsmith"))
        );
        assert_eq!(
            rules.resolve("person:").unwrap_err().rule,
            "entity_key_invalid"
        );
        assert_eq!(
            rules.resolve("event:2026-12-06-memi-rollout").unwrap(),
            "event:2026-12-06-memi-rollout"
        );
        assert_eq!(rules.resolve("place:de/berlin").unwrap(), "place:de/berlin");
    }

    #[test]
    fn patterns_must_be_anchored() {
        assert!(compile("[a-z]+").is_err());
        assert!(compile("^[a-z]+$").is_ok());
        assert!(compile(&format!("^{}$", "a".repeat(300))).is_err());
    }
}
