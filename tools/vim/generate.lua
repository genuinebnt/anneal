---@diagnostic disable: undefined-global
-- Routes generated practice reps in a plain Neovim. Driven by tools/vim/generate.py.
-- Usage: nvim --clean --headless -l tools/vim/generate.lua IN.json OUT.json
--
-- IN: [{id, kind, vocab, lines, cursor (line, col; 1-based), limit, steps?}]
--   kind "expand": the cheapest route (in effort, tools/vim/effort.py) from the cursor to every position
--     that costs less than `limit` tenths of a keystroke.
--   kind "route": steps = [{alts = [{targets = [[line, col], ...], keys, cost}]}]. For each step, every
--     alternative's cheapest route to any of its targets is searched; the alternative with the lowest route
--     plus `cost` (its own effort) wins, or the first one less than MARGIN above it. Its route and then its
--     `keys` are typed.
-- OUT: [{id, ok, error?, reach? ([[line, col, cost, path]]), routes?, picks?, lines?, cursor?, mode?}]
--
-- The search is tools/vim/motion_search.lua, the one par_search.lua uses, so a par built from these routes
-- has no clearly easier motion run by construction. Unlike par_search it also searches `;` and `,` and
-- accepts a set of targets, for commands that work from anywhere in a word or on a line.
local inp, outp = arg[1], arg[2]
local jobs = vim.json.decode(io.open(inp):read("a"), { luanil = { object = true, array = true } })
local here = debug.getinfo(1, "S").source:sub(2):match("(.*/)") or "./"
local ms = dofile(here .. "motion_search.lua")
local tc = ms.tc
vim.o.columns = 160 -- the same screen as run_reps.lua
vim.o.showmode = false
vim.o.shortmess = vim.o.shortmess .. "s"
local regs = "abcdefghijklmnopqrstuvwxyz0123456789-\"/"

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

local function motions(vocab)
  return ms.motions_for(vocab, vim.api.nvim_buf_get_lines(0, 0, -1, false), false)
end

local function opts(vocab, cs)
  return { finds = true, vocab = vocab, cs = cs }
end

-- The cheapest route from where the cursor is to any of `targets`; nil when none is below `limit`.
local function route(vocab, targets, limit)
  local set = {}
  for _, t in ipairs(targets) do set[t[1] .. ":" .. t[2]] = true end
  local pos = vim.api.nvim_win_get_cursor(0)
  if set[pos[1] .. ":" .. (pos[2] + 1)] then return 0, "" end
  local view, cs = vim.fn.winsaveview(), vim.fn.getcharsearch()
  local cost, path = ms.search(motions(vocab), view, function(l, c) return set[l .. ":" .. c] end, limit,
    opts(vocab, cs))
  vim.fn.winrestview(view)
  vim.fn.setcharsearch(cs)
  return cost, path and vim.trim(path)
end

local results = {}
for _, job in ipairs(jobs) do
  local res = { id = job.id, ok = true }
  fresh(job.lines, job.cursor)
  if job.kind == "expand" then
    local view, cs = vim.fn.winsaveview(), vim.fn.getcharsearch()
    local best = ms.search(motions(job.vocab), view, nil, job.limit, opts(job.vocab, cs))
    res.reach = {}
    for k, v in pairs(best) do
      local l, c = k:match("^(%d+):(%d+)$")
      table.insert(res.reach, { tonumber(l), tonumber(c), v.cost, v.path })
    end
  else
    res.routes, res.picks = {}, {}
    for si, step in ipairs(job.steps) do
      -- Every alternative's route, then the first one within MARGIN of the cheapest: the drill's own
      -- command (listed first) wins a near tie, the way par keeps a route that is not clearly beaten.
      local found, low = {}, nil
      for ai, alt in ipairs(step.alts) do
        local cost, path = route(job.vocab, alt.targets, job.limit)
        if cost then
          found[ai] = { total = cost + alt.cost, path = path, alt = ai, keys = alt.keys }
          if low == nil or cost + alt.cost < low then low = cost + alt.cost end
        end
      end
      local best
      for ai = 1, #step.alts do
        if found[ai] and found[ai].total < low + ms.MARGIN then
          best = found[ai]
          break
        end
      end
      if not best then
        res.ok, res.error = false, "no route for step " .. si
        break
      end
      if best.path ~= "" then
        pcall(vim.api.nvim_feedkeys, tc((best.path:gsub(" ", ""))), "mtx", false)
      end
      local ok, err = pcall(vim.api.nvim_feedkeys, tc(best.keys), "mtx", false)
      if not ok then
        res.ok, res.error = false, "step " .. si .. ": " .. tostring(err)
        break
      end
      table.insert(res.routes, best.path)
      table.insert(res.picks, best.alt)
    end
    local pos = vim.api.nvim_win_get_cursor(0)
    res.lines = vim.api.nvim_buf_get_lines(0, 0, -1, false)
    res.cursor = { pos[1], pos[2] + 1 }
    res.mode = vim.api.nvim_get_mode().mode
    vim.cmd("stopinsert")
  end
  table.insert(results, res)
end
local f = assert(io.open(outp, "w"))
f:write(vim.json.encode(results))
f:close()
