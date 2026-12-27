use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashSet},
    io::{self, Write},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use mlua::{
    ChunkMode, Lua, LuaOptions, LuaSerdeExt, MultiValue, StdLib, Value as LuaValue, VmState,
};
use serde_json::{Map, Number, Value, json};
use tokio::time::Instant;

use crate::{
    error::{Error, Result},
    ops::{
        self, Metadata, Operation, decode, encode,
        lua::{Change, EvalRequest, EvalResult, Mode, SOURCE_BYTES, WriteRequest, WriteResult},
    },
    protocol::{RequestContext, deadline_error},
    retrieval::ScopeSelection,
    server::Server,
};

const JSON_BYTES: usize = 1024 * 1024;
const VM_BYTES: usize = 16 * 1024 * 1024;
const JSON_DEPTH: usize = 64;
const INTERRUPTS: usize = 1_000_000;
const HOST_CALLS: usize = 1024;
// Each computed child re-enters Rust on the reader or writer thread's native stack.
const VIEW_DEPTH: usize = 16;
const HOST_BYTES: usize = 8 * JSON_BYTES;
const HOST_ROWS: usize = 1024;
const HOST_MUTATIONS: usize = 128;

struct Request {
    script: String,
    scopes: Vec<String>,
    parameters: Map<String, Value>,
    mode: Option<Mode>,
}

pub(crate) struct CancelOnDrop(Arc<AtomicBool>);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

pub(crate) struct Control {
    cancelled: Arc<AtomicBool>,
    stopping: tokio::sync::watch::Receiver<bool>,
    deadline: Option<Instant>,
    runtime: tokio::runtime::Handle,
    operations: Option<Arc<[&'static str]>>,
}

impl Control {
    fn check(&self) -> Result<()> {
        if self.deadline.is_some_and(|at| Instant::now() >= at) {
            return Err(deadline_error());
        }
        if self.cancelled.load(Ordering::Relaxed) || *self.stopping.borrow() {
            return Err(Error::new("interrupted", "Luau execution interrupted"));
        }
        Ok(())
    }

