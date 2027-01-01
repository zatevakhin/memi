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
            "saved.add",
            json!({"scope":"test","lua": format!("return {{type='view',name='{}',description='Diagnostic',run=function(){source}\nend}}", name.strip_prefix("local.").unwrap())}),
        );
        assert_eq!(saved["result"]["version"], 1, "{saved}");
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
            json!({"scopes":["test"],"lua":script}),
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
    if !cfg!(feature = "lua") {
        return;
    }
    let server = server(true);
    let mut socket = connect(&server);
    let view = "return {type='view',name='answer',description='An answer',run=function() error('only at invocation') end}";
    let operation = "return {type='operation',name='add',description='Add a note',run=function() return memi.write({text='not at publication'}) end}";
    let original = json!({"definition":{"name":"programs","description":"Example programs"}, "lua":[view, operation]});
    let published = request(&mut socket, "package.apply", original.clone());
    assert_eq!(published["result"]["version"], 1, "{published}");
    let bound = request(
        &mut socket,
        "package.bind",
        json!({"package":"programs", "pattern":"test"}),
    );
    assert_eq!(bound["result"]["changed"], true, "{bound}");
    assert_eq!(server.ok(&["query", "--scope", "test"])["items"], json!([]));
    let ran = request(
        &mut socket,
        "query",
        json!({"scopes":["test"],"view":"programs.answer"}),
    );
    assert!(ran.to_string().contains("only at invocation"), "{ran}");
    let mut invalid = original.clone();
    invalid["lua"][0] = json!("return )");
    let error = request(&mut socket, "package.apply", invalid);
    assert_eq!(error["error"]["data"]["details"]["line"], 1, "{error}");
    assert!(error.to_string().contains("lua[0]"), "{error}");
    for (field, input) in [
        (
            "views.answer",
            json!({"definition":{"name":"programs","description":"Example","views":{"answer":{"description":"Answer","query":{},"lua_file":"answer.lua"}}}}),
        ),
        (
            "duplicate",
            json!({"definition":{"name":"programs","description":"Example"},"lua":[view, view]}),
        ),
        (
            "lua_files",
            json!({"definition":{"name":"programs","description":"Example"},"lua_files":["answer.lua"]}),
        ),
    ] {
        let error = request(&mut socket, "package.apply", input);
        assert_eq!(
            error["error"]["data"]["code"], "invalid_argument",
            "{error}"
        );
        assert!(error.to_string().contains(field), "{error}");
    }
    let unchanged = request(&mut socket, "package.apply", original);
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
        json!({"definition":{"name":"answers","description":"Answers"},"lua":[
            "return {type='view',name='flag',description='Test result',run=function() local n=0 for _ in memi.query({}) do n=n+1 end return n~=1 end}"
        ]}),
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
    assert_eq!(value["view"], json!({"name":"answers.flag","version":1}));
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
    for scope in ["test", "fleet:*", "fleet:a"] {
        server.ok(&[
            "maintenance",
            "describe-scope",
            scope,
            "--privacy",
            "confidential",
        ]);
    }
    for params in [
        json!({"scopes":["other"],"view":"answers.flag"}),
        json!({"scopes":["*"],"view":"answers.flag"}),
        json!({"scopes":["absent*"],"view":"answers.flag","parameters":{"unknown":true}}),
    ] {
        let result = request(&mut socket, "query", params);
        assert_eq!(result["error"]["data"]["code"], "not_found", "{result}");
    }
    let nested = request(
        &mut socket,
        "lua.eval",
        json!({"scopes":["other"],"lua":"return memi.view('answers.flag', {})"}),
    );
    assert!(nested.get("error").is_some(), "{nested}");
    let exact = request(
        &mut socket,
        "query",
        json!({"scopes":["test"],"view":"answers.flag"}),
    );
    assert_eq!(exact["result"]["value"], false, "{exact}");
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
        json!({"definition":{"name":"answers","description":"Answers","views":{"rows":{"description":"Rows","query":{}}}},
        "lua": [
            "return {type='view',name='double',description='Double',parameters={n={type='integer'}},run=function(args) assert(secret == nil and _G.secret == nil) return args.n * 2 end}",
            "return {type='view',name='outer',description='Outer',run=function() secret = true local n=0 for _ in memi.view('answers.rows', {}) do n=n+1 end return {n, memi.view('answers.double', {n=2}), memi.view('answers.double', {n=3})} end}",
            "return {type='view',name='cycle',description='Cycle',run=function() pcall(function() return memi.view('answers.outer-cycle', {}) end) return true end}",
            "return {type='view',name='outer-cycle',description='Outer cycle',run=function() return memi.view('answers.cycle', {}) end}",
            "return {type='view',name='bad',description='Bad',run=function() pcall(function() return memi.view('answers.absent', {}) end) return true end}",
            "return {type='view',name='self',description='Self',run=function() return memi.view('answers.self', {}) end}",
            "return {type='view',name='peek',description='Count tentative writes',run=function() local n=0 for _ in memi.query({text_contains='tentative'}) do n=n+1 end return n end}",
            "return {type='view',name='write',description='Disallowed write',run=function() pcall(memi.write, {text='forbidden'}) return true end}",
            "return {type='view',name='scope',description='Disallowed scope',run=function() pcall(memi.query, {scopes={'other'}}) return true end}",
            "return {type='view',name='semantic',description='Disallowed embedding',run=function() pcall(memi.recall, {query='tentative',mode='semantic'}) return true end}",
            "return {type='view',name='budget',description='Many small calls',run=function() for _=1,1025 do pcall(memi.view, 'answers.double', {n=2}) end return true end}"
        ]}),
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
                "scopes":["test"], "dry_run":mode == "preview",
                "lua":format!("memi.write({{text='tentative'}}) return memi.view('{name}', {{}})")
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

