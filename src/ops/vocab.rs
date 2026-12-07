//! Vocabulary operations: the Agent reads `vocab.show|list|check` (tool `memory_vocab`) and the
//! Admin changes `vocab.apply|add_type|add_relation|bind|unbind` (tool `memory_vocab_admin`)
//! (design D7, D9, D10, D14, D16, D19).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rusqlite::{Connection, Transaction, params};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Metadata, Operation, Toolset, changes::write_meta, read::read_meta};
use crate::{
    error::{Error, Result},
    model,
    server::{ScopePolicy, Server},
    store::events::Outbox,
    vocab::{self, CORE, CaseRule, Catalog, Definition, RelationDef, Rules, TypeDef},
};

const fn admin_meta(method: &'static str, cli_path: &'static [&'static str]) -> Metadata {
    Metadata {
        toolset: Toolset::Admin,
        ..write_meta(method, cli_path, "memory_vocab_admin", true)
    }
}

// ─── Reads ───────────────────────────────────────────────────────────────────

#[derive(Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct VocabShowRequest {
    /// Literal scope whose rules in effect to show; omit for the default scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    /// Show this vocabulary's definition instead of the rules for a scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct VocabularyRef {
    pub name: String,
    pub version: i64,
    pub bindings: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct TypeView {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vocabulary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    pub case: CaseRule,
    pub description: String,
    pub examples: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct RelationView {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vocabulary: Option<String>,
    pub from: Vec<String>,
    pub to: Vec<String>,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inverse: Option<String>,
    pub roles: Vec<String>,
}

/// Rules in effect for `scope`, or one vocabulary's definition when `name` was given.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct VocabShowResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vocabularies: Option<Vec<VocabularyRef>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bindings: Option<Vec<String>>,
    pub types: Vec<TypeView>,
    pub relations: Vec<RelationView>,
}

impl Operation for VocabShowRequest {
    type Output = VocabShowResult;
    const META: Metadata = read_meta("vocab.show", &["vocab", "show"], "memory_vocab");
}

#[derive(Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct VocabListRequest {}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct VocabularySummary {
    pub name: String,
    pub description: String,
    pub version: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    pub bindings: Vec<String>,
    pub types: usize,
    pub relations: usize,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct VocabListResult {
    pub vocabularies: Vec<VocabularySummary>,
}

impl Operation for VocabListRequest {
    type Output = VocabListResult;
    const META: Metadata = read_meta("vocab.list", &["vocab", "list"], "memory_vocab");
}

#[derive(Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct VocabCheckRequest {
    /// Scopes or patterns (`*`, `prefix*`) to check; omit for every allowed scope.
    #[serde(default)]
    pub scopes: Vec<String>,
    /// Check as if this vocabulary were also bound to the selected scopes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Maximum items to return, 1 to 1000 (default 100).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// A stored entity string or relation that breaks the rules of its scope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CheckItem {
    /// `entity` or `relation`.
    pub kind: String,
    pub scope: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    pub value: String,
    pub rule: String,
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub type_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vocabulary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
}

impl CheckItem {
    /// What the item is about and the rule it breaks: narrowing compares these (design D10),
    /// so an item that breaks a different rule after the change (for example a non-canonical
    /// string that a new pattern makes invalid) counts as breaking.
    fn subject(&self) -> String {
        json!([
            self.kind,
            self.memory,
            self.index,
            self.from,
            self.to,
            self.role,
            self.value,
            self.rule
        ])
        .to_string()
    }
}

#[derive(Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct VocabCheckResult {
    pub total: usize,
    pub counts: BTreeMap<String, usize>,
    pub items: Vec<CheckItem>,
}

impl Operation for VocabCheckRequest {
    type Output = VocabCheckResult;
    const META: Metadata = read_meta("vocab.check", &["vocab", "check"], "memory_vocab");
}

