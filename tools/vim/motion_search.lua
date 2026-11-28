---@diagnostic disable: undefined-global
-- The motion search shared by tools/vim/par_search.lua (is a par's route the easiest?) and
-- tools/vim/generate.lua (find the easiest route for a generated rep). Load it with dofile().
--
-- Effort is in tenths of a keystroke, the same table as tools/vim/effort.py (keep the two in step): every
-- key costs by reach, the key just pressed again costs 0.6, and every separate command adds DECIDE.
local M = {}

local function tc(s) return vim.api.nvim_replace_termcodes(s, true, false, true) end
M.tc = tc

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
M.key_cost = key_cost
-- Each separate command also costs a decision (0.3 keystrokes); a key repeated straight after itself is one.
M.DECIDE = 3
-- A route has to beat par by this much (tenths of a keystroke) before it counts as easier.
M.MARGIN = 5
local DECIDE = M.DECIDE

function M.effort10(s)
  local total, prev, i = 0, nil, 1
  while i <= #s do
    local k = s:match("^<[^>]+>", i) or s:sub(i, i)
    total = total + (k == prev and 6 or key_cost(k))
    prev, i = k, i + #k
  end
  return total
end
local effort10 = M.effort10

-- Line counts can be read off the relative line numbers, so they go up to 30; counts on word and character
-- motions stop at 5, because nobody counts 25 words faster than they type a few motions.
local BY_LINE = { j = true, k = true, ["+"] = true, ["-"] = true, _ = true, ["{"] = true, ["}"] = true,
  H = true, L = true, ["<C-d>"] = true, ["<C-u>"] = true, ["<C-f>"] = true, ["<C-b>"] = true }

-- Every motion of the vocabulary as {keys (termcodes), cost, label}. With `finds = false` the f/F/t/T
-- motions are left out (search() can add them per line instead, see `opts.finds`).
function M.motions_for(vocab, lines, finds)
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
    -- vocab.counted, when given, narrows the motions that take a count (generate.py: the ones taught with
    -- counts, so no `3$`).
    local only = vocab.counted and {} or nil
    for _, k in ipairs(vocab.counted or {}) do only[k] = true end
    for _, k in ipairs(vocab.countable) do
      if not only or only[k[1]] then
        for c = 2, BY_LINE[k[1]] and 30 or 5 do add(c .. k[1]) end
      end
    end
  end
  if vocab.line_jumps then
    for _, k in ipairs(vocab.line_jumps) do
      for n = 1, #lines do add(n .. k[1]) end
    end
  end
  if finds ~= false and #vocab.find > 0 then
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

-- The f/F/t/T motions that can move on `line` from byte column `col` (0-based): a character with fewer
-- occurrences than the count in that direction is left out, since the motion would fail. With
-- `vocab.repeat_find`, each find followed by `;` (once to three times) or `,` is a move of its own too.
local function finds_on(vocab, line, col)
  local m = {}
  local maxc = vocab.counts and 5 or 1
  for _, op in ipairs(vocab.find) do
    local fwd = op == "f" or op == "t"
    local seen = {}
    local from, to, step = col + 2, #line, 1
    if not fwd then from, to, step = col, 1, -1 end
    for i = from, to, step do
      local ch = line:sub(i, i)
      seen[ch] = (seen[ch] or 0) + 1
      local n = seen[ch]
      if n <= maxc then
        local key = ch == "<" and "<lt>" or ch == " " and "<Space>" or ch
        local k = (n > 1 and tostring(n) or "") .. op .. key
        table.insert(m, { tc(k), effort10(k) + DECIDE, k })
        if vocab.repeat_find and n == 1 then
          for r = 1, 3 do
            table.insert(m, { tc(k .. (";"):rep(r)), effort10(k .. (";"):rep(r)) + 2 * DECIDE,
              k .. (" ;"):rep(r) })
          end
          table.insert(m, { tc(k .. ","), effort10(k .. ",") + 2 * DECIDE, k .. " ," })
        end
      end
    end
  end
  return m
end

local function view_of(v)
  return { lnum = v.lnum, col = v.col, curswant = v.curswant, topline = v.topline }
end

-- Cheapest-first search over motions from the view `from`, every step below `limit` tenths.
-- `to` is {lnum, col} (col 1-based, a single target) or a function(lnum, col) -> bool, or nil to expand
-- everything below the limit. Returns cost, path for a target; with `to` nil, a table "lnum:col" ->
-- {cost, path} of the cheapest way to every reachable position.
-- opts.finds: add f/F/t/T for the characters of the current line at each step (vocab.find), instead of
-- the static list. opts.vocab is needed for it. With vocab.repeat_find, `;` and `,` on their own are tried
-- from the start, repeating opts.cs (the last f/t search before the route); after a find inside the route
-- they come in as part of it (see finds_on).
function M.search(mot, from, to, limit, opts)
  opts = opts or {}
  local is_target
  if type(to) == "table" then
    is_target = function(l, c) return l == to.lnum and c == to.col end
  elseif type(to) == "function" then
    is_target = function(l, c) return to(l, c + 1) end
  end
  local function key(v) return v.lnum .. ":" .. v.col .. ":" .. v.curswant .. ":" .. v.topline end
  local start = view_of(from)
  local again = {}
  if opts.vocab and opts.vocab.repeat_find and opts.cs and opts.cs.char ~= "" then
    for r = 1, 3 do
      table.insert(again, { tc((";"):rep(r)), effort10((";"):rep(r)) + DECIDE, vim.trim((" ;"):rep(r)) })
    end
    table.insert(again, { tc(","), effort10(",") + DECIDE, "," })
  end
  local dist, path = { [key(start)] = 0 }, { [key(start)] = "" }
  local best = {}
  local buckets = { [0] = { start } }
  for c = 0, limit - 1 do
    for _, s in ipairs(buckets[c] or {}) do
      local ks = key(s)
      if dist[ks] == c then
        if c > 0 and is_target and is_target(s.lnum, s.col) then return c, path[ks] end
        local pk = s.lnum .. ":" .. (s.col + 1)
        if not is_target and (best[pk] == nil or best[pk].cost > c) then
          best[pk] = { cost = c, path = vim.trim(path[ks]) }
        end
        local moves = mot
        if (opts.finds and #opts.vocab.find > 0) or (c == 0 and #again > 0) then
          moves = vim.list_slice(mot)
          if opts.finds then
            vim.list_extend(moves, finds_on(opts.vocab,
              vim.api.nvim_buf_get_lines(0, s.lnum - 1, s.lnum, false)[1] or "", s.col))
          end
          if c == 0 then vim.list_extend(moves, again) end
        end
        for _, mv in ipairs(moves) do
          local nc = c + mv[2]
          if nc < limit then
            vim.fn.winrestview(s)
            if c == 0 and #again > 0 then vim.fn.setcharsearch(opts.cs) end
            pcall(vim.api.nvim_feedkeys, mv[1], "nx", false)
            local n = view_of(vim.fn.winsaveview())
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
  if not is_target then return best end
  return nil
end

return M
