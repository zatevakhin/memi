//! `POST /ui/api/overview`: what a store holds and how its groups are connected. Every name
//! comes from the stored data; definitions stay in `catalog`.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    hash::Hash,
};

use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    ApiError, Ui,
    entities::{self, Entry},
    selected::{Selected, selection},
    title::{self, Untitled},
};
use crate::{
    error::{Error, Result},
    model,
    ops::read::Warning,
    retrieval::Privacy,
    server::{ScopePolicy, Server},
    store::{self, records::live_at_sql},
    vocab::Catalog,
};

/// Groups are never cut, so every one can be reached from a page. Pairs of topics grow faster than
/// the store, so only the strongest are listed, and with `topic` also all of that one.
const TOPIC_CONNECTIONS: usize = 100;
/// `entities` has the rest, in the same order.
const MEMBERS: usize = 8;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OverviewRequest {
    /// Scopes or patterns; empty means every allowed scope.
    #[serde(default)]
    scopes: Vec<String>,
    #[serde(default)]
    exclude_scopes: Vec<String>,
    privacy: Option<Privacy>,
    /// A topic whose pairs are all listed.
    topic: Option<String>,
}

#[derive(Serialize)]
pub(super) struct Overview {
    /// Live records in the selected scopes; every other count is about these.
    records: usize,
    scopes: List<ScopeCount>,
    kinds: List<KindCount>,
    record_types: List<RecordType>,
    entity_types: List<EntityType>,
    topics: List<TopicCount>,
    /// Connections between the record and entity types.
    connections: List<Connected>,
    /// Pairs of topics on the same record.
    topic_connections: List<TopicPair>,
    #[serde(skip_serializing_if = "Option::is_none")]
    warnings: Option<[Warning; 1]>,
}

#[derive(Serialize)]
struct List<T> {
    items: Vec<T>,
    /// Entries before the list was cut.
    total: usize,
}

impl<T> FromIterator<T> for List<T> {
    fn from_iter<I: IntoIterator<Item = T>>(items: I) -> Self {
        let items: Vec<T> = items.into_iter().collect();
        Self {
            total: items.len(),
            items,
        }
    }
}

#[derive(Serialize)]
struct ScopeCount {
    scope: String,
    records: usize,
}

#[derive(Serialize)]
struct KindCount {
    kind: String,
    records: usize,
}

/// The records of one type or, without a `type`, the untyped records of one kind.
#[derive(Serialize)]
struct RecordType {
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    type_name: Option<String>,
    kind: String,
    records: usize,
    /// The one entity field that is the type's whole identity: each record stands for that
    /// entity in its scope.
    #[serde(skip_serializing_if = "Option::is_none")]
    identity_field: Option<String>,
    members: Vec<Member>,
}

#[derive(Serialize)]
struct EntityType {
    #[serde(rename = "type")]
    type_name: String,
    entities: usize,
    /// Live records that mention an entity of the type.
    records: usize,
    members: Vec<Member>,
}

#[derive(Serialize)]
struct Member {
    id: String,
    /// The `type:key` of an entity.
    #[serde(skip_serializing_if = "Option::is_none")]
    key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scope: Option<String>,
    label: String,
    #[serde(flatten)]
    untitled: Untitled,
    /// Records and entities it is directly connected to.
    connections: usize,
    /// Records mention the entity and none of them is live.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    past: bool,
}

#[derive(Serialize)]
struct TopicCount {
    topic: String,
    records: usize,
}

#[derive(Serialize)]
struct TopicPair {
    topics: [String; 2],
    records: usize,
}

/// A group of the overview. Names are unique only within a variant: a kind, a type and an
/// entity type may share one.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
enum Group {
    /// Untyped records of a kind.
    Kind(String),
    Type(String),
    EntityType(String),
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(tag = "via", content = "name", rename_all = "snake_case")]
enum Via {
    /// An entity field of the record.
    Field(String),
    /// A stored relation.
    Relation(String),
    /// A relation derived from the fields of a typed record.
    Derived(String),
    /// The record names the entity and nothing else connects them.
    Mention,
}

