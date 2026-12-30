//! OKF is a client-side publication, not a second backup format.
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use serde_json::{Value, json};

use crate::{
    error::{Error, Result},
    retrieval::Privacy,
};

mod files;

#[derive(Default)]
pub(super) struct Bundle {
    memories: BTreeMap<String, Value>,
    entities: BTreeMap<String, Value>,
    relations: Vec<Value>,
    at: String,
    level: Option<Privacy>,
    custom_reference: bool,
    counts: BTreeMap<String, usize>,
}

fn text<'a>(item: &'a Value, field: &str) -> &'a str {
    item[field].as_str().unwrap_or_default()
}

fn strings(value: &Value) -> impl Iterator<Item = &str> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

pub(super) fn publication_refused(level: Privacy) -> Error {
    Error::usage(format!(
        "OKF is a public copy without privacy enforcement; publishing this scope requires explicit --privacy {}",
        level.as_str(),
    ))
}

impl Bundle {
    pub(super) fn check(&self, result: &Value, ceiling: Privacy) -> Result<Privacy> {
        if self.counts.get("header") != Some(&1)
            || self.counts.get("scope") != Some(&1)
            || chrono::DateTime::parse_from_rfc3339(&self.at).is_err()
            || [
                ("memory", "memories"),
                ("entity", "entities"),
                ("package", "packages"),
                ("relation", "relations"),
                ("version", "versions"),
                ("scope", "scopes"),
                ("binding", "bindings"),
                ("saved_view", "saved_views"),
            ]
            .iter()
            .any(|&(item, total)| result[total] != *self.counts.get(item).unwrap_or(&0))
        {
            return Err(Error::new("protocol_mismatch", "incomplete export stream"));
        }
        let level = self.level.ok_or_else(|| {
            Error::new(
                "protocol_mismatch",
                "export did not confirm the requested scope and its privacy",
            )
        })?;
        if level > ceiling {
            return Err(publication_refused(level));
        }
        Ok(level)
    }

    pub(super) fn record(&mut self, scope: &str, item: Value) {
        let ty = text(&item, "type");
        *self.counts.entry(ty.into()).or_default() += 1;
        match ty {
            "header"
                if item["format"] == "memi-export"
                    && item["version"] == crate::ops::transfer::FORMAT_VERSION =>
            {
                self.at = text(&item, "exported_at").into()
            }
            "scope" if item["name"] == scope => {
                self.level = item["privacy"].as_str().and_then(Privacy::parse);
            }
            "memory" if item["scope"] == scope && item["state"] == "live" => {
                self.memories.insert(text(&item, "id").into(), item);
            }
            "entity" => {
                self.entities.insert(text(&item, "key").into(), item);
            }
            "relation" if item["scope"] == scope => self.relations.push(item),
            "package" => {
                self.custom_reference |= item["definition"]["types"].get("reference").is_some()
            }
            _ => {}
        }
    }
}

struct Page {
    id: String,
    title: String,
    path: String,
    body: String,
    links: BTreeSet<(String, String)>,
}

type Pages = BTreeMap<String, (String, String)>; // path -> (stable identity, contents)

fn slug(s: &str, limit: usize) -> String {
    let mut result = String::new();
    for word in s
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
    {
        if result.len() + word.len() + usize::from(!result.is_empty()) > limit {
            break;
        }
        if !result.is_empty() {
            result.push('-');
        }
        result.push_str(&word.to_ascii_lowercase());
    }
    if matches!(result.as_str(), "" | "index" | "log") {
        "page".into()
    } else {
        result
    }
}

fn title(source: &str) -> (String, Option<&str>) {
    let line = source.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= 80 {
        return (line, None);
    }
    let words = line
        .split(' ')
        .scan(0, |len, word| {
            *len += word.chars().count() + 1;
            (*len <= 80).then_some(word)
        })
        .collect::<Vec<_>>();
    let short = if words.is_empty() {
        "Untitled".into()
    } else {
        words.join(" ")
    };
    (format!("{short}\u{2026}"), Some(source))
}

fn yaml(value: &str) -> String {
    json!(value).to_string()
}

fn escape(value: &str) -> String {
    let mut result = String::new();
    for c in value.chars() {
        match c {
            '\r' => (),
            '\n' => result.push_str("<br>"),
            c => {
                if c.is_ascii_punctuation() {
                    result.push('\\');
                }
                result.push(c);
            }
        }
    }
    result
}

fn display(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned)
}

fn is_web(s: &str) -> bool {
    let Some((scheme, rest)) = s.split_once("://") else {
        return false;
    };
    (scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
        && !rest.starts_with('/')
        && !s
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '\\'))
        && reqwest::Url::parse(s).is_ok_and(|url| url.has_host())
}