pub(crate) async fn show(server: &Server, request: VocabShowRequest) -> Result<VocabShowResult> {
    let scope = match (&request.name, request.scope) {
        (Some(_), Some(_)) => return Err(Error::usage("give either a vocabulary name or a scope")),
        (Some(_), None) => None,
        (None, scope) => Some(scope.unwrap_or_else(|| server.default_scope.clone())),
    };
    if let Some(scope) = &scope {
        model::validate_scope(scope)?;
        if model::is_scope_pattern(scope) {
            return Err(Error::usage(
                "vocab show takes a literal scope, not a pattern",
            ));
        }
        server.policy.check(scope)?;
    }
    let name = request.name;
    let policy = server.policy.clone();
    server
        .store
        .read(move |conn| {
            let catalog = Catalog::load(conn)?.visible(&policy);
            if let Some(name) = name {
                let stored = catalog.get(&name).ok_or_else(|| not_found(&name))?;
                let definition = &stored.definition;
                return Ok(VocabShowResult {
                    scope: None,
                    vocabularies: None,
                    name: Some(definition.name.clone()),
                    description: Some(definition.description.clone()),
                    version: Some(stored.version),
                    updated_at: stored.updated_at.clone(),
                    bindings: Some(stored.bindings.clone()),
                    types: definition
                        .types
                        .iter()
                        .map(|t| type_view(t, None))
                        .collect(),
                    relations: definition
                        .relations
                        .iter()
                        .map(|r| relation_view(r, None))
                        .collect(),
                });
            }
            let scope = scope.expect("scope chosen when no name is given");
            let in_effect = catalog.in_effect(&scope, None);
            let mut types = Vec::new();
            let mut relations = Vec::new();
            for stored in &in_effect {
                let vocabulary = Some(stored.definition.name.clone());
                types.extend(
                    stored
                        .definition
                        .types
                        .iter()
                        .map(|t| type_view(t, vocabulary.clone())),
                );
                relations.extend(
                    stored
                        .definition
                        .relations
                        .iter()
                        .map(|r| relation_view(r, vocabulary.clone())),
                );
            }
            types.sort_by(|a, b| a.name.cmp(&b.name));
            relations.sort_by(|a, b| a.name.cmp(&b.name));
            Ok(VocabShowResult {
                scope: Some(scope),
                vocabularies: Some(
                    in_effect
                        .iter()
                        .map(|stored| VocabularyRef {
                            name: stored.definition.name.clone(),
                            version: stored.version,
                            bindings: stored.bindings.clone(),
                        })
                        .collect(),
                ),
                name: None,
                description: None,
                version: None,
                updated_at: None,
                bindings: None,
                types,
                relations,
            })
        })
        .await
}

fn type_view(ty: &TypeDef, vocabulary: Option<String>) -> TypeView {
    TypeView {
        name: ty.name.clone(),
        vocabulary,
        pattern: ty.pattern.clone(),
        case: ty.case,
        description: ty.description.clone(),
        examples: ty.examples.clone(),
    }
}

fn relation_view(relation: &RelationDef, vocabulary: Option<String>) -> RelationView {
    RelationView {
        name: relation.name.clone(),
        vocabulary,
        from: relation.from.clone(),
        to: relation.to.clone(),
        description: relation.description.clone(),
        inverse: relation.inverse.clone(),
        roles: relation.roles.clone(),
    }
}

pub(crate) async fn list(server: &Server, _: VocabListRequest) -> Result<VocabListResult> {
    let policy = server.policy.clone();
    server
        .store
        .read(move |conn| {
            let catalog = Catalog::load(conn)?.visible(&policy);
            Ok(VocabListResult {
                vocabularies: catalog
                    .vocabularies
                    .into_iter()
                    .map(|stored| VocabularySummary {
                        types: stored.definition.types.len(),
                        relations: stored.definition.relations.len(),
                        name: stored.definition.name,
                        description: stored.definition.description,
                        version: stored.version,
                        updated_at: stored.updated_at,
                        bindings: stored.bindings,
                    })
                    .collect(),
            })
        })
        .await
}

