use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mlua::{Lua, Table};
use serde_json::json;
use tool_databus::DataBus;
use tool_transport::TransportManager;

use crate::convert::json_to_lua_value;
use crate::host_services::LuaHostServices;

use super::files::{ShellIo, shell_list_dir, shell_read_file, shell_write_file};
use super::protocol::{OpenRequest, open_session, run_command};
use super::{DEFAULT_EXEC_TIMEOUT_MS, DEFAULT_LOGIN_TIMEOUT_MS, DEFAULT_READ_LIMIT, ShellSession};

#[derive(Clone)]
struct ShellState {
    transport: TransportManager,
    bus: DataBus,
    sessions: Arc<Mutex<HashMap<String, ShellSession>>>,
    stop: Option<Arc<AtomicBool>>,
    next_id: Arc<AtomicU64>,
}

fn poisoned_session_error() -> mlua::Error {
    mlua::Error::RuntimeError("shell 会话表状态异常".to_owned())
}

fn session_port(
    sessions: &Arc<Mutex<HashMap<String, ShellSession>>>,
    id: &str,
) -> Result<String, String> {
    let guard = sessions
        .lock()
        .map_err(|_| "shell 会话表状态异常".to_owned())?;
    guard
        .get(id)
        .map(|session| session.port.clone())
        .ok_or_else(|| format!("未知 shell 会话：{id}"))
}

fn validate_credentials(user: Option<&str>, password: Option<&str>) -> mlua::Result<()> {
    if let Some(user) = user
        && (user.contains('\n') || user.contains('\r'))
    {
        return Err(mlua::Error::RuntimeError("用户名不能包含换行".to_owned()));
    }
    if let Some(password) = password
        && (password.contains('\n') || password.contains('\r'))
    {
        return Err(mlua::Error::RuntimeError("密码不能包含换行".to_owned()));
    }
    Ok(())
}

fn register_open(lua: &Lua, shell: &Table, state: ShellState) -> mlua::Result<()> {
    shell.set(
        "open",
        lua.create_function(move |lua, opts: Table| {
            let port: String = opts.get("port")?;
            let port = state.transport.canonical_open_port_name(&port).unwrap_or(port);
            let baud_rate: u32 = opts.get("baud_rate").unwrap_or(115_200);
            let user: Option<String> = opts.get("user")?;
            let password: Option<String> = opts.get("password")?;
            validate_credentials(user.as_deref(), password.as_deref())?;
            let login_timeout = opts
                .get::<Option<u64>>("login_timeout_ms")?
                .map(Duration::from_millis)
                .unwrap_or(Duration::from_millis(DEFAULT_LOGIN_TIMEOUT_MS));

            let session = open_session(
                &state.transport,
                &state.bus,
                &state.stop,
                OpenRequest {
                    port: &port,
                    baud_rate,
                    user: user.as_deref(),
                    password: password.as_deref(),
                    login_timeout,
                },
            )
            .map_err(mlua::Error::RuntimeError)?;

            let id = format!("shell-{}", state.next_id.fetch_add(1, Ordering::Relaxed));
            let prompt = session.prompt.clone();
            state
                .sessions
                .lock()
                .map_err(|_| poisoned_session_error())?
                .insert(id.clone(), session);
            json_to_lua_value(
                lua,
                &json!({
                    "id": id,
                    "port": port,
                    "prompt": prompt,
                }),
            )
        })?,
    )
}

fn register_exec(lua: &Lua, shell: &Table, state: ShellState) -> mlua::Result<()> {
    shell.set(
        "exec",
        lua.create_function(
            move |lua, (id, command, timeout_ms): (String, String, Option<u64>)| {
                let port = session_port(&state.sessions, &id).map_err(mlua::Error::RuntimeError)?;
                let timeout = Duration::from_millis(timeout_ms.unwrap_or(DEFAULT_EXEC_TIMEOUT_MS));
                let sentinel = format!(
                    "__HW_DONE_{}_{}__",
                    tool_core::now_timestamp_ms(),
                    state.next_id.fetch_add(1, Ordering::Relaxed)
                );
                let output = run_command(
                    &state.transport,
                    &state.bus,
                    &state.stop,
                    &port,
                    &command,
                    timeout,
                    &sentinel,
                )
                .map_err(mlua::Error::RuntimeError)?;
                json_to_lua_value(
                    lua,
                    &json!({
                        "output": output.output,
                        "exit_code": output.exit_code,
                        "elapsed_ms": output.elapsed_ms,
                    }),
                )
            },
        )?,
    )
}

