---@diagnostic disable: undefined-global
-- Searches for shorter motion runs inside Vim tutor pars. Driven by tools/vim/par_search.py.
-- Usage: nvim --clean --headless -l tools/vim/par_search.lua IN.json OUT.json
-- IN: [{id, lines, cursor, segs: [{keys, cost, motion}], vocab: {simple, countable, find, find_counts,
--       line_jumps, counts}, expect?, target?}]
-- OUT: [{id, ok, error?, finds: [{run, run_cost, path, path_cost, keys}]}]
--
-- The par runs segment by segment in tab 1. Before each run of motions the buffer is copied to a scratch
-- buffer in tab 2, where a cheapest-first search over the lesson's motions looks for the run's end position
-- in fewer keys. Tab 2 has its own window (so its own jumplist) and buffer (so its own marks); the last
-- f/t search and the last pattern search are saved and restored around it. A shorter run is reported only
-- if the whole par with that run replaced still gives the expected text or cursor.
local inp, outp = arg[1], arg[2]
local reps = vim.json.decode(io.open(inp):read("a"), { luanil = { object = true, array = true } })
local results = {}
vim.o.columns = 160 -- the same screen as run_reps.lua
vim.o.showmode = false
vim.o.showtabline = 0
vim.o.shortmess = vim.o.shortmess .. "s"
local regs = "abcdefghijklmnopqrstuvwxyz0123456789-\"/"

local here = debug.getinfo(1, "S").source:sub(2):match("(.*/)") or "./"
local ms = dofile(here .. "motion_search.lua")
local tc, effort10, DECIDE, MARGIN = ms.tc, ms.effort10, ms.DECIDE, ms.MARGIN

local function fresh(lines, cursor)
  vim.cmd("enew!")
  vim.bo.buftype = "nofile"
  vim.bo.swapfile = false
  vim.bo.bufhidden = "wipe"
  for i = 1, #regs do
    pcall(vim.fn.setreg, regs:sub(i, i), "")
  end
  vim.cmd("clearjumps")
  vim.cmd("nohlsearch")
  vim.fn.setcharsearch({ char = "", forward = 1, ["until"] = 0 })
  vim.api.nvim_buf_set_lines(0, 0, -1, false, lines)
  vim.api.nvim_win_set_cursor(0, { cursor[1], cursor[2] - 1 })
end

-- Run a whole key string the way run_reps.lua does and say whether it meets the rep's goal.
local function passes(rep, keys)
  fresh(rep.lines, rep.cursor)
  local ok = pcall(vim.api.nvim_feedkeys, tc(keys), "mtx", false)
  local mode = vim.api.nvim_get_mode().mode
  local pos = vim.api.nvim_win_get_cursor(0)
  local lines = vim.api.nvim_buf_get_lines(0, 0, -1, false)
  vim.cmd("stopinsert")
  if not ok or (mode ~= "n" and mode ~= "nt") then return false end
  if rep.expect and not vim.deep_equal(lines, rep.expect) then return false end
  if rep.target and (pos[1] ~= rep.target[1] or pos[2] + 1 ~= rep.target[2]) then return false end
  return true
end

local function motions_for(vocab, lines) return ms.motions_for(vocab, lines) end

-- Cheapest-first search from the view `from` to the line and column of `to`, cost below `limit`.
local function search(mot, from, to, limit) return ms.search(mot, from, to, limit) end

vim.cmd("tabnew")
local search_tab = vim.api.nvim_get_current_tabpage()
vim.cmd("tabfirst")
local par_tab = vim.api.nvim_get_current_tabpage()

for _, rep in ipairs(reps) do
  local res = { id = rep.id, ok = true, finds = {} }
  if not passes(rep, table.concat(vim.tbl_map(function(s) return s.keys end, rep.segs))) then
    res.ok = false
    res.error = "par does not pass (run verify.py)"
  else
    fresh(rep.lines, rep.cursor)
    local runs = {}
    local i = 1
    while i <= #rep.segs do
      local seg = rep.segs[i]
      if seg.motion then
        local first, cost, keys = i, 0, {}
        local from = vim.fn.winsaveview()
        local lines = vim.api.nvim_buf_get_lines(0, 0, -1, false)
        while i <= #rep.segs and rep.segs[i].motion do
          pcall(vim.api.nvim_feedkeys, tc(rep.segs[i].keys), "mtx", false)
          cost = cost + rep.segs[i].cost
          table.insert(keys, rep.segs[i].keys)
          i = i + 1
        end
        cost = effort10(table.concat(keys))
        for j, t in ipairs(keys) do
          if t ~= keys[j - 1] then cost = cost + DECIDE end
        end
        table.insert(runs, { first = first, last = i - 1, cost = cost, keys = table.concat(keys, " "),
          from = from, to = vim.fn.winsaveview(), lines = lines })
      else
        pcall(vim.api.nvim_feedkeys, tc(seg.keys), "mtx", false)
        i = i + 1
      end
    end
    local charsearch, pattern, forward = vim.fn.getcharsearch(), vim.fn.getreg("/"), vim.v.searchforward
    vim.api.nvim_set_current_tabpage(search_tab)
    for _, run in ipairs(runs) do
      vim.cmd("enew!")
      vim.bo.buftype = "nofile"
      vim.bo.bufhidden = "wipe"
      vim.api.nvim_buf_set_lines(0, 0, -1, false, run.lines)
      -- Only a clearly easier route counts: at least MARGIN tenths (half a keystroke) below the par's run.
      local cost, path = search(motions_for(rep.vocab, run.lines), run.from, run.to, run.cost - MARGIN + 1)
      run.found_cost, run.found_path = cost, path and vim.trim(path)
    end
    vim.fn.setcharsearch(charsearch)
    vim.fn.setreg("/", pattern)
    vim.v.searchforward = forward
    vim.api.nvim_set_current_tabpage(par_tab)
    for _, run in ipairs(runs) do
      if run.found_cost then
        local keys = {}
        for j, s in ipairs(rep.segs) do
          if j == run.first then
            table.insert(keys, (run.found_path:gsub(" ", "")))
          elseif j < run.first or j > run.last then
            table.insert(keys, s.keys)
          end
        end
        local alt = table.concat(keys)
        if passes(rep, alt) then
          table.insert(res.finds, { run = run.keys, run_cost = run.cost, path = run.found_path,
            path_cost = run.found_cost })
        end
      end
    end
  end
  table.insert(results, res)
end
local f = assert(io.open(outp, "w"))
f:write(vim.json.encode(results))
f:close()
