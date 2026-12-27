//! A throwaway server for the browser tests, started by web/ui/e2e/fixture.ts. It prints its address, then
//! answers each request line on stdin with one line, and ends with stdin:
//! `{"run": [ARG...]}` runs the CLI, `{"write": REQUEST}` writes records (`memi write --in`),
//! `{"view": VIEW}` saves a view in the scope `home` (`memi view save --in`),
//! `{"embedder": "up" | "down"}` and `{"server": "stop" | "start"}` do what they say.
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
            (kind @ ("view" | "operation" | "package"), definition) => {
                let file = home.path().join("definition.json");
                fs::write(&file, definition.to_string()).unwrap();
                let file = file.to_str().unwrap();
                let args = if kind == "package" {
                    vec![kind, "apply", "--in", file]
                } else {
                    vec![kind, "save", "--scope", "home", "--in", file]
                };
                server.as_ref().unwrap().ok(&args)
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
                    if down {
                        let error = (503, "endpoint down".to_owned());
                        behavior.errors.extend(vec![error; 10_000]);
                    }
                });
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
