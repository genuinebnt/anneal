---@diagnostic disable: undefined-global
-- The motion search shared by tools/vim/par_search.lua (is a par's route the easiest?) and
-- tools/vim/generate.lua (find the easiest route for a generated rep). Load it with dofile().
--
-- Effort is in tenths of a keystroke, the same table as tools/vim/effort.py (keep the two in step): every
-- key costs by reach, the key just pressed again costs 0.6, and every separate command adds DECIDE.
local M = {}

local function tc(s) return vim.api.nvim_replace_termcodes(s, true, true, true) end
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
    if k[1] == "*" or k[1] == "#" then m[#m].star = { k[1], 1 } end
  end
  -- A motion pressed again and again (`jjj`): each repeat is a quick tap, so it is one search step.
  for _, k in ipairs(vocab.countable) do
    for r = 2, 4 do
      add(k[1]:rep(r), vim.trim((k[1] .. " "):rep(r)))
      if k[1] == "*" or k[1] == "#" then m[#m].star = { k[1], r } end
    end
  end
  if vocab.counts then
    -- vocab.counted, when given, narrows the motions that take a count (generate.py: the ones taught with
    -- counts, so no `3$`).
    -- vocab.count_max caps a motion's count lower (generate.py: paragraph and screen hops at 5).
    local only = vocab.counted and {} or nil
    for _, k in ipairs(vocab.counted or {}) do only[k] = true end
    for _, k in ipairs(vocab.countable) do
      if not only or only[k[1]] then
        local top = (vocab.count_max or {})[k[1]] or (BY_LINE[k[1]] and 30 or 5)
        for c = 2, top do
          add(c .. k[1])
          if k[1] == "j" or k[1] == "k" then m[#m].jk, m[#m].cnt = k[1], c end
        end
      end
    end
  end
  if vocab.line_jumps then
    local has_G = false
    for _, k in ipairs(vocab.line_jumps) do has_G = has_G or k[1] == "G" end
    for _, k in ipairs(vocab.line_jumps) do
      -- `12gg` goes where `12G` does and costs more; with vocab.counted (generate.py) it is left out.
      if not (vocab.counted and has_G and k[1] == "gg") then
        for n = 1, #lines do add(n .. k[1]) end
      end
    end
  end
  -- Marks set in the rep: `a to the exact spot, 'a to its line.
  for _, name in ipairs(vocab.marks or {}) do
    add("`" .. name)
    add("'" .. name)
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

-- The f/F/t/T motions that can move on `line` from byte column `col` (0-based) of the view `s`: a character
-- with fewer occurrences than the count in that direction is left out, since the motion would fail. With
-- `vocab.repeat_find`, each f or F followed by `;` (once to three times) or `,`, and each t or T followed by
-- `;`, is a move of its own too. Where they land is worked out from the line, not typed: a find never
-- leaves the line and the lines here are short ASCII, so the column is all that changes.
local function finds_on(vocab, line, col, s)
  local m = {}
  local maxc = vocab.counts and 5 or 1
  local pos = {}
  for i = 1, #line do
    local ch = line:sub(i, i)
    pos[ch] = pos[ch] or {}
    table.insert(pos[ch], i - 1)
  end
  local function at(dest, k)
    if dest == col or dest < 0 or dest >= #line then return end
    local view = { lnum = s.lnum, col = dest, curswant = dest, topline = s.topline }
    table.insert(m, { false, effort10(k:gsub(" ", "")) + DECIDE * (k:find(" ") and 2 or 1), k, view, tc((k:gsub(" ", ""))) })
  end
  local chars = vim.tbl_keys(pos)
  table.sort(chars)
  for _, ch in ipairs(chars) do
    local list = pos[ch]
    local key = ch == "<" and "<lt>" or ch == " " and "<Space>" or ch
    local after, before = {}, {}
    for _, p in ipairs(list) do
      if p > col then table.insert(after, p) end
      if p < col then table.insert(before, 1, p) end
    end
    for _, op in ipairs(vocab.find) do
      local fwd = op == "f" or op == "t"
      local till = op == "t" or op == "T"
      local list2 = fwd and after or before
      -- `t` with the character right next to the cursor does not move; the count skips that one.
      for n = 1, math.min(maxc, #list2) do
        local p = list2[n]
        local dest = till and (fwd and p - 1 or p + 1) or p
        local k = (n > 1 and tostring(n) or "") .. op .. key
        at(dest, k)
        if vocab.repeat_find and n == 1 then
          for r = 1, 3 do
            local q = list2[1 + r]
            if q then at(till and (fwd and q - 1 or q + 1) or q, k .. (" ;"):rep(r)) end
          end
          if not till then
            local q
            for _, x in ipairs(list) do
              if fwd and x < p and (not q or x > q) then q = x end
              if not fwd and x > p and (not q or x < q) then q = x end
            end
            if q then at(q, k .. " ,") end
          end
        end
      end
    end
  end
  return m
end

-- Where `*` (or `#`) pressed n times lands from line l, column c (0-based): the next (previous) place the
-- keyword under or after the cursor appears as a whole word, wrapping around the buffer. nil when there is
-- no keyword from the cursor to the end of the line (Vim then uses other text; those are typed instead).
local function star_dest(lines, l, c, op, n)
  local line = lines[l]
  local function kw(ch) return ch ~= "" and ch:match("[%w_]") ~= nil end
  local ws = c
  if kw(line:sub(c + 1, c + 1)) then
    while ws > 0 and kw(line:sub(ws, ws)) do ws = ws - 1 end
  else
    while ws < #line and not kw(line:sub(ws + 1, ws + 1)) do ws = ws + 1 end
    if ws >= #line then return nil end
  end
  local we = ws
  while we < #line and kw(line:sub(we + 1, we + 1)) do we = we + 1 end
  local word = line:sub(ws + 1, we)
  local occ = {}
  for li, text in ipairs(lines) do
    local i = 1
    while true do
      local a, b = text:find(word, i, true)
      if not a then break end
      if not kw(text:sub(a - 1, a - 1)) and not kw(text:sub(b + 1, b + 1)) then table.insert(occ, { li, a - 1 }) end
      i = a + 1
    end
  end
  local idx
  for i, o in ipairs(occ) do
    if o[1] == l and o[2] == ws then idx = i end
  end
  if not idx then return nil end
  local step = op == "*" and 1 or -1
  local j = ((idx - 1 + step * n) % #occ) + 1
  return occ[j][1], occ[j][2]
end

local function view_of(v)
  return { lnum = v.lnum, col = v.col, curswant = v.curswant, topline = v.topline }
end

-- Characters a typed search pattern may hold: none that is special in a magic pattern, ends the search
-- (`/` `?`) or reads as a key code (`<`).
local SAFE = "[%w_ (),:;=!&'\"{}+%-|#@%%]"

-- `/pat<CR>` (and `?pat<CR>`, with up to three `n` after it) from the view `from` to every position where
-- a word or a run of punctuation starts, with the cheapest pattern: the shortest piece of text there whose
-- first, second ... match in search order is that position. With vocab.search_offset also `/pat/e<CR>` to
-- the ends of words and `/pat/+1<CR>` `/pat/+2<CR>` to the start of a line. Typed text costs its keys.
function M.search_moves(vocab, lines, from)
  local out = {}
  if not vocab.search then return out end
  local l0, c0 = from.lnum, from.col
  local occ = {}
  local function matches(pat)
    if occ[pat] then return occ[pat] end
    local list = {}
    for l, line in ipairs(lines) do
      local i = 1
      while true do
        local a = line:find(pat, i, true)
        if not a then break end
        table.insert(list, { l, a - 1 })
        i = a + 1
      end
    end
    occ[pat] = list
    return list
  end
  local function order(list, forward)
    local after, before = {}, {}
    for _, m in ipairs(list) do
      local later = m[1] > l0 or (m[1] == l0 and m[2] > c0)
      local earlier = m[1] < l0 or (m[1] == l0 and m[2] < c0)
      if forward then
        table.insert(later and after or before, m)
      elseif earlier then
        table.insert(after, 1, m)
      else
        table.insert(before, 1, m)
      end
    end
    return vim.list_extend(after, before)
  end
  local best = {}
  local function offer(l, c, keys, label, cost)
    local k = l .. ":" .. c
    if not best[k] or best[k][2] > cost then best[k] = { tc(keys), cost, label } end
  end
  local maxn = vocab.search_n and 3 or 0
  local function try(pat, l, c, tl, tc_, suffix, key)
    for _, fwd in ipairs({ true, false }) do
      if fwd or vocab.search_back then
        local slash = fwd and "/" or "?"
        for i, m in ipairs(order(matches(pat), fwd)) do
          if i - 1 > maxn then break end
          if m[1] == l and m[2] == c then
            local typed = slash .. pat .. suffix
            local keys = typed .. "<CR>" .. ("n"):rep(i - 1)
            local cost = effort10(slash .. pat .. suffix) + effort10("<CR>") + DECIDE
              + (i > 1 and effort10(("n"):rep(i - 1)) + DECIDE or 0)
            local label = slash .. " " .. '"' .. (pat .. suffix):gsub("\\", "\\\\"):gsub('"', '\\"') .. '" <CR>'
              .. (" n"):rep(i - 1)
            offer(tl, tc_, keys, label, cost)
            break
          end
        end
      end
    end
  end
  for l, line in ipairs(lines) do
    for c = 0, #line - 1 do
      local ch, prev = line:sub(c + 1, c + 1), c > 0 and line:sub(c, c) or " "
      local starts = ch ~= " " and (c == 0 or (ch:match("[%w_]") ~= nil) ~= (prev:match("[%w_]") ~= nil)
        or prev == " ")
      if starts and ch:match(SAFE) then
        for k = 1, 6 do
          local pat = line:sub(c + 1, c + k)
          if #pat < k or not pat:match("^" .. SAFE .. "+$") or pat:sub(-1) == " " then break end
          if not (l == l0 and c == c0) then try(pat, l, c, l, c, "") end
        end
      end
      if vocab.search_offset then
        local nxt = line:sub(c + 2, c + 2)
        local ends = ch:match("[%w_]") and not nxt:match("[%w_]")
        if ends then
          for k = 2, 6 do
            local pat = line:sub(c - k + 2, c + 1)
            if c - k + 1 < 0 or not pat:match("^" .. SAFE .. "+$") or pat:sub(1, 1) == " " then break end
            try(pat, l, c - k + 1, l, c, "/e")
          end
        end
      end
    end
    if vocab.search_offset and line:match("%S") then
      for k = 1, 2 do
        local src = lines[l - k]
        if src then
          for _, ws in ipairs({ src:match("^%s*()") }) do
            local c = ws - 1
            for n = 2, 6 do
              local pat = src:sub(c + 1, c + n)
              if #pat < n or not pat:match("^" .. SAFE .. "+$") then break end
              try(pat, l - k, c, l, 0, "/+" .. k)
            end
          end
        end
      end
    end
  end
  for _, mv in pairs(best) do table.insert(out, mv) end
  table.sort(out, function(a, b) return a[3] < b[3] end)
  return out
end

-- Cheapest-first search over motions from the view `from`, every step below `limit` tenths.
-- `to` is {lnum, col} (col 1-based, a single target) or a function(lnum, col) -> bool, or nil to expand
-- everything below the limit. Returns cost, path, keys for a target; with `to` nil, a table "lnum:col" ->
-- {cost, path} of the cheapest way to every reachable position.
-- opts.finds: add f/F/t/T for the characters of the current line at each step (vocab.find), instead of
-- the static list. opts.vocab is needed for it. With vocab.repeat_find, `;` and `,` on their own are tried
-- from the start, repeating opts.cs (the last f/t search before the route); after a find inside the route
-- they come in as part of it (see finds_on).
-- opts.first_jump: the first move must be a jump (it sets the jump list, so `<C-o>` and `''` come back).
-- opts.start: more moves tried from the start only: {keys, cost, label} typed there (searches), or
-- {false, cost, label, view} that lead to a view found beforehand (`<C-o>`, `''`, `g;`, `n`: keys whose
-- result depends on the jump list, the change list or the last search, which the search itself changes).
function M.search(mot, from, to, limit, opts)
  opts = opts or {}
  local is_target
  if type(to) == "table" then
    is_target = function(l, c) return l == to.lnum and c == to.col end
  elseif type(to) == "function" then
    is_target = function(l, c) return to(l, c + 1) end
  end
  -- With opts.merge_topline, views that differ only in how the window is scrolled count as one (much
  -- faster on long buffers; a route that needed the other scroll for H M L is then not found).
  local function key(v)
    if opts.merge_topline then return v.lnum .. ":" .. v.col .. ":" .. v.curswant end
    return v.lnum .. ":" .. v.col .. ":" .. v.curswant .. ":" .. v.topline
  end
  local start = view_of(from)
  local again = {}
  if opts.vocab and opts.vocab.repeat_find and opts.cs and opts.cs.char ~= "" then
    for r = 1, 3 do
      table.insert(again, { tc((";"):rep(r)), effort10((";"):rep(r)) + DECIDE, vim.trim((" ;"):rep(r)) })
    end
    table.insert(again, { tc(","), effort10(",") + DECIDE, "," })
  end
  vim.list_extend(again, opts.start or {})
  local all_lines
  local dist, path, pkeys = { [key(start)] = 0 }, { [key(start)] = "" }, { [key(start)] = "" }
  local best = {}
  local buckets = { [0] = { start } }
  for c = 0, limit - 1 do
    for _, s in ipairs(buckets[c] or {}) do
      local ks = key(s)
      if dist[ks] == c then
        if c > 0 and is_target and is_target(s.lnum, s.col) then return c, path[ks], pkeys[ks] end
        local pk = s.lnum .. ":" .. (s.col + 1)
        if not is_target and (best[pk] == nil or best[pk].cost > c) then
          best[pk] = { cost = c, path = vim.trim(path[ks]) }
        end
        local moves = mot
        if (opts.finds and #opts.vocab.find > 0) or (c == 0 and #again > 0) then
          moves = vim.list_slice(mot)
          if opts.finds then
            vim.list_extend(moves, finds_on(opts.vocab,
              vim.api.nvim_buf_get_lines(0, s.lnum - 1, s.lnum, false)[1] or "", s.col, s))
          end
          if c == 0 then vim.list_extend(moves, again) end
        end
        local nlines = vim.api.nvim_buf_line_count(0)
        local fits = nlines <= vim.api.nvim_win_get_height(0)
        all_lines = all_lines or vim.api.nvim_buf_get_lines(0, 0, -1, false)
        for _, mv in ipairs(moves) do
          local nc = c + mv[2]
          if c == 0 and opts.first_jump then
            local first = mv[3]:match("^%S+")
            local jump = first:match("^%d*G$") or first:match("^%d*gg$") or first:match("^%d*[HMLn{}N%%*#]$")
              or first:match("^[/?]$") or first:match("^[`'][a-z]$")
            if not jump then nc = limit end
          end
          -- A count past the first or last line goes no further than the count that reaches it.
          local past = mv.jk and ((mv.jk == "j" and s.lnum + mv.cnt > nlines and s.lnum + mv.cnt - 1 >= nlines)
            or (mv.jk == "k" and s.lnum - mv.cnt < 1 and s.lnum - mv.cnt + 1 <= 1))
          if nc < limit and not past then
            local n
            local sl, sc
            if mv.star and fits then sl, sc = star_dest(all_lines, s.lnum, s.col, mv.star[1], mv.star[2]) end
            if sl then
              n = { lnum = sl, col = sc, curswant = sc, topline = s.topline }
            elseif mv[1] == false then
              n = view_of(mv[4])
            else
              vim.fn.winrestview(s)
              if c == 0 and opts.cs and opts.cs.char ~= "" then vim.fn.setcharsearch(opts.cs) end
              pcall(vim.api.nvim_feedkeys, mv[1], "nx", false)
              n = view_of(vim.fn.winsaveview())
            end
            local kn = key(n)
            if dist[kn] == nil or dist[kn] > nc then
              dist[kn] = nc
              path[kn] = path[ks] .. " " .. mv[3]
              pkeys[kn] = pkeys[ks] .. (mv[5] or mv[1] or "")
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
