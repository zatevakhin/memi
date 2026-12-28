use reqwest::Url;
use rusqlite::OptionalExtension;
use serde_json::Map;
use std::fmt::Write as _;

use super::*;
use crate::{typed, vocab::Catalog};

#[derive(Default, Deserialize)]
struct Page {
    #[serde(rename = "type")]
    concept_type: Option<String>,
    title: Option<String>,
    description: Option<String>,
    tags: Option<yaml_serde::Value>,
    status: Option<String>,
    generated: Option<Value>,
    verified: Option<Value>,
    stale_after: Option<Value>,
}

#[derive(Default, Deserialize)]
struct Index {
    #[serde(default, deserialize_with = "declared_version")]
    okf_version: Option<yaml_serde::Value>,
}

// A null declaration is still a declaration, not permission to import bodies.
fn declared_version<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<yaml_serde::Value>, D::Error> {
    yaml_serde::Value::deserialize(deserializer).map(Some)
}

fn frontmatter_bytes(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)
}

// A later YAML error must not turn a declared OKF bundle into full-text imports.
fn declares_version(bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(bytes);
    let mut lines = text.lines();
    lines.next() == Some("---")
        && lines.take_while(|line| *line != "---").any(|line| {
            line.split_once(':')
                .is_some_and(|(key, _)| key.trim().trim_matches(['\'', '"']) == "okf_version")
        })
}

pub(super) fn check_index(scan: &mut Scan, root: &Path) -> Result<()> {
    let index = root.join("index.md");
    if scan.request.is_okf() && index.is_symlink() {
        return Ok(());
    }
    if !fs::metadata(&index).is_ok_and(|metadata| metadata.is_file()) {
        return Ok(());
    }
    let Ok(bytes) = fs::read(&index) else {
        return Ok(());
    };
    let bytes = frontmatter_bytes(&bytes);
    let require_okf = || Error::usage("this bundle declares okf_version; use --format okf");
    match parse::<Index>(bytes) {
        Ok((
            Index {
                okf_version: Some(version),
            },
            _,
        )) => {
            if !scan.request.is_okf() {
                return Err(require_okf());
            }
            if version.as_str() != Some("0.3") && version.as_f64() != Some(0.3) {
                scan.diagnostic(
                    &index,
                    "warning",
                    format!("unrecognized okf_version: {version:?}"),
                );
            }
        }
        Err(error) if scan.request.is_okf() => scan.unknown(&index, error),
        Err(_) if declares_version(bytes) => return Err(require_okf()),
        _ => {}
    }
    Ok(())
}

pub(super) fn base_url(value: &str) -> Result<Url> {
    let error = || {
        Error::usage(
            "base URL must be an absolute HTTP(S) directory URL without a query or fragment",
        )
    };
    let url = Url::parse(value).map_err(|_| error())?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.has_host()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(error());
    }
    Ok(url)
}

// Markdown keys always contain colons. Encode each component so OKF keys never do.
fn key(source: &str, layer: &str, relative: &str) -> String {
    let mut key = String::from("okf");
    for component in [source, layer, relative] {
        key.push('/');
        for byte in component.bytes() {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
                key.push(char::from(byte));
            } else {
                write!(key, "%{byte:02X}").unwrap();
            }
        }
    }
    key
}

pub(crate) fn is_key(key: &str) -> bool {
    key.starts_with("okf/") && !key.contains(':')
}

