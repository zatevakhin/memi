mod support;

#[path = "support/fake_embedder.rs"]
mod fake_embedder;

use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    time::Duration,
};

use serde_json::{Value, json};
use support::server::{TestHome, TestServer};

fn server(enabled: bool) -> TestServer {
    let home = TestHome::new();
    fs::write(
        home.path().join("config.toml"),
        format!("[lua]\nenabled = {enabled}\n"),
    )
    .unwrap();
    TestServer::start(home, &[], &[])
}

fn connect(server: &TestServer) -> BufReader<UnixStream> {
    let socket = UnixStream::connect(server.home.socket()).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut socket = BufReader::new(socket);
    send(
        &mut socket,
        json!({"id":0,"method":"hello","params":{"protocol":memi::protocol::VERSION}}),
    );
    assert!(receive(&mut socket).get("result").is_some());
    socket
}

fn send(socket: &mut BufReader<UnixStream>, mut frame: Value) {
    frame["jsonrpc"] = json!("2.0");
    writeln!(socket.get_mut(), "{frame}").unwrap();
}

fn receive(socket: &mut BufReader<UnixStream>) -> Value {
    let mut line = String::new();
    assert_ne!(socket.read_line(&mut line).unwrap(), 0);
    serde_json::from_str::<memi::package_file::JsonValue>(&line)
        .unwrap()
        .0
}

fn request(socket: &mut BufReader<UnixStream>, method: &str, params: Value) -> Value {
    send(socket, json!({"id":1,"method":method,"params":params}));
    receive(socket)
}

#[test]
#[cfg(feature = "lua")]
fn raised_values_reach_only_the_caller() {
    let server = server(true);
    server.ok(&["write", "--scope", "test", "seed"]);
    let mut socket = connect(&server);
    for (name, source) in [
        ("local.child", "\nassert(false, 'record changed')"),
        ("local.parent", "return memi.view('local.child', {})"),
    ] {
        let saved = request(
            &mut socket,
            "view.save",
            json!({"scope":"test","name":name,"description":"Diagnostic","lua":source}),
        );
        assert_eq!(saved["result"]["revision"], 1, "{saved}");
    }
    let before = server.ok(&["events"]);
    for (script, expected) in [
        ("error('stop')", "stop"),
        ("error({secret='private'})", "table"),
        ("error(42)", "number"),
        ("error(string.rep('bounded', 10000))", "bounded"),
    ] {
        let reply = request(
            &mut socket,
            "lua.eval",
            json!({"scopes":["test"],"script":script}),
        );
        let error = &reply["error"];
        assert_eq!(error["data"]["code"], "lua_error", "{error}");
        let text = error["message"].as_str().unwrap();
        assert!(text.contains(expected), "{error}");
        assert!(!text.contains("private") && !text.contains("stack traceback"));
        assert!(text.len() < 2048);
    }
    let reply = request(
        &mut socket,
        "query",
        json!({"scopes":["test"],"view":"local.parent"}),
    );
    let error = &reply["error"];
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("record changed"), "{error}");
    let details = &error["data"]["details"];
    assert_eq!(details["line"], 2, "{error}");
    assert_eq!(details["phase"], "execute");
    assert_eq!(
        details["call_chain"],
        json!(["local.parent", "local.child"])
    );
    assert_eq!(server.ok(&["events"])["events"], before["events"]);
}

#[test]
fn programmable_package_installation_is_not_invocation() {
    let server = server(true);
    let mut socket = connect(&server);
    let mut definition = json!({
        "name":"programs", "description":"Example programs",
        "views":{"answer":{"description":"An answer", "lua":"error('not at publication')"}},
        "operations":{"add":{"description":"Add a note", "lua":"return memi.write({text='not at publication'})"}}
    });
    let apply = |socket: &mut BufReader<UnixStream>, definition: &Value| {
        request(socket, "package.apply", json!({"definition":definition}))
    };
    let published = apply(&mut socket, &definition);
    assert_eq!(published["result"]["version"], 1, "{published}");
    let bound = request(
        &mut socket,
        "package.bind",
        json!({"package":"programs", "pattern":"test"}),
    );
    assert_eq!(bound["result"]["changed"], true, "{bound}");
    assert_eq!(server.ok(&["query", "--scope", "test"])["items"], json!([]));

    let original = definition.clone();
    if cfg!(feature = "lua") {
        definition["views"]["answer"]["lua"] = json!("return )");
        let error = apply(&mut socket, &definition);
        assert_eq!(
            error["error"]["data"]["code"], "invalid_argument",
            "{error}"
        );
        assert_eq!(error["error"]["data"]["details"]["line"], 1, "{error}");
    }
    definition = original.clone();
    definition["views"]["answer"]["query"] = json!({});
    let error = apply(&mut socket, &definition);
    assert_eq!(
        error["error"]["data"]["code"], "invalid_argument",
        "{error}"
    );
    definition = original.clone();
    definition["operations"]["answer"] = definition["operations"]["add"].clone();
    let error = apply(&mut socket, &definition);
    assert_eq!(
        error["error"]["data"]["code"], "invalid_argument",
        "{error}"
    );
    let unchanged = apply(&mut socket, &original);
    assert_eq!(
        unchanged["result"]["version"], bound["result"]["version"],
        "{unchanged}"
    );
    assert_eq!(unchanged["result"]["changed"], false, "{unchanged}");
}

#[test]
fn computed_view_is_not_a_page_and_stays_within_package_bindings() {
    if !cfg!(feature = "lua") {
        return;
    }
    let server = server(true);
    for scope in ["test", "other"] {
        server.ok(&["write", "--scope", scope, scope]);
    }
    let mut socket = connect(&server);
    let package = request(
        &mut socket,
        "package.apply",
        json!({"definition":{
            "name":"answers","description":"Answers","views":{
                "flag":{"description":"Test result","lua":"local n = 0 for _ in memi.query({}) do n += 1 end return n ~= 1"}
            }
        }}),
    );
    assert_eq!(package["result"]["version"], 1, "{package}");
    server.ok(&["package", "bind", "answers", "test"]);
    let result = request(
        &mut socket,
        "query",
        json!({"scopes":["*"],"view":"answers.flag"}),
    );
    let value = &result["result"];
    assert_eq!(value["value"], false, "{result}");
    assert_eq!(value["searched_scopes"], json!(["test"]));
    assert_eq!(value["view"], json!({"name":"answers.flag","revision":1}));
    assert!(value.get("items").is_none() && value.get("next_cursor").is_none());
    // A default scope is literal, even if its stored name ends in a star.
    server.ok(&["write", "--scope", "fleet:*", "literal"]);
    server.ok(&["write", "--scope", "fleet:a", "outside"]);
    server.ok(&["package", "bind", "answers", "fleet:*"]);
    let literal = request(
        &mut socket,
        "query",
        json!({"default_scope":"fleet:*","view":"answers.flag"}),
    );
    assert_eq!(literal["result"]["searched_scopes"], json!(["fleet:*"]));
    assert_eq!(literal["result"]["value"], false, "{literal}");
    for extra in [
        json!({"limit":1}),
        json!({"cursor":"previous"}),
        json!({"source":"override"}),
    ] {
        let mut params = extra;
        params["scopes"] = json!(["*"]);
        params["view"] = json!("answers.flag");
        let result = request(&mut socket, "query", params);
        assert_eq!(
            result["error"]["data"]["code"], "invalid_argument",
            "{result}"
        );
    }
    let result = request(
        &mut socket,
        "query",
        json!({"scopes":["other"],"view":"answers.flag"}),
    );
    assert_eq!(result["result"]["searched_scopes"], json!([]), "{result}");
    assert_eq!(
        result["result"].get("value"),
        Some(&Value::Null),
        "{result}"
    );
}

