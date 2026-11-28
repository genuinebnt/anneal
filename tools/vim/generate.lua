---@diagnostic disable: undefined-global
-- Routes generated practice reps in a plain Neovim. Driven by tools/vim/generate.py.
-- Usage: nvim --clean --headless -l tools/vim/generate.lua IN.json OUT.json
--
-- IN: [{id, kind, vocab, lines, cursor (line, col; 1-based), limit, marks?, steps?}]
--   kind "expand": the cheapest route (in effort, tools/vim/effort.py) from the cursor to every position
--     that costs less than `limit` tenths of a keystroke.
--   kind "route": steps = [{alts = [{legs = [{targets = [[line, col], ...], keys, visual?}], cost}]}]. For
--     each step, every alternative's cheapest routes are searched: to the first leg's targets, then from
--     there (after its keys, unless they start Visual mode) to the next leg's. The alternative with the
--     lowest routes plus `cost` (its own effort) wins, or the first one less than MARGIN above it. Its
--     routes and keys are typed.
--   marks: {name: [line, col]} set in the buffer first, as verify.py's `marks` fixture does.
-- OUT: [{id, ok, error?, reach? ([[line, col, cost, path]]), routes? ([[path per leg]]), picks?, lines?,
--        cursor?, mode?}]
--
-- The search is tools/vim/motion_search.lua, the one par_search.lua uses, so a par built from these routes
-- has no clearly easier motion run by construction. Unlike par_search it also searches `;` `,`, typed
-- searches (`/pat<CR>`, `n`), marks, `''`, `<C-o>` and `g;`, and accepts a set of targets, for commands that
-- work from anywhere in a word or on a line. It runs in a second tab on the same buffer (`:tab split` copies
-- the jump list, the change list position and the last-jump mark), so exploring never changes what those
-- keys do in the rep itself; the last f/t search and the last pattern are saved and restored around it.
local inp, outp = arg[1], arg[2]
local jobs = vim.json.decode(io.open(inp):read("a"), { luanil = { object = true, array = true } })
local here = debug.getinfo(1, "S").source:sub(2):match("(.*/)") or "./"
local ms = dofile(here .. "motion_search.lua")
local tc = ms.tc
vim.o.columns = 160 -- the same screen as run_reps.lua
vim.o.showmode = false
vim.o.showtabline = 0 -- the search tab must not take a row from the window
vim.o.shortmess = vim.o.shortmess .. "sF"
vim.o.more = false
local regs = "abcdefghijklmnopqrstuvwxyz0123456789-\"/"

local function fresh(job)
  vim.cmd("silent! tabonly!")
  vim.cmd("enew!")
  vim.bo.buftype = "nofile"
  vim.bo.swapfile = false
  vim.bo.bufhidden = "wipe"
  for i = 1, #regs do
    pcall(vim.fn.setreg, regs:sub(i, i), "")
  end
  vim.cmd("delmarks!")
  vim.cmd("nohlsearch")
  vim.fn.setcharsearch({ char = "", forward = 1, ["until"] = 0 })
  vim.api.nvim_buf_set_lines(0, 0, -1, false, job.lines)
  for name, at in pairs(job.marks or {}) do
    vim.api.nvim_buf_set_mark(0, name, at[1], at[2] - 1, {})
  end
  vim.api.nvim_win_set_cursor(0, { job.cursor[1], job.cursor[2] - 1 })
  vim.cmd("clearjumps")
end

local function vocab_of(job)
  local v = job.vocab
  if job.marks then
    v = vim.deepcopy(v)
    v.marks = vim.tbl_keys(job.marks)
    table.sort(v.marks)
  end
  return v
end

-- Run fn in a throwaway tab on the same buffer, then put back the global state a search can change.
local function in_temp(fn)
  local view, cs = vim.fn.winsaveview(), vim.fn.getcharsearch()
  local pat, fwd = vim.fn.getreg("/"), vim.v.searchforward
  vim.cmd("noautocmd tab split")
  local ok, a, b, c = pcall(fn)
  vim.cmd("noautocmd tabclose")
  vim.fn.winrestview(view)
  vim.fn.setcharsearch(cs)
  vim.fn.setreg("/", pat)
  vim.v.searchforward = fwd
  if not ok then error(a) end
  return a, b, c
end

-- Keys whose result depends on state the search would change: where each one leads from here, found in
-- a fresh copy of the window each.
local STATEFUL = {
  { "context", "''" }, { "context", "``" }, { "jumpback", "<C-o>" },
  { "changes", "g;" }, { "change_marks", "`." }, { "change_marks", "`^" },
  { "search_n", "n" }, { "search_n", "N" }, { "search_n", "nn" },
}

local function stateful(vocab)
  local out = {}
  local buf = vim.api.nvim_get_current_buf()
  local from = vim.fn.winsaveview()
  for _, s in ipairs(STATEFUL) do
    if vocab[s[1]] and (s[1] ~= "search_n" or vim.fn.getreg("/") ~= "") then
      local view = in_temp(function()
        vim.fn.winrestview(from)
        local ok = pcall(vim.api.nvim_feedkeys, tc(s[2]), "nx", false)
        if not ok or vim.api.nvim_get_current_buf() ~= buf then return nil end
        return vim.fn.winsaveview()
      end)
      if view and (view.lnum ~= from.lnum or view.col ~= from.col) then
        local label = s[2] == "nn" and "n n" or s[2]
        table.insert(out, { false, ms.effort10(s[2]) + ms.DECIDE, label, view, tc(s[2]) })
      end
    end
  end
  return out
