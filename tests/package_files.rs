//! The starter packages and the embedded `core` are TOML files. Each must parse to exactly the
//! JSON object the former `.json` file held; those objects are kept here as literals. Only the view
//! `open-promises` of `commitments` came later.

use memi::package_file::{Format, parse};
use serde_json::Value;

fn toml(text: &str) -> Value {
    parse(Format::Toml, text).expect("the TOML file parses")
}

fn json(text: &str) -> Value {
    serde_json::from_str(text).expect("the expected JSON parses")
}

const SOFTWARE_JSON: &str = r####"{
  "name": "software",
  "description": "Software work: repositories, changes, sessions and the services they run",
  "entities": [
    {"name": "agent", "pattern": "^[a-z0-9][a-z0-9._-]*$", "case": "lower", "description": "An agent, by its name", "examples": ["reviewer-bot"]},
    {"name": "branch", "case": "exact", "description": "A branch name, as written", "examples": ["feature/login"]},
    {"name": "ci", "pattern": "^[a-z0-9._/-]*[0-9]+$", "case": "lower", "description": "A CI run: optional pipeline path, then its number", "examples": ["build/12"]},
    {"name": "code", "case": "exact", "description": "A code symbol, as written", "examples": ["Store::open"]},
    {"name": "commit", "pattern": "^([a-z0-9._-]+@)?[0-9a-f]{7,40}$", "case": "lower", "description": "A commit hash, optionally <repo>@<hash>", "examples": ["abc1234", "webapp@0123abcd"]},
    {"name": "endpoint", "case": "exact", "description": "An API endpoint, as written", "examples": ["GET /api/items"]},
    {"name": "env", "case": "exact", "description": "A deployment environment", "examples": ["staging"]},
    {"name": "issue", "pattern": "^[a-z0-9][a-z0-9._-]*#[0-9]+$", "case": "lower", "description": "An issue <repo>#<n>", "examples": ["webapp#12"]},
    {"name": "model", "pattern": "^[a-z0-9._-]+/.+$", "case": "exact", "description": "A model <provider>/<id>: lowercase provider, id as written", "examples": ["example/Model-1"]},
    {"name": "mr", "pattern": "^[a-z0-9][a-z0-9._-]*![0-9]+$", "case": "lower", "description": "A merge request <repo>!<n>", "examples": ["webapp!61"]},
    {"name": "path", "case": "exact", "description": "A file path, as written", "examples": ["src/main.rs"]},
    {"name": "pr", "pattern": "^[a-z0-9][a-z0-9._-]*#[0-9]+$", "case": "lower", "description": "A pull request <repo>#<n>", "examples": ["webapp#1286"]},
    {"name": "profile", "pattern": "^[a-z0-9][a-z0-9._-]*$", "case": "lower", "description": "A configuration profile", "examples": ["default"]},
    {"name": "release", "pattern": "^[a-z0-9][a-z0-9._-]*@[0-9][0-9a-z.+-]*$", "case": "lower", "description": "A release <name>@<version>", "examples": ["webapp@1.2.0"]},
    {"name": "repo", "pattern": "^[a-z0-9][a-z0-9._-]*$", "case": "lower", "description": "A repository", "examples": ["webapp"]},
    {"name": "service", "pattern": "^[a-z0-9][a-z0-9._-]*$", "case": "lower", "description": "A running service", "examples": ["cache"]},
    {"name": "session", "pattern": "^01[0-9a-f]{6}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$", "case": "lower", "description": "An agent session ID (full UUIDv7)", "examples": ["01900000-0000-7000-8000-000000000001"]},
    {"name": "skill", "pattern": "^[a-z0-9][a-z0-9._-]*$", "case": "lower", "description": "An agent skill", "examples": ["memi"]},
    {"name": "spec", "case": "exact", "description": "A specification or capability name", "examples": ["memory-records"]},
    {"name": "ticket", "pattern": "^[a-z]+-[0-9]+$", "case": "lower", "description": "Tracker ticket", "examples": ["abc-12"]}
  ],
  "relations": [
    {"name": "backports", "from": ["commit"], "to": ["release"], "description": "Backported into the release", "roles": []},
    {"name": "caused_by", "from": ["memory", "issue"], "to": ["memory", "entity"], "description": "The source was caused by the target (because, root cause)", "roles": []},
    {"name": "closes", "from": ["commit", "pr", "mr"], "to": ["issue"], "description": "The change closes the issue", "roles": []},
    {"name": "delegated_to", "from": ["session", "agent", "person"], "to": ["session", "agent", "person"], "description": "The source delegated work to the target", "roles": []},
    {"name": "dispatched", "from": ["session", "agent", "person"], "to": ["session", "agent"], "description": "The source dispatched the target to do work", "roles": []},
    {"name": "explains", "from": ["memory"], "to": ["memory", "entity"], "description": "The memory explains the target", "roles": []},
    {"name": "fixes", "from": ["commit", "pr", "mr"], "to": ["issue", "memory"], "description": "The change fixes the issue or the problem a memory records", "roles": []},
    {"name": "merged_as", "from": ["pr", "mr"], "to": ["commit"], "description": "The change was merged as the commit", "roles": []},
    {"name": "pins", "from": ["entity"], "to": ["release", "commit", "model"], "description": "The thing pins the release, commit or model", "roles": []},
    {"name": "reverts", "from": ["commit", "pr", "mr"], "to": ["commit", "pr", "mr"], "description": "The source reverts the target", "roles": []},
    {"name": "runs_on", "from": ["service", "agent", "model", "env"], "to": ["host", "device"], "description": "The source runs on the host or device", "roles": []},
    {"name": "stacked_on", "from": ["pr", "mr", "branch"], "to": ["pr", "mr", "branch"], "description": "The source is stacked on the target", "inverse": "stacked_under", "roles": []},
    {"name": "worked_on", "from": ["session", "agent", "person"], "to": ["entity", "memory"], "description": "The source worked on the thing, in a role", "roles": ["operator", "worker", "reviewer"]}
  ]
}
"####;