fn page_body(
    kind: &str,
    title: &str,
    desc: Option<&str>,
    date: &str,
    tags: &Value,
    resource: &str,
) -> String {
    let mut page = format!("---\ntype: {}\ntitle: {}\n", yaml(kind), yaml(title));
    if let Some(desc) = desc {
        let _ = writeln!(page, "description: {}", yaml(desc));
    }
    if is_web(resource) {
        let _ = writeln!(page, "resource: {}", yaml(resource));
    }
    if tags.as_array().is_some_and(|tags| !tags.is_empty()) {
        let _ = writeln!(page, "tags: {tags}");
    }
    let _ = writeln!(page, "---\n\n# {}\n", escape(title));
    if let Some(day) = date.get(..10) {
        let _ = writeln!(page, "Recorded: {day}\n");
    }
    page
}

fn link(here: &str, target: &str, label: &str) -> String {
    let (parent, _) = here.rsplit_once('/').unwrap_or(("", here));
    let parent = parent
        .split('/')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    let target = target.split('/').collect::<Vec<_>>();
    let common = parent
        .iter()
        .zip(&target)
        .take_while(|(a, b)| a == b)
        .count();
    format!(
        "[{}]({}{})",
        escape(label),
        "../".repeat(parent.len() - common),
        target[common..].join("/")
    )
}

fn current(relation: &Value, at: &str) -> bool {
    let time = |key| {
        let value = text(relation, key);
        chrono::DateTime::parse_from_rfc3339(value)
            .map(|time| time.timestamp())
            .ok()
            .or_else(|| {
                chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d")
                    .ok()?
                    .and_hms_opt(0, 0, 0)
                    .map(|time| time.and_utc().timestamp())
            })
    };
    let Ok(at) = chrono::DateTime::parse_from_rfc3339(at) else {
        return false;
    };
    time("since").is_none_or(|since| since <= at.timestamp())
        && time("until").is_none_or(|until| at.timestamp() < until)
}