#[test]
fn nested_views_share_authority_without_sharing_globals() {
    if !cfg!(feature = "lua") {
        return;
    }
    let fake = fake_embedder::FakeEmbedder::start();
    let home = TestHome::new();
    home.embedding_config(&fake.url, "\n[lua]\nenabled = true\n");
    let server = TestServer::start(home, &[], &[]);
    for scope in ["test", "other"] {
        server.ok(&["write", "--scope", scope, scope]);
    }
    let mut socket = connect(&server);
    let package = request(
        &mut socket,
        "package.apply",
        json!({"definition":{
            "name":"answers","description":"Answers","views":{
                "rows":{"description":"Rows","query":{}},
                "double":{"description":"Double","parameters":{"n":{"type":"integer"}},"lua":"assert(secret == nil and _G.secret == nil) return args.n * 2"},
                "outer":{"description":"Outer","lua":"secret = true local n = 0 for _ in memi.view('answers.rows', {}) do n += 1 end return {n, memi.view('answers.double', {n=2}), memi.view('answers.double', {n=3})}"},
                "cycle":{"description":"Cycle","lua":"pcall(function() return memi.view('answers.outer-cycle', {}) end) return true"},
                "outer-cycle":{"description":"Outer cycle","lua":"return memi.view('answers.cycle', {})"},
                "bad":{"description":"Bad","lua":"pcall(function() return memi.view('answers.absent', {}) end) return true"},
                "self":{"description":"Self","lua":"return memi.view('answers.self', {})"},
                "peek":{"description":"Count tentative writes","lua":"local n = 0 for _ in memi.query({text_contains='tentative'}) do n += 1 end return n"},
                "write":{"description":"Disallowed write","lua":"pcall(memi.write, {text='forbidden'}) return true"},
                "scope":{"description":"Disallowed scope","lua":"pcall(memi.query, {scopes={'other'}}) return true"},
                "semantic":{"description":"Disallowed embedding","lua":"pcall(memi.recall, {query='tentative',mode='semantic'}) return true"},
                "budget":{"description":"Many small calls","lua":"for _=1,1025 do pcall(memi.view, 'answers.double', {n=2}) end return true"}
            }
        }}),
    );
    assert_eq!(package["result"]["version"], 1, "{package}");
    server.ok(&["package", "bind", "answers", "test"]);
    let run = |socket: &mut BufReader<UnixStream>, name| {
        request(socket, "query", json!({"scopes":["*"],"view":name}))
    };
    let value = run(&mut socket, "answers.outer");
    assert_eq!(value["result"]["value"], json!([1, 4, 6]), "{value}");
    let cycle = run(&mut socket, "answers.cycle");
    assert_eq!(cycle["error"]["data"]["code"], "lua_cycle", "{cycle}");
    assert_eq!(
        cycle["error"]["data"]["details"]["call_chain"],
        json!(["answers.cycle", "answers.outer-cycle", "answers.cycle"])
    );
    let missing = run(&mut socket, "answers.bad");
    assert_eq!(missing["error"]["data"]["code"], "not_found", "{missing}");
    for (name, code) in [
        ("answers.self", "lua_cycle"),
        ("answers.budget", "lua_limit"),
    ] {
        let result = run(&mut socket, name);
        assert_eq!(result["error"]["data"]["code"], code, "{result}");
    }
    let write = |socket: &mut BufReader<UnixStream>, name: &str, mode: &str| {
        request(
            socket,
            "lua.write",
            json!({
                "scopes":["test"], "mode":mode,
                "script":format!("memi.write({{text='tentative'}}) return memi.view('{name}', {{}})")
            }),
        )
    };
    let read = run(&mut socket, "answers.semantic");
    assert_eq!(read["result"]["value"], true, "{read}");
    let retrieval_requests = || {
        fake.requests()
            .iter()
            .filter(|request| request.input.iter().any(|text| text.contains("tentative")))
            .count()
    };
    assert_eq!(retrieval_requests(), 1);
    let preview = write(&mut socket, "answers.peek", "preview");
    assert_eq!(preview["result"]["value"], 1, "{preview}");
    assert_eq!(preview["result"]["committed"], false, "{preview}");
    for (name, code) in [
        ("answers.write", "permission_denied"),
        ("answers.scope", "permission_denied"),
        ("answers.semantic", "invalid_argument"),
    ] {
        let result = write(&mut socket, name, "commit");
        assert_eq!(result["error"]["data"]["code"], code, "{result}");
    }
    assert_eq!(run(&mut socket, "answers.peek")["result"]["value"], 0);
    assert_eq!(retrieval_requests(), 1);
}