pub(super) fn document(
    scan: &mut Scan,
    root: &Path,
    path: &Path,
    base: Option<&Url>,
    max_text: usize,
) {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) => return scan.unknown(path, error.to_string()),
    };
    let page = match parse::<Page>(frontmatter_bytes(&bytes)) {
        Ok((page, _)) => page,
        Err(error) => return scan.unknown(path, error),
    };
    let Some(concept_type) = page
        .concept_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        *scan.result.missing_type.get_or_insert(0) += 1;
        return;
    };
    match page.status.as_deref().map(str::trim).unwrap_or_default() {
        "" | "stable" | "draft" => {}
        "deprecated" => return,
        status => {
            scan.diagnostic(
                path,
                "warning",
                format!("unknown OKF status {status:?}; not current"),
            );
            return;
        }
    }
    let relative = path.strip_prefix(root).expect("walked beneath source root");
    let Some(relative) = relative.to_str() else {
        return scan.unknown(path, "OKF path must be UTF-8");
    };
    let key = key(&scan.request.source, &scan.layer, relative);
    scan.seen.insert(key.clone());
    let place = if let Some(base) = base {
        let mut url = base.clone();
        url.path_segments_mut()
            .expect("HTTP(S) URL with a host")
            .pop_if_empty()
            .extend(relative.split('/'));
        url.to_string()
    } else {
        let Some(place) = path.to_str() else {
            return scan.unknown(path, "OKF place must be UTF-8");
        };
        place.to_owned()
    };
    let summary = page
        .title
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            path.file_stem()
                .and_then(|s| s.to_str())
                .expect("UTF-8 Markdown filename")
                .to_owned()
        });
    let mut topics = match page.tags {
        Some(yaml_serde::Value::String(tag)) => vec![tag],
        Some(yaml_serde::Value::Sequence(tags)) => tags
            .iter()
            .filter_map(|t| t.as_str().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    };
    topics.retain(|t| !t.trim().is_empty());
    let type_topic = format!("okf:{concept_type}");
    if !topics.contains(&type_topic) {
        topics.push(type_topic);
    }
    let claims: Map<_, _> = [
        ("generated", page.generated),
        ("verified", page.verified),
        ("stale_after", page.stale_after),
    ]
    .into_iter()
    .filter_map(|(name, value)| Some((name.to_owned(), value?)))
    .collect();
    let fields = Fields {
        summary: Some(summary),
        source: Some(scan.request.source.clone()),
        topics: Some(topics),
        metadata: Some(json!({"okf": claims})),
        ..Fields::default()
    };
    let mut memory = match super::super::records::prepare_memory_with(
        String::new(),
        &fields,
        scan.scope.clone(),
        Kind::new("reference"),
        scan.now,
        max_text,
        true,
    ) {
        Ok(memory) => memory,
        Err(error) => return scan.diagnostic(path, "error", error.message),
    };
    memory.type_name = Some("reference".into());
    memory.fields.insert("place".into(), json!(place));
    if let Some(description) = page.description.filter(|s| !s.trim().is_empty()) {
        memory
            .fields
            .insert("author_description".into(), json!(description));
    }
    scan.documents.insert(
        key,
        Document {
            path: path.to_owned(),
            fingerprint: format!("{:x}", Sha256::digest(&bytes)),
            memory: Some(memory),
            summary_defaulted: false,
            pinned: None,
        },
    );
}

