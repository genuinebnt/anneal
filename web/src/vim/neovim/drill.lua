-- The drill's side of Neovim: sets up a rep the way tools/vim/run_reps.lua does (the checker's own runner), and
-- reports the state the page shows and the checks verify.py makes. Loaded once into the running Neovim as the
-- global `Drill`. The page calls Drill.setup(rep, want) before a rep; after that, every time Neovim is idle again
-- (SafeState: nothing pending, waiting for a key) it sends the page `drill` with the number of keys typed so far
-- and the state, so the page knows which key ended a command and when the rep is done.
local M = {}

local home = "/drill"
local regs = "abcdefghijklmnopqrstuvwxyz0123456789-\"/"
local ns = vim.api.nvim_create_namespace("anneal_drill")

-- Stock Neovim, as `nvim --clean` starts and as run_reps.lua sets it: no swap files, one message line that never
-- waits for Enter. The rest only changes how the screen looks: line numbers, and a status line holding the file
-- name and the partly typed command (the page reads that back for its own status line).
vim.o.shortmess = vim.o.shortmess .. "sFI"
vim.o.more = false
vim.o.showmode = false
vim.o.swapfile = false
vim.o.number = true
vim.o.showcmdloc = "statusline"
vim.o.statusline = " %f%( %m%)%=%S "
vim.o.ruler = false
vim.fn.mkdir(home, "p")
vim.cmd.cd(home)

-- Back to one tab, one window and one empty scratch buffer, with nothing left from the rep before.
local function reset()
  vim.cmd("silent! tabonly!")
  vim.cmd("silent! only!")
  vim.cmd("enew!")
  local keep = vim.api.nvim_get_current_buf()
  for _, b in ipairs(vim.api.nvim_list_bufs()) do
    if b ~= keep then pcall(vim.api.nvim_buf_delete, b, { force = true }) end
  end
  vim.cmd.cd(home)
  vim.bo.buftype = "nofile"
  vim.bo.bufhidden = "wipe" -- earlier reps' words must not reach Ctrl-n completion
  vim.bo.swapfile = false
  for i = 1, #regs do
    pcall(vim.fn.setreg, regs:sub(i, i), "")
  end
  vim.fn.setcharsearch({ char = "", forward = 1, ["until"] = 0 })
  vim.cmd("delmarks!")
  vim.cmd("delmarks A-Z0-9")
  vim.cmd("nohlsearch")
end

local function rel(name)
  if name == "" then return "" end
  return vim.fn.fnamemodify(name, ":.")
end

-- The current buffer's name; a netrw folder listing has no name, so it reports the folder it lists.
local function current_name()
  if vim.bo.filetype == "netrw" and vim.b.netrw_curdir then
    return rel(vim.b.netrw_curdir)
  end
  return rel(vim.fn.bufname("%"))
end

local function load(name)
  local b = vim.fn.bufadd(name)
  vim.fn.bufload(b)
  vim.bo[b].buflisted = true
  return b
end

-- winlayout() with each window replaced by the name of the file it shows.
local function layout(node)
  if node[1] == "leaf" then
    return rel(vim.fn.bufname(vim.fn.winbufnr(node[2])))
  end
  local kids = {}
  for _, k in ipairs(node[2]) do table.insert(kids, layout(k)) end
  return { node[1], kids }
end

-- Size of a layout node along an axis ("col" stacks windows, so its axis is height).
local function extent(node, axis)
  if node[1] == "leaf" then
    return axis == "col" and vim.fn.winheight(node[2]) or vim.fn.winwidth(node[2])
  end
  if node[1] == axis then
    local total = #node[2] - 1
    for _, k in ipairs(node[2]) do total = total + extent(k, axis) end
    return total
  end
  return extent(node[2][1], axis)
end

-- Every split in the tab shares its space evenly between its parts (give or take one row or column).
local function equal(node)
  if node[1] == "leaf" then return true end
  local lo, hi = math.huge, -math.huge
  for _, k in ipairs(node[2]) do
    local e = extent(k, node[1])
    lo, hi = math.min(lo, e), math.max(hi, e)
    if not equal(k) then return false end
  end
  return hi - lo <= 1
end

local function write(path, text)
  vim.fn.mkdir(vim.fn.fnamemodify(path, ":h"), "p")
  local f = assert(io.open(path, "w"))
  f:write(text)
  f:close()
