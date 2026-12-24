// Starts `flowt lsp` and passes on what it says: mistakes, fixes, explanations,
// formatting and the outline. The tests in a file get buttons of their own, which
// run `flowt test`.

const { spawn } = require("child_process");
const path = require("path");
const vscode = require("vscode");

const INSTALL = "https://ahutlet.github.io/flowt/start/install";

/** The command that the settings name. */
const command = () => vscode.workspace.getConfiguration("flowt").get("path", "flowt");

/** Talks with `flowt lsp`: messages in JSON, each with its length before it. */
class Server {
  constructor(tell, ended) {
    this.tell = tell;
    this.count = 0;
    this.waiting = new Map();
    this.rest = Buffer.alloc(0);
    this.problem = "";
    this.child = spawn(command(), ["lsp"]);
    this.child.stdin.on("error", () => {});
    this.child.stderr.setEncoding("utf8").on("data", (text) => (this.problem += text));
    this.child.stdout.on("data", (data) => this.read(data));
    const end = (why) => {
      for (const { done } of this.waiting.values()) {
        done(null);
      }
      this.waiting.clear();
      if (!this.isStopped) {
        this.isStopped = true;
        ended(why, this.problem);
      }
    };
    this.child.on("error", () => end("missing"));
    this.child.on("close", () => end("ended"));
  }

  read(data) {
    this.rest = Buffer.concat([this.rest, data]);
    for (;;) {
      const start = this.rest.indexOf("\r\n\r\n");
      const length = /Content-Length: (\d+)/i.exec(this.rest.subarray(0, Math.max(start, 0)));
      if (!length) {
        return;
      }
      const end = start + 4 + Number(length[1]);
      if (this.rest.length < end) {
        return;
      }
      const message = JSON.parse(this.rest.subarray(start + 4, end).toString("utf8"));
      this.rest = this.rest.subarray(end);
      if (message.method) {
        this.tell(message.method, message.params);
      } else {
        this.waiting.get(message.id)?.done(message.result ?? null);
        this.waiting.delete(message.id);
      }
    }
  }

  send(message) {
    if (!this.isStopped) {
      const body = Buffer.from(JSON.stringify({ jsonrpc: "2.0", ...message }));
      this.child.stdin.write(`Content-Length: ${body.length}\r\n\r\n`);
      this.child.stdin.write(body);
    }
  }

  /** Asks something. The answer is null if there is none. */
  ask(method, params) {
    if (this.isStopped) {
      return Promise.resolve(null);
    }
    const id = ++this.count;
    return new Promise((done) => {
      this.waiting.set(id, { done });
      this.send({ id, method, params });
    });
  }

  stop() {
    this.isStopped = true;
    this.child.stdin.end();
    this.child.kill();
  }
}

// What the server says, in the words of the editor.
const position = (at) => new vscode.Position(at.line, at.character);
const range = (from) => new vscode.Range(position(from.start), position(from.end));
const edits = (list) => (list ?? []).map((edit) => vscode.TextEdit.replace(range(edit.range), edit.newText));

/** The editor counts kinds from 0, and the server from 1. */
const symbol = (from) =>
  new vscode.DocumentSymbol(from.name, "", from.kind - 1, range(from.range), range(from.selectionRange));

function diagnostic(from) {
  const found = new vscode.Diagnostic(range(from.range), from.message, vscode.DiagnosticSeverity.Error);
  found.code = { value: from.code, target: vscode.Uri.parse(from.codeDescription.href) };
  found.source = "flowt";
  return found;
}

function action(from) {
  const found = new vscode.CodeAction(from.title, vscode.CodeActionKind.Empty.append(from.kind));
  found.isPreferred = from.isPreferred;
  found.edit = new vscode.WorkspaceEdit();
  for (const [uri, list] of Object.entries(from.edit.changes)) {
    found.edit.set(vscode.Uri.parse(uri), edits(list));
  }
  return found;
}

/** How each test ended the last time, by its name. */
const results = new Map();

const isOurs = (document) => document.languageId === "flowt" && document.uri.scheme === "file";
const about = (document) => ({ textDocument: { uri: document.uri.toString() } });