pub(super) fn reconcile(
    scan: &mut Scan,
    conn: &Connection,
    tx: Option<&Transaction<'_>>,
    embed: Option<&crate::embed::EmbedClient>,
    changed: &mut Vec<String>,
) -> Result<()> {
    let catalog = Catalog::load(conn)?;
    let owners = catalog.reference_owners();
    if !owners.is_empty() {
        return Err(Error::usage(format!(
            "OKF sync requires core reference; installed package(s) {} own the name. See docs/reference/packages.md for migration guidance",
            owners.into_iter().collect::<Vec<_>>().join(", ")
        )));
    }
    let (definition, ty) = catalog
        .memory_type(&scan.scope, "reference")
        .expect("core reference present");
    let now = model::timestamp(scan.now);
    let mut stmt = conn.prepare(
        "SELECT m.managed_key,m.managed_fingerprint,m.id,m.public_id,m.status,m.managed_source,m.managed_layer
         FROM memories m JOIN scopes s ON s.id=m.scope_id
         WHERE s.name=?1 AND m.managed_key LIKE 'okf/%'",
    )?;
    let mut owned = BTreeMap::new();
    let mut other = BTreeSet::new();
    let mut rows = stmt.query([&scan.scope])?;
    while let Some(row) = rows.next()? {
        let key: String = row.get(0)?;
        if !is_key(&key) {
            continue;
        }
        if row.get::<_, Option<String>>(5)?.as_deref() == Some(scan.request.source.as_str())
            && row.get::<_, Option<String>>(6)?.as_deref() == Some(scan.layer.as_str())
        {
            owned.insert(
                key,
                Existing {
                    fingerprint: row.get(1)?,
                    rowid: row.get(2)?,
                    id: row.get(3)?,
                    status: row.get(4)?,
                },
            );
        } else {
            other.insert(key);
        }
    }
    drop(rows);
    drop(stmt);
    // A move cannot make another page's place available within this scan.
    let mut plans = Vec::new();
    for (key, mut doc) in std::mem::take(&mut scan.documents) {
        if other.contains(&key) {
            scan.conflict(&doc.path, "source key belongs to another source or layer");
            continue;
        }
        let old = owned.remove(&key);
        if old.as_ref().is_some_and(|o| o.status == "forgotten") {
            scan.result.unchanged += 1;
            continue;
        }
        let incoming = doc.memory.take().expect("OKF concept");
        let identity = typed::identity_key(ty, &incoming.fields).expect("OKF place");
        let owner = place_owner(
            conn,
            &scan.scope,
            &identity,
            old.as_ref().map(|o| o.id.as_str()),
            &now,
        )?;
        let adopt = old.is_none()
            && owner
                .as_ref()
                .is_some_and(|owner| owner.unmanaged && owner.local && owner.live);
        if let Some(owner) = &owner
            && !adopt
        {
            let mut message = format!("exact place belongs to {}", owner.id);
            if owner.unmanaged && !owner.local {
                message.push_str(
                    "; no local creation record. OKF cannot adopt references restored from JSONL. Sync into another scope to keep both.",
                );
            }
            scan.conflict(&doc.path, message);
            continue;
        }
        plans.push((key, doc, old, incoming, identity, owner));
    }
    for (key, doc, old, mut incoming, identity, owner) in plans {
        let adopt = owner.is_some();
        let previous = if let Some(old) = &old {
            records::by_id(conn, &old.id, &now)?
        } else if let Some(owner) = owner {
            records::by_id(conn, &owner.id, &now)?
        } else {
            None
        };
        // Preview ignores expired live rows; apply also releases their stale index keys.
        if let Some(tx) = tx
            && let Some(owner) = crate::ops::typed_write::find_owner(
                tx,
                &scan.scope,
                "reference",
                &identity,
                previous.as_ref().map(|record| record.memory.id.as_str()),
                &now,
            )?
        {
            return Err(crate::ops::typed_write::conflict(&owner));
        }
        if let Some(previous) = previous {
            if !is_reference(&previous.memory) {
                scan.conflict(
                    &doc.path,
                    format!("source key belongs to non-reference {}", previous.memory.id),
                );
                continue;
            }
            let raw = old.as_ref().and_then(|old| old.fingerprint.as_deref());
            let (digest, gone) = match raw.and_then(|fp| fp.strip_prefix("gone:")) {
                Some(digest) => (Some(digest), true),
                None => (raw, false),
            };
            let byte_change = digest.is_some_and(|digest| digest != doc.fingerprint);
            let moved = previous.memory.fields.get("place") != incoming.fields.get("place");
            let inactive = old.as_ref().is_some_and(|old| old.status == "inactive");
            if !adopt && !inactive && !gone && !byte_change && !moved && raw.is_some() {
                scan.result.unchanged += 1;
                continue;
            }
            if adopt {
                scan.result.adopted.push(previous.memory.id.clone());
            } else if inactive {
                scan.result.reactivated.push(previous.memory.id.clone());
            } else {
                scan.result.updated += 1;
            }
            if let Some(tx) = tx {
                let mut memory = previous.memory.clone();
                memory.summary = incoming.summary;
                memory.topics = incoming.topics;
                let claims = incoming.metadata["okf"].take();
                if !memory.metadata.is_object() {
                    memory.metadata = json!({});
                }
                memory.metadata["okf"] = claims;
                let outdated = !memory.text.trim().is_empty()
                    && (byte_change || memory.fields.get("outdated") == Some(&Value::Bool(true)));
                memory.fields = incoming.fields;
                complete(&mut memory, definition.version, outdated);
                save(
                    tx,
                    &previous,
                    &mut memory,
                    Some(&identity),
                    Some((&key, &doc.fingerprint, scan)),
                    &now,
                    embed,
                )?;
                changed.push(memory.id);
            }
        } else {
            scan.result.created += 1;
            if let Some(tx) = tx {
                complete(&mut incoming, definition.version, false);
                records::insert(tx, &mut incoming, false, None, embed)?;
                tx.execute("UPDATE memories SET identity_key=?2,managed_source=?3,managed_layer=?4,managed_key=?5,managed_fingerprint=?6 WHERE public_id=?1",
                    params![incoming.id, identity, scan.request.source, scan.layer, key, doc.fingerprint])?;
                changed.push(incoming.id);
            }
        }
    }
    if !scan.unidentified {
        for (key, old) in owned {
            if scan.seen.contains(&key) || old.status == "forgotten" || old.status == "inactive" {
                continue;
            }
            let fingerprint = old.fingerprint.as_deref().unwrap_or_default();
            let previous = records::by_id(conn, &old.id, &now)?.expect("owned memory");
            if !is_reference(&previous.memory) {
                continue;
            }
            if previous.memory.state == "live" && !previous.memory.text.trim().is_empty() {
                if fingerprint.starts_with("gone:") {
                    continue;
                }
                scan.result.updated += 1;
                if let Some(tx) = tx {
                    let mut memory = previous.memory.clone();
                    complete(&mut memory, definition.version, true);
                    save(
                        tx,
                        &previous,
                        &mut memory,
                        None,
                        Some((&key, &format!("gone:{fingerprint}"), scan)),
                        &now,
                        embed,
                    )?;
                    changed.push(memory.id);
                }
            } else {
                deactivate(&mut scan.result, tx, changed, old, "removed", &now)?;
            }
        }
    }
    Ok(())
}

