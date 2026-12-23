//! Lua VM 构造与沙箱加固。
//!
//! 本文件是生产代码里**唯一**的 VM 构造点：`sandbox_lua` 把 `Lua::new_with(子集)` 与
//! `harden_globals` 焊在一起，"建了 VM 却忘了加固" 就没法再顺手写出来。插件事件循环与
//! 阻塞式运行都经这一处构造；新增任何能跑插件源码的 VM 一律调用本函数，不要自己
//! `new_with`；本文件 `mod tests` 的静态守卫按本函数的名字与全 crate 的出现次数把关，
//! 并把 `Lua::new()`、`Lua::default()`、`unsafe_new*`、`new_with_options` 这些"绕过本
//! 函数"的拼法一并列为违规。
//!
//! 另提供一次性脚本的 `install_budget_hook`（超时 + 停止标记）。常驻事件循环的停止 hook
//! 由 `event_loop` 自己安装，两者各管一条执行路径。

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use mlua::{Lua, LuaOptions, StdLib, Table, Value, VmState};

/// 单个插件 VM 的堆内存上限（32 MiB）。
///
/// 指令超时钩子挡不住「少量指令里分配大块内存」（`string.rep("x", 1e9)` 只需一条指令），
/// 所以在 VM 构造点同时装上内存上限，超限时分配返回 Lua 内存错误而不是拖垮宿主。
pub(crate) const LUA_MEMORY_LIMIT_BYTES: usize = 32 * 1024 * 1024;

/// mlua 在建 state 时无条件打开 `base`（`luaL_requiref(state, "_G", luaopen_base, 1)`，
/// mlua-0.11.6 `src/state/raw.rs:139`），`StdLib` 位掩码只能增删其它标准库、无法移除
/// base。Lua 5.4 的 `dofile`、`loadfile`、`load` 都在 `base_funcs` 里，因此必须显式
/// 抹掉：否则插件可读取并执行宿主文件系统上的任意 `.lua`（含其它插件源码），沙箱边界
/// 形同虚设。
///
/// `PACKAGE` 是启用的（插件要 `require("hw.codec")`），所以这里同时收紧 `require`：
/// `package.searchers` 只保留 preload 一个。mlua 的 safe 构造器已经把两个 C searcher
/// 换成报错桩（`disable_c_modules`，`src/state.rs:2286`），但 Lua 文件 searcher 仍然按
/// `package.path` 去 `luaL_loadfile` 打开磁盘，而 `package.path` 对插件可写 —— 不摘掉
/// 它，抹掉 `loadfile` 只是给同一扇门换了把锁。
///
/// `package.searchpath` 是同一个 searcher 用的解析原语（loadlib.c `searchpath`），摘掉
/// searcher 后它依然可被插件直接调用，用任意模板探测宿主文件是否存在。它是这一类漏洞的
/// 兄弟，所以一并置 nil —— 探测元数据也是信息泄露，而这里没有任何插件需要它。
///
/// 沙箱在脚本执行前移除 `dofile`、`loadfile`、`load` 与 `package.searchpath`。
pub(crate) fn harden_globals(lua: &Lua) -> mlua::Result<()> {
    for name in ["dofile", "loadfile", "load"] {
        lua.globals().set(name, mlua::Value::Nil)?;
    }
    // `package` 不在 = PACKAGE 没装载，`require` 也不存在，没什么可收紧；
    // `package` 在而 `searchers` 取不到就往上报错，宁可拒绝启动也不静默留着文件 searcher。
    if let Ok(package) = lua.globals().get::<Table>("package") {
        let searchers: Table = package.get("searchers")?;
        let preload_searcher = searchers.get::<Value>(1)?;
        let frozen = lua.create_table()?;
        frozen.set(1, preload_searcher)?;
        package.set("searchers", frozen)?;
        package.set("searchpath", Value::Nil)?;
    }
    Ok(())
}

