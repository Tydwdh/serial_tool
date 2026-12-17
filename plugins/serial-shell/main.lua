-- 串口 Shell：一个面板装配连接、文件浏览、编辑器和控制台。
-- 原生侧只提供 ctx.shell（串口控制台）和动态表单模块；这里不新增原生面板。

local P = "serial-shell.workspace"
local C = "serial-shell.console"
local MAX_EDIT_BYTES = 32 * 1024
local MAX_LOG_BYTES = 256 * 1024

local S = {
  session = nil,
  root = "gcodes",
  cwd = "",
  entries = {},
  file = nil,
  readonly = false,
  pending_delete = nil,
}

local function trim(value)
  return (tostring(value or ""):gsub("^%s+", ""):gsub("%s+$", ""))
end

local function shq(value)
  return "'" .. tostring(value or ""):gsub("'", "'\\''") .. "'"
end

local function join(base, name)
  base = tostring(base or ""):gsub("/+$", "")
  name = tostring(name or ""):gsub("^/+", "")
  if base == "" then
    return name
  end
  if name == "" then
    return base
  end
  return base .. "/" .. name
end

local function parent(path)
  path = tostring(path or ""):gsub("/+$", "")
  return path:match("^(.*)/[^/]+$") or ""
end

local function normalize_cwd(path)
  return trim(path):gsub("^/+", ""):gsub("/+$", "")
end

local function human_size(size)
  size = tonumber(size) or 0
  if size >= 1024 * 1024 then
    return string.format("%.1f MB", size / 1024 / 1024)
  elseif size >= 1024 then
    return string.format("%.1f KB", size / 1024)
  end
  return tostring(size) .. " B"
end

local function json_escape(value)
  local text = tostring(value or "")
  text = text:gsub("\\", "\\\\"):gsub('"', '\\"')
  text = text:gsub("\n", "\\n"):gsub("\r", "\\r"):gsub("\t", "\\t")
  return text
end

local function root_path(root)
  if root == "udisk" then
    return "/media/creality"
  end
  local base = trim(ctx.config.get("data_root", ""))
  if base == "" then
    base = "/usr/data/printer_data"
  end
  return join(base, root)
end

local function abs_path()
  return join(root_path(S.root), S.cwd)
end

local function set_status(field, text, level)
  ctx.ui.set_value(P, field, { text = tostring(text), level = level or "idle" })
end

local function message(text, level)
  text = tostring(text)
  set_status("message", text, level)
  if ctx.ui.set_status then
    pcall(ctx.ui.set_status, text)
  end
end

local function connection_status(text, level)
  set_status("status", text, level)
end

local function strip_ansi(text)
  text = tostring(text or "")
  text = text:gsub("\27%[[0-9;?]*[A-Za-z]", "")
  text = text:gsub("\27%][^\7]*\7", "")
  text = text:gsub("\r\n", "\n"):gsub("\r", "")
  return text
end

local function append_console(text)
  if ctx.ui.terminal_write then
    ctx.ui.terminal_write(C, tostring(text or ""))
  end
end

local function require_session()
  if not S.session then
    message("未连接：先点「连接」", "warn")
    return false
  end
  return true
end

local function sync_location(values)
  local root = tostring(values.root or S.root)
  if root ~= S.root then
    S.root = root
    S.cwd = ""
    S.file = nil
    ctx.ui.set_value(P, "cwd", "")
    ctx.ui.set_value(P, "path", abs_path())
    ctx.ui.set_enabled(P, "save", false)
    ctx.ui.set_enabled(P, "print", false)
  else
    local cwd = normalize_cwd(values.cwd)
    if cwd ~= S.cwd then
      S.cwd = cwd
    end
  end
end