pub(crate) async fn check(server: &Server, request: VocabCheckRequest) -> Result<VocabCheckResult> {
    let limit = request.limit.unwrap_or(100) as usize;
    if !(1..=1000).contains(&limit) {
        return Err(Error::usage("limit must be from 1 to 1000"));
    }
    for pattern in &request.scopes {
        model::validate_scope_pattern(pattern)?;
    }
    let policy = server.policy.clone();
    server
        .store
        .read(move |conn| {
            let catalog = Catalog::load(conn)?;
            if let Some(name) = &request.name
                && catalog.get(name).is_none()
            {
                return Err(not_found(name));
            }
            let selected = |scope: &str| {
                policy.allows(scope)
                    && (request.scopes.is_empty()
                        || request
                            .scopes
                            .iter()
                            .any(|pattern| model::scope_matches(pattern, scope)))
            };
            let mut items = collect(conn, &catalog, request.name.as_deref(), &selected, &policy)?;
            // D5 rule 1, as on writes: an untyped string matching one visible entity suggests it.
            let mut matches = HashMap::<String, Option<String>>::new();
            for item in &mut items {
                if item.kind == "entity" && item.rule == "entity_untyped" {
                    let value = item.value.trim();
                    if !matches.contains_key(value) {
                        let mut found =
                            crate::store::entities::untyped_matches(conn, value, &policy)?;
                        let one = (found.len() == 1).then(|| found.remove(0));
                        matches.insert(value.to_owned(), one);
                    }
                    item.suggestion = matches[value].clone();
                }
            }
            Ok(summarize(items, limit))
        })
        .await
}

fn summarize(items: Vec<CheckItem>, limit: usize) -> VocabCheckResult {
    let mut counts = BTreeMap::new();
    for item in &items {
        *counts.entry(item.rule.clone()).or_insert(0) += 1;
    }
    VocabCheckResult {
        total: items.len(),
        counts,
        items: items.into_iter().take(limit).collect(),
    }
}

