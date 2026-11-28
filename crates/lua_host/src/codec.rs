//! 内置 `hw.codec` / `hw.utils` Lua 模块。

use mlua::{Lua, Table, Value};

/// 注册 hw.codec 到 package.preload，插件脚本可 require("hw.codec")。
pub fn register_codec(lua: &Lua) -> mlua::Result<()> {
    let package: Table = lua.globals().get("package")?;
    let preload: Table = package.get("preload")?;
    preload.set("hw.codec", lua.create_function(create_codec_table)?)?;
    Ok(())
}

fn create_codec_table(lua: &Lua, (): ()) -> mlua::Result<Value> {
    let tbl = lua.create_table()?;

    register_conversion_apis(lua, &tbl)?;
    register_checksum_apis(lua, &tbl)?;
    register_text_apis(lua, &tbl)?;

    Ok(Value::Table(tbl))
}

/// 编码/解码：`to_hex`、`from_hex`。
fn register_conversion_apis(lua: &Lua, tbl: &Table) -> mlua::Result<()> {
    tbl.set(
        "to_hex",
        lua.create_function(|_, bytes: mlua::String| {
            let hex: String = bytes
                .as_bytes()
                .iter()
                .map(|byte| format!("{byte:02X}"))
                .collect();
            Ok(hex)
        })?,
    )?;

    tbl.set(
        "from_hex",
        lua.create_function(|lua, hex: mlua::String| {
            let hex_str = hex.to_str()?;
            // 与 `tool_core::parse_hex` 的 `normalize_hex_token` 保持一致（Task 6 起，
            // HEX 判定的唯一真相在 tool-core，transport 与 web 都调它）：
            // 去除 0x/0X 前缀、删除 _/- 分隔符、过滤空白，使两端对 0xFF/AA_BB 等输入行为一致。
            // 刻意不一致的一处：本函数面向 Lua，要求偶数长度并直接报错，
            // 而 `parse_hex` 的宽松模式会给奇数长 token 左补 0——见 `#25` 一致性用例。
            let hex_clean: String = hex_str
                .trim()
                .trim_start_matches("0x")
                .trim_start_matches("0X")
                .replace(['_', '-'], "")
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect();
            if !hex_clean.len().is_multiple_of(2) {
                return Err(mlua::Error::RuntimeError(
                    "hex string must have even length".into(),
                ));
            }
            let bytes: Vec<u8> = (0..hex_clean.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex_clean[i..i + 2], 16))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| mlua::Error::RuntimeError("invalid hex string".into()))?;
            Ok(Value::String(lua.create_string(&bytes)?))
        })?,
    )?;

    Ok(())
}

/// 校验和：`xor8`、`crc16_modbus`。
fn register_checksum_apis(lua: &Lua, tbl: &Table) -> mlua::Result<()> {
    tbl.set(
        "xor8",
        lua.create_function(|_, text: mlua::String| {
            let xor: u8 = text.as_bytes().iter().fold(0, |acc, &b| acc ^ b);
            Ok(xor)
        })?,
    )?;

    tbl.set(
        "crc16_modbus",
        lua.create_function(|_, bytes: mlua::String| {
            let mut crc: u16 = 0xFFFF;
            for &byte in &*bytes.as_bytes() {
                crc ^= byte as u16;
                for _ in 0..8 {
                    crc = if crc & 0x0001 != 0 {
                        (crc >> 1) ^ 0xA001
                    } else {
                        crc >> 1
                    };
                }
            }
            Ok(crc)
        })?,
    )?;

    Ok(())
}

/// 文本处理：`trim_line`、`split_lines`。
fn register_text_apis(lua: &Lua, tbl: &Table) -> mlua::Result<()> {
    tbl.set(
        "trim_line",
        lua.create_function(|_, line: mlua::String| {
            let s = line
                .to_str()?
                .trim_end_matches('\r')
                .trim_end_matches('\n')
                .to_owned();
            Ok(s)
        })?,
    )?;

    tbl.set(
        "split_lines",
        lua.create_function(|lua, text: mlua::String| {
            // to_str 的借用在收集完就结束，下面的建表调用不再持有它
            let lines: Vec<String> = text
                .to_str()?
                .lines()
                .map(|l| l.trim_end_matches('\r').to_owned())
                .collect();
            let arr = lua.create_table()?;
            for (index, line) in lines.iter().enumerate() {
                arr.set(index + 1, line.as_str())?;
            }
            Ok(Value::Table(arr))
        })?,
    )?;

    Ok(())
}

/// 注册 hw.utils 到 package.preload。提供常用工具函数。
pub fn register_utils(lua: &Lua) -> mlua::Result<()> {
    let package: Table = lua.globals().get("package")?;
    let preload: Table = package.get("preload")?;
    preload.set("hw.utils", lua.create_function(create_utils_table)?)?;
    Ok(())
}