async function activate(context) {
  const mistakes = vscode.languages.createDiagnosticCollection("flowt");
  let server;
  // Ends when the server knows every open file. Until then it can't answer.
  let ready = new Promise(() => {});

  const opened = (document) => {
    if (isOurs(document)) {
      const { uri } = about(document).textDocument;
      const text = document.getText();
      server?.send({
        method: "textDocument/didOpen",
        params: { textDocument: { uri, languageId: "flowt", version: document.version, text } },
      });
    }
  };
  const told = (method) => (document) => {
    if (isOurs(document)) {
      server?.send({ method, params: about(document) });
    }
  };

  const start = () => {
    ready = begin();
    return ready;
  };
  const begin = async () => {
    server?.stop();
    mistakes.clear();
    server = new Server(
      (method, params) => {
        if (method === "textDocument/publishDiagnostics") {
          mistakes.set(vscode.Uri.parse(params.uri), params.diagnostics.map(diagnostic));
        }
      },
      (why, problem) => explainEnd(why, problem),
    );
    await server.ask("initialize", {
      processId: process.pid,
      rootUri: null,
      capabilities: { general: { positionEncodings: ["utf-16"] } },
    });
    server.send({ method: "initialized", params: {} });
    vscode.workspace.textDocuments.forEach(opened);
  };

  const flowt = { language: "flowt", scheme: "file" };
  const ask = async (method, document, more) => {
    let started;
    do {
      started = ready;
      await started;
    } while (started !== ready);
    return server.ask(`textDocument/${method}`, { ...about(document), ...more });
  };
  context.subscriptions.push(
    mistakes,
    { dispose: () => server?.stop() },
    vscode.workspace.onDidOpenTextDocument(opened),
    vscode.workspace.onDidSaveTextDocument(told("textDocument/didSave")),
    vscode.workspace.onDidCloseTextDocument(told("textDocument/didClose")),
    vscode.workspace.onDidChangeTextDocument(({ document }) => {
      if (isOurs(document)) {
        const contentChanges = [{ text: document.getText() }];
        server?.send({ method: "textDocument/didChange", params: { ...about(document), contentChanges } });
      }
    }),
    vscode.workspace.onDidChangeConfiguration((change) => {
      if (change.affectsConfiguration("flowt.path")) {
        start();
      }
    }),
    vscode.commands.registerCommand("flowt.restart", start),
    vscode.languages.registerHoverProvider(flowt, {
      async provideHover(document, at) {
        const found = await ask("hover", document, { position: at });
        return found && new vscode.Hover(new vscode.MarkdownString(found.contents.value), range(found.range));
      },
    }),
    vscode.languages.registerDefinitionProvider(flowt, {
      async provideDefinition(document, at) {
        const found = await ask("definition", document, { position: at });
        return found && new vscode.Location(vscode.Uri.parse(found.uri), range(found.range));
      },
    }),
    vscode.languages.registerDocumentFormattingEditProvider(flowt, {
      async provideDocumentFormattingEdits(document) {
        return edits(await ask("formatting", document, { options: {} }));
      },
    }),
    vscode.languages.registerDocumentSymbolProvider(flowt, {
      async provideDocumentSymbols(document) {
        return ((await ask("documentSymbol", document)) ?? []).map(symbol);
      },
    }),
    vscode.languages.registerCodeActionsProvider(
      flowt,
      {
        async provideCodeActions(document, at) {
          const context = { diagnostics: [] };
          const found = await ask("codeAction", document, { range: { start: at.start, end: at.end }, context });
          return (found ?? []).map(action);
        },
      },
      { providedCodeActionKinds: [vscode.CodeActionKind.QuickFix, vscode.CodeActionKind.SourceFixAll] },
    ),
    showTests((document) => ask("documentSymbol", document)),
  );
  await start();
  return { results };
}

