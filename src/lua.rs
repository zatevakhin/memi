use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap, HashSet},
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
    retrieval::{Privacy, ScopeSelection},
    server::Server,
    views::{self, ProgramDef},
};

const JSON_BYTES: usize = 1024 * 1024;
const VM_BYTES: usize = 16 * 1024 * 1024;
const JSON_DEPTH: usize = 64;
const INTERRUPTS: usize = 1_000_000;
const HOST_CALLS: usize = 1024;
// Each computed child re-enters Rust on the reader or writer thread's native stack.
const VIEW_DEPTH: usize = 16;
const MIN_HOST_BYTES: usize = 8 * JSON_BYTES;
const HOST_BYTES_PER_ROW: usize = 4096;
const HOST_MUTATIONS: usize = 128;

struct Request {
    script: String,
    scopes: Vec<String>,
    parameters: Map<String, Value>,
    max_answer_bytes: Option<u32>,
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
            return Err(Error::new("interrupted", "Lua execution interrupted"));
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
            max_answer_bytes,
            dry_run,
            privacy: _,
        } = ops::decode_preserving_numbers(&params)?;
        let mode = if dry_run { Mode::Preview } else { Mode::Commit };
        Request {
            script,
            scopes,
            parameters,
            max_answer_bytes,
            mode: Some(mode),
        }
    } else {
        let EvalRequest {
            script,
            scopes,
            parameters,
            max_answer_bytes,
            privacy: _,
        } = ops::decode_preserving_numbers(&params)?;
        Request {
            script,
            scopes,
            parameters,
            max_answer_bytes,
            mode: None,
        }
    };
    ops::lua::validate_max_answer_bytes(request.max_answer_bytes)?;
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
            Error::usage("Lua source must be text"),
            "compile",
            None,
        ));
    }
    if request.script.len() > SOURCE_BYTES {
        return Err(diagnostic(
            limit("source bytes", SOURCE_BYTES, "shorten the program"),
            "compile",
            None,
        ));
    }
    if request.scopes.is_empty() {
        request.scopes.push(server.default_scope.clone());
    }
    let selection = ScopeSelection::new(server, &request.scopes, None, false)?;
    let scoped = server.scoped(false, Some(&request.scopes), one_scope(&request.scopes));
    let (_cancelled, control) = control(Some(context));
    match request.mode {
        None => {
            server
                .store
                .read(move |conn| {
                    let tx = conn.unchecked_transaction()?;
                    let eligible = selection.eligible(&tx)?;
                    let warnings = eligible.warning().into_iter().collect();
                    request.scopes = eligible.names;
                    encode(EvalResult {
                        value: evaluate(&request, &control, &scoped, &tx, None, None)?,
                        warnings,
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
            max_answer_bytes: named.max_answer_bytes,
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
        max_answer_bytes: plan.max_answer_bytes,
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

// An exact policy freezes the admitted scopes, including outer literal choices above the level.
fn program_reader(server: &Server, scopes: &[String]) -> Server {
    let mut reader = server.view_reader(scopes, one_scope(scopes));
    reader.default_privacy = Privacy::Confidential;
    reader
}

fn one_scope(scopes: &[String]) -> Option<&str> {
    match scopes {
        [one] => Some(one),
        _ => None,
    }
}

fn host_bytes(max_rows: u32) -> usize {
    (max_rows as usize)
        .saturating_mul(HOST_BYTES_PER_ROW)
        .max(MIN_HOST_BYTES)
}

fn limit(resource: &str, value: usize, advice: &str) -> Error {
    Error::new(
        "lua_limit",
        format!("Lua {resource} limit of {value} exceeded; {advice}"),
    )
}

fn memory_limit() -> Error {
    limit(
        "VM memory (bytes)",
        VM_BYTES,
        "stream rows instead of keeping them, or use smaller tables",
    )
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
        mlua::Error::MemoryError(_) => memory_limit(),
        mlua::Error::SyntaxError { message, .. } => {
            let hint = syntax_hint(&message)
                .unwrap_or_else(|| "compiler detail omitted because it may quote source".into());
            Error::usage(format!("invalid Lua syntax: {hint}"))
        }
        _ => Error::new("lua_error", "Lua execution failed"),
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

    // The safe wrapper failed lua_rollback_protected_memory,
    // lua_rollback_protected_handler_memory and bounded_failure_releases_the_writer.
    // Native pcall returns the same false/string pair for LUA_ERRMEM and for
    // error("not enough memory", 0). Only the raw status can distinguish them.
    let failure = mlua::LightUserData(Rc::as_ptr(fatal).cast_mut().cast());
    // Inspect only a copy of wrapped callback errors. mlua also resumes wrapped
    // Rust panics during value conversion rather than returning them to scripts.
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
    // SAFETY: exec_raw supplies a locked, protected mlua frame with these three
    // arguments at indices 1..=3 and room for the two temporary copies. Each
    // closure consumes its upvalues in the order required by protected_call,
    // leaving exactly two functions for mlua to read. The debug library is not
    // loaded, so scripts cannot read or replace the private upvalues. The VM's
    // interrupt callback owns a clone of fatal, and both callers of sandbox
    // keep the original Rc until after VM teardown. Vendored Luau uses C++
    // exceptions; allocation failures unwind through C-unwind to exec_raw.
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
/// # Safety
/// Only Luau may call this, in an active C frame of a live mlua-owned state,
/// with C++ exception unwinding (not longjmp) and the private upvalues from
/// `install_protected_calls`: a live, same-thread latch pointer, the mlua error
/// classifier and, for `HANDLER`, the fallback string.
unsafe extern "C-unwind" fn protected_call<const HANDLER: bool>(
    state: *mut mlua::ffi::lua_State,
) -> std::ffi::c_int {
    use mlua::ffi;

    // SAFETY: Upvalue 1 is Rc::as_ptr from the live latch allocation. Use a
    // shared reference only; reentrant calls use the same RefCell and no borrow
    // guard is held across a VM call or error.
    let fatal = unsafe {
        let ptr = ffi::lua_tolightuserdata(state, ffi::lua_upvalueindex(1));
        &*ptr.cast::<RefCell<Option<Error>>>()
    };
    let check_fatal = |status| {
        let error = if status == ffi::LUA_ERRMEM {
            Some(memory_limit())
        } else if status != ffi::LUA_OK
            && fatal.borrow().is_none()
            // SAFETY: A failed lua_pcall leaves an error object at the top.
            && unsafe { ffi::lua_type(state, -1) } == ffi::LUA_TUSERDATA
        {
            // SAFETY: Reserve two slots for the classifier and a copy of the
            // error. The call consumes both, leaving the original below its
            // single result or failure (including a rewrapped Rust panic).
            let classified = unsafe {
                ffi::lua_rawcheckstack(state, 2);
                ffi::lua_pushvalue(state, ffi::lua_upvalueindex(2));
                ffi::lua_pushvalue(state, -2);
                ffi::lua_pcall(state, 1, 1, 0)
            };
            match classified {
                ffi::LUA_OK => {
                    // SAFETY: Pop only the classifier's one boolean result.
                    let memory = unsafe {
                        let memory = ffi::lua_toboolean(state, -1) != 0;
                        ffi::lua_pop(state, 1);
                        memory
                    };
                    memory.then(memory_limit)
                }
                ffi::LUA_ERRMEM => Some(memory_limit()),
                _ => Some(Error::new("internal_error", "Lua callback failed")),
            }
        } else {
            None
        };
        if let Some(error) = error
            && fatal.borrow().is_none()
        {
            // SAFETY: This state was initialized by mlua. The returned Lua
            // reference is used only for stack inspection in this call frame.
            let lua = unsafe { Lua::get_or_init_from_ptr(state) };
            let error = diagnostic(error, "execute", stack_line(lua));
            fatal.replace(Some(error));
        }
        if fatal.borrow().is_some() {
            // SAFETY: No RefCell borrow is live. lua_error needs a stack value;
            // an empty frame has room for a nil and no allocation is needed.
            // The original failure is already latched outside the VM. Luau's
            // exception unwinds through C-unwind to the enclosing protected call.
            unsafe {
                if ffi::lua_gettop(state) == 0 {
                    ffi::lua_pushnil(state);
                }
                ffi::lua_error(state);
            }
        }
    };

    // SAFETY: The active C frame has Luau's minimum push space. Validation
    // ensures there is a callable slot (checked by lua_pcall) and, for xpcall,
    // a handler. Moving it below f leaves exactly nargs arguments above f.
    let status = unsafe {
        if HANDLER {
            ffi::luaL_checktype(state, 2, ffi::LUA_TFUNCTION);
            // f, handler, args -> handler, f, args
            ffi::lua_pushvalue(state, 2);
            ffi::lua_remove(state, 2);
            ffi::lua_insert(state, 1);
        } else {
            ffi::luaL_checkany(state, 1);
        }
        let nargs = ffi::lua_gettop(state) - 1 - i32::from(HANDLER);
        ffi::lua_pcall(state, nargs, ffi::LUA_MULTRET, 0)
    };
    check_fatal(status);
    let ok = status == ffi::LUA_OK;
    let handled = if HANDLER && !ok {
        // Check each status separately: an error handler can mask allocator failure.
        // SAFETY: After the failed call the stack is exactly [handler, error].
        let status = unsafe { ffi::lua_pcall(state, 1, 1, 0) };
        check_fatal(status);
        Some(status)
    } else {
        None
    };

    if handled.is_some_and(|status| status != ffi::LUA_OK) {
        // SAFETY: Replace the handler's single error with xpcall's fallback.
        unsafe {
            ffi::lua_pop(state, 1);
            ffi::lua_pushvalue(state, ffi::lua_upvalueindex(3));
        }
    } else if HANDLER && ok {
        // SAFETY: On xpcall success the saved handler is still at index 1.
        unsafe { ffi::lua_remove(state, 1) };
    }
    // SAFETY: Reserve room even if results filled the frame. After the push,
    // index 1 exists even for zero results. Return the entire reordered frame.
    unsafe {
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
    let lua = sandbox(control, &fatal)?;
    let budget = Budget {
        calls: Cell::new(HOST_CALLS),
        bytes: Cell::new(host_bytes(server.lua_max_rows)),
        rows: Cell::new(server.lua_max_rows as usize),
        #[cfg(feature = "test-hooks")]
        iterator_opened: Cell::new(false),
    };
    let active = RefCell::new(
        name.into_iter()
            .map(|name| identity(name, &request.scopes))
            .collect(),
    );
    let reader = program_reader(server, &request.scopes);
    let host = Host {
        server: &reader,
        write_server: server,
        privacy: server.default_privacy,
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
    let answer_limit = request
        .max_answer_bytes
        .unwrap_or(server.lua_max_answer_bytes);
    let result = execute(
        &lua,
        &host,
        &request.script,
        &request.parameters,
        name.is_some(),
        Some(answer_limit),
    );
    if let Some(error) = fatal.borrow_mut().take() {
        return Err(error);
    }
    result
}

fn sandbox(control: &Arc<Control>, fatal: &Rc<RefCell<Option<Error>>>) -> Result<Lua> {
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
                Err(limit(
                    "execution interrupts",
                    INTERRUPTS,
                    "do less work per run",
                ))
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
        install_protected_calls(&lua, fatal)?;
        lua.sandbox(true)
    };
    prepare().map_err(|e| vm_error(e, "setup"))?;
    Ok(lua)
}

pub(crate) struct Definition {
    pub name: String,
    pub operation: bool,
    pub program: ProgramDef,
}

pub(crate) async fn load_definitions(
    sources: Vec<String>,
    context: RequestContext,
    package: bool,
) -> Result<Vec<Definition>> {
    let (_cancel, control) = control(Some(context));
    tokio::task::spawn_blocking(move || {
        sources
            .into_iter()
            .enumerate()
            .map(|(index, source)| {
                load_definition(source, &control).map_err(|mut error| {
                    if package {
                        error.message = format!("lua[{index}]: {}", error.message);
                    }
                    error
                })
            })
            .collect()
    })
    .await
    .map_err(|_| Error::new("internal_error", "Lua definition reader failed"))?
}

fn load_definition(source: String, control: &Arc<Control>) -> Result<Definition> {
    control.check()?;
    if source.as_bytes().contains(&0) {
        return Err(diagnostic(
            Error::usage("Lua source must be text"),
            "compile",
            None,
        ));
    }
    if source.len() > SOURCE_BYTES {
        return Err(diagnostic(
            limit("source bytes", SOURCE_BYTES, "shorten the program"),
            "compile",
            None,
        ));
    }
    let fatal = Rc::new(RefCell::new(None));
    let lua = sandbox(control, &fatal)?;
    let gate = BindingGate::new(BindingStage::Blocked);
    let value = lua.scope(|scope| {
        let memi = bindings(&lua, scope, None, &gate, &fatal)?;
        let chunk = chunk(&lua, &source, memi, LuaValue::Nil)?;
        protected(&lua, chunk, ())
    });
    if let Some(error) = fatal.borrow_mut().take() {
        return Err(error);
    }
    control.check()?;
    let value = value.map_err(|e| vm_error(e, "execute"))?;
    definition(&lua, &definition_table(value)?, &source)
}

fn definition_table(value: LuaValue) -> Result<mlua::Table> {
    match value {
        LuaValue::Table(table) => Ok(table),
        _ => Err(Error::usage("a Lua definition must return a table")),
    }
}

fn definition(lua: &Lua, table: &mlua::Table, source: &str) -> Result<Definition> {
    for key in table.pairs::<LuaValue, LuaValue>() {
        let (key, _) = key.map_err(|e| vm_error(e, "conversion"))?;
        let LuaValue::String(key) = key else {
            return Err(Error::usage("Lua definition keys must be strings"));
        };
        let key = key
            .to_str()
            .map_err(|_| Error::usage("Lua definition keys must be UTF-8"))?;
        if !matches!(
            &*key,
            "type" | "name" | "description" | "parameters" | "run"
        ) {
            return Err(Error::usage(format!(
                "unknown Lua definition key `{key}`; allowed keys are `type`, `name`, `description`, `parameters`, and `run`"
            )));
        }
    }
    let string = |key| {
        let invalid = || Error::usage(format!("Lua definition `{key}` must be a UTF-8 string"));
        let value = table
            .raw_get::<LuaValue>(key)
            .map_err(|e| vm_error(e, "conversion"))?;
        let LuaValue::String(value) = value else {
            return Err(invalid());
        };
        value.to_str().map(|s| s.to_owned()).map_err(|_| invalid())
    };
    let operation = match string("type")?.as_str() {
        "view" => false,
        "operation" => true,
        _ => {
            return Err(Error::usage(
                "Lua definition `type` must be `view` or `operation`",
            ));
        }
    };
    let name = string("name")?;
    if name.contains('.') {
        return Err(Error::usage("Lua definition `name` takes no prefix"));
    }
    views::name(&name, "Lua definition")?;
    table
        .raw_get::<mlua::Function>("run")
        .map_err(|_| Error::usage("Lua definition `run` must be a function"))?;
    let value = table
        .raw_get::<LuaValue>("parameters")
        .map_err(|e| vm_error(e, "conversion"))?;
    let parameters = if value.is_nil() {
        BTreeMap::new()
    } else {
        let invalid =
            || Error::usage("Lua definition `parameters` must be an object of typed parameters");
        let mut remaining = JSON_BYTES;
        let value = from_lua(lua, value, &mut remaining, &mut HashSet::new(), 0)
            .map_err(|e| if e.code == "lua_limit" { e } else { invalid() })?;
        if !value.is_object() {
            return Err(invalid());
        }
        serde_json::from_value(value)
            .map_err(|e| Error::usage(format!("Lua definition `parameters`: {e}")))?
    };
    let description = string("description")?;
    views::validate_header("Lua definition", &description, &parameters)?;
    Ok(Definition {
        name,
        operation,
        program: ProgramDef {
            description,
            parameters,
            lua: source.to_owned(),
        },
    })
}

fn execute(
    lua: &Lua,
    host: &Host<'_, '_, '_>,
    source: &str,
    parameters: &Map<String, Value>,
    saved: bool,
    answer_limit: Option<u32>,
) -> Result<Value> {
    // Only the return value identifies an ad hoc definition. Its outer calls may
    // already have read data when we reject it, but a rejected write rolls back.
    // Installation and named execution block outer calls before any host access.
    let gate = BindingGate::new(if saved {
        BindingStage::Blocked
    } else {
        BindingStage::Detect
    });
    let to_args = |parameters: &Map<String, Value>| {
        let params = Value::Object(parameters.clone());
        check_bytes(&params)
            .and_then(|()| into_lua(lua, &params, 0))
            .map_err(|e| mlua::Error::external(diagnostic(e, "conversion", None)))
    };
    let value = lua
        .scope(|scope| {
            let memi = bindings(lua, scope, Some(host), &gate, host.fatal)?;
            let args = if saved { LuaValue::Nil } else { to_args(parameters)? };
            let chunk = chunk(lua, source, memi, args)?;
            host.control.check().map_err(mlua::Error::external)?;
            let value = protected(lua, chunk, ())?;
            if !saved && !matches!(&value, LuaValue::Table(table) if matches!(table.raw_get::<LuaValue>("run")?, LuaValue::Function(_))) {
                return Ok(value);
            }
            if gate.called.get() {
                return Err(mlua::Error::external(outer_call_error(gate.line.get())));
            }
            let table = definition_table(value).map_err(mlua::Error::external)?;
            let run = table.raw_get::<mlua::Function>("run").map_err(|_| {
                mlua::Error::external(Error::usage("Lua definition `run` must be a function"))
            })?;
            let args = if saved {
                to_args(parameters)?
            } else {
                let parsed = definition(lua, &table, source).map_err(mlua::Error::external)?;
                if parsed.operation && !host.mutation {
                    return Err(mlua::Error::external(Error::usage("a Lua operation requires --write or --dry-run (MCP: memory_lua_write)")));
                }
                if !parsed.operation {
                    gate.stage.set(BindingStage::ReadOnly);
                }
                let bound = views::bind_parameters(&parsed.program.parameters, parameters)
                    .map_err(mlua::Error::external)?;
                to_args(&bound)?
            };
            if !matches!(gate.stage.get(), BindingStage::ReadOnly) {
                gate.stage.set(BindingStage::Open);
            }
            protected(lua, run, args)
        })
        .map_err(|e| vm_error(e, "execute"))?;
    let convert = || {
        let mut remaining = JSON_BYTES;
        let converted = from_lua(lua, value.clone(), &mut remaining, &mut HashSet::new(), 0);
        if let Some(limit) = answer_limit {
            match &converted {
                Ok(value) => check_answer_size(serialized_size(value)? as u128, limit)?,
                Err(error) if remaining == 0 && error.code == "lua_limit" => {
                    // Measure without expanding repeated tables into an unbounded JSON tree.
                    let mut measure = AnswerMeasure {
                        lua,
                        control: host.control,
                        tables: HashMap::new(),
                        strings: HashMap::new(),
                        active: HashSet::new(),
                    };
                    let (size, _) = measure.size(value, 0)?;
                    check_answer_size(size, limit)?;
                }
                Err(_) => {}
            }
        } else if let Ok(value) = &converted {
            check_bytes(value)?;
        }
        converted
    };
    let value = convert().map_err(|e| diagnostic(e, "conversion", None))?;
    host.control.check()?;
    Ok(value)
}

fn chunk(
    lua: &Lua,
    source: &str,
    memi: mlua::Table,
    args: LuaValue,
) -> mlua::Result<mlua::Function> {
    // Each chunk gets fresh globals; only the sandboxed standard library is shared.
    let env = lua.create_table()?;
    let fallback = lua.create_table()?;
    fallback.raw_set("__index", lua.globals())?;
    fallback.raw_set("__metatable", false)?;
    env.set_metatable(Some(fallback))?;
    env.raw_set("_G", env.clone())?;
    env.raw_set("args", args)?;
    env.raw_set("memi", memi)?;
    lua.load(source.as_bytes())
        .set_name("=script")
        .set_mode(ChunkMode::Text)
        .set_environment(env)
        .into_function()
        .map_err(|e| mlua::Error::external(vm_error(e, "compile")))
}

fn protected(
    lua: &Lua,
    function: mlua::Function,
    args: impl mlua::IntoLuaMulti,
) -> mlua::Result<LuaValue> {
    // Capture the raised value before mlua converts it into a traceback.
    let protected: mlua::Function = lua.globals().get("pcall")?;
    let mut args = args.into_lua_multi(lua)?;
    args.push_front(LuaValue::Function(function));
    let mut values = protected.call::<MultiValue>(args)?;
    unpack(values.pop_front(), values).map_err(mlua::Error::external)
}

fn unpack(status: Option<LuaValue>, mut values: MultiValue) -> Result<LuaValue> {
    if !matches!(status, Some(LuaValue::Boolean(true))) {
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
        let error = Error::new("lua_error", format!("Lua execution failed: {reason}"));
        return Err(diagnostic(error, "execute", line));
    }
    if values.len() > 1 {
        return Err(diagnostic(invalid_value(), "conversion", None));
    }
    Ok(values.pop_front().unwrap_or(LuaValue::Nil))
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

#[derive(Clone, Copy)]
struct Host<'a, 'tx, 'conn> {
    server: &'a Server,
    write_server: &'a Server,
    privacy: Privacy,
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

#[derive(Clone, Copy)]
enum BindingStage {
    Blocked,
    Detect,
    Open,
    ReadOnly,
}

struct BindingGate {
    stage: Cell<BindingStage>,
    called: Cell<bool>,
    line: Cell<Option<usize>>,
}

impl BindingGate {
    fn new(stage: BindingStage) -> Self {
        Self {
            stage: Cell::new(stage),
            called: Cell::new(false),
            line: Cell::new(None),
        }
    }
}

fn outer_call_error(line: Option<usize>) -> Error {
    diagnostic(Error::usage("use memi inside run"), "host", line)
}

type HostAction<'tx, 'conn> = for<'a> fn(&Host<'a, 'tx, 'conn>, Value) -> Result<Value>;

fn bindings<'scope, 'env: 'scope, 'a, 'tx, 'conn>(
    lua: &Lua,
    scope: &'scope mlua::Scope<'scope, 'env>,
    host: Option<&'env Host<'a, 'tx, 'conn>>,
    gate: &'env BindingGate,
    fatal: &'env RefCell<Option<Error>>,
) -> mlua::Result<mlua::Table> {
    let allowed_host = move |lua: &Lua| {
        match gate.stage.get() {
            BindingStage::Blocked => {
                let error = outer_call_error(stack_line(lua));
                fatal.replace(Some(error.clone()));
                return Err(mlua::Error::external(error));
            }
            BindingStage::Detect if !gate.called.replace(true) => gate.line.set(stack_line(lua)),
            _ => {}
        }
        Ok(host.expect("open bindings have a host"))
    };
    let bindings = lua.create_table()?;
    let bind = |name, operation, action: HostAction<'tx, 'conn>| {
        bindings.raw_set(
            name,
            scope.create_function(move |lua, argument: LuaValue| {
                allowed_host(lua)?.call(lua, argument, operation, action)
            })?,
        )
    };
    bind("get", ops::read::GetRequest::META, |host, arg| {
        host.get(arg)
    })?;
    bind(
        "history",
        ops::changes::HistoryRequest::META,
        |host, arg| host.history(arg),
    )?;
    bind("graph", ops::graph::GraphRequest::META, |host, arg| {
        host.graph(arg)
    })?;
    bind("stats", ops::StatsRequest::META, |host, arg| {
        host.stats(arg)
    })?;
    bind(
        "catalog",
        ops::catalog::CatalogRequest::META,
        |host, arg| host.catalog(arg),
    )?;
    bind(
        "recall",
        crate::retrieval::RecallRequest::META,
        |host, arg| host.recall(arg),
    )?;
    bind(
        "context",
        crate::retrieval::ContextRequest::META,
        |host, arg| host.context(arg),
    )?;
    bind(
        "similar",
        crate::retrieval::similar::SimilarRequest::META,
        |host, arg| host.similar(arg),
    )?;
    for (name, operation, action) in [
        (
            "write",
            ops::records::WriteRequest::META,
            (|host: &Host<'_, 'tx, 'conn>, arg| host.write(arg)) as HostAction<'tx, 'conn>,
        ),
        ("link", ops::changes::LinkAddRequest::META, |host, arg| {
            host.link(arg)
        }),
    ] {
        bindings.raw_set(
            name,
            scope.create_function(move |lua, argument: LuaValue| {
                let host = allowed_host(lua)?;
                host.checked(lua, || {
                    if !host.mutation || matches!(gate.stage.get(), BindingStage::ReadOnly) {
                        host.charge_call()?;
                        return Err(if host.depth > 0 {
                            Error::new("permission_denied", "nested views are read-only")
                        } else if !host.active.borrow().is_empty()
                            || matches!(gate.stage.get(), BindingStage::ReadOnly)
                        {
                            Error::new("lua_error", "saved views are read-only")
                        } else {
                            Error::new(
                                "lua_error",
                                "writing requires --write or --dry-run (MCP: memory_lua_write)",
                            )
                        });
                    }
                    let applied = (|| {
                        host.charge_call()?;
                        host.authorize(operation)?;
                        let argument = host.argument(lua, argument)?;
                        host.result(lua, action(host, argument)?)
                    })();
                    if let Err(error) = &applied {
                        host.fatal.replace(Some(error.clone()));
                    }
                    applied
                })
            })?,
        )?;
    }
    bindings.raw_set(
        "query",
        scope.create_function(move |lua, argument: LuaValue| {
            allowed_host(lua)?.open_iterator(lua, scope, argument)
        })?,
    )?;
    bindings.raw_set(
        "view",
        scope.create_function(move |lua, (name, parameters): (LuaValue, LuaValue)| {
            allowed_host(lua)?.nested_view(lua, scope, name, parameters)
        })?,
    )?;
    bindings.set_readonly(true);
    Ok(bindings)
}

impl<'tx, 'conn> Host<'_, 'tx, 'conn> {
    fn call(
        &self,
        lua: &Lua,
        argument: LuaValue,
        operation: Metadata,
        action: HostAction<'tx, 'conn>,
    ) -> mlua::Result<LuaValue> {
        self.checked(lua, || {
            self.charge_call()?;
            self.authorize(operation)?;
            let mut argument = self.argument(lua, argument)?;
            if operation.read_only
                && let Some((server, scopes, privacy)) = self.narrow_read(&mut argument)?
            {
                let child = Host {
                    server: &server,
                    scopes: &scopes,
                    privacy,
                    ..*self
                };
                return self.result(lua, action(&child, argument)?);
            }
            self.result(lua, action(self, argument)?)
        })
    }

    fn narrow_read(&self, argument: &mut Value) -> Result<Option<(Server, Vec<String>, Privacy)>> {
        let Some(level) = argument
            .as_object_mut()
            .and_then(|fields| fields.remove("privacy"))
        else {
            return Ok(None);
        };
        let privacy = ops::parse_read_privacy(&level)?;
        if privacy > self.privacy {
            return Err(Error::usage(
                "a Lua read cannot raise the outer privacy level",
            ));
        }
        if privacy == self.privacy {
            return Ok(None);
        }
        let scopes = ScopeSelection::broad(self.server)
            .with_privacy(privacy)
            .eligible(self.conn)?
            .names;
        Ok(Some((
            program_reader(self.server, &scopes),
            scopes,
            privacy,
        )))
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
            // Keep the typed error for uncaught host failures. Lua can read the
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
                .ok_or_else(|| limit("host calls", HOST_CALLS, "make fewer memi calls"))?,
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
                .ok_or_else(|| Error::new("lua_limit", format!(
                    "Lua row limit of {} exceeded; narrow the filter, give memi.query a limit, or raise [lua] max_rows",
                    self.server.lua_max_rows,
                )))?,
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
            let mut input = empty_request(self.argument(lua, argument)?);
            let narrowed = self.narrow_read(&mut input)?;
            let (server, scopes) = narrowed
                .as_ref()
                .map_or((self.server, self.scopes), |(server, scopes, _)| {
                    (server, scopes.as_slice())
                });
            if input.as_object().is_some_and(|fields| {
                ["cursor", "view"]
                    .iter()
                    .any(|key| fields.contains_key(*key))
            }) {
                return Err(Error::usage("query iterators do not take a cursor or view"));
            }
            let mut request: ops::query::QueryRequest = decode(input)?;
            if request
                .limit
                .is_some_and(|limit| !(1..=self.server.lua_max_rows).contains(&limit))
            {
                return Err(Error::usage(format!(
                    "memi.query limit must be from 1 to {} ([lua] max_rows)",
                    self.server.lua_max_rows
                )));
            }
            default_selection(scopes, &mut request.scopes, &mut request.default_scope);
            let ids = ops::query::ids_on(server, self.conn, request, &mut || self.charge_row())?;
            self.iterator_barrier()?;
            Ok((ids, server.scoped(false, None, None)))
        })?;
        self.iterator(scope, ids.0, ids.1)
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
                let mut request = QueryRequest {
                    view: Some(name.clone()),
                    parameters: Some(parameters),
                    ..Default::default()
                };
                default_selection(self.scopes, &mut request.scopes, &mut request.default_scope);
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
                            return Err(limit(
                                "view nesting",
                                VIEW_DEPTH,
                                "use fewer nested views",
                            ));
                        }
                        let server = program_reader(self.server, scopes);
                        let child = Host {
                            server: &server,
                            write_server: self.write_server,
                            privacy: self.privacy,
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
                        let result =
                            execute(lua, &child, &plan.source, &plan.parameters, true, None);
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
        self.budget
            .bytes
            .set(self.budget.bytes.get().checked_sub(bytes).ok_or_else(|| {
                limit(
                    "host data (bytes)",
                    host_bytes(self.server.lua_max_rows),
                    "select fewer rows",
                )
            })?);
        Ok(())
    }

    fn charge_mutation(&self, writer: &Writer<'_, '_>) -> Result<()> {
        self.control.check()?;
        writer
            .remaining
            .set(writer.remaining.get().checked_sub(1).ok_or_else(|| {
                limit(
                    "host mutations",
                    HOST_MUTATIONS,
                    "make fewer changes per run",
                )
            })?);
        Ok(())
    }

    fn write(&self, argument: Value) -> Result<Value> {
        use ops::records::{self, Ctx, prepare_write};
        let writer = self.writer.expect("only mutation mode binds write");
        let request = records::decode_write(argument)?;
        let server = self.write_server;
        if let Some(scope) = &request.scope {
            server.policy.check(scope)?;
        }
        let prepared = prepare_write(&server.policy, &server.default_scope, request)?;
        let mut outbox = writer.outbox.borrow_mut();
        let result = prepared.run(
            writer.tx,
            &mut outbox,
            &Ctx::new(server, crate::model::now()),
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
        let server = self.write_server;
        if let Some(scope) = &link.scope {
            server.policy.check(scope)?;
        }
        let role = relation::validate_change(&link, true)?;
        self.charge_mutation(writer)?;
        let mut outbox = writer.outbox.borrow_mut();
        let result = relation::change_in(writer.tx, &mut outbox, server, link, &role, true)?;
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
        default_selection(self.scopes, &mut request.scopes, &mut request.default_scope);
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
        default_selection(self.scopes, &mut request.scopes, &mut request.default_scope);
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
        default_selection(self.scopes, &mut request.scopes, &mut request.default_scope);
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

fn default_selection(
    eligible: &[String],
    scopes: &mut Vec<String>,
    default_scope: &mut Option<String>,
) {
    if scopes.is_empty() && default_scope.is_none() {
        if let Some(scope) = one_scope(eligible) {
            *default_scope = Some(scope.to_owned());
        } else {
            scopes.push("*".to_owned());
        }
    }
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
    Error::usage("value cannot be represented losslessly as JSON in Lua")
}

fn into_lua(lua: &Lua, value: &Value, depth: usize) -> Result<LuaValue> {
    if depth > JSON_DEPTH {
        return Err(limit(
            "JSON depth",
            JSON_DEPTH,
            "use a less deeply nested value",
        ));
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
    if bytes > *remaining {
        *remaining = 0;
        return Err(limit(
            "serialized bytes",
            JSON_BYTES,
            "use fewer fields or smaller values",
        ));
    }
    *remaining -= bytes;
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
        return Err(limit(
            "JSON depth",
            JSON_DEPTH,
            "use a less deeply nested value",
        ));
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

fn check_answer_size(bytes: u128, limit: u32) -> Result<()> {
    if bytes <= u128::from(limit) {
        return Ok(());
    }
    let bound = if bytes == u128::MAX { "at least " } else { "" };
    Err(Error::new(
        "lua_limit",
        format!(
            "Lua answer is {bound}{bytes} JSON bytes; limit is {limit}. Return totals, fewer fields or fewer rows, or raise max_answer_bytes (--max-answer-bytes or [lua] max_answer_bytes; maximum {}).",
            ops::lua::MAX_ANSWER_BYTES,
        ),
    ))
}

struct AnswerMeasure<'a> {
    lua: &'a Lua,
    control: &'a Control,
    // Table identity maps to encoded bytes and height. Height still counts on reuse.
    tables: HashMap<usize, (u128, usize)>,
    strings: HashMap<usize, usize>,
    active: HashSet<usize>,
}

impl AnswerMeasure<'_> {
    fn string_size(&mut self, text: mlua::String) -> Result<u128> {
        // Repeated values and keys can share one immutable string in the VM.
        let pointer = text.to_pointer() as usize;
        if let Some(&size) = self.strings.get(&pointer) {
            return Ok(size as u128);
        }
        let size = serialized_size(text.to_str().map_err(|_| invalid_value())?.as_ref())?;
        self.strings.insert(pointer, size);
        Ok(size as u128)
    }

    fn size(&mut self, value: LuaValue, depth: usize) -> Result<(u128, usize)> {
        let check_depth = |height| {
            if depth + height > JSON_DEPTH {
                return Err(limit(
                    "JSON depth",
                    JSON_DEPTH,
                    "use a less deeply nested value",
                ));
            }
            Ok(())
        };
        check_depth(0)?;
        self.control.check()?;
        let table = match value {
            LuaValue::Table(table) => table,
            LuaValue::String(text) => return Ok((self.string_size(text)?, 0)),
            value => {
                let value = from_lua(self.lua, value, &mut 1, &mut HashSet::new(), depth)?;
                return Ok((serialized_size(&value)? as u128, 0));
            }
        };
        let pointer = table.to_pointer() as usize;
        if let Some(&(bytes, height)) = self.tables.get(&pointer) {
            check_depth(height)?;
            return Ok((bytes, height));
        }
        if !self.active.insert(pointer) {
            return Err(invalid_value());
        }
        let array = table
            .metatable()
            .is_some_and(|m| m == self.lua.array_metatable());
        let mut bytes = 2_u128;
        let (mut count, mut max_index, mut height) = (0, 0, 0);
        for pair in table.pairs::<LuaValue, LuaValue>() {
            let (key, value) = pair.map_err(|e| vm_error(e, "conversion"))?;
            match key {
                LuaValue::Integer(i) if i > 0 && (count == 0 || max_index > 0) => {
                    max_index = max_index.max(i)
                }
                LuaValue::String(key) if !array && max_index == 0 => {
                    bytes = bytes.saturating_add(1 + self.string_size(key)?);
                }
                _ => return Err(invalid_value()),
            }
            let (child_bytes, child_height) = self.size(value, depth + 1)?;
            bytes = bytes
                .saturating_add(child_bytes)
                .saturating_add(u128::from(count > 0));
            height = height.max(child_height + 1);
            count += 1;
        }
        if (array || max_index > 0) && count != max_index {
            return Err(invalid_value());
        }
        self.active.remove(&pointer);
        self.tables.insert(pointer, (bytes, height));
        Ok((bytes, height))
    }
}

fn check_bytes(value: &Value) -> Result<()> {
    serialized_bytes(value).map(|_| ())
}

fn serialized_bytes(value: &Value) -> Result<usize> {
    let size = serialized_size(value)?;
    if size > JSON_BYTES {
        return Err(limit(
            "serialized bytes",
            JSON_BYTES,
            "use fewer fields or smaller values",
        ));
    }
    Ok(size)
}

fn serialized_size(value: &(impl serde::Serialize + ?Sized)) -> Result<usize> {
    struct Counter(usize);
    impl Write for Counter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0 = self
                .0
                .checked_add(buf.len())
                .ok_or_else(|| io::Error::other("byte count overflow"))?;
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut counter = Counter(0);
    serde_json::to_writer(&mut counter, value).map_err(|_| {
        limit(
            "serialized bytes",
            JSON_BYTES,
            "use fewer fields or smaller values",
        )
    })?;
    Ok(counter.0)
}
