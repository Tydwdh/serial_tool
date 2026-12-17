-- serial-shell 插件的无宿主单测：mock ctx，加载 main.lua，驱动单面板 UI 事件。
--
-- 原生侧只提供 ctx.shell / 动态表单 / list 选项模块；本测试验证插件如何装配它们。

local handlers = {}
local values = {}
local options = {}
local enabled = {}
local config = { port = "COM4", user = "admin", baud = "3000000", root = "gcodes" }
local shell_calls = {}
local commands = {}

local function record(list, value)
  list[#list + 1] = value
end

ctx = {
  plugin = { id = "serial-shell" },
  log = {},
  config = {
    get = function(key, default)
      local value = config[key]
      if value == nil then return default end
      return value
    end,
    set = function(key, value) config[key] = value end,
  },
  bus = {
    on = function(topic, callback) handlers[topic] = callback end,
  },
  timer = {
    after = function(_, _) end,
  },
  commands = {
    register = function(id, callback) commands[id] = callback end,
  },
  ui = {
    set_value = function(panel, field, value) values[panel .. "." .. field] = value end,
    set_enabled = function(panel, field, value) enabled[panel .. "." .. field] = value end,
    set_options = function(panel, field, list) options[panel .. "." .. field] = list end,
    terminal_write = function(panel, text)
      local key = panel .. ".terminal"
      values[key] = (values[key] or "") .. tostring(text)
    end,
    terminal_clear = function(panel) values[panel .. ".terminal"] = "" end,
  },
  shell = {
    open = function(opts)
      record(shell_calls, { kind = "open", options = opts })
      return { id = "s1", port = opts.port, prompt = "#" }
    end,
    exec = function(_, command)
      record(shell_calls, { kind = "exec", command = command })
      if command:find("test -e", 1, true) then
        return { output = "MISSING", exit_code = 0 }
      end
      if command:find("printer/print/start", 1, true) then
        return { output = "{}", exit_code = 0 }
      end
      return { output = "ok", exit_code = 0 }
    end,
    list_dir = function(_, path)
      record(shell_calls, { kind = "list_dir", path = path })
      return {
        path = path,
        entries = {
          { name = "config", dir = true, size = 0, mtime = 1 },
          { name = "printer.cfg", dir = false, size = 12, mtime = 2 },
        },
      }
    end,
    read_file = function(_, path, _, _, tail)
      record(shell_calls, { kind = "read_file", path = path, tail = tail })
      return { text = "[printer]\nkinematics: none\n", bytes = 27, size = 27, truncated = false }
    end,
    write_file = function(_, path, content)
      record(shell_calls, { kind = "write_file", path = path, content = content })
      return { ok = true, bytes = #content }
    end,
    close = function(_, id) record(shell_calls, { kind = "close", id = id }) end,
    close_all = function() record(shell_calls, { kind = "close_all" }) end,
  },
}

for _, level in ipairs({ "trace", "debug", "info", "warn", "error" }) do
  ctx.log[level] = function(message) record(shell_calls, { kind = "log_" .. level, message = tostring(message) }) end
end

local function fire(topic, payload)
  local handler = handlers[topic]
  assert(handler, "missing handler for " .. topic)
  handler({ payload = payload })
end

local function last_call(kind)
  for index = #shell_calls, 1, -1 do
    if shell_calls[index].kind == kind then return shell_calls[index] end
  end
  return nil
end

local script = arg[0]:gsub("tests[\\/]main_test.lua$", "main.lua")
dofile(script)

-- 面板由宿主在脚本加载后创建：恢复保存的串口设置。
fire("ui.panel.create", { id = "serial-shell.workspace" })
fire("ui.panel.create", { id = "serial-shell.console" })
assert(values["serial-shell.workspace.port"] == "COM4", "saved port not restored")
assert(values["serial-shell.workspace.baud"] == "3000000", "saved baud not restored")
assert(values["serial-shell.workspace.user"] == "admin", "saved user not restored")
assert(values["serial-shell.workspace.root"] == "gcodes", "saved root not restored")

-- 连接表单直接带上端口/用户名/密码。
fire("ui.form.action", {
  action = "connect",
  values = { port = "COM4", baud = "3000000", user = "admin", password = "secret", root = "gcodes" },
})
local opened = last_call("open")
assert(opened, "ctx.shell.open not called")
assert(opened.options.port == "COM4", "wrong port")
assert(opened.options.baud_rate == 3000000, "form baud")
assert(opened.options.user == "admin", "form user")
assert(opened.options.password == "secret", "form password")
assert(values["serial-shell.workspace.status"].level == "success", "connect status not success")
assert(last_call("list_dir").path == "/usr/data/printer_data/gcodes", "initial listing")

local list = options["serial-shell.workspace.files"]
assert(list and #list == 2, "file options not populated")
assert(list[1].value == "dir:config", "directory option missing")
assert(list[2].value == "file:printer.cfg", "file option missing")

-- 进入目录，再打开文件。
fire("ui.form.action", {
  action = "open",
  values = { files = "dir:config", root = "gcodes", cwd = "" },
})
assert(last_call("list_dir").path == "/usr/data/printer_data/gcodes/config", "directory navigation failed")

fire("ui.form.action", {
  action = "open",
  values = { files = "file:printer.cfg", root = "gcodes", cwd = "config" },
})
local read = last_call("read_file")
assert(read.path == "/usr/data/printer_data/gcodes/config/printer.cfg", "file path")
assert(read.tail == false, "gcode file should not tail")
assert(values["serial-shell.workspace.content"]:find("kinematics", 1, true), "file not loaded")
assert(enabled["serial-shell.workspace.save"] == true, "config should be editable")

-- 日志自动只读，保存按钮禁用。
fire("ui.form.action", {
  action = "open",
  values = { files = "file:klippy.log", root = "logs", cwd = "" },
})
assert(last_call("read_file").tail == true, "logs should tail")
assert(enabled["serial-shell.workspace.save"] == false, "logs should be read-only")

-- 切回可编辑文件后保存。
fire("ui.form.action", {
  action = "open",
  values = { files = "file:printer.cfg", root = "gcodes", cwd = "config" },
})
fire("ui.form.action", { action = "save", values = { content = "edited" } })
local saved = last_call("write_file")
assert(saved.content == "edited", "save content not forwarded")
assert(values["serial-shell.workspace.message"].level == "success", "save status")

-- 新建文件（mock 返回 MISSING）。
fire("ui.form.action", { action = "create", values = { new_name = "new.cfg", root = "config", cwd = "" } })
local created = last_call("write_file")
assert(created.path:find("new.cfg", 1, true), "create path")
assert(created.content == "", "create should write empty content")

-- 发送区工具栏命令走同一个控制台。
assert(commands["serial-shell.exec"], "exec command not registered")
commands["serial-shell.exec"]({ send = { input = "ls /tmp" } })
local executed = last_call("exec")
assert(executed.command == "ls /tmp", "console command")
assert(values["serial-shell.workspace.message"].level == "success", "command status")
local console = values["serial-shell.console.terminal"] or ""
assert(console:find("ok", 1, true), "console output")
assert(console:find("# ls /tmp", 1, true), "ssh-like prompt")

-- 原生终端回车 -> ui.terminal.input -> 插件执行。
fire("ui.terminal.input", {
  panel_id = "serial-shell.console",
  command = "pwd",
})
assert(last_call("exec").command == "pwd", "terminal input command")
assert((values["serial-shell.console.terminal"] or ""):find("# pwd", 1, true), "terminal prompt")

-- 发送区工具栏实际把 context 包在 payload.context 下；两条路径都要能读。
commands["serial-shell.exec"]({ context = { send = { input = "ls /root" } } })
assert(last_call("exec").command == "ls /root", "nested toolbar context")

-- 打印：打开 gcodes 下的 gcode，再点打印。
fire("ui.form.action", {
  action = "open",
  values = { files = "file:test.gcode", root = "gcodes", cwd = "" },
})
fire("ui.form.action", { action = "print", values = { files = "file:test.gcode", root = "gcodes", cwd = "" } })
local print_call = nil
for _, call in ipairs(shell_calls) do
  if call.kind == "exec" and call.command:find("printer/print/start", 1, true) then
    print_call = call
  end
end
assert(print_call, "print start not dispatched")
assert(print_call.command:find("--post-data", 1, true), "print must post JSON")
assert(values["serial-shell.workspace.message"].level == "success", "print status")

-- 暂停/继续/取消：通过本机 wget POST Moonraker。
fire("ui.form.action", { action = "pause", values = {} })
assert(last_call("exec").command:find("/printer/print/pause", 1, true), "pause request")
fire("ui.form.action", { action = "resume", values = {} })
assert(last_call("exec").command:find("/printer/print/resume", 1, true), "resume request")
fire("ui.form.action", { action = "cancel", values = {} })
assert(values["serial-shell.workspace.message"].level == "warn", "cancel needs confirmation")
fire("ui.form.action", { action = "cancel", values = {} })
assert(last_call("exec").command:find("/printer/print/cancel", 1, true), "cancel request")

-- 断开与停用清理。
fire("ui.form.action", { action = "disconnect", values = {} })
assert(last_call("close"), "disconnect should close the session")
on_disable()
assert(last_call("close"), "on_disable should close the session")

print("serial-shell lua tests passed")