/// The resolver over stored data (design D9): every entity string of a memory that is not
/// forgotten and every relation, in the scopes `selected` accepts, checked against the rules in
/// effect for its scope (plus `extra` as if bound there).
fn collect(
    conn: &Connection,
    catalog: &Catalog,
    extra: Option<&str>,
    selected: &dyn Fn(&str) -> bool,
    policy: &ScopePolicy,
) -> Result<Vec<CheckItem>> {
    let mut cache = HashMap::<String, Rules>::new();
    let mut rules = |scope: &str| -> Result<Rules> {
        if let Some(rules) = cache.get(scope) {
            return Ok(rules.clone());
        }
        let rules = catalog.rules(scope, extra)?;
        cache.insert(scope.to_owned(), rules.clone());
        Ok(rules)
    };
    let aliases = crate::store::entities::aliases(conn)?;
    let alias = |ty: &str, key: &str| aliases.get(&(ty.to_owned(), key.to_owned())).cloned();
    let mut items = Vec::new();
    let mut memories = conn.prepare(
        "SELECT m.public_id,s.name,m.entities_json FROM memories m JOIN scopes s ON s.id=m.scope_id
        WHERE m.status<>'forgotten' AND m.entities_json<>'[]' ORDER BY s.name,m.public_id",
    )?;
    let rows = memories
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, scope, entities) in rows {
        if !selected(&scope) {
            continue;
        }
        let entities: Vec<String> = serde_json::from_str(&entities)
            .map_err(|_| Error::new("store_unavailable", "invalid stored entities"))?;
        let rules = rules(&scope)?;
        for (index, value) in entities.into_iter().enumerate() {
            let violation = match rules.resolve_with(&value, &alias) {
                Ok(canonical) if canonical == value => continue,
                Ok(canonical) => vocab::Violation {
                    rule: "entity_not_canonical",
                    type_name: canonical.split_once(':').map(|(ty, _)| ty.to_owned()),
                    vocabulary: canonical
                        .split_once(':')
                        .and_then(|(ty, _)| rules.types.get(ty))
                        .map(|rule| rule.vocabulary.clone()),
                    pattern: None,
                    suggestion: Some(canonical),
                },
                Err(violation) => violation,
            };
            items.push(CheckItem {
                kind: "entity".into(),
                scope: scope.clone(),
                memory: Some(id.clone()),
                index: Some(index),
                from: None,
                to: None,
                role: None,
                value,
                rule: violation.rule.into(),
                type_name: violation.type_name,
                vocabulary: violation.vocabulary,
                pattern: violation.pattern,
                suggestion: violation.suggestion,
            });
        }
    }
    let mut relations = conn.prepare(
        "SELECT r.from_kind,r.from_id,r.to_kind,r.to_id,r.relation,r.role,s.name,
            fm.status,fs.name,tm.status,ts.name,fe.type,te.type
        FROM relations r JOIN scopes s ON s.id=r.scope_id
        LEFT JOIN memories fm ON r.from_kind='memory' AND fm.public_id=r.from_id
        LEFT JOIN scopes fs ON fs.id=fm.scope_id
        LEFT JOIN memories tm ON r.to_kind='memory' AND tm.public_id=r.to_id
        LEFT JOIN scopes ts ON ts.id=tm.scope_id
        LEFT JOIN entities fe ON r.from_kind='entity' AND fe.public_id=r.from_id
        LEFT JOIN entities te ON r.to_kind='entity' AND te.public_id=r.to_id
        ORDER BY s.name,r.from_id,r.to_id,r.relation,r.role",
    )?;
    let rows = relations
        .query_map([], |r| {
            Ok((
                [
                    r.get::<_, String>(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ],
                [
                    r.get::<_, Option<String>>(7)?,
                    r.get(8)?,
                    r.get(9)?,
                    r.get(10)?,
                    r.get(11)?,
                    r.get(12)?,
                ],
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (
        [from_kind, from, to_kind, to, relation, role, scope],
        [
            from_status,
            from_scope,
            to_status,
            to_scope,
            from_type,
            to_type,
        ],
    ) in rows
    {
        // D15: the relation's scope and every memory end that still exists must be allowed.
        let hidden = |scope: &Option<String>| scope.as_deref().is_some_and(|s| !policy.allows(s));
        if !selected(&scope)
            || hidden(&from_scope)
            || hidden(&to_scope)
            || from_status.as_deref() == Some("forgotten")
            || to_status.as_deref() == Some("forgotten")
        {
            continue;
        }
        let end = |kind: &str, ty: Option<String>| {
            if kind == "memory" {
                vocab::MEMORY.to_owned()
            } else {
                ty.unwrap_or_else(|| vocab::ENTITY.to_owned())
            }
        };
        let rules = rules(&scope)?;
        if let Err(violation) = rules.check_relation(
            &relation,
            &end(&from_kind, from_type),
            &end(&to_kind, to_type),
            &role,
        ) {
            items.push(CheckItem {
                kind: "relation".into(),
                scope,
                memory: None,
                index: None,
                from: Some(from),
                to: Some(to),
                role: (!role.is_empty()).then_some(role),
                value: relation,
                rule: violation.rule.into(),
                type_name: None,
                vocabulary: violation.vocabulary,
                pattern: None,
                suggestion: None,
            });
        }
    }
    Ok(items)
}

/// Design D10: a narrowing applies only if no stored item breaks that did not break before.
fn narrowing(tx: &Transaction<'_>, before: &Catalog, after: &Catalog) -> Result<()> {
    let everything = |_: &str| true;
    let unrestricted = ScopePolicy::unrestricted();
    let old = collect(tx, before, None, &everything, &unrestricted)?
        .into_iter()
        .map(|item| item.subject())
        .collect::<BTreeSet<_>>();
    let breaking = collect(tx, after, None, &everything, &unrestricted)?
        .into_iter()
        .filter(|item| !old.contains(&item.subject()))
        .collect::<Vec<_>>();
    if breaking.is_empty() {
        return Ok(());
    }
    let total = breaking.len();
    Err(Error::new(
        "invalid_state",
        format!(
            "the change would break {total} stored item(s); fix them first (see `memi vocab check`)"
        ),
    )
    .with_details(
        json!({"total": total, "violations": breaking.into_iter().take(100).collect::<Vec<_>>()}),
    ))
}

// ─── Changes ─────────────────────────────────────────────────────────────────

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct VocabApplyRequest {
    /// The vocabulary definition; it replaces the stored one (a missing type is a removal).
    pub definition: Definition,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct VocabAddTypeRequest {
    /// Vocabulary that receives the type.
    pub vocabulary: String,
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

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct VocabAddRelationRequest {
    /// Vocabulary that receives the relation.
    pub vocabulary: String,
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
    /// Optional closed list of roles.
    #[serde(default)]
    pub roles: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct VocabBindRequest {
    /// Vocabulary to bind.
    pub vocabulary: String,
    /// Exact scope, `*`, or `prefix*`.
    pub pattern: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct VocabUnbindRequest {
    /// Vocabulary to unbind.
    pub vocabulary: String,
    /// The bound pattern to remove.
    pub pattern: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct VocabChangeResult {
    pub vocabulary: String,
    pub version: i64,
    pub changed: bool,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct VocabBindResult {
    pub vocabulary: String,
    pub pattern: String,
    pub version: i64,
    pub changed: bool,
}

impl Operation for VocabApplyRequest {
    type Output = VocabChangeResult;
    const META: Metadata = admin_meta("vocab.apply", &["vocab", "apply"]);
}

impl Operation for VocabAddTypeRequest {
    type Output = VocabChangeResult;
    const META: Metadata = admin_meta("vocab.add_type", &["vocab", "add-type"]);
}

impl Operation for VocabAddRelationRequest {
    type Output = VocabChangeResult;
    const META: Metadata = admin_meta("vocab.add_relation", &["vocab", "add-relation"]);
}

impl Operation for VocabBindRequest {
    type Output = VocabBindResult;
    const META: Metadata = admin_meta("vocab.bind", &["vocab", "bind"]);
}

impl Operation for VocabUnbindRequest {
    type Output = VocabBindResult;
    const META: Metadata = admin_meta("vocab.unbind", &["vocab", "unbind"]);
}

fn not_found(name: &str) -> Error {
    Error::new("not_found", format!("vocabulary `{name}` does not exist"))
}

/// Design D10: vocabulary changes act on the whole store, so they need an unrestricted policy.
fn unrestricted(server: &Server) -> Result<()> {
    if server.policy.restricted() {
        return Err(Error::new(
            "permission_denied",
            "vocabulary changes need a session whose scope policy allows every scope",
        ));
    }
    Ok(())
}

pub(crate) fn record(
    tx: &Transaction<'_>,
    outbox: &mut Outbox,
    now: &str,
    vocabulary: &str,
    version: i64,
    action: &str,
    detail: Value,
) -> Result<()> {
    tx.execute(
        "INSERT INTO vocab_changes (vocabulary,seq,version,action,detail_json,at)
        VALUES (?1,(SELECT COALESCE(max(seq),0)+1 FROM vocab_changes WHERE vocabulary=?1),?2,?3,?4,?5)",
        params![vocabulary, version, action, detail.to_string(), now],
    )?;
    // D16: no scope, no definitions; only the name, the version and the action.
    outbox.append(
        tx,
        now,
        "vocabulary.changed",
        None,
        Vec::new(),
        json!({"vocabulary": vocabulary, "version": version, "action": action}),
    )
}

pub(crate) fn insert_type(
    tx: &Transaction<'_>,
    vocabulary: &str,
    ty: &TypeDef,
    added_in: i64,
) -> Result<()> {
    tx.execute(
        "INSERT INTO vocab_types (name,vocabulary,pattern,case_rule,description,examples_json,added_in)
        VALUES (?1,?2,?3,?4,?5,?6,?7)",
        params![ty.name, vocabulary, ty.pattern, ty.case.as_str(), ty.description, json!(ty.examples).to_string(), added_in],
    )?;
    Ok(())
}

pub(crate) fn insert_relation(
    tx: &Transaction<'_>,
    vocabulary: &str,
    relation: &RelationDef,
    added_in: i64,
) -> Result<()> {
    tx.execute(
        "INSERT INTO vocab_relations (name,vocabulary,from_json,to_json,roles_json,inverse,description,added_in)
        VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
        params![
            relation.name,
            vocabulary,
            json!(relation.from).to_string(),
            json!(relation.to).to_string(),
            json!(relation.roles).to_string(),
            relation.inverse,
            relation.description,
            added_in
        ],
    )?;
    Ok(())
}

fn bump(tx: &Transaction<'_>, vocabulary: &str, now: &str) -> Result<i64> {
    Ok(tx.query_row(
        "UPDATE vocabularies SET version=version+1,updated_at=?2 WHERE name=?1 RETURNING version",
        params![vocabulary, now],
        |r| r.get(0),
    )?)
}

pub(crate) async fn apply(
    server: &Server,
    request: VocabApplyRequest,
) -> Result<VocabChangeResult> {
    unrestricted(server)?;
    let definition = request.definition.normalized();
    if definition.name == CORE {
        return Err(vocab::core_is_built_in());
    }
    let now = model::timestamp(model::now());
    server
        .store
        .write(move |tx, outbox| {
            let catalog = Catalog::load(tx)?;
            let name = definition.name.clone();
            let existing = catalog.get(&name).cloned();
            if let Some(stored) = &existing
                && stored.definition == definition
            {
                return Ok(VocabChangeResult { vocabulary: name, version: stored.version, changed: false });
            }
            catalog.without(&name).validate(&definition)?;
            let version = if let Some(stored) = &existing {
                let kept = definition.types.iter().map(|t| t.name.as_str()).collect::<BTreeSet<_>>();
                let removed = stored
                    .definition
                    .types
                    .iter()
                    .map(|t| t.name.as_str())
                    .filter(|name| !kept.contains(name))
                    .collect::<BTreeSet<_>>();
                if let Some((ty, relation, owner)) = catalog.ends_using(&name, &removed) {
                    return Err(Error::usage(format!(
                        "type `{ty}` cannot be removed: relation `{relation}` of vocabulary `{owner}` names it as an end"
                    )));
                }
                narrowing(tx, &catalog, &catalog.with(definition.clone()))?;
                let added = |table: &str| -> Result<HashMap<String, i64>> {
                    let mut statement = tx.prepare(&format!("SELECT name,added_in FROM {table} WHERE vocabulary=?1"))?;
                    Ok(statement
                        .query_map([&name], |r| Ok((r.get(0)?, r.get(1)?)))?
                        .collect::<rusqlite::Result<_>>()?)
                };
                let (types, relations) = (added("vocab_types")?, added("vocab_relations")?);
                tx.execute("DELETE FROM vocab_types WHERE vocabulary=?1", [&name])?;
                tx.execute("DELETE FROM vocab_relations WHERE vocabulary=?1", [&name])?;
                tx.execute("UPDATE vocabularies SET description=?2 WHERE name=?1", params![name, definition.description])?;
                let version = bump(tx, &name, &now)?;
                for ty in &definition.types {
                    insert_type(tx, &name, ty, types.get(&ty.name).copied().unwrap_or(version))?;
                }
                for relation in &definition.relations {
                    insert_relation(tx, &name, relation, relations.get(&relation.name).copied().unwrap_or(version))?;
                }
                version
            } else {
                tx.execute(
                    "INSERT INTO vocabularies (name,description,version,created_at,updated_at) VALUES (?1,?2,1,?3,?3)",
                    params![name, definition.description, now],
                )?;
                for ty in &definition.types {
                    insert_type(tx, &name, ty, 1)?;
                }
                for relation in &definition.relations {
                    insert_relation(tx, &name, relation, 1)?;
                }
                1
            };
            record(tx, outbox, &now, &name, version, "apply", json!(definition))?;
            crate::store::entities::reindex(tx)?;
            Ok(VocabChangeResult { vocabulary: name, version, changed: true })
        })
        .await
}

fn existing(catalog: &Catalog, vocabulary: &str) -> Result<vocab::Stored> {
    if vocabulary == CORE {
        return Err(vocab::core_is_built_in());
    }
    catalog
        .get(vocabulary)
        .cloned()
        .ok_or_else(|| not_found(vocabulary))
}

pub(crate) async fn add_type(
    server: &Server,
    request: VocabAddTypeRequest,
) -> Result<VocabChangeResult> {
    unrestricted(server)?;
    if request.vocabulary == CORE {
        return Err(vocab::core_is_built_in());
    }
    let now = model::timestamp(model::now());
    let ty = TypeDef {
        name: request.name,
        pattern: request.pattern,
        case: request.case,
        description: request.description,
        examples: request.examples,
    };
    let vocabulary = request.vocabulary;
    server
        .store
        .write(move |tx, outbox| {
            let catalog = Catalog::load(tx)?;
            let stored = existing(&catalog, &vocabulary)?;
            if let Some(current) = stored.definition.types.iter().find(|t| t.name == ty.name) {
                if *current == ty {
                    return Ok(VocabChangeResult {
                        vocabulary,
                        version: stored.version,
                        changed: false,
                    });
                }
                return Err(Error::new(
                    "conflict",
                    format!("type `{}` exists with a different definition", ty.name),
                )
                .with_details(json!({"stored": current})));
            }
            catalog.validate_type(&vocabulary, &ty)?;
            let version = bump(tx, &vocabulary, &now)?;
            insert_type(tx, &vocabulary, &ty, version)?;
            crate::store::entities::reindex(tx)?;
            record(
                tx,
                outbox,
                &now,
                &vocabulary,
                version,
                "add_type",
                json!(ty),
            )?;
            Ok(VocabChangeResult {
                vocabulary,
                version,
                changed: true,
            })
        })
        .await
}

pub(crate) async fn add_relation(
    server: &Server,
    request: VocabAddRelationRequest,
) -> Result<VocabChangeResult> {
    unrestricted(server)?;
    if request.vocabulary == CORE {
        return Err(vocab::core_is_built_in());
    }
    let now = model::timestamp(model::now());
    let relation = RelationDef {
        name: request.name,
        from: request.from,
        to: request.to,
        description: request.description,
        inverse: request.inverse,
        roles: request.roles,
    };
    let vocabulary = request.vocabulary;
    server
        .store
        .write(move |tx, outbox| {
            let catalog = Catalog::load(tx)?;
            let stored = existing(&catalog, &vocabulary)?;
            if let Some(current) = stored
                .definition
                .relations
                .iter()
                .find(|r| r.name == relation.name)
            {
                if *current == relation {
                    return Ok(VocabChangeResult {
                        vocabulary,
                        version: stored.version,
                        changed: false,
                    });
                }
                return Err(Error::new(
                    "conflict",
                    format!(
                        "relation `{}` exists with a different definition",
                        relation.name
                    ),
                )
                .with_details(json!({"stored": current})));
            }
            let known = |name: &str| {
                name == vocab::MEMORY
                    || name == vocab::ENTITY
                    || catalog.owner(name, false).is_some()
            };
            catalog.validate_relation(&vocabulary, &relation, &known)?;
            let version = bump(tx, &vocabulary, &now)?;
            insert_relation(tx, &vocabulary, &relation, version)?;
            record(
                tx,
                outbox,
                &now,
                &vocabulary,
                version,
                "add_relation",
                json!(relation),
            )?;
            Ok(VocabChangeResult {
                vocabulary,
                version,
                changed: true,
            })
        })
        .await
}

pub(crate) async fn bind(
    server: &Server,
    request: VocabBindRequest,
    add: bool,
) -> Result<VocabBindResult> {
    unrestricted(server)?;
    if request.vocabulary == CORE {
        return Err(vocab::core_is_built_in());
    }
    model::validate_scope_pattern(&request.pattern)?;
    let now = model::timestamp(model::now());
    let VocabBindRequest {
        vocabulary,
        pattern,
    } = request;
    server
        .store
        .write(move |tx, outbox| {
            let catalog = Catalog::load(tx)?;
            let stored = existing(&catalog, &vocabulary)?;
            let bound = stored.bindings.contains(&pattern);
            let result = |changed| VocabBindResult {
                vocabulary: vocabulary.clone(),
                pattern: pattern.clone(),
                version: stored.version,
                changed,
            };
            if bound == add {
                return Ok(result(false));
            }
            if add {
                tx.execute(
                    "INSERT INTO vocab_bindings (vocabulary,pattern,created_at) VALUES (?1,?2,?3)",
                    params![vocabulary, pattern, now],
                )?;
            } else {
                let mut after = catalog.clone();
                if let Some(entry) = after
                    .vocabularies
                    .iter_mut()
                    .find(|v| v.definition.name == vocabulary)
                {
                    entry.bindings.retain(|p| *p != pattern);
                }
                narrowing(tx, &catalog, &after)?;
                tx.execute(
                    "DELETE FROM vocab_bindings WHERE vocabulary=?1 AND pattern=?2",
                    params![vocabulary, pattern],
                )?;
            }
            crate::store::entities::reindex(tx)?;
            let action = if add { "bind" } else { "unbind" };
            record(
                tx,
                outbox,
                &now,
                &vocabulary,
                stored.version,
                action,
                json!({"pattern": pattern}),
            )?;
            Ok(result(true))
        })
        .await
}