fn create_utils_table(lua: &Lua, (): ()) -> mlua::Result<Value> {
    let tbl = lua.create_table()?;

    register_string_utils(lua, &tbl)?;
    register_table_utils(lua, &tbl)?;
    register_format_utils(lua, &tbl)?;

    Ok(Value::Table(tbl))
}

/// 字符串工具：`split` / `join` / `parse_number` / `starts_with` / `ends_with`。
fn register_string_utils(lua: &Lua, tbl: &Table) -> mlua::Result<()> {
    // hw.utils.split(str, sep) → array of strings
    tbl.set(
        "split",
        lua.create_function(|lua, (s, sep): (mlua::String, mlua::String)| {
            let s = s.to_str()?.to_owned();
            let sep = sep.to_str()?.to_owned();
            let arr = lua.create_table()?;
            for (index, part) in s.split(&sep).enumerate() {
                arr.set(index + 1, part)?;
            }
            Ok(Value::Table(arr))
        })?,
    )?;

    // hw.utils.join(arr, sep) → string
    tbl.set(
        "join",
        lua.create_function(|_lua, (arr, sep): (Table, mlua::String)| {
            let mut parts: Vec<String> = Vec::new();
            for i in 1..=arr.raw_len() {
                if let Ok(v) = arr.get::<mlua::String>(i) {
                    parts.push(v.to_str()?.to_owned());
                }
            }
            Ok(parts.join(sep.to_str()?.as_ref()))
        })?,
    )?;

    // hw.utils.parse_number(s) → number or nil
    tbl.set(
        "parse_number",
        lua.create_function(|_lua, s: mlua::String| {
            let s = s.to_str()?.trim().to_owned();
            if let Ok(i) = s.parse::<i64>() {
                Ok(Value::Integer(i))
            } else if let Ok(f) = s.parse::<f64>() {
                Ok(Value::Number(f))
            } else {
                Ok(Value::Nil)
            }
        })?,
    )?;

    // hw.utils.starts_with(s, prefix) → bool
    tbl.set(
        "starts_with",
        lua.create_function(|_lua, (s, prefix): (mlua::String, mlua::String)| {
            Ok(s.to_str()?.as_ref().starts_with(prefix.to_str()?.as_ref()))
        })?,
    )?;

    // hw.utils.ends_with(s, suffix) → bool
    tbl.set(
        "ends_with",
        lua.create_function(|_lua, (s, suffix): (mlua::String, mlua::String)| {
            Ok(s.to_str()?.as_ref().ends_with(suffix.to_str()?.as_ref()))
        })?,
    )?;

    Ok(())
}

/// 表工具：`table_keys(t)`。
fn register_table_utils(lua: &Lua, tbl: &Table) -> mlua::Result<()> {
    // hw.utils.table_keys(t) → array of keys
    tbl.set(
        "table_keys",
        lua.create_function(|lua, t: Table| {
            let arr = lua.create_table()?;
            for (index, (key, _)) in t.pairs::<Value, Value>().flatten().enumerate() {
                arr.set(index + 1, key)?;
            }
            Ok(Value::Table(arr))
        })?,
    )?;

    Ok(())
}