    fn wait<T>(&self, future: impl std::future::Future<Output = Result<T>>) -> Result<T> {
        self.check()?;
        self.runtime.block_on(async {
            tokio::pin!(future);
            loop {
                tokio::select! {
                    result = &mut future => return result,
                    _ = tokio::time::sleep(Duration::from_millis(5)) => self.check()?,
                }
            }
        })
    }
}

pub(crate) async fn dispatch(
    server: &Server,
    method: &str,
    params: Value,
    context: RequestContext,
) -> Result<Value> {
    let mut request = if method == "lua.write" {
        let WriteRequest {
            script,
            scopes,
            parameters,
            mode,
        } = ops::decode_preserving_numbers(&params)?;
        Request {
            script,
            scopes,
            parameters,
            mode: Some(mode),
        }
    } else {
        let EvalRequest {
            script,
            scopes,
            parameters,
        } = ops::decode_preserving_numbers(&params)?;
        Request {
            script,
            scopes,
            parameters,
            mode: None,
        }
    };
    if request.mode.is_some() {
        let [scope] = request.scopes.as_slice() else {
            return Err(Error::usage("lua.write requires one literal scope"));
        };
        if crate::model::is_scope_pattern(scope) {
            return Err(Error::usage("lua.write requires one literal scope"));
        }
    }
    if request.script.as_bytes().contains(&0) {
        return Err(diagnostic(
            Error::usage("Luau source must be text"),
            "compile",
            None,
        ));
    }
    if request.script.len() > SOURCE_BYTES {
        return Err(diagnostic(limit("source bytes"), "compile", None));
    }
    if request.scopes.is_empty() {
        request.scopes.push(server.default_scope.clone());
    }
    ScopeSelection::new(server, &request.scopes, None, false)?;
    let default_scope = match request.scopes.as_slice() {
        [one] if !crate::model::is_scope_pattern(one) => Some(one.as_str()),
        _ => None,
    };
    let scoped = server.scoped(false, Some(&request.scopes), default_scope);
    let (_cancelled, control) = control(Some(context));
    match request.mode {
        None => {
            server
                .store
                .read(move |conn| {
                    let tx = conn.unchecked_transaction()?;
                    encode(EvalResult {
                        value: evaluate(&request, &control, &scoped, &tx, None, None)?,
                    })
                })
                .await
        }
        Some(mode) => {
            run_write(server, control, mode, move |control, writer| {
                let value = evaluate(&request, control, &scoped, writer.tx, Some(writer), None)?;
                Ok((value, None))
            })
            .await
        }
    }
}

pub(crate) async fn write_named(
    server: &Server,
    named: ops::records::NamedWriteRequest,
    context: RequestContext,
) -> Result<Value> {
    let mode = if named.dry_run {
        Mode::Preview
    } else {
        Mode::Commit
    };
    let scopes = vec![named.scope.clone()];
    let scoped = server.scoped(false, Some(&scopes), Some(&named.scope));
    let (_cancelled, control) = control(Some(context));
    run_write(server, control, mode, move |control, writer| {
        let (program, revision) = resolve_operation(writer.tx, &named.scope, &named.operation)?;
        let request = Request {
            script: program.lua,
            scopes,
            parameters: crate::views::bind_parameters(&program.parameters, &named.parameters)?,
            mode: Some(mode),
        };
        let value = evaluate(
            &request,
            control,
            &scoped,
            writer.tx,
            Some(writer),
            Some(&named.operation),
        )?;
        Ok((value, Some((named.operation, revision))))
    })
    .await
}

fn resolve_operation(
    conn: &rusqlite::Connection,
    scope: &str,
    name: &str,
) -> Result<(crate::views::ProgramDef, i64)> {
    use crate::{views, vocab::Catalog};
    use rusqlite::OptionalExtension;

    let (owner, short) = name.split_once('.').ok_or_else(|| {
        Error::usage(format!(
            "operation `{name}` must be written `<package>.<name>` or `local.<name>`"
        ))
    })?;
    let not_found = || Error::new("not_found", format!("operation `{name}` not found"));
    let (raw, revision) = if owner == views::LOCAL {
        let (text, revision): (String, i64) = conn.query_row(
            "SELECT v.definition_json,v.revision FROM saved_views v JOIN scopes s ON s.id=v.scope_id
             WHERE s.name=?1 AND v.name=?2",
            rusqlite::params![scope, short],
            |row| Ok((row.get(0)?, row.get(1)?)),
        ).optional()?.ok_or_else(not_found)?;
        let crate::package_file::JsonValue::<false>(raw) = serde_json::from_str(&text)
            .map_err(|_| Error::new("store_unavailable", "invalid stored operation"))?;
        if !views::is_operation(&raw) {
            return Err(not_found());
        }
        (views::untag_operation(raw), revision)
    } else {
        let catalog = Catalog::load(conn)?;
        let package = catalog
            .in_effect(scope, None)
            .into_iter()
            .find(|stored| stored.definition.name == owner)
            .ok_or_else(not_found)?;
        let raw = package
            .definition
            .operations
            .get(short)
            .ok_or_else(not_found)?;
        (raw.clone(), package.version)
    };
    Ok((
        views::validate_program(&format!("operation `{name}`"), &raw)?,
        revision,
    ))
}

type OperationRevision = (String, i64);

async fn run_write(
    server: &Server,
    control: Arc<Control>,
    mode: Mode,
    execute: impl FnOnce(&Arc<Control>, &Writer<'_, '_>) -> Result<(Value, Option<OperationRevision>)>
    + Send
    + 'static,
) -> Result<Value> {
    let committed = mode == Mode::Commit;
    let result = server
        .store
        .script_write(committed, move |tx, outbox| {
            control.check()?;
            let writer = Writer {
                tx,
                outbox: RefCell::new(outbox),
                changes: RefCell::new(Vec::new()),
                remaining: Cell::new(HOST_MUTATIONS),
            };
            let (value, named) = execute(&control, &writer)?;
            let result = WriteResult {
                value,
                committed,
                changes: writer.changes.into_inner(),
            };
            let result = match named {
                Some((operation, revision)) => encode(ops::lua::NamedWriteResult {
                    operation,
                    revision,
                    result,
                }),
                None => encode(result),
            }?;
            control.check()?;
            Ok(result)
        })
        .await?;
    if committed && server.embed.is_some() {
        server.embedding_worker.wake.notify_one();
    }
    Ok(result)
}

pub(crate) fn control(context: Option<RequestContext>) -> (CancelOnDrop, Arc<Control>) {
    let cancelled = CancelOnDrop(Arc::new(AtomicBool::new(false)));
    let deadline = context
        .as_ref()
        .and_then(|c| c.meta.timeout_ms)
        .and_then(|ms| Instant::now().checked_add(Duration::from_millis(ms)));
    let (stopping, operations) = match context {
        Some(context) => (context.stopping, context.lua_operations),
        None => (tokio::sync::watch::channel(false).1, None),
    };
    let control = Arc::new(Control {
        cancelled: cancelled.0.clone(),
        stopping,
        operations,
        deadline,
        runtime: tokio::runtime::Handle::current(),
    });
    (cancelled, control)
}

pub(crate) fn read_view_on(
    server: &Server,
    conn: &rusqlite::Connection,
    control: &Arc<Control>,
    plan: &ops::query::Computed,
) -> Result<Value> {
    let scopes = &plan.result.searched_scopes;
    let scoped = server.view_reader(scopes, one_scope(scopes));
    let request = Request {
        script: plan.source.clone(),
        parameters: plan.parameters.clone(),
        scopes: scopes.to_vec(),
        mode: None,
    };
    evaluate(
        &request,
        control,
        &scoped,
        conn,
        None,
        Some(&plan.result.view.name),
    )
}

fn one_scope(scopes: &[String]) -> Option<&str> {
    match scopes {
        [one] if !crate::model::is_scope_pattern(one) => Some(one),
        _ => None,
    }
}

fn limit(resource: &str) -> Error {
    Error::new("lua_limit", format!("Luau {resource} limit exceeded"))
}

fn diagnostic(mut error: Error, phase: &str, line: Option<usize>) -> Error {
    let mut details = match error.details.take() {
        Some(Value::Object(map)) => Value::Object(map),
        Some(other) => json!({"operation_details":other}),
        None => json!({}),
    };
    if let Some(line) = line.filter(|_| details.get("line").is_none()) {
        error.message = format!("{} (line {line})", error.message);
        details["line"] = json!(line);
    }
    details["phase"] = json!(phase);
    if details.get("call_chain").is_none() {
        details["call_chain"] = json!(["script"]);
    }
    error.with_details(details)
}

pub(crate) fn check_syntax(source: &str) -> Result<()> {
    let lua = Lua::new_with(StdLib::NONE, LuaOptions::default())
        .map_err(|error| vm_error(error, "setup"))?;
    lua.set_memory_limit(VM_BYTES)
        .map_err(|error| vm_error(error, "setup"))?;
    lua.load(source.as_bytes())
        .set_name("=script")
        .set_mode(ChunkMode::Text)
        .into_function()
        .map_err(|error| vm_error(error, "compile"))?;
    Ok(())
}

fn source_line(message: &str) -> Option<usize> {
    message.lines().find_map(|line| {
        let (_, after) = line.split_once("script:")?;
        after.split_once(':')?.0.parse().ok()
    })
}

fn vm_error(error: mlua::Error, phase: &str) -> Error {
    if let Some(error) = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<Error>())
    {
        return error.clone();
    }
    let line = source_line(&error.to_string());
    let error = match error {
        mlua::Error::MemoryError(_) => limit("memory"),
        mlua::Error::SyntaxError { message, .. } => {
            let hint = syntax_hint(&message)
                .unwrap_or_else(|| "compiler detail omitted because it may quote source".into());
            Error::usage(format!("invalid Luau syntax: {hint}"))
        }
        _ => Error::new("lua_error", "Luau execution failed"),
    };
    diagnostic(error, phase, line)
}

fn syntax_hint(message: &str) -> Option<String> {
    // Compiler errors can interpolate names, literals and other source text.
    // Only relay fixed diagnostics or a pair of known grammar tokens.
    if message.len() > 256 || message.contains(['\n', '\r']) {
        return None;
    }
    let (line, reason) = message.strip_prefix("script:")?.split_once(": ")?;
    line.parse::<usize>().ok()?;
    match reason {
        "Incomplete statement: expected assignment or a function call"
        | "Malformed string; did you forget to finish it?"
        | "Malformed number"
        | "Expected ',' after table constructor element"
        | "Expected end of file" => return Some(reason.into()),
        _ => {}
    }
    let (expected, found) = reason.strip_prefix("Expected ")?.split_once(", got ")?;
    let expected = expected
        .split_once(" when parsing ")
        .or_else(|| expected.split_once(" (to close "))
        .map_or(expected, |(token, _)| token);
    let token = |text| {
        matches!(
            text,
            "identifier" | "expression" | "type" | "a statement" | "<eof>"
        ) || matches!(
            text,
            "'('"
                | "')'"
                | "'['"
                | "']'"
                | "'{'"
                | "'}'"
                | "'='"
                | "','"
                | "'.'"
                | "':'"
                | "'::'"
                | "';'"
                | "'->'"
                | "'<'"
                | "'>'"
                | "'...'"
                | "'and'"
                | "'break'"
                | "'do'"
                | "'else'"
                | "'elseif'"
                | "'end'"
                | "'false'"
                | "'for'"
                | "'function'"
                | "'if'"
                | "'in'"
                | "'local'"
                | "'nil'"
                | "'not'"
                | "'or'"
                | "'repeat'"
                | "'return'"
                | "'then'"
                | "'true'"
                | "'until'"
                | "'while'"
        )
    };
    (token(expected) && token(found)).then(|| format!("expected {expected}, got {found}"))
}

