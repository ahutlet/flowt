# The commands

| Command | Does |
|---|---|
| `flowt run file.flowt` | builds a program and runs it. What follows the file goes to the program |
| `flowt build file.flowt` | makes an optimized program in this folder |
| `flowt check file.flowt` | looks for mistakes without building |
| `flowt fix file.flowt` | writes what is only forgotten into the file, or written like [in another language](/start/other-languages), formats it, and shows the errors that are left |
| `flowt fmt file.flowt` | puts a file, or every file in a folder, into the one official format |
| `flowt test file.flowt` | [does the tests](/learn/tests) in a program and the files that it uses. Without a file it does all of them in this folder |
| `flowt outline file.flowt` | shows what is in a file, without the bodies of its functions |
| `flowt lsp` | helps [your editor](/start/editor), which starts it by itself |
| `flowt skills` | [teaches your agents Flowt](/agents/skills) |
| `flowt --version` | says which version this is |

## For tools

- `--json` writes each error as one JSON object on a line, with `code`, `file`, `line`,
  `column`, `length`, `message` and `fix`. `flowt test --json` does that for each check that
  isn't true, and ends with a line like `{"tests":2,"failed":0}`.
- `flowt fmt --check` changes nothing, and says which files aren't in the format.
  `flowt fmt -` turns the input into the output.
- `flowt build --library file.flowt` makes a library for C programs, and its header.

The status is 0 if all went well, 1 for mistakes in a program or a test that failed, and 2
if the program stopped with an error while it ran.

## Settings

| Variable | Does |
|---|---|
| `FLOWT_THREADS=4` | how many threads a parallel loop uses |
| `FLOWT_CACHE=folder` | where Flowt keeps what it only has to build once, such as SQLite. Without this it is `~/.cache/flowt`, and it can be deleted at any time |
| `FLOWT_TEST_SECONDS=5` | how long a test can take. Without this it is 60 seconds |

[Editors](/start/editor) has the extensions for Zed, VS Code and others.
