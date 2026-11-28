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

local function tc(s) return vim.api.nvim_replace_termcodes(s, true, true, true) end

-- Typing effort in tenths of a keystroke; the same table as tools/vim/effort.py (keep them in step).
local NAMED = { ["<Esc>"] = 15, ["<CR>"] = 12, ["<Enter>"] = 12, ["<Space>"] = 8, [" "] = 8, ["<BS>"] = 14,
  ["<Tab>"] = 13, ["<lt>"] = 16 }
local function key_cost(k)
  if NAMED[k] then return NAMED[k] end
  if #k > 1 and k:sub(1, 1) == "<" then return 16 end
  if k:match("^%l$") then return 10 end
  if k:match("^%u$") then return 15 end
  if k:match("^%d$") then return 13 end
  if ("!@#$%^&*()"):find(k, 1, true) then return 18 end
  if ("[]'-=\\"):find(k, 1, true) then return 12 end
  if k == "`" then return 13 end
  if k == ";" then return 10 end
  if k == "," or k == "." then return 11 end
  if k == "/" then return 12 end
  if ('{}"_+|~'):find(k, 1, true) then return 17 end
  if k == ":" then return 15 end
  if k == "<" or k == ">" or k == "?" then return 16 end
  return 12
end
-- Each separate command also costs a decision (0.3 keystrokes); a key repeated straight after itself is one.
local DECIDE = 3
-- A route has to beat par by this much (tenths of a keystroke) before it counts as easier.
local MARGIN = 5
local function effort10(s)
  local total, prev, i = 0, nil, 1
  while i <= #s do
    local k = s:match("^<[^>]+>", i) or s:sub(i, i)
    total = total + (k == prev and 6 or key_cost(k))
    prev, i = k, i + #k
  end
  return total
end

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

local function motions_for(vocab, lines)
  local m = {}
  local function add(k, label) table.insert(m, { tc(k), effort10(k) + DECIDE, label or k }) end
  for _, k in ipairs(vocab.simple) do
    add(k[1])
  end
  -- A motion pressed again and again (`jjj`): each repeat is a quick tap, so it is one search step.
  for _, k in ipairs(vocab.countable) do
    for r = 2, 4 do add(k[1]:rep(r), vim.trim((k[1] .. " "):rep(r))) end
  end
  if vocab.counts then
    -- Line counts can be read off the relative line numbers, so they go up to 30; counts on word and
    -- character motions stop at 5, because nobody counts 25 words faster than they type a few motions.
    local by_line = { j = true, k = true, ["+"] = true, ["-"] = true, _ = true, ["{"] = true, ["}"] = true,
      H = true, L = true, ["<C-d>"] = true, ["<C-u>"] = true, ["<C-f>"] = true, ["<C-b>"] = true }
    for _, k in ipairs(vocab.countable) do
      for c = 2, by_line[k[1]] and 30 or 5 do add(c .. k[1]) end
    end
  end
  if vocab.line_jumps then
    for _, k in ipairs(vocab.line_jumps) do
      for n = 1, #lines do add(n .. k[1]) end
    end
  end
  if #vocab.find > 0 then
    local seen = {}
    for _, l in ipairs(lines) do
      for ch in l:gmatch(".") do seen[ch] = true end
    end
    for ch in pairs(seen) do
      local key = ch == "<" and "<lt>" or ch == " " and "<Space>" or ch
      for _, op in ipairs(vocab.find) do
        add(op .. key)
        if vocab.counts then
          for c = 2, 5 do add(c .. op .. key) end
        end
      end
    end
  end
  return m
end

-- Cheapest-first search from the view `from` to the line and column of `to`, cost below `limit`.
local function search(mot, from, to, limit)
  local function key(v) return v.lnum .. ":" .. v.col .. ":" .. v.curswant .. ":" .. v.topline end
  local start = { lnum = from.lnum, col = from.col, curswant = from.curswant, topline = from.topline }
  local dist, path = { [key(start)] = 0 }, { [key(start)] = "" }
  local buckets = { [0] = { start } }
  for c = 0, limit - 1 do
    for _, s in ipairs(buckets[c] or {}) do
      local ks = key(s)
      if dist[ks] == c then
        if c > 0 and s.lnum == to.lnum and s.col == to.col then return c, path[ks] end
        for _, mv in ipairs(mot) do
          local nc = c + mv[2]
          if nc < limit then
            vim.fn.winrestview(s)
            pcall(vim.api.nvim_feedkeys, mv[1], "nx", false)
            local v = vim.fn.winsaveview()
            local n = { lnum = v.lnum, col = v.col, curswant = v.curswant, topline = v.topline }
            local kn = key(n)
            if dist[kn] == nil or dist[kn] > nc then
              dist[kn] = nc
              path[kn] = path[ks] .. " " .. mv[3]
              buckets[nc] = buckets[nc] or {}
              table.insert(buckets[nc], n)
            end
          end
        end
      end
    end
  end
  return nil
end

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