fn install_protected_calls(lua: &Lua, fatal: &Rc<RefCell<Option<Error>>>) -> mlua::Result<()> {
    use mlua::ffi;

    let failure = mlua::LightUserData(Rc::as_ptr(fatal).cast_mut().cast());
    // Ask mlua to inspect a copy of wrapped callback errors. Its value conversion
    // also resumes wrapped Rust panics, which must not become catchable failures.
    let wrapped_memory_error = lua.create_function(|_, value: LuaValue| {
        let LuaValue::Error(error) = value else {
            return Ok(false);
        };
        Ok(error.chain().any(|cause| {
            matches!(
                cause.downcast_ref::<mlua::Error>(),
                Some(mlua::Error::MemoryError(_))
            )
        }))
    })?;
    // SAFETY: evaluate keeps the latch alive until the VM is dropped. It passes
    // the pointer as a private closure upvalue, never as a script value.
    let (pcall, xpcall): (mlua::Function, mlua::Function) = unsafe {
        lua.exec_raw(
            (failure, wrapped_memory_error, "error in error handling"),
            |state| {
                ffi::lua_pushvalue(state, 1);
                ffi::lua_pushvalue(state, 2);
                ffi::lua_pushcclosurek(state, protected_call::<false>, c"pcall".as_ptr(), 2, None);
                ffi::lua_insert(state, 1);
                ffi::lua_pushcclosurek(state, protected_call::<true>, c"xpcall".as_ptr(), 3, None);
            },
        )?
    };
    lua.globals().raw_set("pcall", pcall)?;
    lua.globals().raw_set("xpcall", xpcall)
}

// Keep the results and error objects on the VM stack to preserve their identity.
unsafe extern "C-unwind" fn protected_call<const HANDLER: bool>(
    state: *mut mlua::ffi::lua_State,
) -> std::ffi::c_int {
    use mlua::ffi;

    // SAFETY: Lua invokes this with a live state, arguments on its stack and the
    // upvalues installed above. The C-unwind boundary permits VM errors to unwind.
    unsafe {
        if HANDLER {
            ffi::luaL_checktype(state, 2, ffi::LUA_TFUNCTION);
            // f, handler, args -> handler, f, args
            ffi::lua_pushvalue(state, 2);
            ffi::lua_remove(state, 2);
            ffi::lua_insert(state, 1);
        } else {
            ffi::luaL_checkany(state, 1);
        }
        let check_fatal = |status| {
            let ptr = ffi::lua_tolightuserdata(state, ffi::lua_upvalueindex(1));
            let fatal = &*ptr.cast::<RefCell<Option<Error>>>();
            let error = if status == ffi::LUA_ERRMEM {
                Some(limit("memory"))
            } else if status != ffi::LUA_OK
                && fatal.borrow().is_none()
                && ffi::lua_type(state, -1) == ffi::LUA_TUSERDATA
            {
                ffi::lua_rawcheckstack(state, 2);
                ffi::lua_pushvalue(state, ffi::lua_upvalueindex(2));
                ffi::lua_pushvalue(state, -2);
                match ffi::lua_pcall(state, 1, 1, 0) {
                    ffi::LUA_OK => {
                        let memory = ffi::lua_toboolean(state, -1) != 0;
                        ffi::lua_pop(state, 1);
                        memory.then(|| limit("memory"))
                    }
                    ffi::LUA_ERRMEM => Some(limit("memory")),
                    _ => Some(Error::new("internal_error", "Luau callback failed")),
                }
            } else {
                None
            };
            if let Some(error) = error {
                let lua = Lua::get_or_init_from_ptr(state);
                fatal
                    .borrow_mut()
                    .get_or_insert_with(|| diagnostic(error, "execute", stack_line(lua)));
            }
            if fatal.borrow().is_some() {
                // The original failure is already latched outside the VM.
                if ffi::lua_gettop(state) == 0 {
                    ffi::lua_pushnil(state);
                }
                ffi::lua_error(state);
            }
        };
        let nargs = ffi::lua_gettop(state) - 1 - i32::from(HANDLER);
        let status = ffi::lua_pcall(state, nargs, ffi::LUA_MULTRET, 0);
        check_fatal(status);
        let ok = status == ffi::LUA_OK;
        if HANDLER && !ok {
            // Check each status separately: an error handler can mask allocator failure.
            let handled = ffi::lua_pcall(state, 1, 1, 0);
            check_fatal(handled);
            if handled != ffi::LUA_OK {
                ffi::lua_pop(state, 1);
                ffi::lua_pushvalue(state, ffi::lua_upvalueindex(3));
            }
        } else if HANDLER {
            ffi::lua_remove(state, 1);
        }
        ffi::lua_rawcheckstack(state, 1);
        ffi::lua_pushboolean(state, i32::from(ok));
        ffi::lua_insert(state, 1);
        ffi::lua_gettop(state)
    }
}

