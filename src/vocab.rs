//! Vocabularies: entity types and relation types, the built-in `core`, bindings to scope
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

/// The built-in vocabulary's name.
pub const CORE: &str = "core";
/// Relations no vocabulary may define: written by supersede, consolidate and import, or derived.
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

/// A vocabulary definition: the file `memi vocab apply` reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    /// Vocabulary name: lowercase letter, then lowercase letters, digits or `_`, at most 32 characters.
    pub name: String,
    /// What the vocabulary is for, at most 500 characters.
    pub description: String,
    /// Entity types the vocabulary defines.
    #[serde(default)]
    pub types: Vec<TypeDef>,
    /// Relation types the vocabulary defines.
    #[serde(default)]
    pub relations: Vec<RelationDef>,
}

impl Definition {
    /// Sorts types and relations by name, so that equal definitions compare equal.
    pub fn normalized(mut self) -> Self {
        self.types.sort_by(|a, b| a.name.cmp(&b.name));
        self.relations.sort_by(|a, b| a.name.cmp(&b.name));
        self
    }
}

fn slug(name: &str, what: &str) -> Result<()> {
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

/// The built-in core vocabulary (design D6). It applies to every scope and is never stored.
pub fn core() -> Definition {
    let slug = "^[a-z0-9][a-z0-9._-]*$";
    let ty = |name: &str, pattern: &str, description: &str, example: &str| TypeDef {
        name: name.into(),
        pattern: Some(pattern.into()),
        case: CaseRule::Lower,
        description: description.into(),
        examples: vec![example.into()],
    };
    let list = |items: &[&str]| {
        items
            .iter()
            .map(|item| (*item).to_owned())
            .collect::<Vec<_>>()
    };
    let rel = |name: &str, from: &[&str], to: &[&str], description: &str| RelationDef {
        name: name.into(),
        from: list(from),
        to: list(to),
        description: description.into(),
        inverse: None,
        roles: Vec::new(),
    };
    Definition {
        name: CORE.into(),
        description: "Built-in generic types and relations; applies to every scope".into(),
        types: vec![
            ty("device", slug, "A device", "laptop-1"),
            ty(
                "event",
                "^[0-9]{4}-[0-9]{2}-[0-9]{2}(-[a-z0-9][a-z0-9._-]*)?$",
                "An event: a date with an optional slug",
                "2026-01-02-launch",
            ),
            ty("host", slug, "A host", "node1"),
            ty("org", slug, "An organization", "acme"),
            ty("person", slug, "A person", "alex"),
            ty(
                "place",
                "^[a-z0-9][a-z0-9._/-]*$",
                "A place; nested places use `/`",
                "de/berlin",
            ),
            ty("project", slug, "A project", "demo"),
        ],
        relations: vec![
            rel(
                "about",
                &[MEMORY],
                &[ENTITY],
                "The memory is about the thing (stronger than a mention)",
            ),
            rel(
                "contradicts",
                &[MEMORY],
                &[MEMORY],
                "The source contradicts the target",
            ),
            rel(
                "depends_on",
                &[MEMORY, ENTITY],
                &[MEMORY, ENTITY],
                "The source depends on, is blocked by or waits for the target",
            ),
            rel(
                "derived_from",
                &[MEMORY],
                &[MEMORY],
                "Reserved: the insight was consolidated from the source memory",
            ),
            rel(
                "elaborates",
                &[MEMORY],
                &[MEMORY],
                "The source adds detail to the target",
            ),
            rel(
                "happened_at",
                &[MEMORY, "event"],
                &["place"],
                "The source happened at the place",
            ),
            rel(
                "located_at",
                &[ENTITY],
                &["place", "host"],
                "The thing is located at the place or host",
            ),
            rel(
                "member_of",
                &[ENTITY],
                &["org", "project"],
                "The thing is a member of the organization or project",
            ),
            rel(
                "owned_by",
                &[ENTITY],
                &["person", "org"],
                "The thing is owned by the person or organization",
            ),
            rel(
                "part_of",
                &[ENTITY],
                &[ENTITY],
                "The thing is part of the target thing",
            ),
            rel(
                "related",
                &[MEMORY, ENTITY],
                &[MEMORY, ENTITY],
                "The ends are related",
            ),
            rel(
                "supersedes",
                &[MEMORY],
                &[MEMORY],
                "Reserved: the memory replaces the target",
            ),
        ],
    }
}

/// A vocabulary with its stored state.
#[derive(Debug, Clone)]
pub struct Stored {
    pub definition: Definition,
    pub version: i64,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    pub bindings: Vec<String>,
}

/// Every vocabulary in the store, core first, with their bindings.
#[derive(Debug, Clone)]
pub struct Catalog {
    pub vocabularies: Vec<Stored>,
}

impl Catalog {
    pub fn load(conn: &Connection) -> Result<Self> {
        let mut vocabularies = vec![Stored {
            definition: core(),
            version: 1,
            created_at: None,
            updated_at: None,
            bindings: Vec::new(),
        }];
        let mut statement = conn.prepare_cached(
            "SELECT name,description,version,created_at,updated_at FROM vocabularies ORDER BY name",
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
            "SELECT name,pattern,case_rule,description,examples_json FROM vocab_types WHERE vocabulary=?1 ORDER BY name",
        )?;
        let mut relations = conn.prepare_cached(
            "SELECT name,from_json,to_json,roles_json,inverse,description FROM vocab_relations WHERE vocabulary=?1 ORDER BY name",
        )?;
        let mut bindings = conn.prepare_cached(
            "SELECT pattern FROM vocab_bindings WHERE vocabulary=?1 ORDER BY pattern",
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
            vocabularies.push(Stored {
                definition: Definition {
                    name,
                    description,
                    types,
                    relations,
                },
                version,
                created_at: Some(created_at),
                updated_at: Some(updated_at),
                bindings: bound,
            });
        }
        Ok(Self { vocabularies })
    }

    /// Keeps only the bindings that can match a scope the policy allows (design D15): a
    /// binding to a disallowed scope or prefix would name it. The rules in effect for an
    /// allowed scope are unchanged, since every binding matching it is kept.
    pub(crate) fn visible(mut self, policy: &crate::server::ScopePolicy) -> Self {
        for stored in &mut self.vocabularies {
            stored.bindings.retain(|pattern| policy.may_match(pattern));
        }
        self
    }

    pub fn get(&self, name: &str) -> Option<&Stored> {
        self.vocabularies.iter().find(|v| v.definition.name == name)
    }

    /// The vocabulary that owns a type or relation name.
    pub fn owner(&self, name: &str, relation: bool) -> Option<&str> {
        self.vocabularies.iter().find_map(|v| {
            let found = if relation {
                v.definition.relations.iter().any(|r| r.name == name)
            } else {
                v.definition.types.iter().any(|t| t.name == name)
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
        slug(&definition.name, "vocabulary")?;
        if definition.name == CORE {
            return Err(core_is_built_in());
        }
        description(
            &definition.description,
            &format!("vocabulary `{}`", definition.name),
        )?;
        let mut types = BTreeSet::new();
        for ty in &definition.types {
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
        Ok(())
    }

    pub fn validate_type(&self, vocabulary: &str, ty: &TypeDef) -> Result<()> {
        slug(&ty.name, "type")?;
        if let Some(owner) = self.owner(&ty.name, false) {
            return Err(duplicate("type", &ty.name, owner));
        }
        description(&ty.description, &format!("type `{}`", ty.name))?;
        let rule = TypeRule::new(ty.clone(), vocabulary.to_owned())?;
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
        vocabulary: &str,
        types: &BTreeSet<&str>,
    ) -> Option<(String, String, String)> {
        self.vocabularies
            .iter()
            .filter(|v| v.definition.name != vocabulary)
            .flat_map(|v| v.definition.relations.iter().map(move |r| (v, r)))
            .find_map(|(v, r)| {
                r.from
                    .iter()
                    .chain(&r.to)
                    .find(|end| types.contains(end.as_str()))
                    .map(|end| (end.clone(), r.name.clone(), v.definition.name.clone()))
            })
    }

    /// Returns a copy with `definition` in place of (or added as) its vocabulary.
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

    /// Returns a copy without `definition`'s vocabulary.
    pub fn without(&self, name: &str) -> Self {
        let mut copy = self.clone();
        copy.vocabularies.retain(|v| v.definition.name != name);
        copy
    }
}

pub fn core_is_built_in() -> Error {
    Error::usage("vocabulary `core` is built in and cannot be changed, bound or unbound")
}

fn duplicate(what: &str, name: &str, owner: &str) -> Error {
    Error::usage(format!(
        "{what} `{name}` already belongs to vocabulary `{owner}`"
    ))
    .with_details(json!({what: name, "vocabulary": owner}))
}

/// A type in effect, with its compiled pattern.
#[derive(Debug, Clone)]
pub struct TypeRule {
    pub def: TypeDef,
    pub vocabulary: String,
    regex: Option<Regex>,
}

impl TypeRule {
    pub fn new(def: TypeDef, vocabulary: String) -> Result<Self> {
        let regex = def.pattern.as_deref().map(compile).transpose()?;
        Ok(Self {
            def,
            vocabulary,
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
            vocabulary: Some(self.vocabulary.clone()),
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
    pub vocabulary: String,
}

/// One broken rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    pub rule: &'static str,
    pub type_name: Option<String>,
    pub vocabulary: Option<String>,
    pub pattern: Option<String>,
    pub suggestion: Option<String>,
}

impl Violation {
    fn new(rule: &'static str) -> Self {
        Self {
            rule,
            type_name: None,
            vocabulary: None,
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
        for vocabulary in vocabularies {
            let name = &vocabulary.definition.name;
            for ty in &vocabulary.definition.types {
                rules
                    .types
                    .insert(ty.name.clone(), TypeRule::new(ty.clone(), name.clone())?);
            }
            for relation in &vocabulary.definition.relations {
                rules.relations.insert(
                    relation.name.clone(),
                    RelationRule {
                        def: relation.clone(),
                        vocabulary: name.clone(),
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
            vocabulary: Some(rule.vocabulary.clone()),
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
    if let Some(vocabulary) = &violation.vocabulary {
        item["vocabulary"] = json!(vocabulary);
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
