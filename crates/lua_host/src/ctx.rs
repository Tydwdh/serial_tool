//! `ctx` 表安装：把宿主能力按权限逐项挂到 Lua 的 `ctx` 上。
//!
//! 本文件只负责编排：先清空插件可见的全局表，再按权限装配 `ctx.*` 子表，最后设置
//! `package.path`、注册 `hw.codec`/`hw.utils`、冻结 `package.preload`，并把 `ctx`、
//! `on_disable` 暴露给脚本。每个子 API 的实现住在 `api/*`。
//!
//! 顺序不变量：`hw.*` 必须在冻结 `package.preload` 之前注册；`ctx` 必须在 `testing` API
//! 之前成为全局，因为 bootstrap 脚本要用它。

use std::path::Path;

use mlua::{Function, Lua, Table, Value};
use tool_databus::DataBus;
use tool_transport::TransportManager;

use crate::api::bus::create_bus_api;
use crate::api::commands::create_commands_api;
use crate::api::config::create_config_api;
use crate::api::dialog::create_dialog_api;
use crate::api::fs::create_fs_api;
use crate::api::log::create_log_api;
use crate::api::serial::create_serial_api;
use crate::api::storage::create_storage_api;
use crate::api::task::create_task_api;
use crate::api::test::install_test_api;
use crate::api::timer::create_timer_api;
use crate::api::ui::create_ui_api;
use crate::codec;
use crate::convert::json_to_lua_value;
use crate::globals::{
    PLUGIN_CALLBACKS, PLUGIN_COMMANDS, PLUGIN_DISABLE, PLUGIN_STORAGE, PLUGIN_TASKS, PLUGIN_TIMERS,
};
use crate::host_services::LuaHostServices;
use crate::{LuaRunConfig, has_permission};

/// 在给定 VM 上安装完整 `ctx`；调用方负责在建 VM 前完成沙箱加固。
pub(crate) fn install_ctx(
    lua: &Lua,
    bus: DataBus,
    transport: TransportManager,
    config: &LuaRunConfig,
    host_services: &LuaHostServices,
) -> mlua::Result<()> {
    let ctx = lua.create_table()?;

    reset_plugin_globals(lua)?;
    install_core_apis(lua, &ctx, &bus, &transport, config, host_services)?;
    install_gated_apis(lua, &ctx, &bus, config, host_services)?;
    configure_packages(lua, host_services.plugin_root.as_deref())?;
    expose_context(lua, &ctx, bus, config)?;

    Ok(())
}

/// 插件回调写入的几张全局表：每次装载都从空表开始，避免上一次运行的残留。
fn reset_plugin_globals(lua: &Lua) -> mlua::Result<()> {
    for name in [
        PLUGIN_CALLBACKS,
        PLUGIN_COMMANDS,
        PLUGIN_TIMERS,
        PLUGIN_STORAGE,
        PLUGIN_TASKS,
    ] {
        lua.globals().set(name, lua.create_table()?)?;
    }
    Ok(())
}

/// 无宿主资源依赖的核心子 API：log / bus / commands / serial / ui / timer / session。
fn install_core_apis(
    lua: &Lua,
    ctx: &Table,
    bus: &DataBus,
    transport: &TransportManager,
    config: &LuaRunConfig,
    host_services: &LuaHostServices,
) -> mlua::Result<()> {
    if has_permission(config, "log") {
        ctx.set(
            "log",
            create_log_api(lua, bus.clone(), config.source.clone())?,
        )?;
    }

    if has_permission(config, "bus") {
        ctx.set(
            "bus",
            create_bus_api(
                lua,
                bus.clone(),
                config.source.clone(),
                host_services.stop_flag.clone(),
            )?,
        )?;
    }

    ctx.set(
        "commands",
        create_commands_api(
            lua,
            bus.clone(),
            config.source.clone(),
            host_services.plugin_id.clone(),
        )?,
    )?;

    if has_permission(config, "serial") {
        ctx.set(
            "serial",
            create_serial_api(lua, bus.clone(), transport.clone(), host_services)?,
        )?;
    }

    if has_permission(config, "ui") {
        ctx.set(
            "ui",
            create_ui_api(
                lua,
                bus.clone(),
                config.source.clone(),
                host_services.plugin_id.clone(),
                &host_services.declared_panel_ids,
            )?,
        )?;
    }

    if has_permission(config, "timer") {
        ctx.set("timer", create_timer_api(lua)?)?;
    }

    if has_permission(config, "storage") {
        ctx.set("session", create_storage_api(lua)?)?;
    }

    Ok(())
}

