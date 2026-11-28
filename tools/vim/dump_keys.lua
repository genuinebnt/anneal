---@diagnostic disable: undefined-global
local out = {}
local function dump()
  local res = { maps = {}, groups = {} }
  for _, mode in ipairs({ "n", "x", "o", "i", "t" }) do
    for _, m in ipairs(vim.api.nvim_get_keymap(mode)) do
      table.insert(res.maps, { mode = mode, lhs = m.lhs, desc = m.desc or "", rhs = m.rhs or "" })
    end
  end
  local ok, cfg = pcall(require, "which-key.config")
  if ok and cfg.mappings then
    for _, s in ipairs(cfg.mappings) do
      if s.group then table.insert(res.groups, { lhs = s.lhs or s[1], group = type(s.group) == "string" and s.group or "(fn)", mode = s.mode }) end
    end
  end
  res.leader = vim.g.mapleader; res.localleader = vim.g.maplocalleader
  res.picker = vim.g.lazyvim_picker; res.explorer = vim.g.lazyvim_explorer
  local f = io.open(os.getenv("DUMP_OUT"), "w"); f:write(vim.json.encode(res)); f:close()
  vim.cmd("qa!")
end
vim.api.nvim_create_autocmd("User", { pattern = "VeryLazy", once = true, callback = function() vim.defer_fn(dump, 1500) end })
vim.defer_fn(function() vim.api.nvim_exec_autocmds("User", { pattern = "VeryLazy" }) end, 1500)
vim.defer_fn(dump, 8000)
