//! A throwaway server for the browser tests, started by web/ui/e2e/fixture.ts. It prints its address, then
//! answers each request line on stdin with one line, and ends with stdin:
//! `{"run": [ARG...]}` runs the CLI, `{"write": REQUEST}` writes records (`memi write --in`),
//! `{"view": VIEW}` and `{"program": SOURCE}` add saved definitions in `home`.
//! `{"clock": "+2h" | null}` starts the server again with that clock (needs `test-hooks`).
//! `{"allow": [SCOPE...]}` starts it again for these scopes only, or for all with an empty list.
//! `{"linkScope": {"from": ID, "to": ID, "scope": NAME}}` moves a link to a scope of its own, as an import can.
//! `{"embedder": "up" | "down" | "hold"}` (which keeps its answers back until the next state) and `{"server": "stop" | "start"}` do what they say.
#[path = "support/fake_embedder.rs"]
mod fake_embedder;
mod support;

use std::{env, fs, io, io::BufRead};

use fake_embedder::FakeEmbedder;
use serde_json::{Value, json};
use support::server::{TestHome, TestServer};

fn main() {
    // `cargo test` runs this target too.
    if env::var_os("MEMI_UI_FIXTURE").is_none() {
        return;
    }
    let fake = FakeEmbedder::start();
    let home = TestHome::new();
    home.embedding_config(&fake.url, "");
    let mut server = Some(TestServer::start(home.clone(), &["--ui"], &[]));
    let url = server.as_ref().unwrap().ui_url();
    let port = url.rsplit(':').next().unwrap().to_owned();
    println!("{url}");
    for line in io::stdin().lock().lines() {
        let request: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let (name, value) = request.as_object().unwrap().iter().next().unwrap();
        let answer = match (name.as_str(), value) {
            ("run", Value::Array(args)) => {
                let args: Vec<&str> = args.iter().map(|arg| arg.as_str().unwrap()).collect();
                server.as_ref().unwrap().ok(&args)
            }
            ("write", request) => {
                let file = home.path().join("write.json");
                fs::write(&file, request.to_string()).unwrap();
                let file = file.to_str().unwrap();
                server.as_ref().unwrap().ok(&["write", "--in", file])
            }
            ("view", definition) => {
                let file = home.path().join("view.json");
                fs::write(&file, definition.to_string()).unwrap();
                server.as_ref().unwrap().ok(&[
                    "saved",
                    "add",
                    file.to_str().unwrap(),
                    "--scope",
                    "home",
                ])
            }
            ("program", Value::String(source)) => {
                let file = home.path().join("program.lua");
                fs::write(&file, source).unwrap();
                server.as_ref().unwrap().ok(&[
                    "saved",
                    "add",
                    file.to_str().unwrap(),
                    "--scope",
                    "home",
                ])
            }
            ("package", package) => {
                let mut definition = package["definition"].clone();
                let mut files = Vec::new();
                for (i, program) in package["programs"].as_array().unwrap().iter().enumerate() {
                    let name = format!("program_{i}.lua");
                    fs::write(home.path().join(&name), program.as_str().unwrap()).unwrap();
                    files.push(name);
                }
                definition["lua_files"] = json!(files);
                let file = home.path().join("definition.json");
                fs::write(&file, definition.to_string()).unwrap();
                server
                    .as_ref()
                    .unwrap()
                    .ok(&["package", "apply", "--in", file.to_str().unwrap()])
            }
            ("importDefinitions", Value::Array(records)) => {
                let header = json!({"type":"header","format":"memi-export","version":4,"schema":4,"exported_at":"2026-01-01T00:00:00Z"});
                let mut contents = String::new();
                for record in std::iter::once(&header).chain(records) {
                    contents.push_str(&record.to_string());
                    contents.push('\n');
                }
                let file = home.path().join("definitions.jsonl");
                fs::write(&file, contents).unwrap();
                let result =
                    server
                        .as_ref()
                        .unwrap()
                        .ok(&["import", "--in", file.to_str().unwrap()]);
                assert_eq!(result["rejected"], json!([]), "{result}");
                result
            }
            ("lua", enabled) => {
                drop(server.take());
                let enabled = enabled.as_bool().unwrap();
                home.embedding_config(&fake.url, &format!("\n[lua]\nenabled = {enabled}\n"));
                server = Some(TestServer::start(
                    home.clone(),
                    &["--ui", "--http-port", &port],
                    &[],
                ));
                json!(cfg!(feature = "lua") && enabled)
            }
            ("embedder", state) => {
                let down = state == "down";
                fake.configure(|behavior| {
                    behavior.errors.clear();
                    if let Some(held) = behavior.response_gate.take() {
                        held.cancel();
                    }
                    if state == "hold" {
                        behavior.response_gate = Some(Default::default());
                    }
                    if down {
                        let error = (503, "endpoint down".to_owned());
                        behavior.errors.extend(vec![error; 10_000]);
                    }
                });
                json!(null)
            }
            ("clock", wrong) => {
                assert!(cfg!(feature = "test-hooks"), "a clock needs test-hooks");
                drop(server.take());
                let clock = wrong.as_str().map(|by| ("MEMI_TEST_NOW", by));
                let args = ["--ui", "--http-port", &port];
                server = Some(TestServer::start(home.clone(), &args, clock.as_slice()));
                json!(null)
            }
            ("allow", Value::Array(scopes)) => {
                drop(server.take());
                let mut args = vec!["--ui", "--http-port", &port];
                for scope in scopes {
                    args.extend(["--allow-scope", scope.as_str().unwrap()]);
                }
                server = Some(TestServer::start(home.clone(), &args, &[]));
                json!(null)
            }
            ("linkScope", link) => {
                drop(server.take());
                let db = rusqlite::Connection::open(home.path().join("memi.db")).unwrap();
                let [from, to, scope] =
                    ["from", "to", "scope"].map(|name| link[name].as_str().unwrap());
                let moved = db.execute("UPDATE relations SET scope_id=(SELECT id FROM scopes WHERE name=?3) WHERE from_id=?1 AND to_id=?2", [from, to, scope]).unwrap();
                assert_eq!(moved, 1);
                drop(db);
                let args = ["--ui", "--http-port", &port];
                server = Some(TestServer::start(home.clone(), &args, &[]));
                json!(null)
            }
            ("server", state) => {
                server = None;
                if state == "start" {
                    let args = ["--ui", "--http-port", &port];
                    server = Some(TestServer::start(home.clone(), &args, &[]));
                }
                json!(null)
            }
            _ => panic!("unknown request {request}"),
        };
        println!("{answer}");
    }
}