/// 需要宿主注入资源（对话框通道 / 文件代理 / 配置存储）的子 API：dialog / fs / task / config。
fn install_gated_apis(
    lua: &Lua,
    ctx: &Table,
    bus: &DataBus,
    config: &LuaRunConfig,
    host_services: &LuaHostServices,
) -> mlua::Result<()> {
    if has_permission(config, "dialog")
        && let Some(sender) = host_services.dialog_sender.clone()
    {
        ctx.set(
            "dialog",
            create_dialog_api(
                lua,
                sender,
                host_services.plugin_id.clone(),
                host_services.stop_flag.clone(),
            )?,
        )?;
    }

    if has_permission(config, "fs")
        && let Some(broker) = host_services.file_broker.clone()
    {
        ctx.set(
            "fs",
            create_fs_api(lua, broker, host_services.plugin_id.clone())?,
        )?;
    }

    if has_permission(config, "task") {
        ctx.set(
            "task",
            create_task_api(
                lua,
                bus.clone(),
                config.source.clone(),
                host_services.plugin_id.clone(),
            )?,
        )?;
    }

    if has_permission(config, "config")
        && let Some(store) = &host_services.config_store
    {
        ctx.set(
            "config",
            create_config_api(lua, store.clone(), host_services.plugin_id.clone())?,
        )?;
    }

    Ok(())
}

/// 把 `ctx` 暴露成全局，并装上 `now_ms` / `plugin` / `on_disable` 与测试框架。
fn expose_context(lua: &Lua, ctx: &Table, bus: DataBus, config: &LuaRunConfig) -> mlua::Result<()> {
    ctx.set(
        "now_ms",
        lua.create_function(|_lua, ()| Ok(tool_core::now_timestamp_ms()))?,
    )?;

    ctx.set("plugin", json_to_lua_value(lua, &config.context)?)?;

    lua.globals().set("ctx", ctx)?;

    lua.globals().set(
        "on_disable",
        lua.create_function(|lua, function: Function| lua.globals().set(PLUGIN_DISABLE, function))?,
    )?;

    if has_permission(config, "testing") {
        install_test_api(lua, ctx, bus, config)?;
    }

    Ok(())
}

/// `package.path`/`cpath` + 预注册 `hw.codec`/`hw.utils` + 只读 `package.preload`。
fn configure_packages(lua: &Lua, plugin_root: Option<&Path>) -> mlua::Result<()> {
    set_package_path(lua, plugin_root);
    register_preload_modules(lua);
    freeze_preload(lua)
}

/// 无 `plugin_root` 时（如临时脚本/测试）把 `package.path` 清空，阻止 `require` 读非预期路径。
fn set_package_path(lua: &Lua, plugin_root: Option<&Path>) {
    let package_path = match plugin_root {
        Some(root) => {
            let root_str = root.display().to_string().replace('\\', "/");
            format!("{root_str}/lib/?.lua;{root_str}/?.lua")
        }
        None => String::new(),
    };
    if let Ok(package) = lua.globals().get::<Table>("package") {
        let _ = package.set("path", package_path);
        let _ = package.set("cpath", "");
    }
}

/// 在沙箱加固前注册 `hw.codec` 与 `hw.utils`：加固会把 `package.preload` 替换为只读副本，
/// 之后宿主也写不进去。注册失败只记日志，不让插件整体起不来。
fn register_preload_modules(lua: &Lua) {
    if let Err(e) = codec::register_codec(lua) {
        log::warn!("failed to register hw.codec: {e}");
    }
    if let Err(e) = codec::register_utils(lua) {
        log::warn!("failed to register hw.utils: {e}");
    }
}

/// 沙箱加固：锁定 `package.preload` 为只读，防止插件注入恶意模块。
fn freeze_preload(lua: &Lua) -> mlua::Result<()> {
    let Ok(package) = lua.globals().get::<Table>("package") else {
        return Ok(());
    };
    let Ok(preload) = package.get::<Table>("preload") else {
        return Ok(());
    };

    // 将 preload 替换为冻结副本：插件的 require 可从 preload 读取，
    // 但无法写入新条目（写入被 metatable __newindex 拦截）
    let frozen = lua.create_table()?;
    for (name, loader) in preload.pairs::<String, Function>().flatten() {
        frozen.set(name, loader)?;
    }
    let mt = lua.create_table()?;
    mt.set(
        "__newindex",
        lua.create_function(
            |_lua, (_key, _value): (String, Value)| -> Result<(), mlua::Error> {
                Err(mlua::Error::RuntimeError(
                    "package.preload is read-only".into(),
                ))
            },
        )?,
    )?;
    mt.set("__metatable", "protected")?;
    let _ = frozen.set_metatable(Some(mt));
    let _ = package.set("preload", frozen);
    Ok(())
}