/// 生产代码里**唯一**合法的 Lua VM 构造点：把 `Lua::new_with(子集)` 和 `harden_globals`
/// 焊在同一个函数里，"建了 VM 却忘了加固" 就没法再顺手写出来。插件事件循环与阻塞式运行
/// 都经这一处构造；新增任何能跑插件源码的 VM，一律调用本函数，不要自己 `new_with`；
/// `mod tests` 里的静态守卫按本函数的名字与全 crate 的出现次数把关，并把 `Lua::new()`、
/// `Lua::default()`、`unsafe_new*`、`new_with_options` 这些"绕过本函数"的拼法一并列为违规。
///
/// 返回 `mlua::Result` 而非 `LuaHostResult`：构造与加固的失败都意味着这个 VM 不可信，
/// 调用方必须一并当作启动失败处理（`PluginEventLoop` 就是这么做到的）。
pub(crate) fn sandbox_lua() -> mlua::Result<Lua> {
    let lua = Lua::new_with(
        StdLib::TABLE
            | StdLib::STRING
            | StdLib::MATH
            | StdLib::UTF8
            | StdLib::PACKAGE
            | StdLib::COROUTINE,
        LuaOptions::default(),
    )?;
    lua.set_memory_limit(LUA_MEMORY_LIMIT_BYTES)?;
    harden_globals(&lua)?;
    Ok(lua)
}