#[cfg(feature = "lua")]
#[test]
fn named_write_nested_limits_and_conversion_are_fatal() {
    let server = server(true);
    server.ok(&["write", "--scope", "test", "seed"]);
    let mut socket = connect(&server);
    let mut views = json!({
        "bad":{"description":"Invalid host argument", "lua":"pcall(memi.stats, {scope=function() end}); return true"},
        "link":{"description":"Forbidden link", "lua":"pcall(memi.link, {}); return true"},
        "last":{"description":"Leaf", "lua":"return {false, 0, {ok=true}}"}
    });
    let mut next = "last".to_owned();
    for i in 1..=64 {
        let name = format!("step{i}");
        views[&name] = json!({"description":"Forward", "lua":format!("return memi.view('chain.{next}', {{}})")});
        next = name;
    }
    let applied = request(
        &mut socket,
        "package.apply",
        json!({"definition":{
            "name":"chain", "description":"Nested calls", "views":views,
            "operations":{"run":{"description":"Stage and read", "parameters":{"target":{"type":"string"}},
                "lua":"memi.write({text='staged'}); local _, v = pcall(memi.view, args.target, {}); return v"}}
        }}),
    );
    assert_eq!(applied["result"]["version"], 1, "{applied}");
    server.ok(&["package", "bind", "chain", "test"]);
    let mut invoke = |target| {
        request(
            &mut socket,
            "write",
            json!({
                "scope":"test", "operation":"chain.run", "parameters":{"target":target}
            }),
        )
    };
    let bad = invoke("chain.bad");
    assert_eq!(bad["error"]["data"]["code"], "invalid_argument", "{bad}");
    assert_eq!(
        bad["error"]["data"]["details"]["phase"], "conversion",
        "{bad}"
    );
    for (target, code) in [
        ("chain.step64", "lua_limit"),
        ("chain.step16", "lua_limit"),
        ("chain.link", "permission_denied"),
        ("chain.run", "not_found"),
    ] {
        let failed = invoke(target);
        assert_eq!(failed["error"]["data"]["code"], code, "{failed}");
    }
    assert_eq!(
        server.ok(&["query", "--scope", "test"])["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let valid = invoke("chain.step15");
    assert_eq!(
        valid["result"]["value"],
        json!([false, 0, {"ok":true}]),
        "{valid}"
    );
    assert_eq!(valid["result"]["committed"], true);
}

#[cfg(all(feature = "lua", feature = "test-hooks"))]
#[test]
fn nested_view_cancellation_rolls_back_parent() {
    let home = TestHome::new();
    fs::write(home.path().join("config.toml"), "[lua]\nenabled = true\n").unwrap();
    let barrier = home.path().join("child-iterator");
    let server = TestServer::start(
        home,
        &[],
        &[("MEMI_TEST_LUA_ITERATOR_BARRIER", barrier.to_str().unwrap())],
    );
    server.ok(&["write", "--scope", "test", "seed"]);
    let mut socket = connect(&server);
    let saved = request(
        &mut socket,
        "view.save",
        json!({
            "scope":"test", "name":"local.child", "description":"Open iterator",
            "lua":"return memi.query({})() ~= nil"
        }),
    );
    assert_eq!(saved["result"]["revision"], 1, "{saved}");
    let events = server.ok(&["events"]);
    send(
        &mut socket,
        json!({"id":9,"method":"lua.write","params":{
            "scopes":["test"],"mode":"commit",
            "script":"memi.write({text='staged'}); pcall(memi.view, 'local.child', {}); return true"
        }}),
    );
    let until = std::time::Instant::now() + Duration::from_secs(2);
    while !barrier.exists() && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        barrier.exists(),
        "child iterator did not open: {}",
        receive(&mut socket)
    );
    send(&mut socket, json!({"method":"cancel","params":{"id":9}}));
    let response = receive(&mut socket);
    assert_eq!(
        response["error"]["data"]["code"], "interrupted",
        "{response}"
    );
    let items = server.ok(&["query", "--scope", "test"]);
    assert_eq!(items["items"].as_array().unwrap().len(), 1);
    assert_eq!(items["items"][0]["text"], "seed");
    assert_eq!(server.ok(&["events"])["events"], events["events"]);
    assert_eq!(
        server.ok(&["write", "--scope", "test", "after cancel"])["created"],
        true
    );
}

#[cfg(feature = "lua")]
#[test]
fn named_operation_previews_commits_and_rolls_back_conflicts() {
    let server = server(true);
    let seed = |text| server.ok(&["write", "--scope", "test", text])["memory"]["id"].clone();
    let first = seed("first");
    let second = seed("second");
    let mut socket = connect(&server);
    let definition = json!({
        "scope":"test", "name":"local.correct", "description":"Correct two notes",
        "parameters":{"first":{"type":"string"}, "second":{"type":"string"},
                      "version":{"type":"integer"}},
        "lua":r#"
            memi.write({id=args.first, text='corrected first', expected_version=1})
            memi.write({id=args.second, text='corrected second', expected_version=args.version})
            return 2
        "#
    });
    assert_eq!(
        request(&mut socket, "operation.save", definition)["result"]["revision"],
        1
    );
    let invoke = |socket: &mut BufReader<UnixStream>, version, dry_run| {
        request(
            socket,
            "write",
            json!({"scope":"test", "operation":"local.correct", "dry_run":dry_run,
            "parameters":{"first":first,"second":second,"version":version}}),
        )
    };
    let get =
        |id: &Value| server.ok(&["get", "--no-touch", id.as_str().unwrap()])["memories"][0].clone();
    let preview = invoke(&mut socket, 1, true);
    let preview = &preview["result"];
    assert_eq!(preview["operation"], "local.correct", "{preview}");
    assert_eq!(preview["revision"], 1);
    assert_eq!(preview["value"], 2);
    assert_eq!(preview["committed"], false);
    assert_eq!(preview["changes"][0]["ids"], json!([first]));
    assert_eq!(preview["changes"][1]["ids"], json!([second]));
    assert_eq!(preview["changes"][0]["fields"], json!(["text"]));
    assert_eq!(get(&first)["text"], "first");
    assert_eq!(get(&second)["text"], "second");

    server.ok(&[
        "write",
        "--id",
        second.as_str().unwrap(),
        "intervening edit",
    ]);
    let conflict = invoke(&mut socket, 1, false);
    assert_eq!(conflict["error"]["data"]["code"], "conflict", "{conflict}");
    assert_eq!(get(&first)["version"], 1);
    assert_eq!(get(&second)["text"], "intervening edit");
    let commit = invoke(&mut socket, 2, false);
    assert_eq!(commit["result"]["committed"], true, "{commit}");
    assert_eq!(commit["result"]["changes"][0], preview["changes"][0]);
    assert_eq!(get(&first)["text"], "corrected first");
    assert_eq!(get(&second)["text"], "corrected second");
}

#[test]
fn saved_programs_keep_category_scope_and_source() {
    let server = server(false);
    let seed = server.ok(&["write", "--scope", "test", "seed"]);
    let mut socket = connect(&server);
    let source = "return memi.write({text='not at publication'})";
    let mut definition = json!({
        "scope":"test", "name":"local.example", "description":"Example", "lua":source
    });
    let file = server.home.path().join("op.json");
    let source_file = server.home.path().join("example.lua");
    fs::write(&source_file, source).unwrap();
    fs::write(
        &file,
        json!({"name":"local.example","description":"Example","lua_file":"example.lua"})
            .to_string(),
    )
    .unwrap();
    let saved = server.ok(&[
        "operation",
        "save",
        "--scope",
        "test",
        "--in",
        file.to_str().unwrap(),
    ]);
    assert_eq!(saved["revision"], 1, "{saved}");
    fs::remove_file(source_file).unwrap();
    fs::remove_file(file).unwrap();
    definition["expected_version"] = json!(1);
    let collision = request(&mut socket, "view.save", definition);
    assert_eq!(
        collision["error"]["data"]["code"], "conflict",
        "{collision}"
    );
    let stale = request(
        &mut socket,
        "operation.remove",
        json!({
            "scope":"test","name":"local.example","expected_version":2
        }),
    );
    assert_eq!(stale["error"]["data"]["code"], "conflict", "{stale}");
    let listed = server.ok(&["catalog", "--scope", "test"]);
    assert_eq!(listed["operations"][0]["category"], "operation");
    assert_eq!(listed["operations"][0]["available"], false);
    assert!(listed["operations"][0].get("lua").is_none());
    let saved_view = request(
        &mut socket,
        "view.save",
        json!({
            "scope":"test", "name":"local.example-read", "description":"Example read", "lua":"return false"
        }),
    );
    assert_eq!(saved_view["result"]["revision"], 1, "{saved_view}");
    let saved_query = request(
        &mut socket,
        "view.save",
        json!({
            "scope":"test", "name":"local.notes", "description":"Notes", "query":{"kind":"note"}
        }),
    );
    assert_eq!(saved_query["result"]["revision"], 1, "{saved_query}");
    let home = server.home.clone();
    drop(socket);
    drop(server);
    let server = TestServer::start(home, &[], &[]);
    let mut socket = connect(&server);
    let detail = server.ok(&["catalog", "--scope", "test", "--operation", "local.example"]);
    assert_eq!(detail["operations"][0]["lua"], source);
    let query = request(
        &mut socket,
        "query",
        json!({"scopes":["test"],"view":"local.example"}),
    );
    assert_eq!(query["error"]["data"]["code"], "not_found", "{query}");
    let rows = server.ok(&["query", "--scope", "test"]);
    assert_eq!(rows["items"].as_array().unwrap().len(), 1);
    assert_eq!(rows["items"][0]["id"], seed["memory"]["id"]);
    let read = request(
        &mut socket,
        "query",
        json!({"scopes":["test"],"view":"local.example-read"}),
    );
    assert_eq!(read["error"]["data"]["code"], "lua_unavailable", "{read}");
    let notes = server.ok(&["query", "--scope", "test", "--view", "local.notes"]);
    assert_eq!(notes["items"], rows["items"]);
    let wildcard = request(
        &mut socket,
        "query",
        json!({"scopes":["*"],"view":"local.notes"}),
    );
    assert_eq!(
        wildcard["error"]["data"]["code"], "invalid_argument",
        "{wildcard}"
    );
}

#[test]
fn build_matrix_and_runtime_switch() {
    for enabled in [false, true] {
        let server = server(enabled);
        let mut socket = connect(&server);
        let result = request(&mut socket, "lua.eval", json!({"script":"return 6 * 7"}));
        if enabled && cfg!(feature = "lua") {
            assert_eq!(result["result"]["value"], 42, "{result}");
        } else {
            assert_eq!(
                result["error"]["data"]["code"], "lua_unavailable",
                "{result}"
            );
        }
        assert_eq!(server.ok(&["query"])["items"], json!([]));
    }
}

#[cfg(feature = "lua")]
fn eval(socket: &mut BufReader<UnixStream>, script: &str) -> Value {
    request(socket, "lua.eval", json!({"script":script}))
}

#[cfg(feature = "lua")]
#[test]
fn lua_protected_call_preserves_raised_strings() {
    let server = server(true);
    let response = eval(
        &mut connect(&server),
        r#"
        local ok, err = pcall(error, "exact string", 0)
        local asserted, message = pcall(function() assert(false, "assertion detail") end)
        return not ok and err == "exact string" and not asserted
            and type(message) == "string" and string.find(message, "assertion detail", 1, true) ~= nil
        "#,
    );
    assert_eq!(response["result"]["value"], true, "{response}");
}

#[cfg(feature = "lua")]
#[test]
fn lua_protected_call_preserves_raised_identity() {
    let server = server(true);
    let response = eval(
        &mut connect(&server),
        r#"
        local raised = {reason = "expected"}
        local function raise(arg) assert(arg == raised); error(arg) end
        local ok, caught = pcall(raise, raised)
        local handled = {}
        local received
        local xok, result = xpcall(raise, function(err)
            received = err
            return handled
        end, raised)
        local _, boolean = pcall(error, false)
        local _, nothing = pcall(error, nil)
        return not ok and caught == raised and not xok and received == raised
            and result == handled and boolean == false and nothing == nil
        "#,
    );
    assert_eq!(response["result"]["value"], true, "{response}");
}

#[cfg(feature = "lua")]
#[test]
fn lua_protected_call_uses_native_handler_failure() {
    let server = server(true);
    let response = eval(
        &mut connect(&server),
        r#"
        local ok, err = xpcall(function() error("original", 0) end,
            function() error("handler failure", 0) end)
        return not ok and err == "error in error handling"
        "#,
    );
    assert_eq!(response["result"]["value"], true, "{response}");
}

#[cfg(feature = "lua")]
#[test]
fn lua_protected_call_exposes_readable_host_errors() {
    let server = server(true);
    let response = eval(
        &mut connect(&server),
        r#"
        local ok, missing = pcall(memi.get, "mem_missing")
        local xok, invalid = xpcall(function() return memi.query({limit = 1}) end, tostring)
        local rethrown, same = pcall(error, missing)
        return not ok and string.find(tostring(missing), "not_found", 1, true) ~= nil
            and not xok and string.find(invalid, "invalid_argument", 1, true) ~= nil
            and not rethrown and same == missing
        "#,
    );
    assert_eq!(response["result"]["value"], true, "{response}");
}

#[cfg(feature = "lua")]
#[test]
fn no_shared_state_or_arbitrary_io() {
    let server = server(true);
    let mut socket = connect(&server);
    assert_eq!(
        eval(&mut socket, "secret = 42; return secret")["result"]["value"],
        42
    );
    let result = eval(
        &mut socket,
        r#"
        local ok = pcall(function() memi.write = function() end end)
        return secret == nil and not ok and require == nil and loadstring == nil
            and io == nil and os == nil and debug == nil and print == nil
    "#,
    );
    assert_eq!(result["result"]["value"], true, "{result}");
}

#[cfg(feature = "lua")]
#[test]
fn preserve_computed_data() {
    let server = server(true);
    let fraction = 0.9007199254740993_f64;
    let result = request(
        &mut connect(&server),
        "lua.eval",
        json!({"script":"return args.n", "parameters":{"n":fraction}}),
    );
    assert_eq!(result["result"]["value"].as_f64(), Some(fraction));
    let zero = eval(&mut connect(&server), "return -0.0");
    assert_eq!(
        zero["result"]["value"].as_f64().unwrap().to_bits(),
        (-0.0_f64).to_bits()
    );
    let result = request(
        &mut connect(&server),
        "lua.eval",
        json!({
            "script":"return {sum = args.a + args.b, nested = {false, 0, 'text', args.null, args.empty}, empty = {}}",
            "parameters":{"a":20,"b":22,"null":null,"empty":[]}
        }),
    );
    assert_eq!(
        result["result"]["value"],
        json!({"sum":42,"nested":[false,0,"text",null,[]],"empty":{}}),
        "{result}"
    );
}

#[cfg(feature = "lua")]
#[test]
fn graph_is_not_an_unrestricted_search() {
    let server = server(true);
    let visible = server.ok(&["--scope", "visible", "write", "visible memory"]);
    let hidden = server.ok(&["--scope", "hidden", "write", "hidden memory"]);
    let args = json!({"node":visible["memory"]["id"],"hidden":hidden["memory"]["id"]});
    let result = request(
        &mut connect(&server),
        "lua.eval",
        json!({
            "scopes":["visible"], "parameters":args,
            "script":r#"
            local graph = memi.graph({node=args.node, depth=2})
            local visible = memi.get(args.node)
            local hidden = pcall(memi.get, args.hidden)
            assert(not pcall(memi.history, args.hidden))
            assert(not pcall(memi.graph, {node=args.hidden, scopes={'*'}}))
            assert(memi.stats({scope='*'}).scopes.hidden == nil)
            local broadened = pcall(memi.stats, {scope='hidden'})
            return {graph=graph, visible=visible.id, hidden=hidden, broadened=broadened}
        "#
        }),
    );
    let value = &result["result"]["value"];
    assert_eq!(value["visible"], args["node"], "{result}");
    assert_eq!(value["graph"]["nodes"][0]["id"], args["node"]);
    assert_eq!(value["graph"]["truncated"], false);
    assert_eq!(value["hidden"], false);
    assert_eq!(value["broadened"], false);
    assert!(!value.to_string().contains(args["hidden"].as_str().unwrap()));
}

#[cfg(feature = "lua")]
fn seed_rows(socket: &mut BufReader<UnixStream>, count: usize) -> Vec<Value> {
    (0..count)
        .map(|rank| {
            let response = request(
                socket,
                "write",
                json!({
                    "scope":"test", "type":"expense", "fields":{"amount":rank}, "text":"expense"
                }),
            );
            assert!(response["result"]["memory"]["id"].is_string(), "{response}");
            response["result"]["memory"]["id"].clone()
        })
        .collect()
}

#[cfg(feature = "lua")]
fn install_expenses(server: &TestServer) {
    let package = server.home.path().join("expenses.json");
    fs::write(&package, json!({
        "name":"expenses", "description":"Expenses",
        "types":{"expense":{"description":"Expense", "kind":"fact", "behavior":"record", "fields":{"amount":{"type":"integer"}}}},
        "views":{"ordered":{"description":"Ordered expenses", "query":{"type":"expense", "order_by":{"field":"amount","direction":"asc"}}}}
    }).to_string()).unwrap();
    server.ok(&["package", "apply", "--in", package.to_str().unwrap()]);
    server.ok(&["package", "bind", "expenses", "test"]);
}

#[cfg(all(feature = "lua", feature = "test-hooks"))]
#[test]
fn lua_iterates_one_passive_snapshot_during_a_concurrent_write() {
    let home = TestHome::new();
    fs::write(home.path().join("config.toml"), "[lua]\nenabled = true\n").unwrap();
    let barrier = home.path().join("script-barrier");
    let server = TestServer::start(
        home,
        &[],
        &[("MEMI_TEST_LUA_ITERATOR_BARRIER", barrier.to_str().unwrap())],
    );
    install_expenses(&server);
    let mut other = connect(&server);
    let expected = seed_rows(&mut other, 128);
    let mut reader = connect(&server);
    send(
        &mut reader,
        json!({"id":9,"method":"lua.eval","params":{
            "scopes":["test"],"script":r#"
            local query, view = {}, {}
            for row in memi.query({type='expense', order_by={field='amount', direction='asc'}}) do
                table.insert(query, row.id)
            end
            for row in memi.view('expenses.ordered', {}) do table.insert(view, row.id) end
            return {query=query, view=view, first=memi.get(query[1]).fields.amount,
                history=#memi.history(query[1]).versions, stats=memi.stats().total,
                catalog=memi.catalog({view='expenses.ordered'}).views[1].name}
        "#
        }}),
    );
    let until = std::time::Instant::now() + Duration::from_secs(2);
    while !barrier.exists() && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(5));
    }
    if !barrier.exists() {
        panic!("iterator did not open: {}", receive(&mut reader));
    }
    let edited = request(
        &mut other,
        "write",
        json!({"id":expected[0], "fields":{"amount":1000}}),
    );
    assert_eq!(
        edited["result"]["memory"]["fields"]["amount"], 1000,
        "{edited}"
    );
    seed_rows(&mut other, 1);
    fs::remove_file(barrier).unwrap();
    let response = receive(&mut reader);
    let value = &response["result"]["value"];
    assert_eq!(value["query"], json!(expected), "{response}");
    assert_eq!(value["view"], value["query"]);
    assert_eq!(value["first"], 0);
    assert_eq!(value["history"], 0);
    assert_eq!(value["stats"], 128);
    assert_eq!(value["catalog"], "expenses.ordered");
}