struct PlaceOwner {
    id: String,
    unmanaged: bool,
    local: bool,
    live: bool,
}

fn place_owner(
    conn: &Connection,
    scope: &str,
    identity: &str,
    except: Option<&str>,
    now: &str,
) -> Result<Option<PlaceOwner>> {
    // A restored expired row can later become inactive or forgotten without a key.
    Ok(conn
        .query_row(
            "SELECT m.public_id, m.managed_key IS NULL AND m.managed_source IS NULL,
         EXISTS (SELECT 1 FROM local_references WHERE memory_id=m.id),
         m.kind='reference' AND m.status='live' AND (m.expires_at IS NULL OR m.expires_at>?4)
         FROM memories m JOIN scopes s ON s.id=m.scope_id
         WHERE s.name=?1 AND m.type='reference' AND m.public_id<>COALESCE(?3,'')
         AND (m.identity_key=?2 OR (m.identity_key IS NULL AND m.status<>'live'
              AND json_extract(m.fields_json,'$.place')=json_extract(?2,'$[0]')))
         AND (m.status='live' OR m.managed_source IS NOT NULL)
         AND (m.status<>'live' OR m.expires_at IS NULL OR m.expires_at>?4)
         ORDER BY (m.managed_source IS NOT NULL OR m.managed_key IS NOT NULL) DESC, m.id LIMIT 1",
            params![scope, identity, except, now],
            |row| {
                Ok(PlaceOwner {
                    id: row.get(0)?,
                    unmanaged: row.get(1)?,
                    local: row.get(2)?,
                    live: row.get(3)?,
                })
            },
        )
        .optional()?)
}

fn is_reference(memory: &Memory) -> bool {
    memory.kind.as_str() == "reference" && memory.type_name.as_deref() == Some("reference")
}

pub(crate) fn is_managed_reference(memory: &Memory) -> bool {
    is_reference(memory)
        && memory
            .managed
            .as_ref()
            .and_then(|managed| managed.key.as_deref())
            .is_some_and(is_key)
}

fn complete(memory: &mut Memory, revision: i64, outdated: bool) {
    memory.fields.insert("outdated".into(), json!(outdated));
    memory.validation = model::Validation::of(Vec::new());
    memory.definition_revision = Some(revision);
    memory.rendered_text = Some(typed::render(&memory.fields, &memory.text));
}

fn save(
    tx: &Transaction<'_>,
    previous: &records::Stored,
    memory: &mut Memory,
    identity: Option<&str>,
    managed: Option<(&str, &str, &Scan)>,
    now: &str,
    embed: Option<&crate::embed::EmbedClient>,
) -> Result<()> {
    let rowid = tx.query_row(
        "SELECT id FROM memories WHERE public_id=?1",
        [&memory.id],
        |row| row.get::<_, i64>(0),
    )?;
    memory.version += 1;
    memory.updated_at = now.into();
    tx.execute("INSERT INTO memory_versions(memory_id,version,snapshot_json,replaced_at) VALUES (?1,?2,?3,?4)",
        params![rowid, previous.memory.version, json!(previous.memory).to_string(), now])?;
    // Update identity before reactivation, so the unique live-place index sees the new place.
    if let Some(identity) = identity {
        tx.execute(
            "UPDATE memories SET identity_key=?2 WHERE id=?1",
            params![rowid, identity],
        )?;
    }
    if let Some((key, fingerprint, scan)) = managed {
        tx.execute("UPDATE memories SET managed_source=?2,managed_layer=?3,managed_key=?4,managed_fingerprint=?5 WHERE id=?1",
            params![rowid, scan.request.source, scan.layer, key, fingerprint])?;
    }
    tx.execute("UPDATE memories SET summary=?2,summary_defaulted=0,topics_json=?3,metadata_json=?4,version=?5,updated_at=?6,
         status='live',status_reason=NULL,status_before_forget=NULL,invalidated_at=NULL,forgotten_at=NULL,consolidated_at=NULL WHERE id=?1",
        params![rowid, memory.summary, json!(memory.topics).to_string(), memory.metadata.to_string(), memory.version, now])?;
    records::update_typed(tx, rowid, memory)?;
    records::write_index(tx, rowid, memory)?;
    reset_embedding(tx, rowid, memory, false, embed)
}