#[derive(Serialize)]
struct Connected {
    from: Group,
    to: Group,
    #[serde(flatten)]
    via: Via,
    /// Distinct connected pairs.
    count: usize,
}

pub(super) async fn read(
    State(ui): State<Ui>,
    body: std::result::Result<Json<OverviewRequest>, JsonRejection>,
) -> std::result::Result<Json<Overview>, ApiError> {
    let Json(request) = body.map_err(|_| Error::usage("invalid overview parameters"))?;
    let server = ui.server()?;
    Ok(Json(ui.bounded(&server, run(&server, request)).await?))
}

async fn run(server: &Server, request: OverviewRequest) -> Result<Overview> {
    let reader = super::excluding(server, &request.exclude_scopes).await?;
    let server = reader.as_ref().unwrap_or(server);
    let selection = selection(server, &request.scopes)?
        .with_privacy(request.privacy.unwrap_or(server.default_privacy));
    let every = request.scopes.is_empty() || request.scopes == ["*"];
    let policy = server.policy.clone();
    let now = model::timestamp(model::now());
    server
        .store
        .read(move |conn| {
            let tx = conn.unchecked_transaction()?;
            let eligible = selection.eligible(&tx)?;
            let policy = policy.intersect_literals(&eligible.names);
            let selected = Selected::from_names(&tx, &eligible.names, &policy)?;
            let mut answer = overview(
                &tx,
                &selected,
                every,
                &policy,
                &now,
                request.topic.as_deref(),
            )?;
            answer.warnings = eligible.warning().map(|warning| [warning]);
            Ok(answer)
        })
        .await
}

/// The live records and the visible entities. Both are nodes of one graph: a record's node is
/// its index, an entity's its index after all records.
struct Nodes {
    /// Row IDs and public IDs of the records, newest first.
    records: Vec<(i64, String)>,
    entities: Vec<Entry>,
    /// The group of each node, an index into `groups`.
    group: Vec<usize>,
    groups: Vec<Group>,
    /// The type and fields of each typed record.
    fields: Vec<(usize, String, String)>,
}

impl Nodes {
    /// Calls `each` with the group, scope ID and kind of every record.
    fn read(
        conn: &Connection,
        selected: &Selected,
        every: bool,
        now: &str,
        mut each: impl FnMut(usize, i64, String),
    ) -> Result<Self> {
        let mut groups = Interned::new();
        let mut nodes = Self {
            records: Vec::new(),
            entities: entities::visible(conn, selected, every, now)?,
            group: Vec::new(),
            groups: Vec::new(),
            fields: Vec::new(),
        };
        let mut statement = conn.prepare_cached(concat!(
            "SELECT m.id,m.public_id,m.scope_id,m.kind,m.type,
                CASE WHEN m.type IS NOT NULL THEN m.fields_json END FROM memories m
            WHERE ",
            live_at_sql!("m", "?2"),
            " AND m.scope_id IN (SELECT value FROM json_each(?1))
            ORDER BY m.created_at DESC,m.public_id DESC",
        ))?;
        let mut rows = statement.query(params![selected.ids, now])?;
        while let Some(row) = rows.next()? {
            let kind: String = row.get(3)?;
            let group = groups.add(match row.get::<_, Option<String>>(4)? {
                Some(name) => {
                    let fields = (nodes.records.len(), name.clone(), row.get(5)?);
                    nodes.fields.push(fields);
                    Group::Type(name)
                }
                None => Group::Kind(kind.clone()),
            });
            each(group, row.get(2)?, kind);
            nodes.records.push((row.get(0)?, row.get(1)?));
            nodes.group.push(group);
        }
        for entity in &nodes.entities {
            let group = groups.add(Group::EntityType(entity.type_name.clone()));
            nodes.group.push(group);
        }
        nodes.groups = groups.items;
        Ok(nodes)
    }

    fn entity(&self, node: usize) -> Option<&Entry> {
        node.checked_sub(self.records.len())
            .map(|n| &self.entities[n])
    }