const COMMITMENTS_JSON: &str = r####"{
  "name": "commitments",
  "description": "Promises and obligations",
  "kinds": {
    "commitment": {"description": "An agreed responsibility"}
  },
  "types": {
    "commitment": {
      "kind": "commitment",
      "description": "An obligation to another party",
      "behavior": "record",
      "fields": {
        "responsible": {"type": "entity", "accepts": ["person", "agent", "org"], "required": true},
        "beneficiary": {"type": "entity", "accepts": ["person", "agent", "org"], "required": true},
        "status": {"type": "enum", "values": ["open", "waiting", "done", "cancelled"], "default": "open"},
        "due": {"type": "date"}
      }
    }
  },
  "views": {
    "by-person": {
      "description": "Open promises to this person or agent, earliest due first",
      "parameters": {"person": {"type": "entity", "accepts": ["person", "agent", "org"]}},
      "query": {
        "type": "commitment",
        "where": [
          {"field": "beneficiary", "op": "eq", "value": {"param": "person"}},
          {"field": "status", "op": "in", "value": ["open", "waiting"]}
        ],
        "order_by": {"field": "due", "direction": "asc"}
      },
      "columns": ["responsible", "beneficiary", "status", "due"]
    },
    "open-promises": {
      "description": "Open promises, the earliest first",
      "query": {
        "type": "commitment",
        "where": [{"field": "status", "op": "in", "value": ["open", "waiting"]}],
        "order_by": {"field": "due", "direction": "asc"}
      },
      "columns": ["responsible", "beneficiary", "status", "due"]
    }
  }
}
"####;

const PERSONAL_JSON: &str = r####"{
  "name": "personal",
  "description": "People and intentions in personal life",
  "kinds": {
    "intention": {"description": "Something the person means to do or experience"}
  },
  "types": {
    "birthday": {
      "description": "One birthday per person in this scope; the year may be unknown",
      "kind": "fact",
      "behavior": "current",
      "identity": ["person"],
      "on_match": "patch",
      "fields": {
        "person": {"type": "entity", "accepts": ["person"], "required": true},
        "month": {"type": "integer", "required": true},
        "day": {"type": "integer", "required": true},
        "year": {"type": "integer"}
      }
    }
  }
}
"####;

