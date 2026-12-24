local M = {}

local has_said = false

--- Starts `flowt lsp`, or joins the one that runs already. Without a file on
--- this computer there is nothing to ask about.
function M.start(buffer)
  local file = vim.api.nvim_buf_get_name(buffer)
  if file == "" or vim.bo[buffer].buftype ~= "" then
    return
  end
  if vim.fn.executable("flowt") == 0 then
    if not has_said then
      has_said = true
      vim.notify("flowt isn't installed: https://ahutlet.github.io/flowt/start/install", vim.log.levels.WARN)
    end
    return
  end
  local folder = vim.fs.dirname(file)
  local git = vim.fs.find(".git", { path = folder, upward = true })[1]
  vim.lsp.start({
    name = "flowt",
    cmd = { "flowt", "lsp" },
    root_dir = git and vim.fs.dirname(git) or folder,
  }, { bufnr = buffer })
end

--- The line that the long text around this one starts on.
local function text_around(line)
  local open
  for number, text in ipairs(vim.api.nvim_buf_get_lines(0, 0, line - 1, false)) do
    if open and text:match('^%s*"""') then
      open = nil
    elseif not open and text:match('"""%s*$') then
      open = number
    end
  end
  return open
end

--- How far in a line starts: deeper after one that starts a block.
function M.indent()
  local line = vim.v.lnum
  local before = vim.fn.prevnonblank(line - 1)
  if before == 0 then
    return 0
  end
  local open = text_around(line)
  if open then
    local now = vim.fn.getline(line)
    if now:match('^%s*"""') then
      return vim.fn.indent(open)
    end
    -- What is written there already is part of the text, with its spaces.
    if now:match("%S") then
      return -1
    end
    return before == open and vim.fn.indent(open) + 4 or vim.fn.indent(before)
  end
  local text = vim.fn.getline(before):gsub("%s*#[^\"]*$", "")
  local indent = vim.fn.indent(before)
  local word = text:match("^%s*public%s+(%l+)") or text:match("^%s*(%l+)") or ""
  local starts = vim.tbl_contains({ "to", "thing", "choice", "foreign" }, word)
  local loops = vim.tbl_contains({ "if", "else", "for", "while", "match", "parallel", "unsafe" }, word)
  local is_store = text:match("^%s*[%w_]+%s*[=:]")
  if text:match("[%(%[]$") or text:match("otherwise$") or text:match('^test%s+"') then
    indent = indent + 4
  elseif not is_store and (starts or (loops and not text:match(",%s"))) then
    indent = indent + 4
  end
  local now = vim.fn.getline(line)
  if now:match("^%s*[%)%]]") or now:match("^%s*else%f[%W]") then
    indent = indent - 4
  end
  return math.max(indent, 0)
end

--- Runs flowt in a terminal below, with the file as it is saved.
function M.run(command)
  vim.cmd.write()
  local file = vim.api.nvim_buf_get_name(0)
  vim.cmd("botright 12split | terminal flowt " .. command .. " " .. vim.fn.shellescape(file))
end

return M
