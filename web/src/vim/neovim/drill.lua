-- The drill's side of Neovim. Every rep gets a fresh Neovim (the page boots the next one while a rep runs), so
-- nothing a rep does reaches the next. The rep is set up by rep.lua, the module the checker (run_reps.lua) uses, and
-- then every time Neovim is idle again (SafeState: nothing pending, waiting for a key) this sends the page `drill`
-- with the state and the checks verify.py makes. Loaded as the global `Drill`, after rep.lua as `Rep`.
local M = {}

local home = "/drill"
local ns = vim.api.nvim_create_namespace("anneal_drill")
-- Where a move rep ends: a mark without a highlight, so it moves with edits; drawn only in the current window (a
-- buffer's extmarks show in every window on it, and in another window the mark would read as a cursor left behind).
local target_ns = vim.api.nvim_create_namespace("anneal_drill_target")
local target = nil -- { buf, id }

vim.api.nvim_set_decoration_provider(target_ns, {
  on_win = function(_, win, buf)
    if not target or buf ~= target[1] or win ~= vim.api.nvim_get_current_win() then return false end
    local at = vim.api.nvim_buf_get_extmark_by_id(buf, target_ns, target[2], { details = true })
    if not at[1] then return false end
    vim.api.nvim_buf_set_extmark(buf, target_ns, at[1], at[2], {
      end_row = at[3].end_row, end_col = at[3].end_col, hl_group = "AnnealTarget", priority = 300, ephemeral = true,
    })
    return false
  end,
})

-- the window left keeps its last drawing until told to draw again
vim.api.nvim_create_autocmd("WinLeave", {
  callback = function()
    local win = vim.api.nvim_get_current_win()
    vim.schedule(function()
      if vim.api.nvim_win_is_valid(win) then pcall(vim.api.nvim__redraw, { win = win, valid = false }) end
    end)
  end,
})

-- Stock Neovim, as `nvim --clean` starts and as run_reps.lua sets it: no swap files, one message line that never
-- waits for Enter. The rest only changes how the screen looks: line numbers, and a status line with the file name
-- and the partly typed command (the page reads that back for its own status line).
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
-- As after a rep before: the checker runs every rep after another, so the reset before a rep always leaves a
-- buffer it has just made, never Neovim's own first, empty one (which `:edit` takes over, leaving the file its own
-- alternate). A line in that first buffer makes the reset make a new one.
vim.api.nvim_buf_set_lines(0, 0, -1, false, { "" , "" })

local start_buf = nil
local want = nil

local function ui()
  for _, u in ipairs(vim.api.nvim_list_uis()) do
    if u.chan and u.chan > 0 then return u.chan end
  end
end

vim.api.nvim_create_autocmd("SafeState", {
  callback = function()
    local chan = want and ui()
    if chan then vim.rpcnotify(chan, "drill", M.state(want)) end
  end,
})