    /// Every node with how many others it is connected to, the most connected first. Entities
    /// that only records of the past mention come after all others; ties keep the node order.
    fn by_connections(&self, links: &[Link]) -> Vec<(usize, usize)> {
        let pairs: HashSet<Pair> = links
            .iter()
            .filter(|(from, to, _)| from != to)
            .map(|(from, to, _)| (*from.min(to), *from.max(to)))
            .collect();
        let mut nodes: Vec<_> = (0..self.group.len()).map(|node| (node, 0)).collect();
        for (a, b) in pairs {
            nodes[a].1 += 1;
            nodes[b].1 += 1;
        }
        nodes.sort_by_key(|(node, connections)| {
            let past = self.entity(*node).is_some_and(Entry::is_past);
            (past, Reverse(*connections))
        });
        nodes
    }
}

/// The visible entities in the order and with the numbers of the members in the overview.
pub(super) fn entities(
    conn: &Connection,
    selected: &Selected,
    every: bool,
    policy: &ScopePolicy,
    now: &str,
) -> Result<Vec<Entry>> {
    let nodes = Nodes::read(conn, selected, every, now, |_, _, _| {})?;
    let catalog = Catalog::load(conn)?.discoverable(policy);
    let (links, _) = links(conn, selected, now, &nodes, &catalog)?;
    let order = nodes.by_connections(&links);
    let offset = nodes.records.len();
    let mut entities: Vec<_> = nodes.entities.into_iter().map(Some).collect();
    Ok(order
        .into_iter()
        .filter_map(|(node, connections)| {
            let mut entity = entities[node.checked_sub(offset)?].take()?;
            entity.connections = Some(connections);
            Some(entity)
        })
        .collect())
}

/// Distinct names in the order they were first seen.
struct Interned<T> {
    index: HashMap<T, usize>,
    items: Vec<T>,
}

impl<T: Clone + Eq + Hash> Interned<T> {
    fn new() -> Self {
        Self {
            index: HashMap::new(),
            items: Vec::new(),
        }
    }

    fn add(&mut self, item: T) -> usize {
        *self.index.entry(item).or_insert_with_key(|item| {
            self.items.push(item.clone());
            self.items.len() - 1
        })
    }
}

/// Orders by count, largest first, then by name.
fn ranked<K: Ord>(counts: impl IntoIterator<Item = (K, usize)>) -> Vec<(K, usize)> {
    let mut counts: Vec<_> = counts.into_iter().collect();
    counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    counts
}