/// 展示工具：`format_size(bytes)` 转人类可读单位。
fn register_format_utils(lua: &Lua, tbl: &Table) -> mlua::Result<()> {
    // hw.utils.format_size(bytes) → human-readable string
    tbl.set(
        "format_size",
        lua.create_function(|_lua, bytes: u64| {
            let units = ["B", "KB", "MB", "GB"];
            let mut size = bytes as f64;
            let mut unit_idx = 0;
            while size >= 1024.0 && unit_idx < units.len() - 1 {
                size /= 1024.0;
                unit_idx += 1;
            }
            if unit_idx == 0 {
                Ok(format!("{bytes} {}", units[unit_idx]))
            } else {
                Ok(format!("{:.1} {}", size, units[unit_idx]))
            }
        })?,
    )?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mlua::{Lua, LuaOptions, StdLib};

    fn setup() -> Lua {
        let lua = Lua::new_with(
            StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::PACKAGE,
            LuaOptions::default(),
        )
        .unwrap();
        register_codec(&lua).unwrap();
        register_utils(&lua).unwrap();
        lua
    }

    #[test]
    fn to_hex_encodes_correctly() {
        let lua = setup();
        lua.load("local c = require('hw.codec'); assert(c.to_hex('\\x00\\xFF\\xAB') == '00FFAB')")
            .exec()
            .unwrap();
    }

    #[test]
    fn from_hex_decodes_correctly() {
        let lua = setup();
        lua.load(
            "local c = require('hw.codec'); assert(c.from_hex('00FFAB') == '\\x00\\xFF\\xAB')",
        )
        .exec()
        .unwrap();
    }

    #[test]
    fn from_hex_rejects_odd_length() {
        let lua = setup();
        let result = lua
            .load("local c = require('hw.codec'); c.from_hex('ABC')")
            .exec();
        assert!(result.is_err());
        // 唯一有意的分歧（见 `from_hex` 注释）：Rust 宽松模式给奇数长 token 左补 0 后放行，
        // Lua 侧则直接报错。这里钉住的是「分歧」本身，不是漂移。
        assert_eq!(tool_core::parse_hex("ABC").unwrap(), vec![0x0A, 0xBC]);
    }

    #[test]
    fn from_hex_rejects_invalid_chars() {
        let lua = setup();
        let result = lua
            .load("local c = require('hw.codec'); c.from_hex('ZZ')")
            .exec();
        assert!(result.is_err());
    }

    // ── #25: from_hex 与 Rust 侧唯一真相 `tool_core::parse_hex` 归一化规则一致 ──
    //
    // 一致性不能只靠注释：每条都在 Lua 断言之后，用**同一段输入**直接调 Rust 函数比对。
    #[test]
    fn from_hex_strips_0x_prefix() {
        let lua = setup();
        lua.load("local c = require('hw.codec'); assert(c.from_hex('0xFF') == '\\xFF')")
            .exec()
            .unwrap();
        assert_eq!(
            tool_core::parse_hex("0xFF").unwrap(),
            vec![0xFF],
            "归一化规则与 tool_core::parse_hex 分叉了"
        );
    }

    #[test]
    fn from_hex_strips_underscores_and_dashes() {
        let lua = setup();
        lua.load(
            "local c = require('hw.codec'); assert(c.from_hex('AA_BB-CC') == '\\xAA\\xBB\\xCC')",
        )
        .exec()
        .unwrap();
        assert_eq!(
            tool_core::parse_hex("AA_BB-CC").unwrap(),
            vec![0xAA, 0xBB, 0xCC],
            "分隔符处理与 tool_core::parse_hex 分叉了"
        );
    }

    #[test]
    fn xor8_computes_correctly() {
        let lua = setup();
        // XOR of 'A'(65) ^ 'B'(66) ^ 'C'(67) = 64
        lua.load("local c = require('hw.codec'); assert(c.xor8('ABC') == 64)")
            .exec()
            .unwrap();
    }

    #[test]
    fn crc16_modbus_known_value() {
        let lua = setup();
        // CRC-16 Modbus for empty input should be 0xFFFF
        lua.load("local c = require('hw.codec'); assert(c.crc16_modbus('') == 0xFFFF)")
            .exec()
            .unwrap();
    }

    #[test]
    fn trim_line_strips_newline() {
        let lua = setup();
        lua.load("local c = require('hw.codec'); assert(c.trim_line('hello\\n') == 'hello')")
            .exec()
            .unwrap();
    }

    #[test]
    fn trim_line_keeps_normal_text() {
        let lua = setup();
        lua.load("local c = require('hw.codec'); assert(c.trim_line('hello') == 'hello')")
            .exec()
            .unwrap();
    }

    #[test]
    fn split_lines_works() {
        let lua = setup();
        lua.load(
            r#"
            local c = require('hw.codec')
            local lines = c.split_lines("a\nb\nc")
            assert(#lines == 3)
            assert(lines[1] == 'a')
            assert(lines[2] == 'b')
            assert(lines[3] == 'c')
        "#,
        )
        .exec()
        .unwrap();
    }

    #[test]
    fn split_lines_strips_cr() {
        let lua = setup();
        lua.load(
            r#"
            local c = require('hw.codec')
            local lines = c.split_lines("a\r\nb\r\n")
            assert(#lines == 2)
            assert(lines[1] == 'a')
            assert(lines[2] == 'b')
        "#,
        )
        .exec()
        .unwrap();
    }

    #[test]
    fn utils_split_works() {
        let lua = setup();
        lua.load(
            r#"local u = require('hw.utils'); local parts = u.split('a,b,c', ','); assert(#parts == 3 and parts[1] == 'a' and parts[3] == 'c')"#,
        )
        .exec()
        .unwrap();
    }

    #[test]
    fn utils_parse_number() {
        let lua = setup();
        lua.load("local u = require('hw.utils'); assert(u.parse_number('42') == 42); assert(u.parse_number('3.14') > 3.13)")
            .exec()
            .unwrap();
    }

    #[test]
    fn utils_starts_with() {
        let lua = setup();
        lua.load("local u = require('hw.utils'); assert(u.starts_with('hello', 'hel')); assert(not u.starts_with('hello', 'lo'))")
            .exec()
            .unwrap();
    }

    #[test]
    fn utils_join_works() {
        let lua = setup();
        lua.load("local u = require('hw.utils'); assert(u.join({'a','b','c'}, ',') == 'a,b,c')")
            .exec()
            .unwrap();
    }

    #[test]
    fn utils_format_size() {
        let lua = setup();
        lua.load("local u = require('hw.utils'); assert(u.format_size(1024) == '1.0 KB')")
            .exec()
            .unwrap();
    }
}