end

local start_buf = nil
local serial = 0
local want = nil
local typed = 0

-- every key typed (not the keys a mapping such as Y's types for it)
vim.on_key(function(_, keys)
  if want and keys and #keys > 0 then typed = typed + 1 end
end, ns)

local function ui()
  for _, u in ipairs(vim.api.nvim_list_uis()) do
    if u.chan and u.chan > 0 then return u.chan end
  end
end

vim.api.nvim_create_autocmd("SafeState", {
  callback = function()
    local chan = want and ui()
    if chan then vim.rpcnotify(chan, "drill", typed, M.state(want)) end
  end,
})

--- Starts a rep. rep: {lines, cursor = {line, col}, file?, files? = {name = text}, alternate?, marks?, windows?,
--- syntax?, relative, target?, goal_lines?}; checks: what M.state checks, or nil for a rep nobody is typing
--- (the checker). A rep with `file` runs on real files in a fresh folder.
function M.setup(rep, checks)
  want = nil
  reset()
  if rep.file then
    serial = serial + 1
    local root = home .. "/rep" .. serial
    write(root .. "/" .. rep.file, table.concat(rep.lines, "\n") .. "\n")
    for name, text in pairs(rep.files or {}) do
      write(root .. "/" .. name, text)
    end
    vim.cmd.cd(vim.fn.fnameescape(root))
    for name in pairs(rep.files or {}) do load(name) end
    vim.cmd("silent edit! " .. vim.fn.fnameescape(rep.file))
    if rep.alternate then
      vim.cmd("silent edit " .. vim.fn.fnameescape(rep.alternate))
      vim.cmd("silent edit #")
    end
  else
    vim.api.nvim_buf_set_lines(0, 0, -1, false, rep.lines)
    -- colours only: the syntax file, not the filetype's settings, which would change how motions see words
    if rep.syntax then vim.bo.syntax = rep.syntax end
  end
  start_buf = vim.api.nvim_get_current_buf()
  for mark, at in pairs(rep.marks or {}) do
    local buf, line, col = start_buf, at[1], at[2]
    if #at == 3 then buf, line, col = load(at[1]), at[2], at[3] end
    vim.api.nvim_buf_set_mark(buf, mark, line, col - 1, {})
  end
  vim.api.nvim_win_set_cursor(0, { rep.cursor[1], rep.cursor[2] - 1 })
  vim.wo.relativenumber = rep.relative and true or false
  -- where a move rep ends, underlined; the lines an edit rep changes, tinted
  if rep.target then
    local line = vim.api.nvim_buf_get_lines(start_buf, rep.target[1] - 1, rep.target[1], false)[1] or ""
    if #line > 0 then
      local col = math.min(rep.target[2] - 1, #line - 1)
      local stop = col + #(vim.fn.strcharpart(line:sub(col + 1), 0, 1))
      vim.api.nvim_buf_set_extmark(start_buf, ns, rep.target[1] - 1, col, { end_col = stop, hl_group = "AnnealTarget", priority = 300 })
    end
  end
  for _, l in ipairs(rep.goal_lines or {}) do
    pcall(vim.api.nvim_buf_set_extmark, start_buf, ns, l - 1, 0, { line_hl_group = "AnnealGoal", priority = 10 })
  end
  for _, cmd in ipairs(rep.windows or {}) do
    vim.cmd(cmd)
  end
  vim.cmd("clearjumps")
  vim.cmd("redraw!")
  typed = 0
  want = checks
  return M.state(checks)
end

--- No rep in progress: no more reports.
function M.stop()
  want = nil
end

--- Line numbers relative or not, mid-rep.
function M.relative(on)
  for _, w in ipairs(vim.api.nvim_list_wins()) do vim.wo[w].relativenumber = on end
end

--- The state after the keys so far, and whether the rep is done: what verify.py checks, in Normal mode with
--- nothing pending. want: {expect?, target?, expect_files?, end_file?, end_alternate?, layout?, end_window?,
--- tabs?, top_line?, equal?}.
function M.state(want)
  want = want or {}
  local mode = vim.api.nvim_get_mode().mode
  local pending = vim.api.nvim_eval_statusline("%S", {}).str
  local pos = vim.api.nvim_win_get_cursor(0)
  local buf = (start_buf and vim.api.nvim_buf_is_valid(start_buf)) and start_buf or vim.api.nvim_get_current_buf()
  local lines = vim.api.nvim_buf_get_lines(buf, 0, -1, false)
  local cur_lines = vim.api.nvim_buf_get_lines(0, pos[1] - 1, pos[1], false)
  local s = {
    mode = mode,
    pending = pending,
    cursor = { pos[1], pos[2] + 1 },
    text = table.concat(lines, "\n"),
    line = cur_lines[1] or "",
  }
  local idle = mode == "n" and pending:gsub("%s", "") == ""
  local done = idle
  local checks = 0
  if want.expect then
    checks = checks + 1
    done = done and s.text == want.expect
  end
  if want.target then
    checks = checks + 1
    done = done and s.cursor[1] == want.target[1] and s.cursor[2] == want.target[2]
  end
  for name, text in pairs(want.expect_files or {}) do
    checks = checks + 1
    done = done and M.file_text(name) == text
  end
  local function check(key, got)
    if want[key] == nil then return end
    checks = checks + 1
    done = done and vim.deep_equal(got, want[key])
  end
  if want.end_file ~= nil then check("end_file", current_name()) end
  if want.end_alternate ~= nil then check("end_alternate", rel(vim.fn.bufname("#"))) end
  if want.end_window ~= nil then check("end_window", vim.fn.winnr()) end
  if want.tabs ~= nil then check("tabs", vim.fn.tabpagenr("$")) end
  if want.top_line ~= nil then check("top_line", vim.fn.line("w0")) end
  if want.equal ~= nil then check("equal", equal(vim.fn.winlayout())) end
  if want.layout ~= nil then
    checks = checks + 1
    done = done and M.layout_matches(want.layout, layout(vim.fn.winlayout()))
  end
  s.idle = idle
  s.done = done and checks > 0
  return s
end

--- Another file's text: its buffer's when it has one (written or not), else the file's. Never loads a buffer, so
--- checking after every key leaves the buffer list as the keys made it.
function M.file_text(name)
  local b = vim.fn.bufnr(name)
  if b ~= -1 and vim.api.nvim_buf_is_loaded(b) then
    return table.concat(vim.api.nvim_buf_get_lines(b, 0, -1, false), "\n")
  end
  local f = io.open(name, "r")
  if not f then return nil end
  local text = f:read("*a")
  f:close()
  return (text:gsub("\n$", ""))
end

--- A layout from winlayout() with file names at the leaves; a wanted leaf "leaf" matches any window.
function M.layout_matches(want, got)
  if type(want) == "string" then
    return type(got) == "string" and (want == "leaf" or want == got)
  end
  if type(got) ~= "table" or #want ~= 2 or #got ~= 2 or want[1] ~= got[1] then return false end
  if #want[2] ~= #got[2] then return false end
  for i = 1, #want[2] do
    if not M.layout_matches(want[2][i], got[2][i]) then return false end
  end
  return true
end

--- What the checker (tools/vim/verify_engine.mjs) compares with native Neovim: the same fields run_reps.lua writes.
function M.report(want_files)
  local pos = vim.api.nvim_win_get_cursor(0)
  local files = {}
  for _, name in ipairs(want_files or {}) do
    files[name] = vim.api.nvim_buf_get_lines(load(name), 0, -1, false)
  end
  local buf = (start_buf and vim.api.nvim_buf_is_valid(start_buf)) and start_buf or 0
  return {
    lines = vim.api.nvim_buf_get_lines(buf, 0, -1, false),
    cursor = { pos[1], pos[2] + 1 },
    mode = vim.api.nvim_get_mode().mode,
    bufname = current_name(),
    alternate = rel(vim.fn.bufname("#")),
    layout = layout(vim.fn.winlayout()),
    winnr = vim.fn.winnr(),
    tabs = vim.fn.tabpagenr("$"),
    topline = vim.fn.line("w0"),
    equal = equal(vim.fn.winlayout()),
    files = files,
  }
end

--- The drill's colours, from the page's theme: {group = {fg = "#rrggbb", bg = ..., sp = ..., bold = true, ...}}.
function M.colors(groups)
  vim.cmd("highlight clear")
  for name, spec in pairs(groups) do
    vim.api.nvim_set_hl(0, name, spec)
  end
end

_G.Drill = M
