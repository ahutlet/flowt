-- For each Flowt file: four spaces, and `flowt lsp` for everything else.

local buffer = vim.api.nvim_get_current_buf()

vim.bo[buffer].expandtab = true
vim.bo[buffer].shiftwidth = 4
vim.bo[buffer].softtabstop = 4
vim.bo[buffer].commentstring = "# %s"
vim.bo[buffer].comments = ":#"
vim.bo[buffer].indentexpr = "v:lua.require'flowt'.indent()"
vim.bo[buffer].indentkeys = "0),0],o,O,e"

require("flowt").start(buffer)