fn render(scope: &str, bundle: Bundle, old: &BTreeMap<String, String>) -> Result<Pages> {
    let mut used: BTreeSet<String> = old.values().cloned().collect();
    let mut path =
        |group: &str, kind: &str, title: &str, id: &str, public_id: &str| -> Result<String> {
            if let Some(path) = old.get(id) {
                return Ok(path.clone());
            }
            let folder = format!("{group}/{}", slug(kind, 48));
            let base = slug(title, 56);
            let normal = format!("{folder}/{base}.md");
            if used.insert(normal.clone()) {
                return Ok(normal);
            }
            let hex = uuid::Uuid::parse_str(public_id)
                .map_err(|_| Error::new("protocol_mismatch", "publication record has no valid ID"))?
                .simple()
                .to_string();
            for suffix in [&hex[24..], &hex[..]] {
                let candidate = format!("{folder}/{base}-{suffix}.md");
                if used.insert(candidate.clone()) {
                    return Ok(candidate);
                }
            }
            Err(Error::new(
                "conflict",
                "cannot allocate a unique publication path",
            ))
        };
    let mut pages = BTreeMap::new();
    let mut mentions: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for (id, memory) in &bundle.memories {
        let kind = memory["memory_type"]
            .as_str()
            .unwrap_or_else(|| text(memory, "kind"));
        let fields = memory["fields"].as_object();
        let prose = text(memory, "text");
        let core_reference =
            kind == "reference" && !bundle.custom_reference && memory["memory_type"] == "reference";
        let summary = text(memory, "summary");
        let field_title;
        let source = if memory["summary_defaulted"] != true && !summary.trim().is_empty() {
            summary
        } else if let Some(sentence) = prose.lines().find(|line| !line.trim().is_empty()) {
            sentence
        } else if core_reference {
            kind
        } else if let Some(fields) = fields.filter(|fields| !fields.is_empty()) {
            field_title = fields
                .iter()
                .map(|(key, value)| format!("{}: {}", key.replace('_', " "), display(value)))
                .collect::<Vec<_>>()
                .join(", ");
            &field_title
        } else if summary.trim().is_empty() {
            kind
        } else {
            summary
        };
        let (mut title, desc) = title(source);
        let id = format!("memory:{id}");
        let path = path("memories", kind, &title, &id, text(memory, "id"))?;
        if core_reference && memory["fields"]["outdated"] == true {
            title.push_str(" [outdated]");
        }
        let resource = if core_reference {
            text(&memory["fields"], "place")
        } else {
            ""
        };
        let mut body = page_body(
            kind,
            &title,
            desc,
            text(memory, "created_at"),
            &memory["topics"],
            resource,
        );
        if !prose.is_empty() {
            body.push_str(prose);
            body.push_str("\n\n");
        }
        if core_reference {
            let author = text(&memory["fields"], "author_description");
            if !author.is_empty() {
                let _ = writeln!(body, "Author's description: {}\n", escape(author));
            }
        }
        for (key, value) in fields.into_iter().flatten() {
            if core_reference
                && (matches!(key.as_str(), "author_description" | "outdated")
                    || (key == "place" && is_web(resource)))
            {
                continue;
            }
            let _ = writeln!(
                body,
                "- {}: {}",
                escape(&key.replace('_', " ")),
                escape(&display(value))
            );
        }
        for reference in memory["references"].as_array().into_iter().flatten() {
            let locator = text(reference, "locator");
            let desc = text(reference, "description");
            let locator = if is_web(locator) {
                format!("<{locator}>")
            } else {
                escape(locator)
            };
            let _ = writeln!(
                body,
                "- {locator}{}",
                if desc.is_empty() {
                    String::new()
                } else {
                    format!(": {}", escape(desc))
                }
            );
        }
        for key in strings(&memory["entities"]) {
            mentions.entry(key).or_default().insert(id.clone());
        }
        pages.insert(
            id.clone(),
            Page {
                id,
                title,
                path,
                body,
                links: BTreeSet::new(),
            },
        );
    }
    for (key, refs) in mentions {
        if refs.len() < 2 {
            for id in refs {
                let _ = writeln!(pages.get_mut(&id).unwrap().body, "\nThing: {}", escape(key));
            }
            continue;
        }
        let Some(entity) = bundle.entities.get(key) else {
            continue;
        };
        let kind = key.split_once(':').map_or("thing", |(kind, _)| kind);
        let (title, desc) = title(
            entity["name"]
                .as_str()
                .filter(|name| !name.trim().is_empty())
                .unwrap_or(key),
        );
        let public_id = text(entity, "id");
        let id = format!("thing:{public_id}");
        let path = path("things", kind, &title, &id, public_id)?;
        let mut body = page_body(
            kind,
            &title,
            desc,
            text(entity, "created_at"),
            &Value::Null,
            "",
        );
        let description = text(entity, "description");
        if !description.is_empty() {
            let _ = writeln!(body, "{}\n", escape(description));
        }
        for memory in &refs {
            pages
                .get_mut(memory)
                .unwrap()
                .links
                .insert((String::new(), id.clone()));
        }
        pages.insert(
            id.clone(),
            Page {
                id,
                title,
                path,
                body,
                links: refs.into_iter().map(|id| (String::new(), id)).collect(),
            },
        );
    }
    let end = |end: &Value| {
        if let Some(id) = end["memory"].as_str() {
            return Some(format!("memory:{id}"));
        }
        let entity = bundle.entities.get(end["entity"].as_str()?)?;
        Some(format!("thing:{}", text(entity, "id")))
    };
    for relation in &bundle.relations {
        if !current(relation, &bundle.at) {
            continue;
        }
        let (Some(from), Some(to)) = (end(&relation["from"]), end(&relation["to"])) else {
            continue;
        };
        if from == to || !pages.contains_key(&from) || !pages.contains_key(&to) {
            continue;
        }
        let name = text(relation, "relation");
        let label = if name == "related" {
            String::new()
        } else {
            name.replace('_', " ")
        };
        pages
            .get_mut(&from)
            .unwrap()
            .links
            .insert((label, to.clone()));
        let reverse = if name == "related" {
            String::new()
        } else {
            format!("{} (incoming)", name.replace('_', " "))
        };
        pages.get_mut(&to).unwrap().links.insert((reverse, from));
    }
    let mut output = Pages::new();
    let mut indexes: BTreeMap<&str, Vec<&Page>> = BTreeMap::new();
    for page in pages.values() {
        let mut body = page.body.clone();
        if !page.links.is_empty() {
            body.push_str("\n## Links\n\n");
        }
        for (label, target) in &page.links {
            let target = &pages[target];
            let lead = if label.is_empty() {
                String::new()
            } else {
                format!("{}: ", escape(label))
            };
            let _ = writeln!(
                body,
                "- {lead}{}",
                link(&page.path, &target.path, &target.title)
            );
        }
        output.insert(page.path.clone(), (page.id.clone(), body));
        indexes
            .entry(page.path.rsplit_once('/').unwrap().0)
            .or_default()
            .push(page);
    }
    let mut root = format!("---\nokf_version: \"0.3\"\n---\n\n# {}\n", escape(scope));
    for (group, heading) in [("memories", "Memories"), ("things", "Things")] {
        let count = indexes
            .iter()
            .filter(|(dir, _)| dir.starts_with(group))
            .map(|(_, pages)| pages.len())
            .sum::<usize>();
        let _ = writeln!(root, "\n## {heading} ({count})\n");
        for (dir, entries) in indexes.iter_mut().filter(|(dir, _)| dir.starts_with(group)) {
            entries.sort_by(|a, b| (&a.title, &a.path).cmp(&(&b.title, &b.path)));
            let kind = dir.split_once('/').unwrap().1;
            let path = format!("{dir}/index.md");
            let _ = writeln!(root, "- [{}]({path}) ({})", escape(kind), entries.len());
            let mut index = format!("# {}\n\n", escape(kind));
            for page in entries.iter() {
                let _ = writeln!(index, "- {}", link(&path, &page.path, &page.title));
            }
            output.insert(path.clone(), (format!("index:{dir}"), index));
        }
    }
    output.insert("index.md".into(), ("root".into(), root));
    Ok(output)
}

pub(super) fn publish(path: &Path, scope: &str, bundle: Bundle) -> Result<Value> {
    files::publish(path, scope, bundle)
}