fn overview(
    conn: &Connection,
    selected: &Selected,
    every: bool,
    policy: &ScopePolicy,
    now: &str,
    topic: Option<&str>,
) -> Result<Overview> {
    let mut scopes: BTreeMap<i64, usize> = BTreeMap::new();
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    let mut kinds_of: HashMap<usize, BTreeMap<String, usize>> = HashMap::new();
    let nodes = Nodes::read(conn, selected, every, now, |group, scope, kind| {
        *scopes.entry(scope).or_default() += 1;
        *kinds.entry(kind.clone()).or_default() += 1;
        *kinds_of.entry(group).or_default().entry(kind).or_default() += 1;
    })?;

    let catalog = Catalog::load(conn)?.discoverable(policy);
    let (links, mentions) = links(conn, selected, now, &nodes, &catalog)?;
    let mut members = members(conn, &nodes, &links)?;

    let mut sizes = vec![0; nodes.groups.len()];
    for &group in &nodes.group {
        sizes[group] += 1;
    }
    let mut mentioned: HashMap<usize, usize> = HashMap::new();
    let mentions: HashSet<_> = mentions
        .into_iter()
        .map(|(record, entity)| (record, nodes.group[entity]))
        .collect();
    for (_, group) in mentions {
        *mentioned.entry(group).or_default() += 1;
    }
    let mut record_types = Vec::new();
    let mut entity_types = Vec::new();
    for (group, records) in ranked(
        nodes
            .groups
            .iter()
            .enumerate()
            .map(|(n, g)| ((g, n), sizes[n])),
    ) {
        let (group, index) = group;
        let (type_name, kind) = match group {
            Group::EntityType(name) => {
                entity_types.push((index, name.clone(), records));
                continue;
            }
            Group::Type(name) => {
                let used = ranked(kinds_of.remove(&index).unwrap_or_default());
                (Some(name.clone()), used[0].0.clone())
            }
            Group::Kind(kind) => (None, kind.clone()),
        };
        record_types.push(RecordType {
            identity_field: type_name
                .as_deref()
                .and_then(|name| identity_field(&catalog, name)),
            type_name,
            kind,
            records,
            members: members.remove(&index).unwrap_or_default(),
        });
    }
    let entity_types = entity_types
        .into_iter()
        .map(|(index, type_name, entities)| EntityType {
            type_name,
            entities,
            records: mentioned.get(&index).copied().unwrap_or(0),
            members: members.remove(&index).unwrap_or_default(),
        })
        .collect();

    let mut counts: HashMap<(usize, usize, &Via), usize> = HashMap::new();
    for (from, to, via) in &links {
        *counts
            .entry((nodes.group[*from], nodes.group[*to], via))
            .or_default() += 1;
    }
    let connections = ranked(
        counts
            .into_iter()
            .map(|((from, to, via), n)| ((&nodes.groups[from], &nodes.groups[to], via), n)),
    )
    .into_iter()
    .map(|((from, to, via), count)| Connected {
        from: from.clone(),
        to: to.clone(),
        via: via.clone(),
        count,
    })
    .collect();
    let (topics, topic_connections) = topics(conn, &nodes, topic)?;
    Ok(Overview {
        records: nodes.records.len(),
        scopes: ranked(
            scopes
                .into_iter()
                .map(|(id, n)| (selected.names[&id].clone(), n)),
        )
        .into_iter()
        .map(|(scope, records)| ScopeCount { scope, records })
        .collect(),
        kinds: ranked(kinds)
            .into_iter()
            .map(|(kind, records)| KindCount { kind, records })
            .collect(),
        record_types: record_types.into_iter().collect(),
        entity_types,
        topics,
        connections,
        topic_connections,
        warnings: None,
    })
}

/// The field that says which entity a record of this type stands for. A field that accepts several
/// entity types leaves open which of them the type is, so such a type stands for none.
fn identity_field(catalog: &Catalog, name: &str) -> Option<String> {
    let ty = catalog
        .vocabularies
        .iter()
        .find_map(|stored| stored.definition.types.get(name))?;
    let [field] = ty.identity.as_slice() else {
        return None;
    };
    let def = ty.fields.get(field)?;
    (def.field_type == "entity" && def.accepts.len() == 1).then(|| field.clone())
}

type Pair = (usize, usize);
type Link = (usize, usize, Via);

