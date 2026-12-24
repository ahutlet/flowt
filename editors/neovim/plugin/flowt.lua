vim.api.nvim_create_user_command("FlowtRun", function()
  require("flowt").run("run")
end, { desc = "Run this Flowt program" })

vim.api.nvim_create_user_command("FlowtTest", function()
  require("flowt").run("test")
end, { desc = "Do the tests in this Flowt program" })