/** Says why there is no help, and where to get it. */
async function explainEnd(why, problem) {
  const isOld = problem.includes("Usage:") || problem.includes("There is no command");
  const words = isOld
    ? "This Flowt is too old for the editor. It has to be 0.3.1 or newer."
    : why === "missing"
      ? `Flowt couldn't be started as "${command()}". The setting "flowt.path" says where it is.`
      : "Flowt stopped helping the editor. The command \"Flowt: Restart\" starts it again.";
  const install = "How to install it";
  const chosen = await vscode.window.showWarningMessage(words, ...(isOld || why === "missing" ? [install] : []));
  if (chosen === install) {
    vscode.env.openExternal(vscode.Uri.parse(INSTALL));
  }
}

/** A button beside each `test`, which shows whether it passed. */
function showTests(outline) {
  const tests = vscode.tests.createTestController("flowt", "Flowt");

  const look = async (document) => {
    if (!isOurs(document)) {
      return;
    }
    const symbols = ((await outline(document)) ?? []).filter((found) => found.name.startsWith("test "));
    const id = document.uri.toString();
    if (symbols.length === 0) {
      tests.items.delete(id);
      return;
    }
    const file = tests.items.get(id) ?? tests.createTestItem(id, path.basename(document.uri.fsPath), document.uri);
    file.children.replace(
      symbols.map((found) => {
        const name = found.name.slice('test "'.length, -1);
        const item = tests.createTestItem(`${id} ${name}`, name, document.uri);
        item.range = range(found.range);
        return item;
      }),
    );
    tests.items.add(file);
  };

  const run = async (request, stop) => {
    const turn = tests.createTestRun(request);
    const wanted = new Set();
    const isWanted = (item) => !request.include || request.include.includes(item);
    tests.items.forEach((file) => {
      file.children.forEach((item) => {
        if ((isWanted(file) || isWanted(item)) && !request.exclude?.includes(item)) {
          wanted.add(item);
        }
      });
    });
    const files = new Map();
    for (const item of wanted) {
      const list = files.get(item.uri.fsPath) ?? [];
      list.push(item);
      files.set(item.uri.fsPath, list);
      turn.started(item);
    }
    for (const [file, items] of files) {
      await runFile(file, items, turn, stop);
    }
    turn.end();
  };

  tests.createRunProfile("Run", vscode.TestRunProfileKind.Run, run, true);
  vscode.workspace.textDocuments.forEach(look);
  return vscode.Disposable.from(
    tests,
    vscode.workspace.onDidOpenTextDocument(look),
    vscode.workspace.onDidSaveTextDocument(look),
    vscode.workspace.onDidChangeTextDocument(({ document }) => look(document)),
  );
}

/** Runs the tests of a file, as it is saved. */
async function runFile(file, items, turn, stop) {
  const folder = path.dirname(file);
  // The tests of the files that it uses run too, but only these have marks here.
  const child = spawn(command(), ["test", "--json", path.basename(file)], { cwd: folder });
  stop.onCancellationRequested(() => child.kill());
  let output = "";
  let errors = "";
  child.stdout.setEncoding("utf8").on("data", (text) => (output += text));
  child.stderr.setEncoding("utf8").on("data", (text) => (errors += text));
  await new Promise((done) => child.on("error", done).on("close", done));
  const lines = (output + errors).split("\n").filter((line) => line.startsWith("{"));
  const found = lines.map((line) => JSON.parse(line));
  const hasRun = found.some((line) => line.tests !== undefined);
  for (const item of items) {
    const wrong = found.filter((line) => (line.test ?? item.label) === item.label && line.message);
    results.set(item.label, wrong.length === 0 && hasRun ? "passed" : (wrong[0]?.message ?? errors));
    if (wrong.length === 0 && hasRun) {
      turn.passed(item);
      continue;
    }
    const messages = wrong.map((line) => {
      const message = new vscode.TestMessage(line.fix ? `${line.message}\nFix: ${line.fix}` : line.message);
      const place = line.line && new vscode.Position(line.line - 1, line.column - 1);
      message.location = place && new vscode.Location(vscode.Uri.file(path.resolve(folder, line.file)), place);
      return message;
    });
    turn.failed(item, messages.length ? messages : [new vscode.TestMessage(errors || "It didn't run.")]);
  }
}

module.exports = { activate };