/// Every distinct link between two nodes, and every (record, entity) mention.
fn links(
    conn: &Connection,
    selected: &Selected,
    now: &str,
    nodes: &Nodes,
    catalog: &Catalog,
) -> Result<(Vec<Link>, Vec<Pair>)> {
    let offset = nodes.records.len();
    let entity_nodes = || (offset..).zip(&nodes.entities);
    let entity_by_key: HashMap<&str, usize> = entity_nodes()
        .map(|(node, entity)| (entity.key.as_str(), node))
        .collect();
    let entity_by_row: HashMap<i64, usize> = entity_nodes()
        .map(|(node, entity)| (entity.rowid, node))
        .collect();
    let record_by_row: HashMap<i64, usize> = (0..)
        .zip(&nodes.records)
        .map(|(node, (rowid, _))| (*rowid, node))
        .collect();
    let node_by_id: HashMap<(&str, &str), usize> = (0..)
        .zip(&nodes.records)
        .map(|(node, (_, id))| (("memory", id.as_str()), node))
        .chain(entity_nodes().map(|(node, entity)| (("entity", entity.id.as_str()), node)))
        .collect();
    let mut links = Vec::new();

    let entity_fields: HashMap<&str, HashSet<&str>> = catalog
        .vocabularies
        .iter()
        .flat_map(|stored| &stored.definition.types)
        .map(|(name, ty)| {
            let fields = ty
                .fields
                .iter()
                .filter(|(_, def)| def.field_type == "entity");
            (
                name.as_str(),
                fields.map(|(name, _)| name.as_str()).collect(),
            )
        })
        .collect();
    let aliases = store::entities::aliases(conn)?;
    for (record, type_name, values) in &nodes.fields {
        let Some(declared) = entity_fields.get(type_name.as_str()) else {
            continue;
        };
        let values: BTreeMap<String, Value> = serde_json::from_str(values).unwrap_or_default();
        for (field, value) in values {
            let Some(key) = value.as_str().filter(|_| declared.contains(field.as_str())) else {
                continue;
            };
            let entity = entity_by_key.get(key).or_else(|| {
                // An alias added after the write: the field keeps the string it was given.
                let (ty, alias) = key.split_once(':')?;
                let canonical = aliases.get(&(ty.to_owned(), alias.to_owned()))?;
                entity_by_key.get(format!("{ty}:{canonical}").as_str())
            });
            if let Some(&entity) = entity {
                links.push((*record, entity, Via::Field(field)));
            }
        }
    }

    // A relation counts when both ends are nodes: a record outside the selected scopes or not
    // live has none, so nothing about it shows.
    let mut statement = conn.prepare_cached(
        "SELECT from_kind,from_id,to_kind,to_id,relation FROM relations
        WHERE scope_id IN (SELECT value FROM json_each(?1))",
    )?;
    let mut rows = statement.query([&selected.ids])?;
    while let Some(row) = rows.next()? {
        let node = |kind: usize, id: usize| -> Result<Option<usize>> {
            let end = (row.get_ref(kind)?.as_str(), row.get_ref(id)?.as_str());
            Ok(match end {
                (Ok(kind), Ok(id)) => node_by_id.get(&(kind, id)).copied(),
                _ => None,
            })
        };
        if let (Some(from), Some(to)) = (node(0, 1)?, node(2, 3)?) {
            links.push((from, to, Via::Relation(row.get(4)?)));
        }
    }

    let mut statement = conn.prepare_cached(concat!(
        "SELECT DISTINCT p.from_entity,p.to_entity,p.relation FROM memory_projections p
        JOIN memories m ON m.id=p.memory_id
        WHERE ",
        live_at_sql!("m", "?2"),
        " AND m.scope_id IN (SELECT value FROM json_each(?1))",
    ))?;
    let mut rows = statement.query(params![selected.ids, now])?;
    while let Some(row) = rows.next()? {
        let ends = (
            entity_by_row.get(&row.get(0)?),
            entity_by_row.get(&row.get(1)?),
        );
        if let (Some(&from), Some(&to)) = ends {
            links.push((from, to, Via::Derived(row.get(2)?)));
        }
    }

    let connected: HashSet<Pair> = links
        .iter()
        .map(|(from, to, _)| (*from.min(to), *from.max(to)))
        .collect();
    let mut mentions = Vec::new();
    let mut statement = conn.prepare_cached("SELECT memory_id,entity_id FROM memory_entities")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let ends = (
            record_by_row.get(&row.get(0)?),
            entity_by_row.get(&row.get(1)?),
        );
        if let (Some(&record), Some(&entity)) = ends {
            mentions.push((record, entity));
            if !connected.contains(&(record, entity)) {
                links.push((record, entity, Via::Mention));
            }
        }
    }
    links.sort_unstable();
    links.dedup();
    Ok((links, mentions))
}