fn evaluate(
    request: &Request,
    control: &Arc<Control>,
    server: &Server,
    conn: &rusqlite::Connection,
    writer: Option<&Writer<'_, '_>>,
    name: Option<&str>,
) -> Result<Value> {
    control.check()?;
    let fatal = Rc::new(RefCell::new(None));
    let lua = Lua::new_with(
        StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8 | StdLib::BIT,
        LuaOptions::default(),
    )
    .map_err(|e| vm_error(e, "setup"))?;
    lua.set_memory_limit(VM_BYTES)
        .map_err(|e| vm_error(e, "setup"))?;
    let failed = fatal.clone();
    let control_for_vm = control.clone();
    let count = Cell::new(0);
    lua.set_interrupt(move |lua| {
        if failed.borrow().is_some() {
            return Err(mlua::Error::runtime("invocation failed"));
        }
        let next = count.get() + 1;
        count.set(next);
        let check = control_for_vm.check().and_then(|_| {
            if next > INTERRUPTS {
                Err(limit("execution"))
            } else {
                Ok(())
            }
        });
        if let Err(error) = check {
            *failed.borrow_mut() = Some(diagnostic(error, "execute", stack_line(lua)));
            return Err(mlua::Error::runtime("invocation failed"));
        }
        Ok(VmState::Continue)
    });
    let prepare = || -> mlua::Result<_> {
        let globals = lua.globals();
        for name in [
            "require",
            "loadstring",
            "getfenv",
            "setfenv",
            "print",
            "collectgarbage",
            "newproxy",
        ] {
            globals.raw_set(name, LuaValue::Nil)?;
        }
        // Native error adds a location by coercing numbers to strings. Keep the
        // raised type and account for this extra frame for string locations.
        let raise: mlua::Function = lua
            .load(
                r#"
                local raise, kind = error, type
                return function(value, level)
                    if kind(value) == "number" then raise(value, 0) end
                    if level == nil then level = 1 end
                    raise(value, if level > 0 then level + 1 else level)
                end
                "#,
            )
            .eval()?;
        globals.raw_set("error", raise)?;
        install_protected_calls(&lua, &fatal)?;
        lua.sandbox(true)
    };
    prepare().map_err(|e| vm_error(e, "setup"))?;
    let budget = Budget {
        calls: Cell::new(HOST_CALLS),
        bytes: Cell::new(HOST_BYTES),
        rows: Cell::new(HOST_ROWS),
        #[cfg(feature = "test-hooks")]
        iterator_opened: Cell::new(false),
    };
    let active = RefCell::new(
        name.into_iter()
            .map(|name| identity(name, &request.scopes))
            .collect(),
    );
    let host = Host {
        server,
        conn,
        control,
        scopes: &request.scopes,
        writer,
        mutation: writer.is_some(),
        depth: 0,
        budget: &budget,
        active: &active,
        fatal: &fatal,
    };
    let result = execute(&lua, &host, &request.script, &request.parameters);
    if let Some(error) = fatal.borrow_mut().take() {
        return Err(error);
    }
    result
}

fn execute(
    lua: &Lua,
    host: &Host<'_, '_, '_>,
    source: &str,
    parameters: &Map<String, Value>,
) -> Result<Value> {
    let params = Value::Object(parameters.clone());
    check_bytes(&params).map_err(|e| diagnostic(e, "conversion", None))?;
    let args = into_lua(lua, &params, 0).map_err(|e| diagnostic(e, "conversion", None))?;
    let mut values = lua
        .scope(|scope| {
            // Each chunk gets fresh globals. The only shared environment is the sandboxed standard library.
            let env = lua.create_table()?;
            let fallback = lua.create_table()?;
            fallback.raw_set("__index", lua.globals())?;
            fallback.raw_set("__metatable", false)?;
            env.set_metatable(Some(fallback))?;
            env.raw_set("_G", env.clone())?;
            env.raw_set("args", args)?;
            env.raw_set("memi", host.bindings(lua, scope)?)?;
            let chunk = lua
                .load(source.as_bytes())
                .set_name("=script")
                .set_mode(ChunkMode::Text)
                .set_environment(env)
                .into_function()
                .map_err(|e| mlua::Error::external(vm_error(e, "compile")))?;
            host.control.check().map_err(mlua::Error::external)?;
            // Capture the raised value before mlua converts it into a traceback.
            let protected: mlua::Function = lua.globals().get("pcall")?;
            protected.call::<MultiValue>(chunk)
        })
        .map_err(|e| vm_error(e, "execute"))?;
    host.control.check()?;
    if !matches!(values.pop_front(), Some(LuaValue::Boolean(true))) {
        let raised = values.pop_front().unwrap_or(LuaValue::Nil);
        let reason = match raised {
            LuaValue::Error(error) => return Err(vm_error(*error, "execute")),
            LuaValue::String(text) => {
                let bytes = text.as_bytes();
                let mut message = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]);
                if bytes.len() > 1024 {
                    message.to_mut().push_str("...");
                }
                message.into_owned()
            }
            LuaValue::Integer(_) | LuaValue::Number(_) => "raised number".into(),
            other => format!("raised {}", other.type_name()),
        };
        let (line, reason) = reason
            .strip_prefix("script:")
            .and_then(|s| s.split_once(": "))
            .and_then(|(line, text)| Some((Some(line.parse().ok()?), text)))
            .unwrap_or((None, reason.as_str()));
        let error = Error::new("lua_error", format!("Luau execution failed: {reason}"));
        return Err(diagnostic(error, "execute", line));
    }
    if values.len() > 1 {
        return Err(diagnostic(invalid_value(), "conversion", None));
    }
    let value = values.pop_front().unwrap_or(LuaValue::Nil);
    let mut remaining = JSON_BYTES;
    let value = from_lua(lua, value, &mut remaining, &mut HashSet::new(), 0)
        .and_then(|value| {
            check_bytes(&value)?;
            Ok(value)
        })
        .map_err(|e| diagnostic(e, "conversion", None))?;
    host.control.check()?;
    Ok(value)
}

type DefinitionId = (String, Option<String>);

fn identity(name: &str, scopes: &[String]) -> DefinitionId {
    let owner = if name.starts_with("local.") {
        one_scope(scopes).map(str::to_owned)
    } else {
        None
    };
    (name.to_owned(), owner)
}

struct Writer<'tx, 'conn> {
    tx: &'tx rusqlite::Transaction<'conn>,
    outbox: RefCell<&'tx mut crate::store::events::Outbox>,
    changes: RefCell<Vec<Change>>,
    remaining: Cell<usize>,
}

struct Host<'a, 'tx, 'conn> {
    server: &'a Server,
    conn: &'a rusqlite::Connection,
    control: &'a Control,
    scopes: &'a [String],
    writer: Option<&'a Writer<'tx, 'conn>>,
    mutation: bool,
    depth: usize,
    budget: &'a Budget,
    active: &'a RefCell<Vec<DefinitionId>>,
    fatal: &'a RefCell<Option<Error>>,
}

struct Budget {
    calls: Cell<usize>,
    bytes: Cell<usize>,
    rows: Cell<usize>,
    #[cfg(feature = "test-hooks")]
    iterator_opened: Cell<bool>,
}