--- Starts the rep. rep: {lines, cursor = {line, col}, file?, files? = {name = text}, alternate?, marks?, windows?,
--- syntax?, relative, target?, goal_lines?}; checks: what M.state checks. A rep with `file` runs on real files.
function M.setup(rep, checks)
  Rep.reset(home)
  target = nil
  local r = { lines = rep.lines, cursor = rep.cursor, marks = rep.marks, windows = rep.windows }
  if rep.file then
    r.root, r.file, r.alternate, r.files = home .. "/rep", rep.file, rep.alternate, {}
    Rep.write(r.root .. "/" .. rep.file, table.concat(rep.lines, "\n") .. "\n")
    for name, text in pairs(rep.files or {}) do
      Rep.write(r.root .. "/" .. name, text)
      table.insert(r.files, name)
    end
    -- `pairs` has no order: sort, as verify.py does, so :bn and :bp walk the same buffer list in both engines
    table.sort(r.files)
  end
  start_buf = Rep.setup(r, function(buf)
    -- colours only: the syntax file, not the filetype's settings, which would change how motions see words
    if rep.syntax and not rep.file then vim.bo[buf].syntax = rep.syntax end
    vim.wo.relativenumber = rep.relative and true or false
    -- where a move rep ends, underlined; the lines an edit rep changes, tinted
    if rep.target then
      local line = vim.api.nvim_buf_get_lines(buf, rep.target[1] - 1, rep.target[1], false)[1] or ""
      if #line > 0 then
        local col = math.min(rep.target[2] - 1, #line - 1)
        local stop = col + #(vim.fn.strcharpart(line:sub(col + 1), 0, 1))
        target = { buf, vim.api.nvim_buf_set_extmark(buf, target_ns, rep.target[1] - 1, col, { end_col = stop }) }
      end
    end
    for _, l in ipairs(rep.goal_lines or {}) do
      pcall(vim.api.nvim_buf_set_extmark, buf, ns, l - 1, 0, { line_hl_group = "AnnealGoal", priority = 10 })
    end
  end)
  vim.cmd("redraw!")
  want = checks
  return M.state(checks)
end

--- Line numbers relative or not, mid-rep.
function M.relative(on)
  for _, w in ipairs(vim.api.nvim_list_wins()) do vim.wo[w].relativenumber = on end
end

--- The state after the keys so far, and whether the rep is done: what verify.py checks, in Normal mode with
--- nothing pending. want: {expect?, target?, expect_files?, end_file?, end_alternate?, layout?, end_window?,
--- tabs?, top_line?, equal?}.
function M.state(w)
  w = w or {}
  local mode = vim.api.nvim_get_mode().mode
  local pending = vim.api.nvim_eval_statusline("%S", {}).str
  local pos = vim.api.nvim_win_get_cursor(0)
  local buf = (start_buf and vim.api.nvim_buf_is_valid(start_buf)) and start_buf or vim.api.nvim_get_current_buf()
  local s = {
    mode = mode,
    pending = pending,
    cursor = { pos[1], pos[2] + 1 },
    text = table.concat(vim.api.nvim_buf_get_lines(buf, 0, -1, false), "\n"),
    wins = #vim.api.nvim_tabpage_list_wins(0),
    tabs = vim.fn.tabpagenr("$"),
  }
  local idle = mode == "n" and pending:gsub("%s", "") == ""
  local done, checks = idle, 0
  local function check(ok)
    checks = checks + 1
    done = done and ok
  end
  if w.expect then check(s.text == w.expect) end
  if w.target then check(s.cursor[1] == w.target[1] and s.cursor[2] == w.target[2]) end
  for name, text in pairs(w.expect_files or {}) do
    check(table.concat(Rep.file_lines(name), "\n") == text)
  end
  if w.end_file ~= nil then check(Rep.current_name() == w.end_file) end
  if w.end_alternate ~= nil then check(Rep.alternate_name() == w.end_alternate) end
  if w.end_window ~= nil then check(vim.fn.winnr() == w.end_window) end
  if w.tabs ~= nil then check(s.tabs == w.tabs) end
  if w.top_line ~= nil then check(vim.fn.line("w0") == w.top_line) end
  if w.equal ~= nil then check(Rep.equal() == w.equal) end
  if w.layout ~= nil then check(Rep.layout_matches(w.layout, Rep.layout())) end
  s.idle = idle
  s.done = done and checks > 0
  return s
end

--- What the checker (tools/vim/verify_engine.mjs) compares with native Neovim: what run_reps.lua writes.
function M.report(want_files)
  return Rep.report(start_buf or vim.api.nvim_get_current_buf(), want_files)
end

--- The drill's colours, from the page's theme: {group = {fg = "#rrggbb", bg = ..., sp = ..., bold = true, ...}}.
function M.colors(groups)
  vim.cmd("highlight clear")
  for name, spec in pairs(groups) do
    vim.api.nvim_set_hl(0, name, spec)
  end
end

_G.Drill = M