/// The first nodes of each group in the order of `by_connections`.
fn members(
    conn: &Connection,
    nodes: &Nodes,
    links: &[Link],
) -> Result<HashMap<usize, Vec<Member>>> {
    let mut summary = conn.prepare_cached(&format!(
        "SELECT m.summary,s.name,{} FROM memories m JOIN scopes s ON s.id=m.scope_id WHERE m.id=?1",
        title::COLUMNS
    ))?;
    let mut members: HashMap<usize, Vec<Member>> = HashMap::new();
    for (node, connections) in nodes.by_connections(links) {
        let group = members.entry(nodes.group[node]).or_default();
        if group.len() == MEMBERS {
            continue;
        }
        group.push(match nodes.entity(node) {
            None => {
                let (rowid, id) = &nodes.records[node];
                let mut rows = summary.query([rowid])?;
                let row = rows.next()?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
                Member {
                    id: id.clone(),
                    key: None,
                    scope: Some(row.get(1)?),
                    label: model::default_summary(&row.get::<_, String>(0)?),
                    untitled: Untitled::read(row, 2)?,
                    connections,
                    past: false,
                }
            }
            Some(entity) => Member {
                id: entity.id.clone(),
                key: Some(entity.key.clone()),
                scope: None,
                label: entity.name.clone().unwrap_or_else(|| entity.key.clone()),
                untitled: Untitled::default(),
                connections,
                past: entity.is_past(),
            },
        });
    }
    Ok(members)
}

/// Every topic, and how many records the pairs of them share: the strongest pairs, and all of
/// `chosen`. Spellings that the `topics` filter treats alike are one topic, shown in its most
/// used spelling.
fn topics(
    conn: &Connection,
    nodes: &Nodes,
    chosen: Option<&str>,
) -> Result<(List<TopicCount>, List<TopicPair>)> {
    let live: HashSet<i64> = nodes.records.iter().map(|(rowid, _)| *rowid).collect();
    let mut spellings: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    let mut of_record: HashMap<i64, BTreeSet<String>> = HashMap::new();
    let mut statement = conn.prepare_cached(
        "SELECT memory_id,normalized,value FROM memory_terms WHERE field='topic'",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let record = row.get(0)?;
        if live.contains(&record) {
            let topic: String = row.get(1)?;
            let spelling = spellings.entry(topic.clone()).or_default();
            *spelling.entry(row.get(2)?).or_default() += 1;
            of_record.entry(record).or_default().insert(topic);
        }
    }
    let names: HashMap<String, String> = spellings
        .into_iter()
        .map(|(topic, spellings)| (topic, ranked(spellings).remove(0).0))
        .collect();
    let mut records: HashMap<&str, usize> = HashMap::new();
    let mut shared: HashMap<(&str, &str), usize> = HashMap::new();
    for topics in of_record.values() {
        for (n, a) in topics.iter().enumerate() {
            *records.entry(&names[a]).or_default() += 1;
            for b in topics.iter().skip(n + 1) {
                *shared.entry((&names[a], &names[b])).or_default() += 1;
            }
        }
    }
    // The larger topic of a pair comes first.
    let pairs = ranked(shared.into_iter().map(|((a, b), n)| {
        let place = |topic| (Reverse(records[topic]), topic);
        (if place(a) <= place(b) { [a, b] } else { [b, a] }, n)
    }));
    let pairs = List {
        total: pairs.len(),
        items: pairs
            .into_iter()
            .enumerate()
            .filter(|(n, (topics, _))| {
                *n < TOPIC_CONNECTIONS || chosen.is_some_and(|topic| topics.contains(&topic))
            })
            .map(|(_, (topics, records))| TopicPair {
                topics: topics.map(str::to_owned),
                records,
            })
            .collect(),
    };
    let topics = ranked(records)
        .into_iter()
        .map(|(topic, records)| TopicCount {
            topic: topic.to_owned(),
            records,
        })
        .collect();
    Ok((topics, pairs))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn connections_name_groups_by_what_they_are() {
        let connected = Connected {
            from: Group::Type("event".into()),
            to: Group::EntityType("event".into()),
            via: Via::Field("subject".into()),
            count: 2,
        };
        assert_eq!(
            json!(connected),
            json!({"from":{"type":"event"},"to":{"entity_type":"event"},"via":"field","name":"subject","count":2})
        );
        let mention = json!(Via::Mention);
        assert_eq!(mention, json!({"via":"mention"}));
    }
}
