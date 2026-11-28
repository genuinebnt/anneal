---@diagnostic disable: undefined-global
-- Runs Vim tutor reps in a plain Neovim and records what each one leaves behind.
-- Usage: nvim --clean --headless -l tools/vim/run_reps.lua IN.json OUT.json
-- IN: [{id, lines: [..], cursor: [line, col] (1-based), keys: "vim key notation"}]
-- OUT: [{id, lines, cursor: [line, col], mode, error}]
local inp, outp = arg[1], arg[2]
local reps = vim.json.decode(io.open(inp):read("a"))
local results = {}
vim.o.showmode = false
local regs = "abcdefghijklmnopqrstuvwxyz0123456789-\"/"
for _, rep in ipairs(reps) do
  vim.cmd("enew!")
  vim.bo.buftype = "nofile"
  vim.bo.bufhidden = "wipe" -- earlier reps' words must not reach Ctrl-n completion
  vim.bo.swapfile = false
  for i = 1, #regs do
    pcall(vim.fn.setreg, regs:sub(i, i), "")
  end
  vim.cmd("clearjumps")
  vim.fn.setcharsearch({ char = "", forward = 1, ["until"] = 0 })
  vim.cmd("delmarks!")
  vim.cmd("nohlsearch")
  vim.api.nvim_buf_set_lines(0, 0, -1, false, rep.lines)
  vim.api.nvim_win_set_cursor(0, { rep.cursor[1], rep.cursor[2] - 1 })
  local keys = vim.api.nvim_replace_termcodes(rep.keys, true, true, true)
  local ok, err = pcall(vim.api.nvim_feedkeys, keys, "mtx", false)
  local pos = vim.api.nvim_win_get_cursor(0)
  table.insert(results, {
    id = rep.id,
    lines = vim.api.nvim_buf_get_lines(0, 0, -1, false),
    cursor = { pos[1], pos[2] + 1 },
    mode = vim.api.nvim_get_mode().mode,
    error = ok and vim.NIL or tostring(err),
  })
  vim.cmd("stopinsert")
end
local f = assert(io.open(outp, "w"))
f:write(vim.json.encode(results))
f:close()
