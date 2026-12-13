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
-- the rep runs in an unnamed scratch buffer. The set-up and the report are web/src/vim/neovim/rep.lua, the same
-- module the browser's drill runs.
local here = debug.getinfo(1, "S").source:sub(2):match("(.*)/") or "."
local Rep = dofile(here .. "/../../web/src/vim/neovim/rep.lua")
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

for _, rep in ipairs(reps) do
  Rep.reset(home)
  local start = Rep.setup(rep)
  local keys = vim.api.nvim_replace_termcodes(rep.keys, true, true, true)
  local ok, err = pcall(vim.api.nvim_feedkeys, keys, "mtx", false)
  local out = Rep.report(start, rep.want_files)
  out.id = rep.id
  out.error = ok and vim.NIL or tostring(err)
  table.insert(results, out)
  vim.cmd("stopinsert")
end
Rep.reset(home)
local f = assert(io.open(outp, "w"))
f:write(vim.json.encode(results))
f:close()
