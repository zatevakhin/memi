use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Read, Write},
    path::{Component, Path},
};

use cap_std::{
    ambient_authority,
    fs::{Dir, OpenOptions, OpenOptionsExt},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{Bundle, render};
use crate::error::{Error, Result};

const LIST: &str = ".memi-pages.json";
const ROOT: &str = "index.md";

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: u8,
    scope: String,
    pages: BTreeMap<String, Entry>,
    checksum: String,
}

impl Manifest {
    // Detect accidental changes to paths, IDs and scope, not just page contents.
    fn checksum(&self) -> Result<String> {
        serde_json::to_vec(&(self.version, &self.scope, &self.pages))
            .map(|bytes| digest(&bytes))
            .map_err(|e| Error::new("io_error", e.to_string()))
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: String,
    sha256: String,
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn split_root(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let mut lines = bytes.split_inclusive(|&byte| byte == b'\n');
    let first = lines.next()?;
    if !matches!(first, b"---\n" | b"---\r\n") {
        return None;
    }
    let mut end = first.len();
    for line in lines {
        end += line.len();
        if matches!(line, b"---\n" | b"---\r\n") {
            return Some(bytes.split_at(end));
        }
    }
    None
}

fn hash(path: &str, bytes: &[u8]) -> Option<String> {
    let body = if path == ROOT {
        split_root(bytes)?.1
    } else {
        bytes
    };
    Some(digest(body))
}

fn valid_entry(path: &str, id: &str) -> bool {
    if path == ROOT {
        return id == "root";
    }
    let parts: Vec<_> = path.split('/').collect();
    let [group @ ("memories" | "things"), kind, file] = parts.as_slice() else {
        return false;
    };
    let slug = |s: &str| {
        !s.is_empty()
            && s.split('-').all(|word| {
                !word.is_empty()
                    && word
                        .bytes()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            })
    };
    let Some(stem) = file.strip_suffix(".md") else {
        return false;
    };
    if !slug(kind) || !slug(stem) || stem == "log" {
        return false;
    }
    if stem == "index" {
        return id == format!("index:{group}/{kind}");
    }
    let prefix = if *group == "memories" {
        "memory:"
    } else {
        "thing:"
    };
    id.strip_prefix(prefix)
        .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
}

fn manifest_bytes(manifest: &Manifest) -> Result<Vec<u8>> {
    let mut bytes =
        serde_json::to_vec_pretty(manifest).map_err(|e| Error::new("io_error", e.to_string()))?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn parse_manifest(bytes: &[u8], scope: &str) -> Result<Manifest> {
    let damaged = || Error::new("conflict", "invalid .memi-pages.json; nothing was changed");
    let manifest: Manifest = serde_json::from_slice(bytes).map_err(|_| damaged())?;
    if manifest.version != 1
        || !manifest.pages.contains_key(ROOT)
        || manifest.checksum()? != manifest.checksum
        || manifest_bytes(&manifest)? != bytes
    {
        return Err(damaged());
    }
    if manifest.scope != scope {
        return Err(Error::new(
            "conflict",
            ".memi-pages.json belongs to another scope; nothing was changed",
        ));
    }
    let mut ids = BTreeSet::new();
    for (path, entry) in &manifest.pages {
        if !valid_entry(path, &entry.id)
            || !ids.insert(&entry.id)
            || entry.sha256.len() != 64
            || !entry.sha256.bytes().all(|c| c.is_ascii_hexdigit())
        {
            return Err(damaged());
        }
    }
    Ok(manifest)
}

fn open_dir(dir: &Dir, name: &Path) -> io::Result<Dir> {
    let mut options = OpenOptions::new();
    options
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY);
    Ok(Dir::from_std_file(
        dir.open_with(name, &options)?.into_std(),
    ))
}

fn descend(dir: &Dir, name: &Path, create: bool) -> io::Result<Dir> {
    match open_dir(dir, name) {
        Err(error) if create && error.kind() == io::ErrorKind::NotFound => {
            match dir.create_dir(name) {
                Ok(()) => (),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
                Err(error) => return Err(error),
            }
            open_dir(dir, name)
        }
        result => result,
    }
}

fn destination(path: &Path) -> Result<Dir> {
    let path = crate::paths::absolute(path.to_owned())?;
    if path.components().any(|c| c == Component::ParentDir) || path == Path::new("/") {
        return Err(Error::usage(
            "OKF export requires a folder path without '..'",
        ));
    }
    // Resolve links in the caller's destination only, not in publication entries.
    let label = path.display().to_string();
    let mut prefix = path.as_path();
    let resolved = loop {
        match fs::canonicalize(prefix) {
            Ok(existing) => break existing.join(path.strip_prefix(prefix).unwrap()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                prefix = prefix.parent().ok_or_else(|| io_error(&label, e))?;
            }
            Err(e) => return Err(io_error(&label, e)),
        }
    };
    if resolved == Path::new("/") {
        return Err(Error::usage(
            "OKF export requires a folder path without '..'",
        ));
    }
    let mut dir = Dir::open_ambient_dir("/", ambient_authority()).map_err(|e| io_error("/", e))?;
    for c in resolved.components() {
        if let Component::Normal(name) = c {
            dir = descend(&dir, Path::new(name), true).map_err(|e| io_error(&label, e))?;
        }
    }
    Ok(dir)
}

fn parent<'a>(root: &Dir, file: &'a str, create: bool) -> io::Result<(Dir, &'a str)> {
    let mut dir = root.try_clone()?;
    let (parent, name) = file.rsplit_once('/').unwrap_or(("", file));
    for part in parent.split('/').filter(|part| !part.is_empty()) {
        dir = descend(&dir, Path::new(part), create)?;
    }
    Ok((dir, name))
}

// Directory handles never follow symlinks. O_NONBLOCK also avoids waiting on a FIFO where a
// publication file was expected, and all later writes use new inodes (never edit hard links).
fn read(dir: &Dir, name: &str) -> io::Result<Option<Vec<u8>>> {
    let mut options = OpenOptions::new();
    options
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    let mut file = match dir.open_with(name, &options) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(Some(bytes))
}

fn existing(root: &Dir, path: &str) -> io::Result<Option<Vec<u8>>> {
    match parent(root, path, false) {
        Ok((dir, name)) => read(&dir, name),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn io_error(path: &str, error: io::Error) -> Error {
    Error::new("io_error", format!("cannot publish {path}: {error}"))
}

fn changed(path: &str) -> Error {
    Error::new(
        "conflict",
        format!("preserved {path}: it changed during publication"),
    )
}

fn replace(root: &Dir, path: &str, before: Option<&[u8]>, after: &[u8]) -> Result<()> {
    let (dir, name) = parent(root, path, true).map_err(|e| io_error(path, e))?;
    let temp = format!(".memi-{}", uuid::Uuid::now_v7());
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    let mut file = dir
        .open_with(&temp, &options)
        .map_err(|e| io_error(path, e))?;
    let result = (|| {
        file.write_all(after).map_err(|e| io_error(path, e))?;
        drop(file);
        if read(&dir, name).map_err(|_| changed(path))?.as_deref() != before {
            return Err(changed(path));
        }
        if before.is_none() {
            dir.hard_link(&temp, &dir, name).map_err(|e| {
                if e.kind() == io::ErrorKind::AlreadyExists {
                    changed(path)
                } else {
                    io_error(path, e)
                }
            })
        } else {
            dir.rename(&temp, &dir, name).map_err(|e| io_error(path, e))
        }
    })();
    let _ = dir.remove_file(&temp);
    result
}

fn list(
    dir: &Dir,
    base: &str,
    owned: &BTreeSet<&str>,
    preserved: &mut BTreeSet<String>,
) -> io::Result<()> {
    for entry in dir.entries()? {
        let entry = entry?;
        let name = entry.file_name();
        let path = format!("{base}{}", name.to_string_lossy());
        let category = entry.file_type()?;
        if category.is_dir() {
            if let Ok(child) = open_dir(dir, Path::new(&name)) {
                list(&child, &format!("{path}/"), owned, preserved)?;
            } else {
                preserved.insert(path);
            }
        } else if path != LIST && !owned.contains(path.as_str()) {
            preserved.insert(path);
        }
    }
    Ok(())
}

pub(super) fn publish(path: &Path, scope: &str, bundle: Bundle) -> Result<Value> {
    let root = destination(path)?;
    let lock = root
        .try_clone()
        .map_err(|e| io_error("publication folder", e))?
        .into_std_file();
    fs2::FileExt::try_lock_exclusive(&lock)
        .map_err(|_| Error::new("conflict", "publication folder is locked"))?;
    let raw = read(&root, LIST)
        .map_err(|_| Error::new("conflict", "unsafe .memi-pages.json; nothing was changed"))?;
    let previous = raw
        .as_deref()
        .map(|bytes| parse_manifest(bytes, scope))
        .transpose()?
        .unwrap_or_default();
    let paths = previous
        .pages
        .iter()
        .map(|(path, entry)| (entry.id.clone(), path.clone()))
        .collect();
    let mut rendered = render(scope, bundle, &paths)?;
    let owned = previous
        .pages
        .keys()
        .chain(rendered.keys())
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    let mut preserved = BTreeSet::new();
    list(&root, "", &owned, &mut preserved).map_err(|e| io_error("publication folder", e))?;
    let mut before = BTreeMap::new();
    let mut conflicts = BTreeSet::new();
    for path in owned {
        match (existing(&root, path), previous.pages.get(path)) {
            (Ok(Some(bytes)), Some(entry))
                if hash(path, &bytes).as_deref() == Some(&entry.sha256) =>
            {
                before.insert(path.to_owned(), bytes);
            }
            (Ok(None), _) => (),
            _ => {
                conflicts.insert(path.to_owned());
            }
        }
    }
    if !conflicts.is_empty() {
        let obsolete = previous
            .pages
            .keys()
            .filter(|path| {
                !rendered.contains_key(*path)
                    && (before.contains_key(*path) || conflicts.contains(*path))
            })
            .collect::<Vec<_>>();
        preserved.extend(conflicts.iter().cloned());
        return Err(Error::new(
            "conflict",
            format!(
                "publication unchanged; preserved conflicting paths: {}",
                conflicts.into_iter().collect::<Vec<_>>().join(", ")
            ),
        )
        .with_details(json!({"written":0,"removed":0,"preserved":preserved,"obsolete":obsolete})));
    }
    if let Some(old) = before.get(ROOT) {
        let index = &mut rendered.get_mut(ROOT).unwrap().1;
        let (frontmatter, _) = split_root(old).unwrap();
        let (_, new_body) = split_root(index.as_bytes()).unwrap();
        *index = String::from_utf8([frontmatter, new_body].concat()).map_err(|_| {
            Error::new(
                "conflict",
                "invalid UTF-8 in preserved index.md frontmatter",
            )
        })?;
    }
    let mut next = Manifest {
        version: 1,
        scope: scope.to_owned(),
        ..Manifest::default()
    };
    let (mut written, mut removed) = (0, 0);
    for (path, (id, body)) in &rendered {
        let old = before.get(path).map(Vec::as_slice);
        if old != Some(body.as_bytes()) {
            replace(&root, path, old, body.as_bytes())?;
            written += 1;
        }
        next.pages.insert(
            path.clone(),
            Entry {
                id: id.clone(),
                sha256: hash(path, body.as_bytes()).unwrap(),
            },
        );
    }
    for (path, bytes) in before
        .iter()
        .filter(|(path, _)| !rendered.contains_key(*path))
    {
        let (dir, name) = parent(&root, path, false).map_err(|_| changed(path))?;
        if read(&dir, name).map_err(|_| changed(path))?.as_ref() != Some(bytes) {
            return Err(changed(path));
        }
        dir.remove_file(name).map_err(|e| io_error(path, e))?;
        removed += 1;
    }
    next.checksum = next.checksum()?;
    let bytes = manifest_bytes(&next)?;
    if raw.as_deref() != Some(&bytes) {
        replace(&root, LIST, raw.as_deref(), &bytes)?;
    }
    let memories = next
        .pages
        .values()
        .filter(|entry| entry.id.starts_with("memory:"))
        .count();
    let things = next
        .pages
        .values()
        .filter(|entry| entry.id.starts_with("thing:"))
        .count();
    Ok(
        json!({"scope":scope,"memories":memories,"things":things,"written":written,"removed":removed,"preserved":preserved}),
    )
}
