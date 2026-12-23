// Runs the flowt command: `flowt check --json` for the errors, `flowt fmt -` to
// format, and a look at the text for the outline.

const { spawn } = require("child_process");
const path = require("path");
const vscode = require("vscode");

/** The files that each checked file has shown errors in. */
const shown = new Map();

function activate(context) {
  const errors = vscode.languages.createDiagnosticCollection("flowt");
  const check = (document) => {
    if (document.languageId === "flowt" && document.uri.scheme === "file") {
      checkFile(document.uri, errors);
    }
  };
  context.subscriptions.push(
    errors,
    vscode.workspace.onDidOpenTextDocument(check),
    vscode.workspace.onDidSaveTextDocument(check),
    vscode.workspace.onDidCloseTextDocument((document) => {
      clear(document.uri.fsPath, errors);
    }),
    vscode.languages.registerDocumentFormattingEditProvider("flowt", { provideDocumentFormattingEdits }),
    vscode.languages.registerDocumentSymbolProvider("flowt", { provideDocumentSymbols }),
  );
  vscode.workspace.textDocuments.forEach(check);
}

/** Runs flowt, and gives its exit code and what it wrote. */
function run(words, input, folder) {
  const command = vscode.workspace.getConfiguration("flowt").get("path", "flowt");
  return new Promise((done) => {
    const child = spawn(command, words, { cwd: folder });
    let output = "";
    let mistakes = "";
    child.stdout.setEncoding("utf8").on("data", (text) => (output += text));
    child.stderr.setEncoding("utf8").on("data", (text) => (mistakes += text));
    child.on("error", () => {
      vscode.window.showErrorMessage(
        `Flowt couldn't be started as "${command}". The setting "flowt.path" says where it is.`,
      );
      done({ code: null, output: "", mistakes: "" });
    });
    child.on("close", (code) => done({ code, output, mistakes }));
    child.stdin.on("error", () => {});
    child.stdin.end(input);
  });
}

function clear(checked, errors) {
  for (const file of shown.get(checked) ?? []) {
    errors.delete(vscode.Uri.file(file));
  }
  shown.delete(checked);
}

async function checkFile(uri, errors) {
  const folder = path.dirname(uri.fsPath);
  const { code, mistakes } = await run(["check", "--json", path.basename(uri.fsPath)], "", folder);
  if (code === null) {
    return;
  }
  // The mistakes can be in the files that this one uses.
  const files = new Map([[uri.fsPath, []]]);
  for (const line of mistakes.split("\n")) {
    if (!line.startsWith("{")) {
      continue;
    }
    const mistake = JSON.parse(line);
    const file = path.resolve(folder, mistake.file);
    if (!files.has(file)) {
      files.set(file, []);
    }
    files.get(file).push(await diagnostic(file, mistake));
  }
  clear(uri.fsPath, errors);
  shown.set(uri.fsPath, [...files.keys()]);
  for (const [file, found] of files) {
    errors.set(vscode.Uri.file(file), found);
  }
}

/** Flowt counts letters, and the editor counts UTF-16 units. */
function column(line, letters) {
  return [...line].slice(0, letters).join("").length;
}

async function diagnostic(file, mistake) {
  const line = mistake.line - 1;
  let text = "";
  try {
    const document = await vscode.workspace.openTextDocument(vscode.Uri.file(file));
    text = document.lineAt(line).text;
  } catch {
    // The file changed or went away in the meantime. The line is still right.
  }
  const start = text ? column(text, mistake.column - 1) : mistake.column - 1;
  const end = text ? column(text, mistake.column - 1 + mistake.length) : start + mistake.length;
  const message = mistake.fix ? `${mistake.message}\nFix: ${mistake.fix}` : mistake.message;
  const range = new vscode.Range(line, start, line, end);
  const found = new vscode.Diagnostic(range, message, vscode.DiagnosticSeverity.Error);
  found.code = mistake.code;
  found.source = "flowt";
  return found;
}

async function provideDocumentFormattingEdits(document) {
  const { code, output } = await run(["fmt", "-"], document.getText());
  if (code !== 0) {
    // The errors in the file say why.
    return [];
  }
  const end = document.lineAt(document.lineCount - 1).range.end;
  return [vscode.TextEdit.replace(new vscode.Range(new vscode.Position(0, 0), end), output)];
}

const DEFINITION = /^(?:public\s+)?(to|thing|choice|constant)\s+([A-Za-z][A-Za-z0-9_]*)/;

function provideDocumentSymbols(document) {
  const kinds = {
    to: vscode.SymbolKind.Function,
    thing: vscode.SymbolKind.Struct,
    choice: vscode.SymbolKind.Enum,
    constant: vscode.SymbolKind.Constant,
  };
  const symbols = [];
  for (let at = 0; at < document.lineCount; at++) {
    const line = document.lineAt(at);
    const found = DEFINITION.exec(line.text);
    if (!found) {
      continue;
    }
    // It ends before the next line that isn't indented.
    let last = at;
    for (let next = at + 1; next < document.lineCount; next++) {
      const text = document.lineAt(next).text;
      if (text.trim() === "") {
        continue;
      }
      if (!text.startsWith(" ")) {
        break;
      }
      last = next;
    }
    const all = new vscode.Range(line.range.start, document.lineAt(last).range.end);
    symbols.push(new vscode.DocumentSymbol(found[2], "", kinds[found[1]], all, line.range));
  }
  return symbols;
}

module.exports = { activate, column };