#[test]
fn outer_privacy_fences_lua_reads_and_nested_views() {
    if !cfg!(feature = "lua") {
        return;
    }
    let server = server(true);
    let mut ids = Vec::new();
    for (scope, level) in [
        ("fixture:a", "normal"),
        ("fixture:b", "private"),
        ("fixture:c", "confidential"),
    ] {
        let row = server.ok(&["write", "--scope", scope, scope]);
        ids.push(row["memory"]["id"].as_str().unwrap().to_owned());
        server.ok(&["maintenance", "describe-scope", scope, "--privacy", level]);
    }
    let mut socket = connect(&server);
    let program = format!(
        r#"
        return {{type='view',name='outer',description='Outer',run=function()
            local n=0
            for _ in memi.view('fixture.rows', {{}}) do n+=1 end
            return {{n=n, stats=memi.stats(), lookup=memi.get('{0}').scope,
                graph=memi.graph({{node='{0}'}}), recall=memi.recall({{query='',mode='keyword'}})}}
        end}}
    "#,
        ids[1]
    );
    let saved = request(
        &mut socket,
        "package.apply",
        json!({
            "definition":{"name":"fixture","description":"Fixture","views":{"rows":{"description":"Rows","query":{}}}},
            "lua":[program,
                "return {type='view',name='raise',description='Raise',run=function() return memi.stats({privacy='confidential'}) end}"]
        }),
    );
    assert_eq!(saved["result"]["version"], 1, "{saved}");
    for scope in ["fixture:a", "fixture:b", "fixture:c"] {
        server.ok(&["package", "bind", "fixture", scope]);
    }
    let script = "return memi.view('fixture.outer', {})";
    let scopes = ["fixture:*"];
    let private = request(
        &mut socket,
        "lua.eval",
        json!({"scopes":scopes,"privacy":"private",
            "lua":"local n=0 for _ in memi.query({privacy='normal'}) do n+=1 end return n"}),
    );
    assert_eq!(private["result"]["value"], 1, "{private}");
    let verify = |result: &Value| {
        let value = &result["value"];
        assert_eq!(value["n"], 2, "{result}");
        assert_eq!(value["stats"]["scopes"].as_object().unwrap().len(), 2);
        assert_eq!(value["lookup"], "fixture:b");
        assert!(value["graph"].is_object());
        assert!(!value.to_string().contains("privacy"));
        assert!(!value.to_string().contains("fixture:c"));
        let warnings = result["warnings"].as_array().unwrap();
        assert_eq!(warnings.len(), 1, "{result}");
        assert_eq!(warnings[0]["counts"], json!({"confidential":1}));
    };
    for (method, args) in [
        (
            "query",
            json!({"view":"fixture.outer","scopes":scopes,"privacy":"private"}),
        ),
        (
            "lua.eval",
            json!({"scopes":scopes,"privacy":"private","lua":script}),
        ),
    ] {
        let reply = request(&mut socket, method, args);
        let result = &reply["result"];
        verify(result);
        let text = memi::render::text(method, result);
        assert_eq!(text.matches("Use --privacy confidential").count(), 1);
        let rendered: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(rendered["value"], result["value"]);
    }
    let path = server.home.path().join("fixture.lua");
    std::fs::write(&path, script).unwrap();
    verify(&server.ok(&[
        "lua",
        "eval",
        "--scope",
        "fixture:*",
        "--privacy",
        "private",
        "--in",
        path.to_str().unwrap(),
    ]));
    let exact = request(
        &mut socket,
        "lua.eval",
        json!({"scopes":["fixture:c"],"lua":format!("return memi.get({:?}).scope", ids[2])}),
    );
    assert_eq!(exact["result"]["value"], "fixture:c", "{exact}");
    for script in [
        "return memi.view('fixture.raise', {})".into(),
        "return memi.stats({scope='fixture:c'})".into(),
        format!("return memi.get({:?})", ids[2]),
        format!("return memi.history({:?})", ids[2]),
        format!("return memi.graph({{node={:?}}})", ids[2]),
    ] {
        let reply = request(
            &mut socket,
            "lua.eval",
            json!({"scopes":scopes,"lua":script}),
        );
        assert!(reply.get("error").is_some(), "{reply}");
    }
    let hidden = "error('hidden-source-canary')";
    let edit = "memi.write({text='staged fixture'}) return memi.view('fixture.outer', {})";
    let blocked = "memi.write({text='rolled back fixture'}) return memi.get(args.id)";
    for (scope, name, kind, body) in [
        ("fixture:c", "hidden-view", "view", hidden),
        ("fixture:c", "hidden-operation", "operation", hidden),
        ("fixture:b", "edit", "operation", edit),
        ("fixture:b", "blocked", "operation", blocked),
    ] {
        let params = if name == "blocked" {
            "parameters={id={type='string'}},"
        } else {
            ""
        };
        let lua = format!(
            "return {{type='{kind}',name='{name}',description='Discovery {name}',{params}run=function(args) {body} end}}"
        );
        let saved = request(&mut socket, "saved.add", json!({"scope":scope,"lua":lua}));
        assert_eq!(saved["result"]["version"], 1, "{saved}");
    }
    for needle in ["hidden-view", "hidden-operation", "hidden-source-canary"] {
        let list = server.ok(&["catalog", "--search", needle]);
        assert!(!list.to_string().contains(needle), "{list}");
    }
    let exact = server.ok(&[
        "catalog",
        "--scope",
        "fixture:c",
        "--view",
        "local.hidden-view",
    ]);
    assert!(exact["views"][0]["lua"].to_string().contains(hidden));
    let mut write = |operation, privacy, preview, parameters| {
        request(
            &mut socket,
            "write",
            json!({"scope":"fixture:b","operation":operation,"privacy":privacy,
                "dry_run":preview,"parameters":parameters}),
        )
    };
    let rows = || {
        server.ok(&["query", "--scope", "fixture:b"])["items"]
            .as_array()
            .unwrap()
            .len()
    };
    let preview = write("local.edit", "normal", true, json!({}));
    assert_eq!(preview["result"]["committed"], false, "{preview}");
    assert_eq!(preview["result"]["value"]["n"], 2, "{preview}");
    assert_eq!(rows(), 1);
    let blocked = write("local.blocked", "confidential", false, json!({"id":ids[2]}));
    assert!(blocked.get("error").is_some(), "{blocked}");
    assert_eq!(rows(), 1);
    let commit = write("local.edit", "normal", false, json!({}));
    assert_eq!(commit["result"]["committed"], true, "{commit}");
    assert_eq!(rows(), 2);
}