/// 给一次性脚本装执行预算 hook：停止标记优先，其次超时，都是运行期错误。
///
/// 每 10k 条指令检查一次，让死循环在 `timeout_ms` 量级内被打断；`timeout_ms` 至少按 1ms
/// 计，避免 0 被当成"立刻超时"以外的新语义。
pub(crate) fn install_budget_hook(
    lua: &Lua,
    timeout_ms: u64,
    stop: Arc<AtomicBool>,
) -> mlua::Result<()> {
    let deadline = Instant::now() + Duration::from_millis(timeout_ms.max(1));

    lua.set_hook(
        mlua::HookTriggers::new().every_nth_instruction(10_000),
        move |_lua, _debug| {
            if stop.load(Ordering::Relaxed) {
                return Err(mlua::Error::RuntimeError("脚本已停止".to_owned()));
            }

            if Instant::now() >= deadline {
                return Err(mlua::Error::RuntimeError("脚本超时".to_owned()));
            }

            Ok(VmState::Continue)
        },
    )
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::LuaHostResult;
    use crate::run_script_for_test;
    use tool_databus::DataBus;
    use tool_transport::TransportManager;

    /// 在一对一次性的总线/传输上跑完脚本并交回结果：沙箱用例的断言全在脚本里，
    /// 宿主侧只判断这段脚本有没有跑失败。
    fn run_in_scratch_vm(source: &str) -> LuaHostResult<()> {
        let bus = DataBus::new();
        let transport = TransportManager::new(bus.clone());
        run_script_for_test(source, bus, transport)
    }

    #[test]
    fn sandbox_package_preload_is_read_only() {
        // 尝试写入 package.preload 应该被 metatable 拦截
        let result = run_in_scratch_vm(
            r#"
local ok, err = pcall(function()
    package.preload.evil = function() return "pwned" end
end)
assert(not ok, "package.preload must be read-only, got success")
assert(err ~= nil, "expected error message")
"#,
        );
        assert!(result.is_ok(), "sandbox test should pass: {result:?}");
    }

    #[test]
    fn sandbox_base_file_loaders_are_absent() {
        // 断言"全局不存在"，不是"调用报错了"：后者在文件缺失时与被禁不可区分。
        let result = run_in_scratch_vm(
            r#"
assert(dofile == nil, "dofile must be nil, got " .. type(dofile))
assert(loadfile == nil, "loadfile must be nil, got " .. type(loadfile))
assert(load == nil, "load must be nil, got " .. type(load))
-- base 本身不能没：pcall/assert/type 都是 base_funcs 的成员
assert(type(pcall) == "function", "pcall must survive")
assert(type(assert) == "function", "assert must survive")
"#,
        );
        assert!(result.is_ok(), "沙箱基线断言失败：{result:?}");
    }

    #[test]
    fn sandbox_cannot_require_os_or_io() {
        // PACKAGE 在沙箱构造点（sandbox_lua）上是启用的（插件要 require("hw.codec")），
        // 所以 require 是真实逃逸面。
        let result = run_in_scratch_vm(
            r#"
-- 真风险不在"require 报不报错"上：require 只有在标准库被装进 package.loaded 之后才可能拿到
-- 活模块，那是 stdlib 位集的**后果**，不是沙箱边界本身。原来的写法把后果当判据：抹掉
-- dofile/loadfile/load、放松 searcher 收紧、留不留 package.searchpath —— 它一种都看不见。
-- 判据直接查边界本身：这些库既不许是活的 global，也不许留在 package.loaded 里 —— 只抹
-- global 却留着 package.loaded 的话，require("os") 照样返回活表。
local widened = {}
for _, name in ipairs({"os", "io", "debug", "ffi"}) do
    local live_global = rawget(_G, name)
    local live_loaded = package.loaded and package.loaded[name]
    if live_global ~= nil or live_loaded ~= nil then
        widened[#widened + 1] = string.format(
            "%s: global=%s package.loaded=%s", name, type(live_global), type(live_loaded))
    end
end
assert(#widened == 0,
    "stdlib modules must be absent from the sandbox, got: " .. table.concat(widened, ", "))
-- package.path 对插件可写；只要 Lua 文件 searcher 还在，require 就会按被改写的
-- 模板去 open 宿主磁盘上的 .lua（searcher_Lua -> luaL_loadfile）。探针目录不必
-- 真的存在：searcher 会把逐个试过的文件名写进错误串，据此判定碰没碰文件系统。
package.path = "/hwbench-t2-sandbox-probe/?.lua"
local probe_ok, probe_err = pcall(require, "hwbench_t2_sandbox_probe")
assert(probe_ok == false, "require must not resolve modules from the filesystem")
assert(not tostring(probe_err):find("hwbench-t2-sandbox-probe", 1, true),
    "require still probes host paths: " .. tostring(probe_err))
-- package.searchpath 是那个 searcher 底层的解析原语，摘掉 searcher 并不拿走它：
-- 插件仍可直接调用它拿"宿主某路径下有没有这个文件"的答案。断言不存在，不报错。
assert(package.searchpath == nil,
    "package.searchpath must be nil, got " .. type(package.searchpath))
-- 收紧 searcher 不能顺手弄坏宿主自己注册进 preload 的模块。
assert(pcall(require, "hw.codec") == true,
    "require('hw.codec') must still resolve from the preload searcher")
"#,
        );
        assert!(result.is_ok(), "require 逃逸用例失败：{result:?}");
    }

    #[test]
    fn sandbox_lua_enforces_a_memory_limit() {
        let lua = crate::sandbox::sandbox_lua().expect("sandbox VM must construct");
        let result = lua
            .load(
                r#"
local chunks = {}
local index = 0
while true do
    index = index + 1
    chunks[index] = string.rep("x", 1024 * 1024)
end
"#,
            )
            .set_name("memory-limit")
            .exec();
        let error = result.expect_err("unbounded allocation must hit the VM memory limit");
        assert!(
            matches!(error, mlua::Error::MemoryError(_)),
            "expected a memory allocation error, got: {error:?}"
        );
    }

    #[test]
    fn sandbox_cannot_rebind_globals_to_escape_harden() {
        // load(string) 被抹掉后，插件不得还有办法从字符串造 chunk。
        let result = run_in_scratch_vm(
            r#"
assert(load == nil, "load must be nil, got " .. type(load))
assert(loadfile == nil, "loadfile must be nil, got " .. type(loadfile))
assert(dofile == nil, "dofile must be nil, got " .. type(dofile))
-- 原来这里是一句 pcall(loadstring("return 1")) == false：loadstring 在 Lua 5.4 已被删除，
-- 调用一个 nil 全局必然报错，它挡不住任何东西（零断言）。字符串→chunk 的真判据就是上面的
-- load 那一行 —— 5.4 里从字符串造 chunk 的入口只剩 load，没有别的拼法可查。
assert(package.loadlib == nil or pcall(package.loadlib, "x.so", "y") == false)
"#,
        );
        assert!(result.is_ok(), "字符串→chunk 逃逸未被挡住：{result:?}");
    }

    /// 逐行扫描 Rust 源码，产出「生产代码」的 `(行号, 去掉注释与字面量后的文本)`。
    ///
    /// 静态守卫全靠它，所以扫描本身必须可信，两类误判都得挡住：
    /// - 行注释、跨行块注释、字符串与字符字面量里出现的 `Lua::new()` 不算违规；
    /// - `mod tests { ... }` 整块跳过 —— 这是唯一的豁免，且只豁免测试模块本身：
    ///   `bundled_gcode_sender_lua_tests` 需要一个不加沙箱的 VM，因为
    ///   `plugins/gcode-sender/tests/main_test.lua` 用 `dofile` 定位插件 main.lua，
    ///   `convert.rs` 的纯转换用例同理；它们是测试夹具，不是插件能碰到的运行时。
    ///   跨行的 `/* */` 与 `r#"..."#` 状态会带到下一行，判定不会因换行而丢。
    fn production_code_lines(text: &str) -> Vec<(usize, String)> {
        fn raw_string_ends_at(chars: &[char], index: usize, hashes: usize) -> bool {
            chars.get(index) == Some(&'"')
                && (1..=hashes).all(|offset| chars.get(index + offset) == Some(&'#'))
        }

        let mut lines = Vec::new();
        let mut depth = 0i32;
        let mut block_comment = 0usize;
        let mut raw_hashes: Option<usize> = None;
        let mut in_string = false;
        let mut in_test_module = false;

        for (number, raw_line) in text.lines().enumerate() {
            let chars: Vec<char> = raw_line.chars().collect();
            let mut code = String::new();
            let mut after_mod = false;
            let mut index = 0usize;

            while index < chars.len() {
                let ch = chars[index];

                if block_comment > 0 {
                    let next = chars.get(index + 1).copied();
                    if ch == '*' && next == Some('/') {
                        block_comment -= 1;
                        index += 2;
                    } else if ch == '/' && next == Some('*') {
                        block_comment += 1;
                        index += 2;
                    } else {
                        index += 1;
                    }
                    code.push(' ');
                    continue;
                }
                if let Some(hashes) = raw_hashes {
                    if raw_string_ends_at(&chars, index, hashes) {
                        raw_hashes = None;
                        index += 1 + hashes;
                    } else {
                        index += 1;
                    }
                    code.push(' ');
                    continue;
                }
                if in_string {
                    if ch == '\\' {
                        index += 2;
                    } else {
                        if ch == '"' {
                            in_string = false;
                        }
                        index += 1;
                    }
                    code.push(' ');
                    continue;
                }

                let next = chars.get(index + 1).copied();
                if ch == '/' && next == Some('/') {
                    break; // 行注释：本行剩余部分不是代码
                }
                if ch == '/' && next == Some('*') {
                    block_comment = 1;
                    index += 2;
                    code.push(' ');
                    continue;
                }
                if ch == '"' {
                    in_string = true;
                    index += 1;
                    code.push(' ');
                    continue;
                }
                if ch == '\'' {
                    // 字符字面量 vs 生命周期：只有形如 'x' / '\x' 才按字面量吃掉。
                    let closed_at = if next == Some('\\') {
                        chars
                            .get(index + 3..)
                            .and_then(|rest| rest.iter().position(|c| *c == '\''))
                            .map(|offset| index + 4 + offset)
                    } else if chars.get(index + 2) == Some(&'\'') {
                        Some(index + 3)
                    } else {
                        None
                    };
                    if let Some(end) = closed_at {
                        index = end;
                        code.push(' ');
                    } else {
                        code.push('\'');
                        index += 1;
                    }
                    continue;
                }
                if ch.is_ascii_alphabetic() || ch == '_' {
                    let start = index;
                    while index < chars.len()
                        && (chars[index].is_ascii_alphanumeric() || chars[index] == '_')
                    {
                        index += 1;
                    }
                    let token: String = chars[start..index].iter().collect();
                    // r"..."、r#"..."#、b"..."、br#"..."# —— 前缀必须紧贴引号。
                    let is_raw = matches!(token.as_str(), "r" | "br" | "rb");
                    let is_byte_string = token == "b";
                    if is_raw || is_byte_string {
                        let mut probe = index;
                        let mut hashes = 0usize;
                        while chars.get(probe) == Some(&'#') {
                            hashes += 1;
                            probe += 1;
                        }
                        if chars.get(probe) == Some(&'"') {
                            if is_byte_string && hashes == 0 {
                                in_string = true;
                            } else {
                                raw_hashes = Some(hashes);
                            }
                            index = probe + 1;
                            code.push(' ');
                            continue;
                        }
                    }
                    if token == "mod" {
                        after_mod = true;
                    } else {
                        if after_mod && token == "tests" {
                            in_test_module = true;
                        }
                        after_mod = false;
                    }
                    code.push_str(&token);
                    continue;
                }
                match ch {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth <= 0 && in_test_module {
                            in_test_module = false;
                            depth = depth.max(0);
                        }
                    }
                    _ => {}
                }
                code.push(ch);
                index += 1;
            }

            if !in_test_module && !code.trim().is_empty() {
                lines.push((number + 1, code));
            }
        }
        lines
    }

    #[test]
    fn production_code_never_opens_all_stdlibs() {
        /// `fn <name> { … }` 在生产代码行序列里的闭区间（含首尾），靠花括号配对算出来。
        /// 规则 2/3 全靠它定位「唯一受制裁的 VM 构造点」，所以它自己也得上夹具。
        fn fn_span(lines: &[(usize, String)], name: &str) -> Option<(usize, usize)> {
            let header = format!("fn {name}");
            let start = lines.iter().find(|(_, code)| code.contains(&header))?.0;
            let mut depth = 0i32;
            let mut opened = false;
            for (number, code) in lines.iter().filter(|(number, _)| *number >= start) {
                for ch in code.chars() {
                    match ch {
                        '{' => {
                            depth += 1;
                            opened = true;
                        }
                        '}' => depth -= 1,
                        _ => {}
                    }
                }
                if opened && depth <= 0 {
                    return Some((start, *number));
                }
            }
            None
        }

        /// 裸构造器的每一种拼法 —— 每一种都等价于"建了一台没人加固的 VM"。
        /// - `Lua::new()`：`StdLib::ALL_SAFE`，含 IO/OS（`os.execute` 可用）。
        /// - `Lua::default()`：mlua-0.11.6 `src/state.rs:170-174` 的 `impl Default for Lua`
        ///   就是 `fn default() -> Self { Lua::new() }`，所以它是上面那个 bug 的**字面同义词**；
        ///   而文本里既不含 `Lua::new()` 也不含 `Lua::new_with(`，只会撞在这一条上。
        /// - `unsafe_new`：裸词，同时兜住 `Lua::unsafe_new()` 与
        ///   `Lua::unsafe_new_with(StdLib::ALL, ..)` —— 比 ALL_SAFE 还宽，连 C 模块都放进来。
        /// - `new_with_options`：mlua 0.11.6 里还没有这个入口，它是别的版本里的第四种构造
        ///   拼法；将来升依赖时不能靠人记得补守卫。
        ///
        /// 受制裁的 `Lua::new_with(` 不在这里：它由规则 2 数次数、规则 3 查加固。
        ///
        /// 文本守卫的极限要说清楚：`let lua: Lua = Default::default();` 这种靠类型推断的写法
        /// 没有任何拼法可匹配。所以每一处插件可达的 VM 都另外配了一条行为背垫
        /// （`sandbox_*` 走 `run_script_blocking`、`plugin_event_loop_runs_lua_*`、
        /// `load_plugin_runs_lua_*`），拼法清单只是第一道网。
        const FORBIDDEN_CONSTRUCTORS: [&str; 4] = [
            "Lua::new()",
            "Lua::default(",
            "unsafe_new",
            "new_with_options",
        ];

        fn forbidden_constructor(code: &str) -> Option<&'static str> {
            FORBIDDEN_CONSTRUCTORS
                .iter()
                .find(|pattern| code.contains(**pattern))
                .copied()
        }

        fn flagged(text: &str) -> Vec<usize> {
            production_code_lines(text)
                .into_iter()
                .filter(|(_, code)| forbidden_constructor(code).is_some())
                .map(|(number, _)| number)
                .collect()
        }

        // 扫描器不可信 = 守卫零断言，所以先拿夹具自证：命中生产代码、忽略噪声、
        // 并且跳过测试模块后能恢复正常。
        assert_eq!(
            flagged(
                r#"
fn setup() {
    let lua = Lua::new();
}
"#
            ),
            vec![3],
            "扫描器漏掉了生产代码里的 Lua::new()"
        );
        assert_eq!(
            flagged(
                r#"
// 注释里提到 Lua::new() 不算违规
/* 块注释里的 Lua::new()
   跨行也一样 */
let hint = "字符串里的 Lua::new()";
mod tests {
    fn helper() { let _ = Lua::new(); }
}
"#
            ),
            Vec::<usize>::new(),
            "扫描器把注释/字符串/测试模块里的 Lua::new() 也算成了违规"
        );
        assert_eq!(
            flagged(
                r#"
mod tests {
    fn helper() { let _ = Lua::new(); }
}
let quote = '"';
let _ = Lua::new();
"#
            ),
            vec![6],
            "扫描器跳过 mod tests 后没恢复，或被 '\"' 字面量弄乱了状态"
        );
        // 同义词夹具：FORBIDDEN_CONSTRUCTORS 里每一种拼法都要真的能命中（漏一种 = 守卫对该
        // 写法形同虚设），同时受制裁的 `Lua::new_with(` 和满屏合法的 `LuaOptions::default()`
        // 不许被 `Lua::default(` 误伤。
        assert_eq!(
            flagged(
                r#"
fn plain() { let _ = Lua::new(); }
fn synonym() { let _ = Lua::default(); }
fn unsafe_plain() { let _ = unsafe { Lua::unsafe_new() }; }
fn unsafe_with() { let _ = unsafe { Lua::unsafe_new_with(StdLib::ALL, LuaOptions::default()) }; }
fn renamed_api() { let _ = Lua::new_with_options(StdLib::ALL_SAFE, LuaOptions::default()); }
fn sanctioned() { let _ = Lua::new_with(StdLib::TABLE, LuaOptions::default()); }
"#
            ),
            vec![2, 3, 4, 5, 6],
            "裸构造器的同义词拼法必须逐个点名；Lua::new_with( 与 LuaOptions::default() 不该被误伤"
        );

        // fn_span 是规则 2/3 的支点，先自证：区间恰好框住函数体，既不缩水也不外溢。
        let span_fixture = production_code_lines(
            r#"
fn helper() {
    let lua = Lua::new_with();
}
fn sandbox_lua() {
    let lua = Lua::new_with();
    harden_globals(&lua);
}
fn other() {
    let lua = Lua::new_with();
}
"#,
        );
        let span = fn_span(&span_fixture, "sandbox_lua").expect("夹具里就该找得到 sandbox_lua");
        assert_eq!(
            span,
            (5, 8),
            "fn_span 的花括号配对没框住 sandbox_lua 函数体"
        );
        let (inside_span, outside_span): (Vec<usize>, Vec<usize>) = span_fixture
            .iter()
            .filter(|(_, code)| code.contains("Lua::new_with("))
            .map(|(number, _)| *number)
            .partition(|number| *number >= span.0 && *number <= span.1);
        assert_eq!(
            inside_span,
            vec![6],
            "fn_span 把函数体内的构造点算到了区间外"
        );
        assert_eq!(
            outside_span,
            vec![3, 10],
            "fn_span 区间外溢到了相邻函数，会替漏网的 VM 打掩护"
        );

        // 三条规则共用同一份「生产代码」行集：
        // 1. 不许任何裸构造器：`Lua::new()` / `Lua::default()`（mlua 里它就是 `Lua::new()`）/
        //    `unsafe_new*` / `new_with_options` —— 全都等价于"开了一台没人加固的 VM"；
        // 2. 全 crate 只许一处 `Lua::new_with(`，且必须在 `sandbox_lua` 体内；
        // 3. `sandbox_lua` 自己必须调 `harden_globals`。
        // 规则 2 把构造收敛到一处：拼法清单只看得见裸构造器，看不见 `new_with(含 PACKAGE)`
        // 却没跟着 harden_globals 的 VM；把加固焊进唯一构造点，"再开一个没加固的 VM" 才从
        // "记得不记得" 变成 "过不过守卫"。
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut production: Vec<(String, usize, String)> = Vec::new();
        let mut checked = 0usize;
        let mut stack = vec![root];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).expect("读取 src 目录失败") {
                let path = entry.expect("目录项").path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                    continue;
                }
                checked += 1;
                let text = std::fs::read_to_string(&path).expect("读取源文件失败");
                let file = path.display().to_string();
                for (number, code) in production_code_lines(&text) {
                    production.push((file.clone(), number, code));
                }
            }
        }
        assert!(
            checked >= 19,
            "扫描到的 .rs 文件过少（{checked}），守卫可能失效"
        );

        let mut offenders: Vec<String> = production
            .iter()
            .filter_map(|(file, number, code)| {
                forbidden_constructor(code)
                    .map(|spelling| format!("{file}:{number} 用了 {spelling}"))
            })
            .collect();
        // read_dir 顺序由 OS 决定，报错信息按路径排序后才可复现。
        offenders.sort();
        assert!(
            offenders.is_empty(),
            "生产代码不得用裸构造器打开未经加固的 Lua VM（拼法清单 {:?}）：{offenders:?}",
            FORBIDDEN_CONSTRUCTORS
        );

        let constructors: Vec<(String, usize)> = production
            .iter()
            .filter(|(_, _, code)| code.contains("Lua::new_with("))
            .map(|(file, number, _)| (file.clone(), *number))
            .collect();
        assert!(
            !constructors.is_empty(),
            "生产代码里一个 Lua::new_with 都没扫到，扫描器可能在空转"
        );
        assert_eq!(
            constructors.len(),
            1,
            "Lua VM 构造点必须收敛到 sandbox_lua 一处；多出来的每一处都没人保证加固过：{:?}",
            {
                let mut listed: Vec<String> = constructors
                    .iter()
                    .map(|(file, number)| format!("{file}:{number}"))
                    .collect();
                listed.sort();
                listed
            }
        );
        let (ctor_file, ctor_line) = constructors[0].clone();
        let ctor_lines: Vec<(usize, String)> = production
            .iter()
            .filter(|(file, _, _)| *file == ctor_file)
            .map(|(_, number, code)| (*number, code.clone()))
            .collect();
        let sanctioned = fn_span(&ctor_lines, "sandbox_lua").unwrap_or_else(|| {
            panic!(
                "唯一的 Lua::new_with 在 {ctor_file}:{ctor_line}，却找不到 fn sandbox_lua \
                 —— 构造点没有受制裁的落点"
            )
        });
        assert!(
            sanctioned.0 <= ctor_line && ctor_line <= sanctioned.1,
            "Lua::new_with 出现在受制裁构造点之外（{ctor_file}:{ctor_line}，sandbox_lua 覆盖 \
             {sanctioned:?}）：改成调用 sandbox_lua()，否则这个 VM 没人保证加固过"
        );
        assert!(
            ctor_lines.iter().any(|(number, code)| {
                (sanctioned.0..=sanctioned.1).contains(number) && code.contains("harden_globals(")
            }),
            "sandbox_lua 没调用 harden_globals(...)：沙箱构造点和裸 new_with 等价，全部插件 \
             VM 会同时失去加固"
        );
    }
}