fn register_read_file(lua: &Lua, shell: &Table, state: ShellState) -> mlua::Result<()> {
    shell.set(
        "read_file",
        lua.create_function(
            move |lua,
                  (id, path, max_bytes, timeout_ms, tail): (
                String,
                String,
                Option<u64>,
                Option<u64>,
                Option<bool>,
            )| {
                let port = session_port(&state.sessions, &id).map_err(mlua::Error::RuntimeError)?;
                let limit = max_bytes.unwrap_or(DEFAULT_READ_LIMIT) as usize;
                let tail = tail.unwrap_or(false);
                let timeout =
                    Duration::from_millis(timeout_ms.unwrap_or(DEFAULT_EXEC_TIMEOUT_MS * 2));
                let file = shell_read_file(
                    ShellIo {
                        transport: &state.transport,
                        bus: &state.bus,
                        stop: &state.stop,
                        port: &port,
                    },
                    &path,
                    limit,
                    tail,
                    timeout,
                )
                .map_err(mlua::Error::RuntimeError)?;
                json_to_lua_value(
                    lua,
                    &json!({
                        "text": file.text,
                        "bytes": file.bytes,
                        "size": file.size,
                        "truncated": file.truncated,
                    }),
                )
            },
        )?,
    )
}

fn register_write_file(lua: &Lua, shell: &Table, state: ShellState) -> mlua::Result<()> {
    shell.set(
        "write_file",
        lua.create_function(
            move |lua, (id, path, content, timeout_ms): (String, String, String, Option<u64>)| {
                let port = session_port(&state.sessions, &id).map_err(mlua::Error::RuntimeError)?;
                let timeout = Duration::from_millis(timeout_ms.unwrap_or(60_000));
                shell_write_file(
                    ShellIo {
                        transport: &state.transport,
                        bus: &state.bus,
                        stop: &state.stop,
                        port: &port,
                    },
                    &path,
                    content.as_bytes(),
                    timeout,
                )
                .map_err(mlua::Error::RuntimeError)?;
                json_to_lua_value(
                    lua,
                    &json!({
                        "ok": true,
                        "bytes": content.len(),
                    }),
                )
            },
        )?,
    )
}

fn register_list_dir(lua: &Lua, shell: &Table, state: ShellState) -> mlua::Result<()> {
    shell.set(
        "list_dir",
        lua.create_function(
            move |lua, (id, path, timeout_ms): (String, String, Option<u64>)| {
                let port = session_port(&state.sessions, &id).map_err(mlua::Error::RuntimeError)?;
                let timeout =
                    Duration::from_millis(timeout_ms.unwrap_or(DEFAULT_EXEC_TIMEOUT_MS));
                let entries = shell_list_dir(
                    ShellIo {
                        transport: &state.transport,
                        bus: &state.bus,
                        stop: &state.stop,
                        port: &port,
                    },
                    &path,
                    timeout,
                )
                .map_err(mlua::Error::RuntimeError)?;
                let entries: Vec<serde_json::Value> = entries
                    .into_iter()
                    .map(|entry| {
                        json!({
                            "name": entry.name,
                            "dir": entry.dir,
                            "size": entry.size,
                            "mtime": 0,
                            "modified": entry.modified,
                        })
                    })
                    .collect();
                json_to_lua_value(
                    lua,
                    &json!({
                        "path": path,
                        "entries": entries,
                    }),
                )
            },
        )?,
    )
}

fn register_close(lua: &Lua, shell: &Table, state: ShellState) -> mlua::Result<()> {
    shell.set(
        "close",
        lua.create_function(move |_lua, id: String| {
            let session = state
                .sessions
                .lock()
                .map_err(|_| poisoned_session_error())?
                .remove(&id);
            if let Some(session) = session
                && session.opened_by_us
            {
                state.transport.close_port(&session.port);
            }
            Ok(())
        })?,
    )
}

fn register_close_all(lua: &Lua, shell: &Table, state: ShellState) -> mlua::Result<()> {
    shell.set(
        "close_all",
        lua.create_function(move |_lua, ()| {
            let drained: Vec<ShellSession> = state
                .sessions
                .lock()
                .map_err(|_| poisoned_session_error())?
                .drain()
                .map(|(_, session)| session)
                .collect();
            for session in drained {
                if session.opened_by_us {
                    state.transport.close_port(&session.port);
                }
            }
            Ok(())
        })?,
    )
}

/// `ctx.shell` 的安装入口。仅在 native 运行时且插件拥有 `serial` 权限时调用。
pub(super) fn create_shell_api(
    lua: &Lua,
    bus: DataBus,
    transport: TransportManager,
    host_services: &LuaHostServices,
) -> mlua::Result<Table> {
    let shell = lua.create_table()?;
    let state = ShellState {
        transport,
        bus,
        sessions: Arc::new(Mutex::new(HashMap::new())),
        stop: host_services.stop_flag.clone(),
        next_id: Arc::new(AtomicU64::new(1)),
    };

    register_open(lua, &shell, state.clone())?;
    register_exec(lua, &shell, state.clone())?;
    register_read_file(lua, &shell, state.clone())?;
    register_write_file(lua, &shell, state.clone())?;
    register_list_dir(lua, &shell, state.clone())?;
    register_close(lua, &shell, state.clone())?;
    register_close_all(lua, &shell, state)?;
    Ok(shell)
}