#[cfg(feature = "lua")]
#[test]
fn named_write_nested_limits_and_conversion_are_fatal() {
    let server = server(true);
    server.ok(&["write", "--scope", "test", "seed"]);
    let mut socket = connect(&server);
    let mut lua = vec![
        "return {type='view',name='bad',description='Invalid host argument',run=function() pcall(memi.stats, {scope=function() end}); return true end}".to_owned(),
        "return {type='view',name='link',description='Forbidden link',run=function() pcall(memi.link, {}); return true end}".to_owned(),
        "return {type='view',name='last',description='Leaf',run=function() return {false, 0, {ok=true}} end}".to_owned(),
        "return {type='operation',name='run',description='Stage and read',parameters={target={type='string'}},run=function(args) memi.write({text='staged'}); local _, v = pcall(memi.view,args.target,{}); return v end}".to_owned(),
    ];
    let mut next = "last".to_owned();
    for i in 1..=64 {
        let name = format!("step{i}");
        lua.push(format!("return {{type='view',name='{name}',description='Forward',run=function() return memi.view('chain.{next}', {{}}) end}}"));
        next = name;
    }
    let applied = request(
        &mut socket,
        "package.apply",
        json!({"definition":{"name":"chain", "description":"Nested calls"},"lua":lua}),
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
        if code == "lua_limit" {
            assert_eq!(
                failed["error"]["message"],
                "Lua view nesting limit of 16 exceeded; use fewer nested views (line 1)"
            );
        }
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
        "saved.add",
        json!({"scope":"test", "lua":"return {type='view',name='child',description='Open iterator',run=function() return memi.query({})() ~= nil end}"}),
    );
    assert_eq!(saved["result"]["version"], 1, "{saved}");
    let events = server.ok(&["events"]);
    send(
        &mut socket,
        json!({"id":9,"method":"lua.write","params":{
            "scopes":["test"],
            "lua":"memi.write({text='staged'}); pcall(memi.view, 'local.child', {}); return true"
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
        "scope":"test",
        "lua":r#"return {type='operation',name='correct',description='Correct two notes',
            parameters={first={type='string'},second={type='string'},version={type='integer'}},
            run=function(args)
                memi.write({id=args.first, text='corrected first', expected_version=1})
                memi.write({id=args.second, text='corrected second', expected_version=args.version})
                return 2
            end}"#
    });
    assert_eq!(
        request(&mut socket, "saved.add", definition)["result"]["version"],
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
    assert_eq!(preview["version"], 1);
    assert_eq!(preview["value"], 2);
    assert_eq!(preview["committed"], false);
    assert_eq!(preview["changes"][0]["ids"], json!([first]));
    assert_eq!(preview["changes"][1]["ids"], json!([second]));
    assert_eq!(preview["changes"][0]["fields"], json!(["text", "summary"]));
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
    let server = server(true);
    let seed = server.ok(&["write", "--scope", "test", "seed"]);
    let mut socket = connect(&server);
    let source = "return {type='operation',name='example',description='Example',run=function() return memi.write({text='not at publication'}) end}";
    let notes = json!({"name":"notes", "description":"Notes", "query":{"kind":"note"}});
    let saved_query = request(
        &mut socket,
        "saved.add",
        json!({"scope":"test", "view":notes}),
    );
    assert_eq!(saved_query["result"]["version"], 1, "{saved_query}");
    if cfg!(feature = "lua") {
        let file = server.home.path().join("op.lua");
        fs::write(&file, source).unwrap();
        let saved = server.ok(&["saved", "add", file.to_str().unwrap(), "--scope", "test"]);
        assert_eq!(saved["version"], 1, "{saved}");
        fs::remove_file(file).unwrap();
        let collision = request(
            &mut socket,
            "saved.add",
            json!({"scope":"test", "expected_version":1, "view":{"name":"example","description":"Example","query":{}}}),
        );
        assert_eq!(
            collision["error"]["data"]["code"], "conflict",
            "{collision}"
        );
        let stale = request(
            &mut socket,
            "saved.remove",
            json!({"scope":"test","name":"local.example","expected_version":2}),
        );
        assert_eq!(stale["error"]["data"]["code"], "conflict", "{stale}");
    }
    let home = server.home.clone();
    drop(socket);
    drop(server);
    fs::write(home.path().join("config.toml"), "[lua]\nenabled = false\n").unwrap();
    let server = TestServer::start(home, &[], &[]);
    let mut socket = connect(&server);
    if cfg!(feature = "lua") {
        let detail = server.ok(&["catalog", "--scope", "test", "--operation", "local.example"]);
        assert_eq!(detail["operations"][0]["lua"], source);
        assert_eq!(detail["operations"][0]["available"], false);
        let shown = server
            .home
            .run(&["saved", "show", "local.example", "--scope", "test"]);
        assert!(shown.status.success(), "{shown:?}");
        assert_eq!(shown.stdout, source.as_bytes());
        let wrong_category = request(
            &mut socket,
            "query",
            json!({"scopes":["test"],"view":"local.example"}),
        );
        assert_eq!(
            wrong_category["error"]["data"]["code"], "not_found",
            "{wrong_category}"
        );
    }
    let unavailable = request(
        &mut socket,
        "saved.add",
        json!({"scope":"test","lua":source}),
    );
    assert_eq!(
        unavailable["error"]["data"]["code"], "lua_unavailable",
        "{unavailable}"
    );
    let rows = server.ok(&["query", "--scope", "test"]);
    assert_eq!(rows["items"].as_array().unwrap().len(), 1);
    assert_eq!(rows["items"][0]["id"], seed["memory"]["id"]);
    assert_eq!(
        server.ok(&["query", "--scope", "test", "--view", "local.notes"])["items"],
        rows["items"]
    );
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

#[cfg(feature = "lua")]
#[test]
fn saved_add_only_reads_the_lua_definition_table() {
    let server = server(true);
    server.ok(&["write", "--scope", "test", "seed"]);
    let mut socket = connect(&server);
    let mut add = |source: &str| {
        request(
            &mut socket,
            "saved.add",
            json!({"scope":"test", "lua":source}),
        )
    };
    for (source, key) in [
        (
            "return {type='view',name='x',description='X',paramters={},run=function() end}",
            "paramters",
        ),
        ("return {type='view',name='x',description='X'}", "run"),
        (
            "return {type='other',name='x',description='X',run=function() end}",
            "type",
        ),
        (
            "return {type='view',name='local.x',description='X',run=function() end}",
            "no prefix",
        ),
        ("return 123", "table"),
    ] {
        let error = add(source);
        assert_eq!(
            error["error"]["data"]["code"], "invalid_argument",
            "{error}"
        );
        assert!(error.to_string().contains(key), "{error}");
    }
    let error = add("-- top level\npcall(memi.query, {})\nreturn {}");
    assert!(error.to_string().contains("use memi inside run"), "{error}");
    assert_eq!(error["error"]["data"]["details"]["line"], 2, "{error}");
    for source in [
        "while true do end",
        "pcall(string.rep, 'x', 32 * 1024 * 1024) return {}",
    ] {
        let error = add(source);
        assert_eq!(error["error"]["data"]["code"], "lua_limit", "{error}");
    }
    let source = "local write = memi.write\nreturn {type='operation',name='x',description='X',run=function() write({text='attempt'}) end}";
    let saved = add(source);
    assert_eq!(saved["result"]["name"], "local.x", "{saved}");
    assert_eq!(
        server.ok(&["query", "--scope", "test"])["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let detail = server.ok(&["catalog", "--scope", "test", "--operation", "local.x"]);
    assert_eq!(detail["operations"][0]["lua"], source);
}

#[cfg(feature = "lua")]
#[test]
fn try_the_file_you_are_going_to_save() {
    let server = server(true);
    server.ok(&["write", "--scope", "test", "seed"]);
    let mut socket = connect(&server);
    let view = "local query = memi.query\n local calls = 0\n return {type='view',name='x',description='X',parameters={n={type='integer'}},run=function(a) local n=0 for _ in query({}) do n=n+1 end calls=calls+1 return a.n+n+calls end}";
    let operation = "local write = memi.write\n return {type='operation',name='y',description='Y',run=function() write({text='changed'}) return true end}";
    let result = request(
        &mut socket,
        "lua.eval",
        json!({"lua":view,"scopes":["test"],"parameters":{"n":40}}),
    );
    assert_eq!(result["result"]["value"], 42, "{result}");
    for source in [view, operation] {
        let saved = request(
            &mut socket,
            "saved.add",
            json!({"scope":"test","lua":source}),
        );
        assert!(saved["result"].is_object(), "{saved}");
    }
    for _ in 0..2 {
        let result = request(
            &mut socket,
            "query",
            json!({"view":"local.x","scopes":["test"],"parameters":{"n":40}}),
        );
        assert_eq!(result["result"]["value"], 42, "{result}");
    }
    let nested = request(
        &mut socket,
        "lua.eval",
        json!({"lua":"return memi.view('local.x',{n=40})","scopes":["test"]}),
    );
    assert_eq!(nested["result"]["value"], 42, "{nested}");
    let refused = request(
        &mut socket,
        "lua.eval",
        json!({"lua":operation,"scopes":["test"]}),
    );
    assert!(refused.to_string().contains("operation"), "{refused}");
    let preview = request(
        &mut socket,
        "lua.write",
        json!({"lua":operation,"scopes":["test"],"dry_run":true}),
    );
    assert_eq!(preview["result"]["committed"], false, "{preview}");
    let bad = format!("memi.write({{text='must roll back'}})\n{operation}");
    let refused = request(
        &mut socket,
        "lua.write",
        json!({"lua":bad,"scopes":["test"]}),
    );
    assert!(
        refused.to_string().contains("use memi inside run"),
        "{refused}"
    );
    assert_eq!(
        server.ok(&["query", "--scope", "test"])["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let commit = request(
        &mut socket,
        "lua.write",
        json!({"lua":operation,"scopes":["test"]}),
    );
    assert_eq!(commit["result"]["committed"], true, "{commit}");
    let named = request(
        &mut socket,
        "write",
        json!({"scope":"test","operation":"local.y"}),
    );
    assert_eq!(named["result"]["value"], true, "{named}");
}

#[test]
fn build_matrix_and_runtime_switch() {
    for enabled in [false, true] {
        let server = server(enabled);
        let mut socket = connect(&server);
        let result = request(&mut socket, "lua.eval", json!({"lua":"return 6 * 7"}));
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
    request(socket, "lua.eval", json!({"lua":script}))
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
        local xok, invalid = xpcall(function() return memi.query({limit = 0}) end, tostring)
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
        json!({"lua":"return args.n", "parameters":{"n":fraction}}),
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
            "lua":"return {sum = args.a + args.b, nested = {false, 0, 'text', args.null, args.empty}, empty = {}}",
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
            "lua":r#"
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
            "scopes":["test"],"lua":r#"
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
#[test]
fn lua_answer_has_a_size_limit() {
    let server = server(true);
    server.ok(&["write", "--scope", "test", "seed"]);
    let mut socket = connect(&server);
    let view = "return {type='view',name='large',description='Large',run=function() return string.rep('x',153600) end}";
    for source in [
        view,
        "return {type='operation',name='large-write',description='Large write',run=function() memi.write({text='must not persist'}) return memi.view('local.large') end}",
        "return {type='view',name='small',description='Small',run=function() return #memi.view('local.large') end}",
    ] {
        let saved = request(
            &mut socket,
            "saved.add",
            json!({"scope":"test","lua":source}),
        );
        assert!(saved["result"].is_object(), "{saved}");
    }
    let large = json!({"view":"local.large","scopes":["test"]});
    let error = request(&mut socket, "query", large.clone());
    assert_eq!(error["error"]["data"]["code"], "lua_limit", "{error}");
    for hint in ["153602", "131072", "max_answer_bytes", "1048576"] {
        assert!(
            error["error"]["message"].as_str().unwrap().contains(hint),
            "{error}"
        );
    }
    let mut allowed = large;
    allowed["max_answer_bytes"] = json!(153602);
    let answer = request(&mut socket, "query", allowed);
    assert_eq!(answer["result"]["value"], "x".repeat(153600));
    let nested = request(
        &mut socket,
        "query",
        json!({"view":"local.small","scopes":["test"]}),
    );
    assert_eq!(nested["result"]["value"], 153600, "{nested}");
    // A compact Lua value can encode over 64 GiB. Measure shared strings once.
    let excessive = request(
        &mut socket,
        "lua.write",
        json!({"scopes":["test"],"lua":r#"
            assert(pcall(memi.write, {text='must not persist'}))
            return table.create(65536, string.rep('x', 1048576))
        "#}),
    );
    assert_eq!(
        excessive["error"]["data"]["code"], "lua_limit",
        "{excessive}"
    );
    assert!(excessive.to_string().contains("68719673345"), "{excessive}");
    for dry_run in [true, false] {
        let failed = request(
            &mut socket,
            "write",
            json!({"operation":"local.large-write","scope":"test","dry_run":dry_run}),
        );
        assert_eq!(failed["error"], error["error"], "{failed}");
    }
    assert_eq!(
        server.ok(&["query", "--scope", "test"])["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    for (method, params) in [
        ("query", json!({"max_answer_bytes":20000})),
        ("write", json!({"text":"no","max_answer_bytes":20000})),
        (
            "lua.eval",
            json!({"lua":"error('must not run')","max_answer_bytes":1048577}),
        ),
    ] {
        let invalid = request(&mut socket, method, params);
        assert_eq!(
            invalid["error"]["data"]["code"], "invalid_argument",
            "{invalid}"
        );
    }
}

#[cfg(feature = "lua")]
fn server_with_rows(max_rows: usize) -> TestServer {
    let home = TestHome::new();
    fs::write(
        home.path().join("config.toml"),
        format!("[lua]\nenabled = true\nmax_rows = {max_rows}\n"),
    )
    .unwrap();
    TestServer::start(home, &[], &[])
}

#[cfg(feature = "lua")]
#[test]
fn lua_query_latest_ten_of_many() {
    let server = server_with_rows(20);
    let mut socket = connect(&server);
    install_expenses(&server);
    let ids = seed_rows(&mut socket, 30);
    let result = request(
        &mut socket,
        "lua.eval",
        json!({"scopes":["test"],"lua":r#"
        local result = {}
        for row in memi.query({type='expense',limit=10}) do table.insert(result,row.id) end
        for _ in memi.query({type='expense',limit=10}) do end
        return result
    "#}),
    );
    let expected: Vec<_> = ids.iter().rev().take(10).collect();
    assert_eq!(result["result"]["value"], json!(expected), "{result}");
    for limit in [0, 21] {
        let error = eval(
            &mut socket,
            &format!("return memi.query({{limit={limit}}})"),
        );
        assert_eq!(
            error["error"]["data"]["code"], "invalid_argument",
            "{error}"
        );
    }
}

#[cfg(feature = "lua")]
#[test]
fn lua_count_a_whole_store() {
    let connect_for_count = |server: &TestServer| {
        let socket = connect(server);
        // Debug builds can exceed the usual fixture timeout without exceeding the server deadline.
        socket
            .get_ref()
            .set_read_timeout(Some(Duration::from_secs(35)))
            .unwrap();
        socket
    };
    let mut server = server(true);
    let mut socket = connect_for_count(&server);
    let seed = |socket: &mut BufReader<UnixStream>, i: usize| {
        let text = format!("{i:05} {}", "x".repeat(2042));
        let response = request(socket, "write", json!({"scope":"test","text":text}));
        assert!(response["result"]["memory"]["id"].is_string(), "{response}");
    };
    for i in 0..10_000 {
        seed(&mut socket, i);
    }
    let count = |socket: &mut BufReader<UnixStream>| {
        request(
            socket,
            "lua.eval",
            json!({"scopes":["test"],"lua":"local n=0 for _ in memi.query({}) do n=n+1 end return n"}),
        )
    };
    let started = std::time::Instant::now();
    let result = count(&mut socket);
    #[cfg(target_os = "linux")]
    {
        let status = fs::read_to_string(format!("/proc/{}/status", server.pid())).unwrap();
        let peak = status
            .lines()
            .find(|line| line.starts_with("VmHWM:"))
            .unwrap();
        eprintln!(
            "10,000 rows evaluated in {:.3}s; server {peak}",
            started.elapsed().as_secs_f64()
        );
    }
    assert_eq!(result["result"]["value"], 10_000, "{result}");
    seed(&mut socket, 10_000);
    let failed = count(&mut socket);
    assert_eq!(failed["error"]["data"]["code"], "lua_limit", "{failed}");
    let message = failed["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("limit") && message.contains("[lua] max_rows"),
        "{failed}"
    );
    let home = server.home.clone();
    drop(socket);
    drop(server);
    fs::write(
        home.path().join("config.toml"),
        "[lua]\nenabled = true\nmax_rows = 10001\n",
    )
    .unwrap();
    server = TestServer::start(home, &[], &[]);
    let result = count(&mut connect_for_count(&server));
    assert_eq!(result["result"]["value"], 10_001, "{result}");
}

#[cfg(feature = "lua")]
fn row_budget(extra: bool) {
    let server = server_with_rows(1024);
    let mut socket = connect(&server);
    install_expenses(&server);
    seed_rows(&mut socket, 128);
    let response = request(
        &mut socket,
        "lua.write",
        json!({
            "scopes":["test"],  "parameters":{"extra":extra}, "lua":r#"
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
            json!({"lua":format!("memi.write({{id=args.id,text='staged'}})\n{script}"),
                "scopes":["test"],"parameters":{"id":id}}),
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
        json!({"scopes":["test"],"parameters":{"id":id},"lua":r#"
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
            json!({"lua":script,"scopes":["test","other"]}),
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
            json!({"lua":script,"scopes":["test"],"dry_run":mode == "preview"}),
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
fn lexical_recall_in_lua_sees_drafts_without_publishing_them() {
    let server = server(true);
    server.ok(&["write", "quartz", "--scope", "test"]);
    server.ok(&["write", "quartz", "--scope", "hidden"]);
    server.ok(&[
        "maintenance",
        "describe-scope",
        "hidden",
        "--privacy",
        "confidential",
    ]);
    let mut socket = connect(&server);
    let recall = |socket: &mut _| {
        let reply = request(
            socket,
            "recall",
            json!({
                "query":"quartz", "scopes":["test"], "mode":"keyword", "explain":true,
                "_meta":{"no_touch":true},
            }),
        );
        assert!(reply.get("error").is_none(), "{reply}");
        reply["result"]["results"].clone()
    };
    let before = recall(&mut socket);
    assert_eq!(before.as_array().unwrap().len(), 1);
    let lua = r#"
        local new=memi.write({text='quartz draft'})
        local hits=memi.recall({query='quartz', mode='keyword'}).results
        for _, hit in hits do
            if hit.id == new.memory.id then return #hits end
        end
        error('draft missing from keyword recall')
    "#;
    for dry_run in [true, false] {
        let reply = request(
            &mut socket,
            "lua.write",
            json!({"lua":lua,"scopes":["test"],"dry_run":dry_run}),
        );
        assert_eq!(reply["result"]["committed"], !dry_run, "{reply}");
        assert_eq!(reply["result"]["value"], 2, "{reply}");
        let after = recall(&mut socket);
        if dry_run {
            assert_eq!(after, before);
        } else {
            assert_eq!(after.as_array().unwrap().len(), 2);
        }
    }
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
            json!({"lua":script,"scopes":["test"],"dry_run":mode == "preview","parameters":{"id":id}}),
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
        json!({"scopes":["test"],  "lua":r#"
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
#[test]
fn typed_length_refusal_rolls_back_a_lua_write() {
    let server = server(true);
    let file = server.home.path().join("samples.toml");
    std::fs::write(&file, "name = 'samples'\ndescription = 'Synthetic'\n[types.sample_note]\nkind = 'note'\ndescription = 'Sample'\nbehavior = 'record'\n[types.sample_note.fields.label]\ntype = 'string'\n[types.sample_note.limits.fields]\nlabel = { refuse_above = 2 }\n").unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", "samples", "test"]);
    let before = server.ok(&["events"]);
    let mut socket = connect(&server);
    let response = request(
        &mut socket,
        "lua.write",
        json!({"scopes":["test"],"lua":
        "memi.write({text='staged'})\nmemi.write({type='sample_note',fields={label='abc'}})"}),
    );
    assert_eq!(
        response["error"]["data"]["code"], "invalid_argument",
        "{response}"
    );
    assert!(
        response
            .to_string()
            .contains("fields.label has 3 characters")
    );
    assert_eq!(server.ok(&["--scope", "test", "query"])["items"], json!([]));
    assert_eq!(server.ok(&["events"]), before);
}

#[cfg(feature = "lua")]
#[test]
fn lua_type_expiry_uses_the_effective_fields() {
    let server = server(true);
    let file = server.home.path().join("samples.toml");
    std::fs::write(&file, "name = 'samples'\ndescription = 'Synthetic'\n[types.sample_note]\nkind = 'note'\ndescription = 'Sample'\nbehavior = 'record'\n[types.sample_note.fields.label]\ntype = 'string'\n[types.sample_note.expire]\nafter = '2d'\nwhen.label = 'blue'\n").unwrap();
    server.ok(&["package", "apply", "--in", file.to_str().unwrap()]);
    server.ok(&["package", "bind", "samples", "test"]);
    let mut socket = connect(&server);
    let response = request(
        &mut socket,
        "lua.write",
        json!({"scopes":["test"],"lua":
        "return memi.write({type='sample_note',fields={label='blue'}}).memory"}),
    );
    assert_eq!(
        response["result"]["value"]["expires_at_source"], "type",
        "{response}"
    );
    assert_eq!(
        server.ok(&["--scope", "test", "query"])["items"][0]["expires_at_source"],
        "type"
    );
}

#[cfg(feature = "lua")]
fn check_write_rolled_back(script: &str, code: &str, phase: Option<&str>) {
    let server = server(true);
    let mut socket = connect(&server);
    let response = request(
        &mut socket,
        "lua.write",
        json!({"scopes":["test"],  "lua":format!(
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
        json!({"scopes":["test"],  "lua":r#"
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
    let mut frame = json!({"id":9,"method":"lua.write","params":{"scopes":["test"],
        "lua":"xpcall(memi.write, function() return 'caught' end, {text='staged',idempotency_key='stage'}); return true"}});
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
        json!({"scopes":["test"],  "parameters":{"x":value},
            "lua":"local w = memi.write({text='literal', metadata=args.x}); return {id=w.memory.id, x=args.x}"}),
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
            "lua":"return memi.get(args.id).metadata"}),
    );
    assert_eq!(reread["result"]["value"], value, "{reread}");

    let updated = request(
        &mut socket,
        "lua.write",
        json!({"scopes":["test"],  "parameters":{"id":id},
            "lua":"memi.write({id=args.id, text='updated'}); return memi.history(args.id).versions[1].snapshot.metadata"}),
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
            r#"{{"jsonrpc":"2.0","id":1,"method":"lua.write","params":{{"scopes":["test"],"lua":"memi.write({{text=tostring(args.n)}}); return args.n","parameters":{{"n":{number}}}}}}}"#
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
            r#"{{"jsonrpc":"2.0","id":1,"method":"lua.eval","params":{{"lua":"return args.n[1]","parameters":{{"n":[{number}]}}}}}}"#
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
        json!({"scopes":["test"], "lua":"return memi.get(args.id).metadata.amount", "parameters":{"id":id}}),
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
        json!({"scopes":["test"],  "parameters":{"id":id},
            "lua":"memi.write({text='staged'}); return pcall(memi.get, args.id) and true or false"}),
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
            json!({"scopes":["test"],"lua":script,"parameters":parameters}),
        );
        assert_eq!(
            result["error"]["data"]["details"]["phase"], "conversion",
            "{result}"
        );
    }
}

#[cfg(feature = "lua")]
#[test]
fn lua_source_and_host_data_limits_name_the_budget() {
    let server = server_with_rows(1);
    let mut socket = connect(&server);
    let overlong = format!("--{}", "x".repeat(65_535));
    let source = eval(&mut socket, &overlong);
    assert_eq!(source["error"]["data"]["code"], "lua_limit", "{source}");
    assert_eq!(
        source["error"]["message"],
        "Lua source bytes limit of 65536 exceeded; shorten the program"
    );

    let written = request(
        &mut socket,
        "write",
        json!({"scope":"test","text":"x".repeat(200_000)}),
    );
    let id = written["result"]["memory"]["id"].as_str().unwrap();
    let script = format!("for _ = 1, 64 do memi.get('{id}') end");
    let data = request(
        &mut socket,
        "lua.eval",
        json!({"scopes":["test"],"lua":script}),
    );
    assert_eq!(data["error"]["data"]["code"], "lua_limit", "{data}");
    assert_eq!(
        data["error"]["message"],
        "Lua host data (bytes) limit of 8388608 exceeded; select fewer rows (line 1)"
    );
}

#[cfg(feature = "lua")]
#[test]
fn bounded_failure_releases_the_writer() {
    let server = server(true);
    let mut socket = connect(&server);
    for (script, hint) in [
        (
            "for _ = 1, 1025 do memi.stats() end",
            "Lua host calls limit of 1024 exceeded; make fewer memi calls",
        ),
        (
            "local batch={}; for i=1,129 do batch[i]={text='item '..i} end; pcall(memi.write,{writes=batch})",
            "Lua host mutations limit of 128 exceeded; make fewer changes per run",
        ),
        (
            "while true do pcall(function() while true do end end) end",
            "Lua execution interrupts limit of 1000000 exceeded; do less work per run",
        ),
        (
            "local ok = pcall(function() return string.rep('x', 32 * 1024 * 1024) end); return ok",
            "Lua VM memory (bytes) limit of 16777216 exceeded; stream rows instead of keeping them, or use smaller tables",
        ),
        (
            "local ok = xpcall(function() return string.rep('x', 32 * 1024 * 1024) end, function() return 'caught' end); return ok",
            "Lua VM memory (bytes) limit of 16777216 exceeded; stream rows instead of keeping them, or use smaller tables",
        ),
        ("return string.rep('x', 1024 * 1024 + 1)", "1048579"),
        (
            "local t = {}; for i = 1, 21 do t = {t,t} end; return t",
            "10485757",
        ),
    ] {
        let result = request(
            &mut socket,
            "lua.write",
            json!({"scopes":["test"],"lua":script}),
        );
        assert_eq!(result["error"]["data"]["code"], "lua_limit", "{result}");
        assert!(
            result["error"]["message"].as_str().unwrap().contains(hint),
            "{result}"
        );
        assert!(server.ok(&["write", "writer released"])["memory"]["id"].is_string());
    }
    send(
        &mut socket,
        json!({"id":2,"method":"lua.write","params":{"scopes":["test"],"lua":"while true do end"}}),
    );
    send(&mut socket, json!({"method":"cancel","params":{"id":2}}));
    assert_eq!(receive(&mut socket)["error"]["data"]["code"], "interrupted");
    assert!(server.ok(&["write", "after cancellation"])["memory"]["id"].is_string());
}