#[cfg(feature = "lua")]
fn row_budget(extra: bool) {
    let server = server(true);
    let mut socket = connect(&server);
    install_expenses(&server);
    seed_rows(&mut socket, 128);
    let response = request(
        &mut socket,
        "lua.write",
        json!({
            "scopes":["test"], "mode":"commit", "parameters":{"extra":extra}, "script":r#"
            for i=1,8 do
                local rows = memi.query({type='expense'})
                assert(rows().id ~= nil)
            end
            if args.extra then pcall(memi.view, 'expenses.ordered', {}) end
            return true
        "#
        }),
    );
    if extra {
        assert_eq!(response["error"]["data"]["code"], "lua_limit", "{response}");
        assert!(
            server.ok(&["write", "writer released after row limit"])["memory"]["id"].is_string()
        );
    } else {
        assert_eq!(response["result"]["value"], true, "{response}");
    }
}

#[cfg(feature = "lua")]
#[test]
fn lua_row_budget_boundary_succeeds() {
    row_budget(false);
}

#[cfg(feature = "lua")]
#[test]
fn lua_row_budget_boundary_rejects_protected_overflow() {
    row_budget(true);
}

#[cfg(feature = "lua")]
#[test]
fn lua_writer_allows_local_retrieval_only() {
    let server = server(true);
    let mut socket = connect(&server);
    let seeded = request(
        &mut socket,
        "write",
        json!({"scope":"test","text":"postgres"}),
    );
    let id = &seeded["result"]["memory"]["id"];
    for script in [
        "pcall(memi.recall, {query='postgres'}); return true",
        "pcall(memi.recall, {query='postgres',mode='semantic'}); return true",
        "pcall(memi.context, {query='postgres'}); return true",
        "pcall(memi.similar, {text='postgres'}); return true",
        "return memi.recall({query='',mode='hybrid'})",
    ] {
        let response = request(
            &mut socket,
            "lua.write",
            json!({"script":format!("memi.write({{id=args.id,text='staged'}})\n{script}"),
                "scopes":["test"],"mode":"commit","parameters":{"id":id}}),
        );
        assert_eq!(
            response["error"]["data"]["code"], "invalid_argument",
            "{response}"
        );
        let history = server.ok(&["history", id.as_str().unwrap()]);
        assert_eq!(history["versions"], json!([]));
    }
    let response = request(
        &mut socket,
        "lua.write",
        json!({"scopes":["test"],"mode":"commit","parameters":{"id":id},"script":r#"
        local results=memi.recall({query='postgres',mode='keyword'})
        assert(memi.context({}).items ~= nil)
        local worked=pcall(memi.similar, {id=args.id})
        assert(not worked) -- Without embeddings the ordinary local operation reports pending.
        return results.results[1].id
    "#}),
    );
    assert_eq!(&response["result"]["value"], id, "{response}");
}

#[cfg(feature = "lua")]
#[test]
fn lua_mutation_is_explicit_and_never_grants_write_access() {
    let home = TestHome::new();
    fs::write(home.path().join("config.toml"), "[lua]\nenabled = true\n").unwrap();
    let script = "return memi.write({text='not allowed'})";
    {
        let server = TestServer::start(home.clone(), &[], &[]);
        let mut socket = connect(&server);
        for source in [script, "return memi.link({})"] {
            let response = eval(&mut socket, source);
            let error = &response["error"]["data"];
            assert_eq!(error["code"], "lua_error", "{response}");
            assert_eq!(error["details"]["phase"], "host", "{response}");
        }
        let response = request(
            &mut socket,
            "lua.write",
            json!({"script":script,"scopes":["test"]}),
        );
        assert_eq!(
            response["error"]["data"]["code"], "invalid_argument",
            "{response}"
        );
        let path = server.home.path().join("authority.lua");
        fs::write(&path, script).unwrap();
        let result = server.run(&[
            "--scope",
            "test",
            "lua",
            "eval",
            "--dry-run",
            "--write",
            "--in",
            path.to_str().unwrap(),
        ]);
        assert!(!result.status.success());
        assert_eq!(server.ok(&["stats"])["total"], 0);
    }
    let server = TestServer::start(home, &["--read-only"], &[]);
    let mut socket = connect(&server);
    for mode in ["preview", "commit"] {
        let response = request(
            &mut socket,
            "lua.write",
            json!({"script":script,"scopes":["test"],"mode":mode}),
        );
        assert_eq!(response["error"]["data"]["code"], "read_only", "{response}");
    }
    assert_eq!(
        eval(&mut socket, "return memi.stats().total")["result"]["value"],
        0
    );
}

#[cfg(feature = "lua")]
#[test]
fn lua_previews_then_commits_a_create_patch_and_link() {
    let server = server(true);
    let mut socket = connect(&server);
    install_expenses(&server);
    let id = &seed_rows(&mut socket, 1)[0];
    let script = r#"
        local a=memi.write({text='receipt',idempotency_key='receipt'})
        local b=memi.write({id=args.id,expected_version=1,fields={amount=42}})
        assert(memi.link({from=a.memory.id,to=b.memory.id,relation='elaborates'}).changed)
        assert(memi.get(args.id).fields.amount == 42)
        assert(#memi.graph({node=a.memory.id}).edges == 1)
        return a.memory.id
    "#;
    let run = |socket: &mut _, mode| {
        request(
            socket,
            "lua.write",
            json!({"script":script,"scopes":["test"],"mode":mode,"parameters":{"id":id}}),
        )
    };
    let preview = run(&mut socket, "preview");
    assert_eq!(preview["result"]["committed"], false, "{preview}");
    let changes = preview["result"]["changes"].as_array().unwrap();
    assert_eq!(
        changes
            .iter()
            .map(|c| c["action"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["created", "updated", "link.added"]
    );
    assert_eq!(changes[1]["ids"], json!([id]));
    assert!(
        changes[1]["fields"]
            .as_array()
            .unwrap()
            .contains(&json!("fields.amount"))
    );
    assert_eq!(
        server.ok(&["--scope", "test", "query"])["items"][0]["fields"]["amount"],
        0
    );
    assert_eq!(
        server.ok(&["history", id.as_str().unwrap()])["versions"],
        json!([])
    );
    let commit = run(&mut socket, "commit");
    assert_eq!(commit["result"]["committed"], true, "{commit}");
    assert_ne!(commit["result"]["value"], preview["result"]["value"]);
    assert_eq!(
        run(&mut socket, "commit")["error"]["data"]["code"],
        "conflict"
    );
    assert_eq!(
        server.ok(&["history", id.as_str().unwrap()])["versions"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[cfg(feature = "lua")]
#[test]
fn lua_open_iterator_keeps_its_order_when_the_sort_key_changes() {
    let server = server(true);
    let mut socket = connect(&server);
    install_expenses(&server);
    let ids = seed_rows(&mut socket, 3);
    let response = request(
        &mut socket,
        "lua.write",
        json!({"scopes":["test"], "mode":"commit", "script":r#"
        local result = {}
        local rows = memi.view('expenses.ordered', {})
        local first = rows()
        result[1] = first.id
        local next_id = memi.view('expenses.ordered', {}) -- also freeze this selection
        next_id()
        local second = next_id().id
        memi.write({id=first.id, fields={amount=7}})
        memi.write({id=second, fields={amount=9}})
        for row in rows do table.insert(result,row.id); if row.id == second then assert(row.fields.amount == 9) end end
        result[4] = memi.view('expenses.ordered', {})().id
        return result
    "#}),
    );
    assert_eq!(
        response["result"]["value"],
        json!([ids[0], ids[1], ids[2], ids[2]]),
        "{response}"
    );
}

#[cfg(feature = "lua")]
fn check_write_rolled_back(script: &str, code: &str, phase: Option<&str>) {
    let server = server(true);
    let mut socket = connect(&server);
    let response = request(
        &mut socket,
        "lua.write",
        json!({"scopes":["test"], "mode":"commit", "script":format!(
            "memi.write({{text='staged',idempotency_key='stage'}})\n{script}"
        )}),
    );
    assert_eq!(response["error"]["data"]["code"], code, "{response}");
    if let Some(phase) = phase {
        assert_eq!(
            response["error"]["data"]["details"]["phase"], phase,
            "{response}"
        );
    }
    if code == "lua_error" {
        assert_eq!(
            response["error"]["data"]["details"]["line"], 2,
            "{response}"
        );
    }
    assert_eq!(server.ok(&["--scope", "test", "query"])["items"], json!([]));
    assert_eq!(server.ok(&["events"])["events"], json!([]));
    assert_eq!(
        server.ok(&["--scope", "test", "write", "--key", "stage", "staged"])["created"],
        true
    );
}

#[cfg(feature = "lua")]
macro_rules! rollback_cases {
    ($($name:ident => ($script:expr, $code:expr, $phase:expr)),+ $(,)?) => {$(
        #[test]
        fn $name() { check_write_rolled_back($script, $code, $phase); }
    )+};
}

#[cfg(feature = "lua")]
rollback_cases! {
    lua_rollback_protected_missing_view => ("pcall(memi.view, 'local.missing', {}); return true", "not_found", Some("host")),
    lua_rollback_protected_loop => ("pcall(function() while true do end end); return true", "lua_limit", Some("execute")),
    lua_rollback_protected_memory => ("xpcall(function() return string.rep('x', 32 * 1024 * 1024) end, function() return false end); return true", "lua_limit", Some("execute")),
    lua_rollback_protected_handler_memory => ("pcall(function() xpcall(error, function() return string.rep('x', 32 * 1024 * 1024) end, 'start handler') end); return true", "lua_limit", Some("execute")),
    lua_rollback_protected_conflict => ("local row=memi.query({})(); pcall(memi.write, {id=row.id,expected_version=9,text='conflict'}); return true", "conflict", Some("host")),
    lua_rollback_uncaught_error => ("error('abort')", "lua_error", Some("execute")),
    lua_rollback_cyclic_result => ("local cyclic = {}; cyclic.self=cyclic; return cyclic", "invalid_argument", Some("conversion")),
    lua_rollback_mixed_keys => ("return {1, name='mixed'}", "invalid_argument", Some("conversion")),
    lua_rollback_nonfinite_result => ("return 0/0", "invalid_argument", Some("conversion")),
    lua_rollback_function_result => ("return function() end", "invalid_argument", Some("conversion")),
    lua_rollback_output_limit => ("return string.rep('x', 1024*1024)", "lua_limit", Some("conversion")),
    lua_rollback_protected_mutation_limit => ("local batch={}; for i=1,128 do table.insert(batch,{text='record '..i}) end; pcall(memi.write,{writes=batch}); return true", "lua_limit", Some("host")),
    lua_rollback_protected_link_failure => ("local row=memi.query({})(); pcall(memi.link, {from=row.id,to=row.id,relation='supersedes'}); return true", "invalid_argument", Some("host")),
    lua_rollback_foreign_write_scope => ("pcall(memi.write, {scope='foreign',text='not allowed'}); return true", "permission_denied", Some("host")),
}

#[cfg(feature = "lua")]
#[test]
fn lua_exact_mutation_budget_succeeds() {
    let server = server(true);
    let response = request(
        &mut connect(&server),
        "lua.write",
        json!({"scopes":["test"], "mode":"commit", "script":r#"
        local batch={}; for i=1,128 do table.insert(batch,{text='record '..i}) end
        return #memi.write({writes=batch}).items
    "#}),
    );
    assert_eq!(response["result"]["value"], 128, "{response}");
    assert_eq!(response["result"]["changes"].as_array().unwrap().len(), 128);
}

#[cfg(all(feature = "lua", feature = "test-hooks"))]
#[test]
fn lua_cancellation_after_staging_releases_the_writer() {
    check_protected_write_interruption(None, "interrupted");
}

#[cfg(all(feature = "lua", feature = "test-hooks"))]
#[test]
fn lua_deadline_after_staging_releases_the_writer() {
    check_protected_write_interruption(Some(1500), "timeout");
}

#[cfg(all(feature = "lua", feature = "test-hooks"))]
fn check_protected_write_interruption(timeout_ms: Option<u64>, code: &str) {
    let home = TestHome::new();
    fs::write(home.path().join("config.toml"), "[lua]\nenabled = true\n").unwrap();
    let barrier = home.path().join("mutation-barrier");
    let server = TestServer::start(
        home,
        &[],
        &[("MEMI_TEST_LUA_MUTATION_BARRIER", barrier.to_str().unwrap())],
    );
    let mut socket = connect(&server);
    let mut frame = json!({"id":9,"method":"lua.write","params":{"scopes":["test"],"mode":"commit",
        "script":"xpcall(memi.write, function() return 'caught' end, {text='staged',idempotency_key='stage'}); return true"}});
    if let Some(timeout_ms) = timeout_ms {
        frame["params"]["_meta"] = json!({"timeout_ms":timeout_ms});
    }
    send(&mut socket, frame);
    let until = std::time::Instant::now() + Duration::from_secs(2);
    while !barrier.exists() && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(5));
    }
    if !barrier.exists() {
        panic!("mutation did not stage: {}", receive(&mut socket));
    }
    if timeout_ms.is_none() {
        send(&mut socket, json!({"method":"cancel","params":{"id":9}}));
    }
    let response = receive(&mut socket);
    assert_eq!(response["error"]["data"]["code"], code, "{response}");
    assert_eq!(server.ok(&["--scope", "test", "query"])["items"], json!([]));
    assert_eq!(server.ok(&["events"])["events"], json!([]));
    assert_eq!(
        server.ok(&["--scope", "test", "write", "--key", "stage", "staged"])["created"],
        true
    );
}

#[cfg(feature = "lua")]
#[test]
fn lua_literal_json_keys_survive_control_and_committed_records() {
    let server = server(true);
    let mut socket = connect(&server);
    let value = json!({"nested":[
        {"$serde_json::private::Number":"1.5"},
        {"$serde_json::private::Number":{"flag":false,"empty":[],"null":null}},
        1.5
    ]});
    let result = request(
        &mut socket,
        "lua.write",
        json!({"scopes":["test"], "mode":"commit", "parameters":{"x":value},
            "script":"local w = memi.write({text='literal', metadata=args.x}); return {id=w.memory.id, x=args.x}"}),
    );
    assert_eq!(result["result"]["value"]["x"], value, "{result}");
    assert_eq!(result["result"]["committed"], true);
    let id = &result["result"]["value"]["id"];
    let records = server.ok(&["--scope", "test", "query"]);
    assert_eq!(records["items"][0]["metadata"], value, "{records}");
    let reread = request(
        &mut socket,
        "lua.eval",
        json!({"scopes":["test"], "parameters":{"id":id},
            "script":"return memi.get(args.id).metadata"}),
    );
    assert_eq!(reread["result"]["value"], value, "{reread}");

    let updated = request(
        &mut socket,
        "lua.write",
        json!({"scopes":["test"], "mode":"commit", "parameters":{"id":id},
            "script":"memi.write({id=args.id, text='updated'}); return memi.history(args.id).versions[1].snapshot.metadata"}),
    );
    assert_eq!(updated["result"]["value"], value, "{updated}");
    assert_eq!(updated["result"]["committed"], true);
}

#[cfg(feature = "lua")]
#[test]
fn lua_integer_overflow_cannot_commit_rounded_parameters() {
    let server = server(true);
    let mut socket = connect(&server);
    for number in ["18446744073709551617", "-9223372036854775809", "1e-400"] {
        // Send the original digits rather than rounding them in the test client.
        writeln!(
            socket.get_mut(),
            r#"{{"jsonrpc":"2.0","id":1,"method":"lua.write","params":{{"scopes":["test"],"mode":"commit","script":"memi.write({{text=tostring(args.n)}}); return args.n","parameters":{{"n":{number}}}}}}}"#
        )
        .unwrap();
        let response = receive(&mut socket);
        assert_eq!(
            response["error"]["data"]["code"], "invalid_argument",
            "{response}"
        );
        assert_eq!(response["error"]["data"]["details"]["phase"], "conversion");
        assert_eq!(server.ok(&["--scope", "test", "query"])["items"], json!([]));
    }
}

#[cfg(feature = "lua")]
#[test]
fn lua_number_parameters_distinguish_large_floats_and_exact_integers() {
    let server = server(true);
    let mut socket = connect(&server);
    for (number, expected) in [
        ("1e30", 1e30),
        ("-1e30", -1e30),
        ("18446744073709551616", 2_f64.powi(64)),
        ("-0", -0.0),
    ] {
        writeln!(
            socket.get_mut(),
            r#"{{"jsonrpc":"2.0","id":1,"method":"lua.eval","params":{{"script":"return args.n[1]","parameters":{{"n":[{number}]}}}}}}"#
        )
        .unwrap();
        let response = receive(&mut socket);
        assert_eq!(
            response["result"]["value"].as_f64().map(f64::to_bits),
            Some(expected.to_bits()),
            "{response}"
        );
        if number == "18446744073709551616" {
            assert_eq!(response["result"]["value"].to_string(), number);
        }
    }
}

#[cfg(feature = "lua")]
fn write_number_metadata(socket: &mut BufReader<UnixStream>, number: &str) -> Value {
    writeln!(
        socket.get_mut(),
        r#"{{"jsonrpc":"2.0","id":1,"method":"write","params":{{"scope":"test","text":"seed","metadata":{{"amount":{number}}}}}}}"#
    )
    .unwrap();
    let response = receive(socket);
    let id = &response["result"]["memory"]["id"];
    assert!(id.is_string(), "{response}");
    id.clone()
}

#[cfg(feature = "lua")]
#[test]
fn lua_number_host_result_accepts_large_floats() {
    let server = server(true);
    let mut socket = connect(&server);
    let id = write_number_metadata(&mut socket, "1e30");
    let response = request(
        &mut socket,
        "lua.eval",
        json!({"scopes":["test"], "script":"return memi.get(args.id).metadata.amount", "parameters":{"id":id}}),
    );
    assert_eq!(
        response["result"]["value"].as_f64(),
        Some(1e30),
        "{response}"
    );
}

#[cfg(feature = "lua")]
#[test]
fn lua_number_lossy_host_result_rolls_back_even_when_protected() {
    let server = server(true);
    let mut socket = connect(&server);
    let id = write_number_metadata(&mut socket, "18446744073709551617");
    let response = request(
        &mut socket,
        "lua.write",
        json!({"scopes":["test"], "mode":"commit", "parameters":{"id":id},
            "script":"memi.write({text='staged'}); return pcall(memi.get, args.id) and true or false"}),
    );
    assert_eq!(
        response["error"]["data"]["code"], "invalid_argument",
        "{response}"
    );
    assert_eq!(response["error"]["data"]["details"]["phase"], "conversion");
    let rows = server.ok(&["--scope", "test", "query"]);
    assert_eq!(rows["items"].as_array().unwrap().len(), 1, "{rows}");
    assert_eq!(rows["items"][0]["id"], id);
}

#[cfg(feature = "lua")]
#[test]
fn unrepresentable_data_is_not_a_successful_write() {
    let server = server(true);
    let mut socket = connect(&server);
    for script in [
        "local t={}; t.t=t; return t",
        "return {42, k=1}",
        "return 0/0",
        "return function() end",
        "return string.char(255)",
        "return args.large",
        "return 1, function() end",
    ] {
        let parameters = if script == "return args.large" {
            json!({"large":9007199254740993_u64})
        } else {
            json!({})
        };
        let result = request(
            &mut socket,
            "lua.write",
            json!({"scopes":["test"],"mode":"commit","script":script,"parameters":parameters}),
        );
        assert_eq!(
            result["error"]["data"]["details"]["phase"], "conversion",
            "{result}"
        );
    }
}

#[cfg(feature = "lua")]
#[test]
fn bounded_failure_releases_the_writer() {
    let server = server(true);
    let mut socket = connect(&server);
    for script in [
        "while true do pcall(function() while true do end end) end",
        "local ok = pcall(function() return string.rep('x', 32 * 1024 * 1024) end); return ok",
        "local ok = xpcall(function() return string.rep('x', 32 * 1024 * 1024) end, function() return 'caught' end); return ok",
        "return string.rep('x', 1024 * 1024 + 1)",
    ] {
        let result = request(
            &mut socket,
            "lua.write",
            json!({"scopes":["test"],"mode":"commit","script":script}),
        );
        assert_eq!(result["error"]["data"]["code"], "lua_limit", "{result}");
        assert!(server.ok(&["write", "writer released"])["memory"]["id"].is_string());
    }
    send(
        &mut socket,
        json!({"id":2,"method":"lua.write","params":{"scopes":["test"],"mode":"commit","script":"while true do end"}}),
    );
    send(&mut socket, json!({"method":"cancel","params":{"id":2}}));
    assert_eq!(receive(&mut socket)["error"]["data"]["code"], "interrupted");
    assert!(server.ok(&["write", "after cancellation"])["memory"]["id"].is_string());
}