const INFRASTRUCTURE_JSON: &str = r####"{
  "name": "infrastructure",
  "description": "Your machines: what each is for, how to reach it and what not to touch",
  "types": {
    "machine": {
      "description": "One machine: what it is for and how to reach it. Read this before you touch the machine",
      "kind": "fact",
      "behavior": "current",
      "identity": ["host"],
      "on_match": "patch",
      "fields": {
        "host": {"type": "entity", "accepts": ["host"], "required": true},
        "used_for": {"type": "string"},
        "reach": {"type": "string", "description": "How to get there, such as `ssh attic`. Never a password"},
        "ask_first": {"type": "string", "description": "What no agent does here before the person has said yes"},
        "ram_gb": {"type": "integer"},
        "os": {"type": "string"}
      }
    }
  },
  "views": {
    "machines": {
      "description": "Machines. What each is for, how to reach it and what needs your yes",
      "columns": ["host", "used_for", "reach", "ask_first", "os", "ram_gb"],
      "query": {"type": "machine", "order_by": {"field": "host", "direction": "asc"}}
    }
  }
}
"####;

const CORE_JSON: &str = r####"{
  "name": "core",
  "description": "Built-in generic types and relations; applies to every scope",
  "entities": [
    {"name":"device","pattern":"^[a-z0-9][a-z0-9._-]*$","case":"lower","description":"A device","examples":["laptop-1"]},
    {"name":"event","pattern":"^[0-9]{4}-[0-9]{2}-[0-9]{2}(-[a-z0-9][a-z0-9._-]*)?$","case":"lower","description":"An event: a date with an optional slug","examples":["2026-01-02-launch"]},
    {"name":"host","pattern":"^[a-z0-9][a-z0-9._-]*$","case":"lower","description":"A host","examples":["node1"]},
    {"name":"org","pattern":"^[a-z0-9][a-z0-9._-]*$","case":"lower","description":"An organization","examples":["acme"]},
    {"name":"person","pattern":"^[a-z0-9][a-z0-9._-]*$","case":"lower","description":"A person","examples":["alex"]},
    {"name":"place","pattern":"^[a-z0-9][a-z0-9._/-]*$","case":"lower","description":"A place; nested places use `/`","examples":["de/berlin"]},
    {"name":"project","pattern":"^[a-z0-9][a-z0-9._-]*$","case":"lower","description":"A project","examples":["demo"]}
  ],
  "relations": [
    {"name":"about","from":["memory"],"to":["entity"],"description":"The memory is about the thing (stronger than a mention)","roles":[]},
    {"name":"contradicts","from":["memory"],"to":["memory"],"description":"The source contradicts the target","roles":[]},
    {"name":"depends_on","from":["memory","entity"],"to":["memory","entity"],"description":"The source depends on, is blocked by or waits for the target","roles":[]},
    {"name":"derived_from","from":["memory"],"to":["memory"],"description":"Reserved: the insight was consolidated from the source memory","roles":[]},
    {"name":"elaborates","from":["memory"],"to":["memory"],"description":"The source adds detail to the target","roles":[]},
    {"name":"happened_at","from":["memory","event"],"to":["place"],"description":"The source happened at the place","roles":[]},
    {"name":"located_at","from":["entity"],"to":["place","host"],"description":"The thing is located at the place or host","roles":[]},
    {"name":"member_of","from":["entity"],"to":["org","project"],"description":"The thing is a member of the organization or project","roles":[]},
    {"name":"owned_by","from":["entity"],"to":["person","org"],"description":"The thing is owned by the person or organization","roles":[]},
    {"name":"part_of","from":["entity"],"to":["entity"],"description":"The thing is part of the target thing","roles":[]},
    {"name":"related","from":["memory","entity"],"to":["memory","entity"],"description":"The ends are related","roles":[]},
    {"name":"supersedes","from":["memory"],"to":["memory"],"description":"Reserved: the memory replaces the target","roles":[]}
  ],
  "kinds": {
    "event": {"description":"Something that happened"},
    "fact": {"description":"A statement believed to be true"},
    "insight": {"description":"A synthesis of other memories; created only by consolidation"},
    "note": {"description":"A free-form note; the default kind"},
    "preference": {"description":"A stated or observed preference"},
    "procedure": {"description":"Steps to do something"},
    "reference": {"description":"A pointer to something outside memi; nothing is fetched"}
  },
  "types": {
    "reference": {
      "kind":"reference",
      "description":"A pointer to something outside memi. Use summary for its title and text for our own summary (initially empty). Only OKF sync automatically fills author_description.",
      "behavior":"current", "identity":["place"], "on_match":"patch",
      "fields": {
        "place":{"type":"string","required":true,"description":"Exact location, such as a URL, a file path or a shelf position"},
        "author_description":{"type":"string","description":"The original author's description, separate from our own summary"},
        "outdated":{"type":"boolean","default":false,"description":"Our summary needs review"}
      }
    }
  }
}
"####;