local function refresh_files()
  if not require_session() then
    return
  end
  local path = abs_path()
  local ok, result = pcall(ctx.shell.list_dir, S.session.id, path, 15000)
  if not ok then
    message("列目录失败：" .. tostring(result), "error")
    return
  end
  local options = {}
  if S.cwd ~= "" then
    options[#options + 1] = { label = "⬆ 上一级", value = "up" }
  end
  for _, entry in ipairs(result.entries or {}) do
    local label = (entry.dir and "📁 " or "📄 ") .. entry.name
    if not entry.dir then
      label = label .. "    " .. human_size(entry.size)
    end
    options[#options + 1] = {
      label = label,
      value = (entry.dir and "dir:" or "file:") .. entry.name,
    }
  end
  if #options == 0 then
    options[1] = { label = "（空目录）", value = "" }
  end
  S.entries = result.entries or {}
  ctx.ui.set_options(P, "files", options)
  message(string.format("%s · %d 项", path, #S.entries), "success")
end

local function navigate(cwd)
  S.cwd = normalize_cwd(cwd)
  ctx.ui.set_value(P, "cwd", S.cwd)
  S.file = nil
  ctx.ui.set_value(P, "path", abs_path())
  ctx.ui.set_value(P, "size", "")
  ctx.ui.set_value(P, "content", "")
  ctx.ui.set_enabled(P, "content", false)
  ctx.ui.set_enabled(P, "save", false)
  ctx.ui.set_enabled(P, "print", false)
  refresh_files()
end

local function open_file(name)
  if not require_session() then
    return
  end
  local path = join(abs_path(), name)
  local tail = S.root == "logs"
  local limit = tail and MAX_LOG_BYTES or MAX_EDIT_BYTES
  local ok, result = pcall(ctx.shell.read_file, S.session.id, path, limit, 30000, tail)
  if not ok then
    message("读取失败：" .. tostring(result), "error")
    return
  end
  S.file = { name = name, path = path, dir = S.cwd, root = S.root }
  S.readonly = tail or result.truncated
  ctx.ui.set_value(P, "path", path)
  ctx.ui.set_value(P, "size", human_size(result.size) .. (result.truncated and "（已截断）" or ""))
  ctx.ui.set_value(P, "content", tostring(result.text or ""))
  ctx.ui.set_enabled(P, "content", not S.readonly)
  ctx.ui.set_enabled(P, "save", not S.readonly)
  ctx.ui.set_enabled(P, "print", S.root == "gcodes" and name:match("%.gcode$") ~= nil)
  message("已打开 " .. name, "success")
end

local function open_selected(values)
  local value = tostring(values.files or "")
  if value == "up" then
    navigate(parent(S.cwd))
  elseif value:sub(1, 4) == "dir:" then
    navigate(join(S.cwd, value:sub(5)))
  elseif value:sub(1, 5) == "file:" then
    open_file(value:sub(6))
  else
    message("先选择一个文件或目录", "warn")
  end
end

local function save_file(values)
  if not S.file then
    message("先打开一个文件", "warn")
    return
  end
  if S.readonly then
    message("只读文件不能保存", "warn")
    return
  end
  local content = tostring(values.content or "")
  if #content > MAX_EDIT_BYTES then
    message("内容超过 512KB 上限", "error")
    return
  end
  local ok, result = pcall(ctx.shell.write_file, S.session.id, S.file.path, content, 60000)
  if not ok then
    message("保存失败：" .. tostring(result), "error")
    return
  end
  message("已保存 " .. S.file.name, "success")
end

local function create_entry(name, is_dir)
  if not require_session() then
    return
  end
  name = trim(name)
  if name == "" or name:find("/", 1, true) then
    message("输入不含 / 的名称", "warn")
    return
  end
  local path = join(abs_path(), name)
  if is_dir then
    local ok, result = pcall(ctx.shell.exec, S.session.id, "mkdir -p -- " .. shq(path), 10000)
    if not ok or (result.exit_code or 0) ~= 0 then
      message("创建目录失败：" .. tostring(result or ""), "error")
      return
    end
    message("已创建目录 " .. name, "success")
    refresh_files()
    return
  end
  local exists = false
  local ok_check, check = pcall(
    ctx.shell.exec,
    S.session.id,
    "test -e " .. shq(path) .. " && echo EXISTS || echo MISSING",
    5000
  )
  if ok_check then
    exists = tostring(check.output or ""):find("EXISTS", 1, true) ~= nil
  else
    message("无法确认文件是否存在：" .. tostring(check), "error")
    return
  end
  if exists then
    message("已存在：" .. name, "warn")
    return
  end
  local ok, result = pcall(ctx.shell.write_file, S.session.id, path, "", 15000)
  if not ok then
    message("创建失败：" .. tostring(result), "error")
    return
  end
  ctx.ui.set_value(P, "new_name", "")
  refresh_files()
  open_file(name)
end

local function selected_entry(values)
  local value = tostring(values.files or "")
  if value:sub(1, 4) == "dir:" then
    return value:sub(5), true
  end
  if value:sub(1, 5) == "file:" then
    return value:sub(6), false
  end
  return nil, false
end

local function rename_selected(values)
  local name, _ = selected_entry(values)
  if not name then
    message("先在文件列表中选中文件或目录", "warn")
    return
  end
  local new_name = trim(values.new_name)
  if new_name == "" or new_name:find("/", 1, true) then
    message("新名称不能为空且不能包含 /", "warn")
    return
  end
  local old_path = join(abs_path(), name)
  local new_path = join(abs_path(), new_name)
  local ok, result = pcall(ctx.shell.exec, S.session.id, "mv -- " .. shq(old_path) .. " " .. shq(new_path), 10000)
  if not ok or (result.exit_code or 0) ~= 0 then
    message("重命名失败：" .. tostring(result or ""), "error")
    return
  end
  message("已重命名 " .. name .. " → " .. new_name, "success")
  S.file = nil
  ctx.ui.set_value(P, "content", "")
  ctx.ui.set_enabled(P, "content", false)
  ctx.ui.set_value(P, "path", abs_path())
  refresh_files()
end

local function delete_selected(values)
  local name, is_dir = selected_entry(values)
  if not name then
    message("先在文件列表中选中文件或目录", "warn")
    return
  end
  local token = tostring(values.files)
  if S.pending_delete ~= token then
    S.pending_delete = token
    message("再次点击「删除选中」确认删除 " .. name, "warn")
    return
  end
  S.pending_delete = nil
  local path = join(abs_path(), name)
  local command = (is_dir and "rm -rf -- " or "rm -f -- ") .. shq(path)
  local ok, result = pcall(ctx.shell.exec, S.session.id, command, 30000)
  if not ok or (result.exit_code or 0) ~= 0 then
    message("删除失败：" .. tostring(result or ""), "error")
    return
  end
  if S.file and S.file.path == path then
    S.file = nil
    ctx.ui.set_value(P, "content", "")
    ctx.ui.set_enabled(P, "content", false)
    ctx.ui.set_value(P, "path", abs_path())
    ctx.ui.set_enabled(P, "save", false)
    ctx.ui.set_enabled(P, "print", false)
  end
  message("已删除 " .. name, "success")
  refresh_files()
end

local function print_current(values)
  if not require_session() then
    return
  end
  local relative
  if S.file and S.file.root == "gcodes" and S.file.name:match("%.gcode$") then
    relative = join(S.file.dir, S.file.name)
  else
    local name, is_dir = selected_entry(values)
    if not name or is_dir or not name:match("%.gcode$") then
      message("先在 gcodes 中选中一个 .gcode", "warn")
      return
    end
    relative = join(S.cwd, name)
  end
  local url = trim(ctx.config.get("moonraker_url", "http://127.0.0.1:7125"))
  local body = '{"filename":"' .. json_escape(relative) .. '"}'
  local command = "wget -q -O - --post-data="
    .. shq(body)
    .. " --header="
    .. shq("Content-Type: application/json")
    .. " "
    .. shq(url .. "/printer/print/start")
  local ok, result = pcall(ctx.shell.exec, S.session.id, command, 30000)
  if not ok then
    message("打印请求失败：" .. tostring(result), "error")
    return
  end
  if (result.exit_code or 0) ~= 0 then
    message("打印失败：" .. tostring(result.output or result.exit_code), "error")
    return
  end
  message("已请求打印 " .. relative, "success")
end

local function moonraker_post(path, label)
  if not require_session() then
    return
  end
  local url = trim(ctx.config.get("moonraker_url", "http://127.0.0.1:7125"))
  local command = "wget -q -O - --post-data='{}' --header="
    .. shq("Content-Type: application/json")
    .. " "
    .. shq(url .. path)
  local ok, result = pcall(ctx.shell.exec, S.session.id, command, 30000)
  if not ok then
    message(label .. "失败：" .. tostring(result), "error")
    return
  end
  if (result.exit_code or 0) ~= 0 then
    message(label .. "失败：" .. tostring(result.output or result.exit_code), "error")
    return
  end
  message(label .. "请求已发送", "success")
end

local function cancel_print()
  if S.pending_cancel then
    S.pending_cancel = nil
    moonraker_post("/printer/print/cancel", "取消打印")
    return
  end
  S.pending_cancel = true
  message("再次点击「取消打印」确认", "warn")
end

local disconnect

local function connect(values)
  if S.session then
    disconnect()
  end
  if ctx.shell == nil then
    connection_status("浏览器端没有 ctx.shell", "error")
    return
  end
  local port = trim(values.port)
  if port == "" then
    connection_status("先选择串口", "warn")
    return
  end
  local baud = tonumber(values.baud) or 3000000
  local user = trim(values.user)
  local password = tostring(values.password or "")
  local login_timeout = tonumber(ctx.config.get("login_timeout_ms", 12000)) or 12000
  connection_status("连接中…", "running")
  local ok, result = pcall(ctx.shell.open, {
    port = port,
    baud_rate = baud,
    user = user,
    password = password,
    login_timeout_ms = login_timeout,
  })
  if not ok then
    local reason = tostring(result):match("^[^\n]+") or tostring(result)
    connection_status("连接失败：" .. reason, "error")
    message("连接失败：" .. reason, "error")
    append_console("连接失败：" .. reason)
    return
  end
  S.session = result
  ctx.config.set("port", port)
  ctx.config.set("baud", string.format("%d", baud))
  ctx.config.set("user", user)
  connection_status("已连接 " .. tostring(result.port), "success")
  message("已连接；控制台可直接执行命令", "success")
  ctx.ui.set_value(C, "prompt", tostring(result.prompt or "#"))
  append_console("已连接 " .. tostring(result.port))
  refresh_files()
end

disconnect = function()
  if S.session then
    pcall(ctx.shell.close, S.session.id)
    S.session = nil
  end
  S.file = nil
  S.readonly = false
  ctx.ui.set_value(P, "content", "")
  ctx.ui.set_enabled(P, "content", false)
  ctx.ui.set_enabled(P, "save", false)
  ctx.ui.set_enabled(P, "print", false)
  connection_status("已断开", "idle")
  message("已断开", "idle")
  ctx.ui.set_value(C, "prompt", "#")
  append_console("已断开")
end

local function run_command(command)
  command = trim(command)
  if command == "" then
    return
  end
  local prompt = (S.session and S.session.prompt) or "#"
  local entry = prompt .. " " .. command .. "\n"
  if not S.session then
    append_console(entry .. "未连接")
    message("未连接：先点「连接」", "warn")
    return
  end
  local ok, result = pcall(ctx.shell.exec, S.session.id, command, 30000)
  if not ok then
    local reason = tostring(result):match("^[^\n]+") or tostring(result)
    append_console(entry .. "错误：" .. reason)
    message("命令失败：" .. reason, "error")
    return
  end
  local output = strip_ansi(result.output or ""):gsub("^\n+", ""):gsub("\n+$", "")
  if output ~= "" then
    entry = entry .. output .. "\n"
  end
  if (result.exit_code or 0) ~= 0 then
    entry = entry .. "(exit " .. tostring(result.exit_code) .. ")\n"
  end
  append_console(entry)
  ctx.log.info("shell: " .. command .. (output ~= "" and ("\n" .. output) or ""))
  if (result.exit_code or 0) ~= 0 then
    message("exit " .. tostring(result.exit_code), "error")
  else
    message("命令完成", "success")
  end
end

local function apply_saved()
  local port = tostring(ctx.config.get("port", ""))
  if port ~= "" then
    ctx.ui.set_value(P, "port", port)
  end
  local baud = tonumber(ctx.config.get("baud", 3000000)) or 3000000
  ctx.ui.set_value(P, "baud", string.format("%d", baud))
  ctx.ui.set_value(P, "user", tostring(ctx.config.get("user", "root")))
  local root = tostring(ctx.config.get("root", "gcodes"))
  S.root = root
  ctx.ui.set_value(P, "root", root)
  ctx.ui.set_value(P, "content", "")
  ctx.ui.set_enabled(P, "content", false)
  ctx.ui.set_enabled(P, "save", false)
  ctx.ui.set_enabled(P, "print", false)
end

ctx.commands.register("serial-shell.exec", function(payload)
  local input = ""
  local send = payload and (payload.send or (payload.context and payload.context.send))
  if send and send.input then
    input = tostring(send.input)
  end
  if trim(input) == "" then
    message("发送区没有命令", "warn")
    return
  end
  run_command(input)
end)

ctx.bus.on("ui.panel.create", function(event)
  local payload = event.payload or {}
  if payload.id == C then
    ctx.ui.set_value(C, "prompt", (S.session and S.session.prompt) or "#")
    if not S.session then
      append_console("串口 Shell：先在文件面板连接，然后在这里输入命令（Enter 执行）")
    end
  elseif payload.id == P then
    apply_saved()
  end
end)

ctx.bus.on("ui.form.action", function(event)
  local payload = event.payload or {}
  local action = payload.action
  local values = payload.values or {}
  local panel_id = payload.panel_id or P
  if panel_id == C then
    return
  end
  sync_location(values)
  if action == "connect" then
    connect(values)
  elseif action == "disconnect" then
    disconnect()
  elseif action == "up" then
    navigate(parent(S.cwd))
  elseif action == "refresh" then
    refresh_files()
  elseif action == "open" then
    open_selected(values)
  elseif action == "save" then
    save_file(values)
  elseif action == "print" then
    print_current(values)
  elseif action == "pause" then
    moonraker_post("/printer/print/pause", "暂停打印")
  elseif action == "resume" then
    moonraker_post("/printer/print/resume", "继续打印")
  elseif action == "cancel" then
    cancel_print()
  elseif action == "create" then
    create_entry(values.new_name, false)
  elseif action == "mkdir" then
    create_entry(values.new_name, true)
  elseif action == "rename" then
    rename_selected(values)
  elseif action == "delete" then
    delete_selected(values)
  end
end)

ctx.bus.on("transport.serial.closed", function(event)
  local payload = event.payload or {}
  if S.session and payload.port == S.session.port then
    S.session = nil
    connection_status("串口已断开", "warn")
    message("串口已断开", "warn")
    append_console("串口已断开")
  end
end)

function on_disable()
  if S.session then
    pcall(ctx.shell.close, S.session.id)
    S.session = nil
  end
end

connection_status("未连接", "idle")
message("选择端口后点「连接」", "idle")
ctx.ui.set_value(C, "prompt", "#")
ctx.timer.after(300, apply_saved)

ctx.bus.on("ui.terminal.input", function(event)
  local payload = event.payload or {}
  if payload.panel_id ~= C then
    return
  end
  run_command(tostring(payload.command or ""))
end)