impl Host<'_, '_, '_> {
    fn bindings<'scope, 'env: 'scope>(
        &'env self,
        lua: &Lua,
        scope: &'scope mlua::Scope<'scope, 'env>,
    ) -> mlua::Result<mlua::Table> {
        let bindings = lua.create_table()?;
        let bind = |name, operation, action: fn(&Self, Value) -> Result<Value>| {
            bindings.raw_set(
                name,
                scope.create_function(move |lua, argument: LuaValue| {
                    self.call(lua, argument, operation, action)
                })?,
            )
        };
        bind("get", ops::read::GetRequest::META, Self::get)?;
        bind("history", ops::changes::HistoryRequest::META, Self::history)?;
        bind("graph", ops::graph::GraphRequest::META, Self::graph)?;
        bind("stats", ops::StatsRequest::META, Self::stats)?;
        bind("catalog", ops::catalog::CatalogRequest::META, Self::catalog)?;
        bind(
            "recall",
            crate::retrieval::RecallRequest::META,
            Self::recall,
        )?;
        bind(
            "context",
            crate::retrieval::ContextRequest::META,
            Self::context,
        )?;
        bind(
            "similar",
            crate::retrieval::similar::SimilarRequest::META,
            Self::similar,
        )?;
        for (name, operation, action) in [
            (
                "write",
                ops::records::WriteRequest::META,
                Self::write as fn(&Self, Value) -> Result<Value>,
            ),
            ("link", ops::changes::LinkAddRequest::META, Self::link),
        ] {
            bindings.raw_set(
                name,
                scope.create_function(move |lua, argument: LuaValue| {
                    self.checked(lua, || {
                        if !self.mutation {
                            self.charge_call()?;
                            return Err(if self.depth > 0 {
                                Error::new("permission_denied", "nested views are read-only")
                            } else if !self.active.borrow().is_empty() {
                                Error::new("lua_error", "saved views are read-only")
                            } else {
                                Error::new(
                                    "lua_error",
                                    "writing requires --write or --dry-run (MCP: memory_lua_write)",
                                )
                            });
                        }
                        let applied = (|| {
                            self.charge_call()?;
                            self.authorize(operation)?;
                            let argument = self.argument(lua, argument)?;
                            self.result(lua, action(self, argument)?)
                        })();
                        if let Err(error) = &applied {
                            self.fatal.replace(Some(error.clone()));
                        }
                        applied
                    })
                })?,
            )?;
        }
        bindings.raw_set(
            "query",
            scope.create_function(move |lua, argument: LuaValue| {
                self.open_iterator(lua, scope, argument)
            })?,
        )?;
        bindings.raw_set(
            "view",
            scope.create_function(move |lua, (name, parameters): (LuaValue, LuaValue)| {
                self.nested_view(lua, scope, name, parameters)
            })?,
        )?;
        bindings.set_readonly(true);
        Ok(bindings)
    }

    fn call(
        &self,
        lua: &Lua,
        argument: LuaValue,
        operation: Metadata,
        action: fn(&Self, Value) -> Result<Value>,
    ) -> mlua::Result<LuaValue> {
        self.checked(lua, || {
            self.charge_call()?;
            self.authorize(operation)?;
            let argument = self.argument(lua, argument)?;
            self.result(lua, action(self, argument)?)
        })
    }

    fn authorize(&self, operation: Metadata) -> Result<()> {
        if self
            .control
            .operations
            .as_ref()
            .is_some_and(|allowed| !allowed.contains(&operation.method))
        {
            return Err(Error::new(
                "permission_denied",
                format!("MCP profile does not allow {}", operation.tool),
            ));
        }
        Ok(())
    }

    fn checked<T>(&self, lua: &Lua, action: impl FnOnce() -> Result<T>) -> mlua::Result<T> {
        let result = self.control.check().and_then(|_| {
            if let Some(error) = self.fatal.borrow().as_ref() {
                return Err(error.clone());
            }
            action()
        });
        result.map_err(|error| {
            let conversion =
                error.details.as_ref().and_then(|d| d["phase"].as_str()) == Some("conversion");
            let fatal = conversion
                || (self.depth > 0 && error.code == "permission_denied")
                || matches!(error.code.as_str(), "lua_limit" | "interrupted" | "timeout");
            let error = if error
                .details
                .as_ref()
                .is_some_and(|d| d.get("phase").is_some())
            {
                // Keep the original phase and source line when a child fails.
                error
            } else {
                diagnostic(error, "host", stack_line(lua))
            };
            if fatal || self.fatal.borrow().is_some() {
                self.fatal.replace(Some(error.clone()));
            }
            // Keep the typed error for uncaught host failures. Luau can read the
            // code and message of a caught host error with tostring.
            mlua::Error::external(error)
        })
    }

    fn charge_call(&self) -> Result<()> {
        self.budget.calls.set(
            self.budget
                .calls
                .get()
                .checked_sub(1)
                .ok_or_else(|| limit("host calls"))?,
        );
        Ok(())
    }

    fn argument(&self, lua: &Lua, argument: LuaValue) -> Result<Value> {
        let mut bytes = JSON_BYTES;
        let argument = from_lua(lua, argument, &mut bytes, &mut HashSet::new(), 0)
            .map_err(|error| diagnostic(error, "conversion", stack_line(lua)))?;
        self.charge_bytes(&argument)?;
        Ok(argument)
    }

    fn result(&self, lua: &Lua, result: Value) -> Result<LuaValue> {
        self.control.check()?;
        self.charge_bytes(&result)?;
        into_lua(lua, &result, 0).map_err(|error| diagnostic(error, "conversion", stack_line(lua)))
    }

    fn charge_row(&self) -> Result<()> {
        self.control.check()?;
        self.budget.rows.set(
            self.budget
                .rows
                .get()
                .checked_sub(1)
                .ok_or_else(|| limit("host rows"))?,
        );
        Ok(())
    }

    fn open_iterator<'scope, 'env: 'scope>(
        &'env self,
        lua: &Lua,
        scope: &'scope mlua::Scope<'scope, 'env>,
        argument: LuaValue,
    ) -> mlua::Result<mlua::Function> {
        let ids = self.checked(lua, || {
            self.charge_call()?;
            self.authorize(ops::query::QueryRequest::META)?;
            let input = empty_request(self.argument(lua, argument)?);
            if input.as_object().is_some_and(|fields| {
                ["cursor", "limit", "view"]
                    .iter()
                    .any(|key| fields.contains_key(*key))
            }) {
                return Err(Error::usage(
                    "query iterators do not take a cursor, limit or view",
                ));
            }
            let mut request: ops::query::QueryRequest = decode(input)?;
            if request.scopes.is_empty() && request.default_scope.is_none() {
                request.scopes = self.scopes.to_vec();
            }
            let ids =
                ops::query::ids_on(self.server, self.conn, request, &mut || self.charge_row())?;
            self.iterator_barrier()?;
            Ok(ids)
        })?;
        self.iterator(scope, ids, self.server.scoped(false, None, None))
    }

    fn nested_view<'scope, 'env: 'scope>(
        &'env self,
        lua: &Lua,
        scope: &'scope mlua::Scope<'scope, 'env>,
        name: LuaValue,
        parameters: LuaValue,
    ) -> mlua::Result<LuaValue> {
        use ops::query::{self, NestedView, QueryRequest};
        self.checked(lua, || {
            let mut target = None;
            let value = (|| {
                self.charge_call()?;
                self.authorize(QueryRequest::META)?;
                let LuaValue::String(name) = name else {
                    return Err(invalid_value());
                };
                let name = name.to_str().map_err(|_| invalid_value())?.to_owned();
                self.charge_bytes(&Value::String(name.clone()))?;
                target = Some(name.clone());
                let Value::Object(parameters) = empty_request(self.argument(lua, parameters)?)
                else {
                    return Err(Error::usage("view parameters must be an object"));
                };
                let request = QueryRequest {
                    scopes: self.scopes.to_vec(),
                    view: Some(name.clone()),
                    parameters: Some(parameters),
                    ..Default::default()
                };
                let invocation =
                    query::view_on(self.server, self.conn, request, &mut || self.charge_row())?;
                match invocation {
                    NestedView::Rows(ids, scopes) => {
                        self.iterator_barrier()?;
                        let server = self.server.view_reader(&scopes, one_scope(&scopes));
                        self.iterator(scope, ids, server)
                            .map(LuaValue::Function)
                            .map_err(|e| vm_error(e, "host"))
                    }
                    NestedView::Computed(plan) => {
                        let scopes = &plan.result.searched_scopes;
                        let id = identity(&name, scopes);
                        if self.active.borrow().contains(&id) {
                            return Err(Error::new("lua_cycle", "recursive view call"));
                        }
                        if self.depth >= VIEW_DEPTH {
                            return Err(limit("view nesting"));
                        }
                        let server = self.server.view_reader(scopes, one_scope(scopes));
                        let child = Host {
                            server: &server,
                            conn: self.conn,
                            control: self.control,
                            scopes,
                            writer: self.writer,
                            mutation: false,
                            depth: self.depth + 1,
                            budget: self.budget,
                            active: self.active,
                            fatal: self.fatal,
                        };
                        self.active.borrow_mut().push(id);
                        let result = execute(lua, &child, &plan.source, &plan.parameters);
                        self.active.borrow_mut().pop();
                        self.result(lua, result?)
                    }
                }
            })();
            value.map_err(|mut error| {
                let fatal = self.fatal.borrow().clone();
                if let Some(fatal) = fatal
                    && fatal
                        .details
                        .as_ref()
                        .and_then(|d| d.get("call_chain"))
                        .is_some_and(|v| v != &json!(["script"]))
                {
                    return fatal;
                }
                let mut chain: Vec<String> = self
                    .active
                    .borrow()
                    .iter()
                    .map(|(name, _)| name.clone())
                    .collect();
                chain.extend(target);
                let mut details = error.details.take().unwrap_or_else(|| json!({}));
                details["call_chain"] = json!(chain);
                error.details = Some(details);
                self.fatal.replace(Some(error.clone()));
                error
            })
        })
    }

    fn iterator_barrier(&self) -> Result<()> {
        #[cfg(feature = "test-hooks")]
        if !self.budget.iterator_opened.replace(true)
            && let Some(path) = std::env::var_os("MEMI_TEST_LUA_ITERATOR_BARRIER")
        {
            self.test_barrier(&std::path::PathBuf::from(path))?;
        }
        Ok(())
    }

    fn iterator<'scope, 'env: 'scope>(
        &'env self,
        scope: &'scope mlua::Scope<'scope, 'env>,
        ids: Vec<String>,
        server: Server,
    ) -> mlua::Result<mlua::Function> {
        let mut ids = ids.into_iter();
        scope.create_function_mut(move |lua, ()| {
            self.checked(lua, || {
                let Some(id) = ids.next() else {
                    return Ok(LuaValue::Nil);
                };
                self.result(lua, encode(ops::query::item_on(&server, self.conn, &id)?)?)
            })
        })
    }

    #[cfg(feature = "test-hooks")]
    fn test_barrier(&self, path: &std::path::Path) -> Result<()> {
        std::fs::write(path, [])
            .map_err(|_| Error::new("internal_error", "could not open test barrier"))?;
        let until = Instant::now() + Duration::from_secs(3);
        while path.exists() {
            self.control.check()?;
            if Instant::now() >= until {
                return Err(crate::protocol::deadline_error());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    }

    fn catalog(&self, argument: Value) -> Result<Value> {
        encode(ops::catalog::catalog_on(
            self.conn,
            self.server,
            decode(empty_request(argument))?,
            true,
        )?)
    }

    fn charge_bytes(&self, value: &Value) -> Result<()> {
        let bytes = serialized_bytes(value)?;
        self.budget.bytes.set(
            self.budget
                .bytes
                .get()
                .checked_sub(bytes)
                .ok_or_else(|| limit("host bytes"))?,
        );
        Ok(())
    }

    fn charge_mutation(&self, writer: &Writer<'_, '_>) -> Result<()> {
        self.control.check()?;
        writer.remaining.set(
            writer
                .remaining
                .get()
                .checked_sub(1)
                .ok_or_else(|| limit("host mutations"))?,
        );
        Ok(())
    }

    fn write(&self, argument: Value) -> Result<Value> {
        use ops::records::{self, Ctx, prepare_write};
        let writer = self.writer.expect("only mutation mode binds write");
        let request = records::decode_write(argument)?;
        if let Some(scope) = &request.scope {
            self.server.policy.check(scope)?;
        }
        let prepared = prepare_write(&self.server.policy, &self.server.default_scope, request)?;
        let mut outbox = writer.outbox.borrow_mut();
        let result = prepared.run(
            writer.tx,
            &mut outbox,
            &Ctx::new(self.server, crate::model::now()),
            || self.charge_mutation(writer),
        )?;
        for item in result
            .items
            .as_deref()
            .unwrap_or_else(|| std::slice::from_ref(&result))
        {
            let change = record_change(writer.tx, item)?;
            self.charge_bytes(&encode(&change)?)?;
            writer.changes.borrow_mut().push(change);
        }
        #[cfg(feature = "test-hooks")]
        if let Some(path) = std::env::var_os("MEMI_TEST_LUA_MUTATION_BARRIER") {
            self.test_barrier(&std::path::PathBuf::from(path))?;
        }
        encode(result)
    }

    fn link(&self, argument: Value) -> Result<Value> {
        use ops::{changes::LinkAddRequest, relation};
        let writer = self.writer.expect("only mutation mode binds link");
        let LinkAddRequest { link } = decode(argument)?;
        if let Some(scope) = &link.scope {
            self.server.policy.check(scope)?;
        }
        let role = relation::validate_change(&link, true)?;
        self.charge_mutation(writer)?;
        let mut outbox = writer.outbox.borrow_mut();
        let result = relation::change_in(writer.tx, &mut outbox, self.server, link, &role, true)?;
        if result.changed {
            let event = outbox
                .last_event()
                .filter(|event| event.kind == "link.added")
                .ok_or_else(|| Error::new("internal_error", "link event missing"))?;
            let change = Change {
                action: event.kind.clone(),
                ids: event.ids.clone(),
                fields: Vec::new(),
                issues: Vec::new(),
            };
            self.charge_bytes(&encode(&change)?)?;
            writer.changes.borrow_mut().push(change);
        }
        encode(result)
    }

    fn scope_defaults(&self, scopes: &mut Vec<String>, default_scope: Option<&str>) {
        if scopes.is_empty() && default_scope.is_none() {
            scopes.extend_from_slice(self.scopes);
        }
    }

    fn require_local(&self, local: bool) -> Result<()> {
        if self.writer.is_some() && !local {
            let error = Error::usage("model-dependent retrieval is not allowed in lua.write");
            self.fatal.replace(Some(error.clone()));
            Err(error)
        } else {
            Ok(())
        }
    }

    fn recall(&self, argument: Value) -> Result<Value> {
        use crate::retrieval::{self, Mode};
        let mut request: retrieval::RecallRequest = decode(argument)?;
        self.require_local(request.mode == Mode::Keyword)?;
        self.scope_defaults(&mut request.scopes, request.default_scope.as_deref());
        let selection = ScopeSelection::for_retrieval(
            self.server,
            &request.scopes,
            request.default_scope.as_deref(),
            true,
        )?;
        retrieval::recall_limit(&request)?;
        let embedding = if request.mode == Mode::Keyword
            || (request.mode == Mode::Hybrid && request.query.trim().is_empty())
        {
            Default::default()
        } else {
            let index = retrieval::semantic::Index::load(self.conn)?;
            self.control.wait(retrieval::search_embedding(
                self.server,
                &request,
                Some(index),
            ))?
        };
        encode(retrieval::recall_on(
            self.server,
            self.conn,
            request,
            selection,
            embedding,
        )?)
    }

    fn context(&self, argument: Value) -> Result<Value> {
        use crate::retrieval;
        let mut request: retrieval::ContextRequest = decode(empty_request(argument))?;
        let query = request.query.filter(|q| !q.trim().is_empty());
        self.require_local(query.is_none())?;
        self.scope_defaults(&mut request.scopes, request.default_scope.as_deref());
        let selection = ScopeSelection::for_retrieval(
            self.server,
            &request.scopes,
            request.default_scope.as_deref(),
            false,
        )?;
        let budget = request.budget.unwrap_or(4000) as usize;
        if let Some(query) = query {
            let request = retrieval::RecallRequest {
                query,
                ..Default::default()
            };
            let index = retrieval::semantic::Index::load(self.conn)?;
            let embedding = self.control.wait(retrieval::search_embedding(
                self.server,
                &request,
                Some(index),
            ))?;
            encode(retrieval::task_context_on(
                self.server,
                self.conn,
                request,
                selection,
                budget,
                embedding,
            )?)
        } else {
            encode(retrieval::standing_context_on(
                self.server,
                self.conn,
                selection,
                budget,
            )?)
        }
    }

    fn similar(&self, argument: Value) -> Result<Value> {
        use crate::retrieval::{semantic, similar};
        let mut request: similar::SimilarRequest = decode(argument)?;
        self.require_local(request.text.is_none())?;
        self.scope_defaults(&mut request.scopes, request.default_scope.as_deref());
        let selection = ScopeSelection::new(
            self.server,
            &request.scopes,
            request.default_scope.as_deref(),
            true,
        )?;
        let query = if request.text.is_some() {
            let index = semantic::Index::load(self.conn)?;
            self.control
                .wait(similar::similar_query(self.server, &request, Some(index)))?
        } else {
            None
        };
        encode(similar::similar_on(
            self.conn,
            &self.server.policy,
            request,
            selection,
            query,
        )?)
    }

    fn get(&self, id: Value) -> Result<Value> {
        let id = id
            .as_str()
            .ok_or_else(|| Error::usage("memi.get expects a memory ID"))?;
        let request = ops::read::GetRequest {
            ids: vec![id.to_owned()],
            include_forgotten: false,
        };
        let mut result = ops::read::get_on(self.conn, &self.server.policy, request)?;
        encode(
            result
                .memories
                .pop()
                .ok_or_else(|| Error::new("not_found", "memory not found"))?,
        )
    }

    fn history(&self, id: Value) -> Result<Value> {
        let id = id
            .as_str()
            .ok_or_else(|| Error::usage("memi.history expects a memory ID"))?;
        encode(ops::changes::history_on(
            self.conn,
            &self.server.policy,
            ops::changes::HistoryRequest { id: id.to_owned() },
        )?)
    }

    fn graph(&self, argument: Value) -> Result<Value> {
        let request: ops::graph::GraphRequest = decode(argument)?;
        for literal in request
            .scopes
            .iter()
            .filter(|s| !crate::model::is_scope_pattern(s))
        {
            self.server.policy.check(literal)?;
        }
        encode(ops::graph::graph_on(
            self.conn,
            &self.server.policy,
            request,
        )?)
    }

    fn stats(&self, argument: Value) -> Result<Value> {
        let request: ops::StatsRequest = decode(empty_request(argument))?;
        let selection = request
            .scope
            .as_ref()
            .map(|scope| ScopeSelection::new(self.server, std::slice::from_ref(scope), None, false))
            .transpose()?;
        encode(ops::read::stats_on(
            self.conn,
            &self.server.policy,
            selection,
        )?)
    }
}

fn record_change(
    conn: &rusqlite::Connection,
    result: &ops::records::WriteResult,
) -> Result<Change> {
    use rusqlite::OptionalExtension;
    let memory = &result.memory;
    let current = encode(memory)?;
    let before = if matches!(result.result.as_str(), "updated" | "formalized") {
        let stored: Option<String> = conn.query_row(
            "SELECT v.snapshot_json FROM memory_versions v JOIN memories m ON m.id=v.memory_id WHERE m.public_id=?1 AND v.version=?2",
            rusqlite::params![memory.id, memory.version - 1], |row| row.get(0),
        ).optional()?;
        stored
            .map(|value| {
                serde_json::from_str::<crate::package_file::JsonValue>(&value)
                    .map(|value| value.0)
                    .map_err(|_| Error::new("store_unavailable", "invalid version snapshot"))
            })
            .transpose()?
            .unwrap_or(Value::Null)
    } else {
        Value::Null
    };
    let mut fields = Vec::new();
    if matches!(
        result.result.as_str(),
        "created" | "superseded" | "updated" | "formalized"
    ) {
        for key in [
            "text",
            "summary",
            "kind",
            "source",
            "authority",
            "authority_locator",
            "references",
            "entities",
            "topics",
            "connections",
            "importance",
            "pinned",
            "metadata",
            "expires_at",
            "type",
        ] {
            if before[key] != current[key] {
                fields.push(key.to_owned());
            }
        }
        let keys = [current["fields"].as_object(), before["fields"].as_object()]
            .into_iter()
            .flatten()
            .flat_map(|map| map.keys())
            .collect::<std::collections::BTreeSet<_>>();
        fields.extend(
            keys.into_iter()
                .filter(|key| before["fields"][*key] != current["fields"][*key])
                .map(|key| format!("fields.{key}")),
        );
    }
    let mut ids = vec![memory.id.clone()];
    if let Some(previous) = &result.previous {
        ids.push(previous.id.clone());
    }
    Ok(Change {
        action: result.result.clone(),
        ids,
        fields,
        issues: memory.validation.issues.clone(),
    })
}

fn empty_request(value: Value) -> Value {
    if value.is_null() {
        Value::Object(Map::new())
    } else {
        value
    }
}

fn stack_line(lua: &Lua) -> Option<usize> {
    (0..32).find_map(|level| {
        lua.inspect_stack(level, |frame| {
            (frame.source().source.as_deref() == Some("=script"))
                .then(|| frame.current_line())
                .flatten()
        })
        .flatten()
    })
}

fn invalid_value() -> Error {
    Error::usage("value cannot be represented losslessly as JSON in Luau")
}

fn into_lua(lua: &Lua, value: &Value, depth: usize) -> Result<LuaValue> {
    if depth > JSON_DEPTH {
        return Err(limit("JSON depth"));
    }
    let vm = |error| vm_error(error, "conversion");
    Ok(match value {
        Value::Null => lua.null(),
        Value::Bool(v) => LuaValue::Boolean(*v),
        Value::String(v) => LuaValue::String(lua.create_string(v).map_err(vm)?),
        Value::Number(v) => {
            let n = v
                .as_f64()
                .filter(|n| n.is_finite())
                .ok_or_else(invalid_value)?;
            let exact = if let Some(i) = v.as_i64() {
                n as i128 == i128::from(i)
            } else if let Some(i) = v.as_u64() {
                n as i128 == i128::from(i)
            } else {
                let token = v.as_str();
                // For integer tokens outside i64/u64, compare the exact decimal
                // digits of the double, not its shortest round-tripping spelling.
                if n == 0.0 {
                    // A nonzero significand must not silently underflow to zero.
                    let significand = token.split(['e', 'E']).next().unwrap_or_default();
                    !significand.bytes().any(|b| matches!(b, b'1'..=b'9'))
                } else {
                    token.contains(['.', 'e', 'E']) || format!("{n:.0}") == token
                }
            };
            if !exact {
                return Err(invalid_value());
            }
            LuaValue::Number(n)
        }
        Value::Array(values) => {
            let table = lua
                .create_table_with_capacity(values.len(), 0)
                .map_err(vm)?;
            table
                .set_metatable(Some(lua.array_metatable()))
                .map_err(vm)?;
            for (i, v) in values.iter().enumerate() {
                table
                    .raw_set(i + 1, into_lua(lua, v, depth + 1)?)
                    .map_err(vm)?;
            }
            LuaValue::Table(table)
        }
        Value::Object(values) => {
            let table = lua
                .create_table_with_capacity(0, values.len())
                .map_err(vm)?;
            for (k, v) in values {
                table
                    .raw_set(k.as_str(), into_lua(lua, v, depth + 1)?)
                    .map_err(vm)?;
            }
            LuaValue::Table(table)
        }
    })
}

fn consume(remaining: &mut usize, bytes: usize) -> Result<()> {
    *remaining = remaining
        .checked_sub(bytes)
        .ok_or_else(|| limit("serialized bytes"))?;
    Ok(())
}

fn from_lua(
    lua: &Lua,
    value: LuaValue,
    remaining: &mut usize,
    active: &mut HashSet<usize>,
    depth: usize,
) -> Result<Value> {
    if depth > JSON_DEPTH {
        return Err(limit("JSON depth"));
    }
    consume(remaining, 1)?;
    Ok(match value {
        LuaValue::Nil => Value::Null,
        LuaValue::LightUserData(v) if v.0.is_null() => Value::Null,
        LuaValue::Boolean(v) => Value::Bool(v),
        LuaValue::Integer(v) => Value::Number(v.into()),
        LuaValue::Number(v) if v.is_finite() => {
            let number = if v.fract() == 0.0 && (-9223372036854775808.0..0.0).contains(&v) {
                Number::from(v as i64)
            } else if v.is_sign_positive() && v.fract() == 0.0 && v < 18446744073709551616.0 {
                Number::from(v as u64)
            } else if v.fract() == 0.0 && v != 0.0 {
                // Shortest float notation can change the integer seen by JSON readers.
                format!("{v:.0}").parse().map_err(|_| invalid_value())?
            } else {
                Number::from_f64(v).ok_or_else(invalid_value)?
            };
            Value::Number(number)
        }
        LuaValue::String(v) => {
            consume(remaining, v.as_bytes().len())?;
            Value::String(v.to_str().map_err(|_| invalid_value())?.to_owned())
        }
        LuaValue::Table(table) => {
            let pointer = table.to_pointer() as usize;
            if !active.insert(pointer) {
                return Err(invalid_value());
            }
            let array = table
                .metatable()
                .is_some_and(|m| m == lua.array_metatable());
            let mut list = BTreeMap::new();
            let mut map = Map::new();
            for pair in table.pairs::<LuaValue, LuaValue>() {
                let (key, value) = pair.map_err(|e| vm_error(e, "conversion"))?;
                match key {
                    LuaValue::Integer(i) if i > 0 && map.is_empty() => {
                        list.insert(i, from_lua(lua, value, remaining, active, depth + 1)?);
                    }
                    LuaValue::String(k) if !array && list.is_empty() => {
                        consume(remaining, k.as_bytes().len() + 1)?;
                        let k = k.to_str().map_err(|_| invalid_value())?.to_owned();
                        map.insert(k, from_lua(lua, value, remaining, active, depth + 1)?);
                    }
                    _ => return Err(invalid_value()),
                }
            }
            active.remove(&pointer);
            if array || !list.is_empty() {
                if list.keys().copied().ne(1..=(list.len() as mlua::Integer)) {
                    return Err(invalid_value());
                }
                Value::Array(list.into_values().collect())
            } else {
                Value::Object(map)
            }
        }
        _ => return Err(invalid_value()),
    })
}

fn check_bytes(value: &Value) -> Result<()> {
    serialized_bytes(value).map(|_| ())
}

fn serialized_bytes(value: &Value) -> Result<usize> {
    struct Counter(usize);
    impl Write for Counter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0 = self
                .0
                .checked_sub(buf.len())
                .ok_or_else(|| io::Error::other("byte limit"))?;
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut counter = Counter(JSON_BYTES);
    serde_json::to_writer(&mut counter, value).map_err(|_| limit("serialized bytes"))?;
    Ok(JSON_BYTES - counter.0)
}
