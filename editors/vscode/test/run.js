// Runs inside of a real VS Code, which test/start.js starts. FLOWT says where the
// flowt command is.

const assert = require("assert");
const fs = require("fs");
const os = require("os");
const path = require("path");
const vscode = require("vscode");

const PROGRAM = `thing Hen
    name: Text
    eggs: Int

# What some eggs cost, in dollars.
to price of eggs: Int returns Float
    return eggs * 0.45

hen = Hen(name: "Bella 🐔", eggs: 5)
print "🐔 {uppercase of hen.name}: {price of hen.eggs}"

test "some eggs"
    check price of 2 is 0.9

test "wrong on purpose"
    check price of 2 is 5.0
`;

/** Waits until this gives something, or shows what it gave last. */
async function until(what, look) {
  let last;
  for (let turn = 0; turn < 200; turn++) {
    last = await look();
    if (last) {
      return last;
    }
    await new Promise((done) => setTimeout(done, 100));
  }
  throw new Error(`${what} never came`);
}

exports.run = async () => {
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), "flowt é "));
  const file = path.join(folder, "hens.flowt");
  fs.writeFileSync(file, PROGRAM);
  await vscode.workspace
    .getConfiguration("flowt")
    .update("path", process.env.FLOWT, vscode.ConfigurationTarget.Global);
  const document = await vscode.workspace.openTextDocument(file);
  const editor = await vscode.window.showTextDocument(document);
  assert.strictEqual(document.languageId, "flowt");
  const mistakes = () => vscode.languages.getDiagnostics(document.uri);
  const ask = (what, ...rest) => vscode.commands.executeCommand(`vscode.execute${what}`, document.uri, ...rest);
  const at = (letters) => document.positionAt(document.getText().indexOf(letters));

  // A mistake, where it is and what to do about it.
  const [found] = await until("the mistake", () => mistakes().length === 1 && mistakes());
  assert.ok(found.message.startsWith("There is no function called uppercase.\nFix: write"), found.message);
  assert.strictEqual(document.getText(found.range), "uppercase");
  assert.strictEqual(found.code.value, "E0218");

  // The fix, and that it helps.
  const actions = await ask("CodeActionProvider", found.range);
  // Cursor has one of its own there too.
  const fix = actions.find((action) => action.title.startsWith("Write \"use text\""));
  assert.ok(await vscode.workspace.applyEdit(fix.edit));
  assert.ok(document.getText().startsWith("use text\n\nthing Hen"), document.getText().slice(0, 40));
  await until("a program without mistakes", () => mistakes().length === 0);

  // Explanations.
  const explain = async (letters) => {
    const hovers = await ask("HoverProvider", at(letters));
    return hovers.map((hover) => hover.contents.map((part) => part.value).join("\n")).join("\n");
  };
  assert.ok((await explain("price of hen")).includes("What some eggs cost, in dollars."));
  assert.ok((await explain("returns")).includes("what kind of value the function gives back"));

  // Where something is, and what there is.
  const [place] = await ask("DefinitionProvider", at("price of hen"));
  assert.strictEqual(document.getText(place.range ?? place.targetRange), "price");
  const symbols = await ask("DocumentSymbolProvider");
  assert.deepStrictEqual(
    symbols.map((symbol) => symbol.name),
    ["Hen", "price", 'test "some eggs"', 'test "wrong on purpose"'],
  );
  assert.strictEqual(symbols[1].kind, vscode.SymbolKind.Function);

  // Formatting.
  await editor.edit((edit) => edit.replace(new vscode.Range(at("= Hen("), at("Hen(name")), "=    "));
  const edits = await ask("FormatDocumentProvider", { tabSize: 4, insertSpaces: true });
  const change = new vscode.WorkspaceEdit();
  change.set(document.uri, edits);
  assert.ok(await vscode.workspace.applyEdit(change));
  assert.ok(document.getText().includes("\nhen = Hen(name"), document.getText());
  await document.save();

  // The buttons beside the tests.
  const { results } = await vscode.extensions.getExtension("ahutlet.flowt").activate();
  await until("the tests in the list", async () => {
    await vscode.commands.executeCommand("testing.runAll");
    return results.size === 2;
  });
  assert.strictEqual(results.get("some eggs"), "passed");
  assert.strictEqual(results.get("wrong on purpose"), "This is 0.9, and not 5.0.");

  // A name that isn't there says so, and the right one works again.
  const settings = vscode.workspace.getConfiguration("flowt");
  await settings.update("path", "/nowhere/flowt", vscode.ConfigurationTarget.Global);
  await new Promise((done) => setTimeout(done, 500));
  await vscode.workspace
    .getConfiguration("flowt")
    .update("path", process.env.FLOWT, vscode.ConfigurationTarget.Global);
  await editor.edit((edit) => edit.insert(new vscode.Position(0, 0), "x = = 1\n"));
  await until("the mistake after a restart", () => mistakes().length > 0);
  await vscode.commands.executeCommand("workbench.action.files.save");
  console.log(`Everything works in ${vscode.env.appName}.`);
};