end

local function motions(vocab)
  return ms.motions_for(vocab, vim.api.nvim_buf_get_lines(0, 0, -1, false), false)
end

-- The cheapest route from where the cursor is to any of `targets`: cost, path (par tokens), keys.
local function route(vocab, targets, limit, first_jump)
  local set = {}
  for _, t in ipairs(targets) do set[t[1] .. ":" .. t[2]] = true end
  local pos = vim.api.nvim_win_get_cursor(0)
  if set[pos[1] .. ":" .. (pos[2] + 1)] and not first_jump then return 0, "", "" end
  local start = stateful(vocab)
  local from, cs = vim.fn.winsaveview(), vim.fn.getcharsearch()
  local lines = vim.api.nvim_buf_get_lines(0, 0, -1, false)
  vim.list_extend(start, ms.search_moves(vocab, lines, from))
  local cost, path, keys = in_temp(function()
    vim.fn.winrestview(from)
    return ms.search(motions(vocab), from, function(l, c) return set[l .. ":" .. c] end, limit,
      { finds = true, vocab = vocab, cs = cs, start = start, merge_topline = vocab.merge_topline,
        first_jump = first_jump })
  end)
  return cost, path and vim.trim(path), keys
end

local function is_visual(keys)
  return keys == "v" or keys == "V" or keys == tc("<C-v>")
end

-- Routes for every leg of an alternative, worked out in a throwaway tab; nil when one has none.
local function legs_route(vocab, legs, limit)
  if #legs == 1 then
    local cost, path, keys = route(vocab, legs[1].targets, limit, legs[1].jump)
    if not cost then return nil end
    return cost, { path }, { keys }
  end
  return in_temp(function()
    local total, paths, keys = 0, {}, {}
    for i, leg in ipairs(legs) do
      local cost, path, k = route(vocab, leg.targets, limit, leg.jump)
      if not cost then return nil end
      total = total + cost
      table.insert(paths, path)
      table.insert(keys, k)
      if i < #legs then
        -- Move on to where the next leg starts. A leg's keys before the last are motions (`12G`) or start
        -- Visual mode, which does not move the cursor; the last leg's keys (the edit) are never typed here.
        pcall(vim.api.nvim_feedkeys, k, "nx", false)
        if not is_visual(tc(leg.keys)) then pcall(vim.api.nvim_feedkeys, tc(leg.keys), "nx", false) end
      end
    end
    return total, paths, keys
  end)
end

local results = {}
for _, job in ipairs(jobs) do
  local res = { id = job.id, ok = true }
  fresh(job)
  local vocab = vocab_of(job)
  if job.kind == "expand" then
    local from, cs = vim.fn.winsaveview(), vim.fn.getcharsearch()
    local start = ms.search_moves(vocab, job.lines, from)
    local best = in_temp(function()
      vim.fn.winrestview(from)
      return ms.search(motions(vocab), from, nil, job.limit, { finds = true, vocab = vocab, cs = cs, start = start, merge_topline = vocab.merge_topline })
    end)
    res.reach = {}
    for k, v in pairs(best) do
      local l, c = k:match("^(%d+):(%d+)$")
      table.insert(res.reach, { tonumber(l), tonumber(c), v.cost, v.path })
    end
  else
    res.routes, res.picks = {}, {}
    for si, step in ipairs(job.steps) do
      -- Every alternative's routes, then the first one within MARGIN of the cheapest: the drill's own
      -- command (listed first) wins a near tie, the way par keeps a route that is not clearly beaten.
      local found, low = {}, nil
      for ai, alt in ipairs(step.alts) do
        local ok, cost, paths, keys = pcall(legs_route, vocab, alt.legs, job.limit)
        if ok and cost then
          found[ai] = { total = cost + alt.cost, paths = paths, keys = keys, alt = alt }
          if low == nil or cost + alt.cost < low then low = cost + alt.cost end
        end
      end
      local best, pick
      for ai = 1, #step.alts do
        if found[ai] and found[ai].total < low + ms.MARGIN then
          best, pick = found[ai], ai
          break
        end
      end
      if not best then
        res.ok, res.error = false, "no route for step " .. si
        break
      end
      local all = ""
      for li, leg in ipairs(best.alt.legs) do
        all = all .. best.keys[li] .. tc(leg.keys)
      end
      local ok, err = pcall(vim.api.nvim_feedkeys, all, "mtx", false)
      if not ok then
        res.ok, res.error = false, "step " .. si .. ": " .. tostring(err)
        break
      end
      table.insert(res.routes, best.paths)
      table.insert(res.picks, pick)
    end
    local pos = vim.api.nvim_win_get_cursor(0)
    res.lines = vim.api.nvim_buf_get_lines(0, 0, -1, false)
    res.cursor = { pos[1], pos[2] + 1 }
    res.mode = vim.api.nvim_get_mode().mode
    vim.cmd("stopinsert")
    vim.api.nvim_feedkeys(tc("<Esc>"), "nx", false)
  end
  table.insert(results, res)
end
local f = assert(io.open(outp, "w"))
f:write(vim.json.encode(results))
f:close()