#[test]
fn type_limits_have_the_same_shape_in_all_three_formats() {
    let json = json(
        r#"{"kind":"note","description":"Sample","behavior":"record","limits":{"summary":{"warn_above":100}}}"#,
    );
    let yaml = parse(Format::Yaml, "kind: note\ndescription: Sample\nbehavior: record\nlimits:\n  summary:\n    warn_above: 100\n").unwrap();
    let toml = toml(
        "kind = 'note'\ndescription = 'Sample'\nbehavior = 'record'\n[limits]\nsummary = { warn_above = 100 }\n",
    );
    for input in [json, yaml, toml] {
        let ty: memi::vocab::MemoryType = serde_json::from_value(input).unwrap();
        let output = serde_json::to_value(ty).unwrap();
        assert_eq!(
            output["limits"],
            serde_json::json!({"summary":{"warn_above":100}})
        );
        for unset in ["embed", "expire", "forget"] {
            assert!(output.get(unset).is_none());
        }
    }
}

#[test]
fn software_toml_is_the_former_json() {
    assert_eq!(
        toml(include_str!("../docs/packages/software.toml")),
        json(SOFTWARE_JSON)
    );
}

#[test]
fn commitments_toml_is_the_former_json() {
    assert_eq!(
        toml(include_str!("../docs/packages/commitments.toml")),
        json(COMMITMENTS_JSON)
    );
}

#[test]
fn personal_toml_is_the_former_json() {
    assert_eq!(
        toml(include_str!("../docs/packages/personal.toml")),
        json(PERSONAL_JSON)
    );
}

#[test]
fn infrastructure_toml_has_the_former_json_and_more() {
    assert_eq!(
        toml(include_str!("../docs/packages/infrastructure.toml")),
        json(INFRASTRUCTURE_JSON)
    );
}

#[test]
fn core_toml_is_the_former_json() {
    assert_eq!(toml(include_str!("../src/core.toml")), json(CORE_JSON));
}

#[test]
fn package_lua_files_are_adjacent_bounded_and_unambiguous() {
    use serde_json::json;
    use std::{fs, os::unix::fs::symlink};
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path().join("package");
    fs::create_dir(&root).unwrap();
    let source =
        "return {type='view',name='answer',description='Answer',run=function() return 42 end}\n";
    fs::write(root.join("answer.lua"), source).unwrap();
    fs::write(root.join("binary.lua"), [0xff]).unwrap();
    fs::write(root.join("large.lua"), vec![b'x'; 65_537]).unwrap();
    fs::write(parent.path().join("outside.lua"), "return 0").unwrap();
    symlink("../outside.lua", root.join("escape.lua")).unwrap();
    for (name, text) in [
        (
            "package.json",
            r#"{"name":"answers","description":"Answers","lua_files":["answer.lua"]}"#,
        ),
        (
            "package.yaml",
            "name: answers\ndescription: Answers\nlua_files: [answer.lua]\n",
        ),
        (
            "package.toml",
            "name = 'answers'\ndescription = 'Answers'\nlua_files = ['answer.lua']\n",
        ),
    ] {
        let file = root.join(name);
        fs::write(&file, text).unwrap();
        let resolved = memi::package_file::load(&file).unwrap();
        assert_eq!(resolved["lua"], json!([source]));
        assert!(resolved.get("lua_files").is_none());
    }
    let file = root.join("package.json");
    for source in [
        "missing.lua",
        "../outside.lua",
        "escape.lua",
        "binary.lua",
        "large.lua",
        ".",
        "/outside.lua",
    ] {
        fs::write(
            &file,
            json!({"name":"answers","description":"Answers","lua_files":[source]}).to_string(),
        )
        .unwrap();
        let error = memi::package_file::load(&file).unwrap_err();
        assert!(error.message.contains(source), "{error}");
    }
}
