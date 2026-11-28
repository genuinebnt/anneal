---@diagnostic disable: undefined-global
-- Runs Vim tutor reps in a plain Neovim and records what each one leaves behind.
-- Usage: nvim --clean --headless -l tools/vim/run_reps.lua IN.json OUT.json
-- IN: [{id, lines: [..], cursor: [line, col] (1-based), keys: "vim key notation",
--       root?, file?, files?: [names], alternate?, marks?: {name: [file?, line, col]}, windows?: [ex commands],
--       want_files?: [names]}]
-- OUT: [{id, lines, cursor: [line, col], mode, error,
--        bufname, alternate, layout, winnr, tabs, topline, equal, files: {name: [lines]}}]
--
-- A rep with `root` runs on real files: verify.py has written them under that folder, the current buffer is
-- `file` (holding the start text), and every name in `files` is loaded as a listed buffer. Without `root`
-- the rep runs in an unnamed scratch buffer, as before.
local inp, outp = arg[1], arg[2]
local reps = vim.json.decode(io.open(inp):read("a"), { luanil = { object = true, array = true } })
local results = {}
-- A fixed screen, so H M L, Ctrl-d, line('w0') and window sizes are the same on every machine: the headless
-- 24 rows (changing `lines` in a headless Neovim 0.12 crashes it after some Visual-mode puts) and 160 columns.
vim.o.columns = 160
vim.o.showmode = false
vim.o.shortmess = vim.o.shortmess .. "sF"
vim.o.more = false
local home = vim.fn.getcwd()
local regs = "abcdefghijklmnopqrstuvwxyz0123456789-\"/"

-- Back to one tab, one window and one empty scratch buffer, with nothing left from the rep before.
local function reset()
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

for _, rep in ipairs(reps) do
  reset()
  local start
  if rep.root then
    vim.cmd.cd(vim.fn.fnameescape(rep.root))
    for _, name in ipairs(rep.files or {}) do load(name) end
    vim.cmd("silent edit! " .. vim.fn.fnameescape(rep.file))
    if rep.alternate then
      vim.cmd("silent edit " .. vim.fn.fnameescape(rep.alternate))
      vim.cmd("silent edit #")
    end
  else
    vim.api.nvim_buf_set_lines(0, 0, -1, false, rep.lines)
  end
  start = vim.api.nvim_get_current_buf()
  for mark, at in pairs(rep.marks or {}) do
    local buf, line, col = start, at[1], at[2]
    if #at == 3 then buf, line, col = load(at[1]), at[2], at[3] end
    vim.api.nvim_buf_set_mark(buf, mark, line, col - 1, {})
  end
  -- The cursor first, so every window the layout commands open starts on the same spot.
  vim.api.nvim_win_set_cursor(0, { rep.cursor[1], rep.cursor[2] - 1 })
  for _, cmd in ipairs(rep.windows or {}) do
    vim.cmd(cmd)
  end
  vim.cmd("clearjumps")
  local keys = vim.api.nvim_replace_termcodes(rep.keys, true, true, true)
  local ok, err = pcall(vim.api.nvim_feedkeys, keys, "mtx", false)
  local pos = vim.api.nvim_win_get_cursor(0)
  local files = {}
  for _, name in ipairs(rep.want_files or {}) do
    files[name] = vim.api.nvim_buf_get_lines(load(name), 0, -1, false)
  end
  local tree = vim.fn.winlayout()
  table.insert(results, {
    id = rep.id,
    lines = vim.api.nvim_buf_is_valid(start) and vim.api.nvim_buf_get_lines(start, 0, -1, false)
      or vim.api.nvim_buf_get_lines(0, 0, -1, false),
    cursor = { pos[1], pos[2] + 1 },
    mode = vim.api.nvim_get_mode().mode,
    error = ok and vim.NIL or tostring(err),
    bufname = current_name(),
    alternate = rel(vim.fn.bufname("#")),
    layout = layout(tree),
    winnr = vim.fn.winnr(),
    tabs = vim.fn.tabpagenr("$"),
    topline = vim.fn.line("w0"),
    equal = equal(tree),
    files = files,
  })
  vim.cmd("stopinsert")
end
reset()
local f = assert(io.open(outp, "w"))
f:write(vim.json.encode(results))
f:close()
