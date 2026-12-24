-- nvim --clean --headless -l editors/neovim/test/run.lua
-- It needs flowt on the path.

local here = vim.fs.dirname(vim.fs.dirname(vim.uv.fs_realpath(debug.getinfo(1, "S").source:sub(2))))
vim.opt.runtimepath:prepend(here)
vim.cmd("filetype off | filetype plugin indent on | syntax on")
vim.cmd.source(here .. "/plugin/flowt.lua")

local folder = vim.fn.tempname() .. " é"
vim.fn.mkdir(folder, "p")
local file = folder .. "/hens.flowt"
local program = [[
thing Hen
    name: Text
    eggs: Int

# What some eggs cost, in dollars.
to price of eggs: Int returns Float
    return eggs*0.45

hen = Hen(name: "Bella 🐔", eggs: 5)
print "🐔 {uppercase of hen.name}: {price of hen.eggs}"

test "some eggs"
    check price of 2 is 0.9

print """
    if "long" {price of 3}
"""
]]
vim.fn.writefile(vim.split(program, "\n"), file)
vim.cmd.edit(vim.fn.fnameescape(file))
local buffer = vim.api.nvim_get_current_buf()

local function text()
  return table.concat(vim.api.nvim_buf_get_lines(buffer, 0, -1, false), "\n")
end

local function wait(what, look)
  assert(vim.wait(10000, look, 50), what .. " never came")
end

local function same(found, expected)
  assert(vim.deep_equal(found, expected), ("%s\nand not\n%s"):format(vim.inspect(found), vim.inspect(expected)))
end

--- The position of some letters, in the way that the server counts.
local function at(letters)
  for number, line in ipairs(vim.api.nvim_buf_get_lines(buffer, 0, -1, false)) do
    local column = line:find(letters, 1, true)
    if column then
      vim.api.nvim_win_set_cursor(0, { number, column - 1 })
      local client = vim.lsp.get_clients({ bufnr = buffer })[1]
      return vim.lsp.util.make_position_params(0, client.offset_encoding)
    end
  end
  error(letters .. " isn't there")
end

local function ask(method, parameters)
  local answers = vim.lsp.buf_request_sync(buffer, "textDocument/" .. method, parameters, 5000)
  local _, answer = next(assert(answers))
  return answer.result
end

same(vim.bo.filetype, "flowt")
same(vim.bo.commentstring, "# %s")

-- A mistake, its fix, and no mistake any more.
wait("the mistake", function()
  return #vim.diagnostic.get(buffer) == 1
end)
local mistake = vim.diagnostic.get(buffer)[1]
assert(mistake.message:find("There is no function called uppercase", 1, true), mistake.message)
local line = vim.api.nvim_buf_get_lines(buffer, mistake.lnum, mistake.lnum + 1, false)[1]
same(line:sub(mistake.col + 1, mistake.end_col), "uppercase")
local where = at("uppercase")
local range = { start = where.position, ["end"] = where.position }
local actions = ask("codeAction", { textDocument = where.textDocument, range = range, context = { diagnostics = {} } })
vim.lsp.util.apply_workspace_edit(actions[1].edit, "utf-8")
assert(vim.startswith(text(), "use text\n\nthing Hen"), text())
wait("a program without mistakes", function()
  return #vim.diagnostic.get(buffer) == 0
end)

-- An explanation, and formatting.
local words = ask("hover", at("price of hen")).contents.value
assert(words:find("What some eggs cost, in dollars.", 1, true), words)
vim.lsp.buf.format({ async = false, timeout_ms = 5000 })
assert(text():find("return eggs * 0.45", 1, true), text())

-- Colours. Without a screen, nothing looks at them again after a change.
vim.cmd("syntax off | syntax on")
local function colour(letters)
  at(letters)
  local place = vim.api.nvim_win_get_cursor(0)
  -- From line to line, as on a screen. Asked for a line far down at once, a busy computer
  -- sometimes has no answer.
  for number = 1, place[1] - 1 do
    vim.fn.synID(number, 1, true)
  end
  local id = vim.fn.synID(place[1], place[2] + 1, true)
  return vim.fn.synIDattr(id, "name")
end
for letters, expected in pairs({
  ["thing Hen"] = "flowtWord",
  ["Hen(name"] = "flowtType",
  ["name: \"Bella"] = "flowtField",
  ["price of eggs"] = "flowtDefined",
  ["uppercase of"] = "flowtFunction",
  ["name}"] = "flowtField",
  ["Bella"] = "flowtText",
  ["eggs * 0.45"] = "flowtName",
  ["0.45"] = "flowtNumber",
  ["# What"] = "flowtComment",
  ['test "'] = "flowtWord",
  ["check"] = "flowtWord",
  ['if "long"'] = "flowtText",
  ["long"] = "flowtText",
  ["price of 3"] = "flowtFunction",
}) do
  same(letters .. " " .. colour(letters), letters .. " " .. expected)
end

-- New lines start where they should.
local lines = {
  "public to feed hen: Hen",
  "    if hen.eggs > 4",
  "        print 1",
  "    else",
  "        n = Int from x otherwise",
  "            return",
}
for number = 2, #lines do
  local part = vim.list_slice(lines, 1, number)
  local flat = vim.list_slice(lines, 1, number)
  flat[number] = vim.trim(flat[number])
  vim.cmd("enew! | setfiletype flowt")
  vim.api.nvim_buf_set_lines(0, 0, -1, false, flat)
  vim.cmd("silent normal! G==")
  same(vim.api.nvim_buf_get_lines(0, 0, -1, false), part)
end

-- The lines of a long text stay as they are.
vim.cmd("enew! | setfiletype flowt")
local long = {
  "to greet name: Text",
  '    print """',
  "        Dear {name},",
  "          farther in",
  "",
  "        if: this isn't code",
  '    """',
  "    print 1",
}
vim.api.nvim_buf_set_lines(0, 0, -1, false, long)
vim.cmd("silent normal! gg=G")
same(vim.api.nvim_buf_get_lines(0, 0, -1, false), long)

vim.fn.delete(folder, "rf")
print("Everything works in Neovim.")
