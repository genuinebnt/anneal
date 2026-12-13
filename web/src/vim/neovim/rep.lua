-- Setting a Vim tutor rep up and reading back what it left: one module for the checker (tools/vim/run_reps.lua, in a
-- native `nvim --clean`) and the drill (drill.lua, in the browser's Neovim), so the two can never set a rep up
-- differently. Returns the module; the drill's host loads it as the global `Rep`.
local M = {}

local regs = "abcdefghijklmnopqrstuvwxyz0123456789-\"/"

--- Back to one tab, one window and one empty scratch buffer in `home`, with nothing left from the rep before.
function M.reset(home)
  vim.cmd("silent! tabonly!")
  vim.cmd("silent! only!")
  vim.cmd("enew!")
  local keep = vim.api.nvim_get_current_buf()
  for _, b in ipairs(vim.api.nvim_list_bufs()) do
    if b ~= keep then pcall(vim.api.nvim_buf_delete, b, { force = true }) end
  end
  vim.cmd.cd(vim.fn.fnameescape(home))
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

--- The current buffer's name; a netrw folder listing has no name, so it reports the folder it lists.
function M.current_name()
  if vim.bo.filetype == "netrw" and vim.b.netrw_curdir then
    return rel(vim.b.netrw_curdir)
  end
  return rel(vim.fn.bufname("%"))
end

--- The alternate file's name.
function M.alternate_name()
  return rel(vim.fn.bufname("#"))
end

--- A file as a listed buffer, loaded.
function M.load(name)
  local b = vim.fn.bufadd(name)
  vim.fn.bufload(b)
  vim.bo[b].buflisted = true
  return b
end

--- winlayout() with each window replaced by the name of the file it shows.
function M.layout(node)
  node = node or vim.fn.winlayout()
  if node[1] == "leaf" then
    return rel(vim.fn.bufname(vim.fn.winbufnr(node[2])))
  end
  local kids = {}
  for _, k in ipairs(node[2]) do table.insert(kids, M.layout(k)) end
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

--- Every split in the tab shares its space evenly between its parts (give or take one row or column).
function M.equal(node)
  node = node or vim.fn.winlayout()
  if node[1] == "leaf" then return true end
  local lo, hi = math.huge, -math.huge
  for _, k in ipairs(node[2]) do
    local e = extent(k, node[1])
    lo, hi = math.min(lo, e), math.max(hi, e)
    if not M.equal(k) then return false end
  end
  return hi - lo <= 1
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

--- Writes a file, making its folders.
function M.write(path, text)
  vim.fn.mkdir(vim.fn.fnamemodify(path, ":h"), "p")
  local f = assert(io.open(path, "w"))
  f:write(text)
  f:close()
end

--- Another file's lines: its buffer's when it has one (written or not), else the file's. Never loads a buffer, so
--- checking after every key leaves the buffer list as the keys made it.
function M.file_lines(name)
  local b = vim.fn.bufnr(name)
  if b ~= -1 and vim.api.nvim_buf_is_loaded(b) then
    return vim.api.nvim_buf_get_lines(b, 0, -1, false)
  end
  local f = io.open(name, "r")
  if not f then return { "" } end -- as a buffer of a file that is not there
  local text = f:read("*a")
  f:close()
  return vim.split((text:gsub("\n$", "")), "\n", { plain = true })
end

--- Sets a rep up after `reset`. rep: {lines, cursor = {line, col}, root?, file?, files? = {names}, alternate?,
--- marks? = {name = {file?, line, col}}, windows? = {ex commands}}. With `root`, the files are already written
--- there (the current file holding the start text) and the rep runs on them; without, in the scratch buffer.
--- `before_windows(buf)`, when given, runs once the cursor is set and before the window commands. Returns the
--- rep's start buffer.
function M.setup(rep, before_windows)
  if rep.root then
    vim.cmd.cd(vim.fn.fnameescape(rep.root))
    for _, name in ipairs(rep.files or {}) do M.load(name) end
    vim.cmd("silent edit! " .. vim.fn.fnameescape(rep.file))
    if rep.alternate then
      vim.cmd("silent edit " .. vim.fn.fnameescape(rep.alternate))
      vim.cmd("silent edit #")
    end
  else
    -- not a change the learner can undo: without this, one `u` too many (or `U`, or `:earlier`) empties the buffer
    local levels = vim.bo.undolevels
    vim.bo.undolevels = -1
    vim.api.nvim_buf_set_lines(0, 0, -1, false, rep.lines)
    -- `U` keeps one line as it was before its changes, and the load left it the buffer's first, empty, line: removing a
    -- line added past the end moves what it keeps off the text
    vim.api.nvim_buf_set_lines(0, -1, -1, false, { "" })
    vim.api.nvim_buf_set_lines(0, -2, -1, false, {})
    vim.bo.undolevels = levels
  end
  local start = vim.api.nvim_get_current_buf()
  for mark, at in pairs(rep.marks or {}) do
    local buf, line, col = start, at[1], at[2]
    if #at == 3 then buf, line, col = M.load(at[1]), at[2], at[3] end
    vim.api.nvim_buf_set_mark(buf, mark, line, col - 1, {})
  end
  -- the cursor first, so every window the layout commands open starts on the same spot
  vim.api.nvim_win_set_cursor(0, { rep.cursor[1], rep.cursor[2] - 1 })
  if before_windows then before_windows(start) end
  for _, cmd in ipairs(rep.windows or {}) do
    vim.cmd(cmd)
  end
  vim.cmd("clearjumps")
  return start
end

--- What a rep left: its start buffer's lines (or the current buffer's when it is gone), the cursor, the mode, the
--- file in the window and the alternate, the layout, the window number, tabs, the first line on screen, whether
--- the splits are even, and the lines of `want_files`.
function M.report(start, want_files)
  local pos = vim.api.nvim_win_get_cursor(0)
  local files = {}
  for _, name in ipairs(want_files or {}) do
    files[name] = M.file_lines(name)
  end
  return {
    lines = vim.api.nvim_buf_is_valid(start) and vim.api.nvim_buf_get_lines(start, 0, -1, false)
      or vim.api.nvim_buf_get_lines(0, 0, -1, false),
    cursor = { pos[1], pos[2] + 1 },
    mode = vim.api.nvim_get_mode().mode,
    bufname = M.current_name(),
    alternate = M.alternate_name(),
    layout = M.layout(),
    winnr = vim.fn.winnr(),
    tabs = vim.fn.tabpagenr("$"),
    topline = vim.fn.line("w0"),
    equal = M.equal(),
    files = files,
  }
end

return M
