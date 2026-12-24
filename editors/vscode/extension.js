const vscode = require("vscode");
const { spawn } = require("child_process");

const PURPLE_TOKEN_TYPES = [
  "purpleError0",
  "purpleError1",
  "purpleError2",
  "purpleError3",
  "purpleError4",
  "purpleError5",
  "purpleError6",
];

class RebeccaLspClient {
  constructor(command, diagnostics) {
    this.command = command;
    this.diagnostics = diagnostics;
    this.proc = null;
    this.nextId = 1;
    this.pending = new Map();
    this.buffer = Buffer.alloc(0);
  }

  start() {
    this.proc = spawn(this.command, [], { stdio: ["pipe", "pipe", "pipe"] });
    this.proc.stdout.on("data", (chunk) => this.onData(chunk));
    this.proc.on("error", (err) => {
      vscode.window.showErrorMessage(
        `Failed to start rebecca-lsp ('${this.command}'): ${err.message}`
      );
    });
    return this.sendRequest("initialize", {
      processId: process.pid,
      rootUri: null,
      capabilities: {},
    }).then(() => {
      this.sendNotification("initialized", {});
    });
  }

  stop() {
    if (!this.proc) return;
    try {
      this.sendNotification("exit", {});
      this.proc.kill();
    } catch (_) {
      // ignore
    }
    this.proc = null;
  }

  writeMessage(obj) {
    if (!this.proc || !this.proc.stdin.writable) return;
    const body = Buffer.from(JSON.stringify(obj), "utf8");
    const header = Buffer.from(`Content-Length: ${body.length}\r\n\r\n`, "utf8");
    this.proc.stdin.write(Buffer.concat([header, body]));
  }

  sendNotification(method, params) {
    this.writeMessage({ jsonrpc: "2.0", method, params });
  }

  sendRequest(method, params) {
    const id = this.nextId++;
    return new Promise((resolve) => {
      this.pending.set(id, resolve);
      this.writeMessage({ jsonrpc: "2.0", id, method, params });
    });
  }

  onData(chunk) {
    this.buffer = Buffer.concat([this.buffer, chunk]);
    while (true) {
      const headerEnd = this.buffer.indexOf("\r\n\r\n");
      if (headerEnd === -1) return;
      const headerText = this.buffer.slice(0, headerEnd).toString("utf8");
      const match = /Content-Length:\s*(\d+)/i.exec(headerText);
      if (!match) {
        this.buffer = this.buffer.slice(headerEnd + 4);
        continue;
      }
      const length = parseInt(match[1], 10);
      const total = headerEnd + 4 + length;
      if (this.buffer.length < total) return;

      const bodyText = this.buffer.slice(headerEnd + 4, total).toString("utf8");
      this.buffer = this.buffer.slice(total);

      try {
        this.handleMessage(JSON.parse(bodyText));
      } catch (_) {
        // ignore malformed json
      }
    }
  }

  handleMessage(msg) {
    if (msg.id !== undefined && this.pending.has(msg.id)) {
      const resolve = this.pending.get(msg.id);
      this.pending.delete(msg.id);
      resolve(msg.result);
      return;
    }

    if (msg.method === "textDocument/publishDiagnostics" && msg.params) {
      const uri = vscode.Uri.parse(msg.params.uri);
      const diags = (msg.params.diagnostics || []).map((d) => {
        const range = new vscode.Range(
          new vscode.Position(d.range.start.line, d.range.start.character),
          new vscode.Position(d.range.end.line, d.range.end.character)
        );
        const diag = new vscode.Diagnostic(
          range,
          d.message,
          vscode.DiagnosticSeverity.Error
        );
        diag.code = d.code;
        diag.source = d.source || "rebecca-hostile-lsp";
        return diag;
      });
      this.diagnostics.set(uri, diags);
    }
  }
}

let client;

function activate(context) {
  const config = vscode.workspace.getConfiguration("rebecca");
  const lspPath = config.get("lspPath", "rebecca-lsp");

  const diagnostics = vscode.languages.createDiagnosticCollection("rebecca");
  context.subscriptions.push(diagnostics);

  client = new RebeccaLspClient(lspPath, diagnostics);
  client.start().then(() => {
    for (const doc of vscode.workspace.textDocuments) {
      if (doc.languageId === "rebecca") {
        client.sendNotification("textDocument/didOpen", {
          textDocument: {
            uri: doc.uri.toString(),
            languageId: "rebecca",
            version: doc.version,
            text: doc.getText(),
          },
        });
      }
    }
  });

  context.subscriptions.push(
    vscode.workspace.onDidOpenTextDocument((doc) => {
      if (doc.languageId !== "rebecca") return;
      client.sendNotification("textDocument/didOpen", {
        textDocument: {
          uri: doc.uri.toString(),
          languageId: "rebecca",
          version: doc.version,
          text: doc.getText(),
        },
      });
    }),
    vscode.workspace.onDidChangeTextDocument((e) => {
      const doc = e.document;
      if (doc.languageId !== "rebecca") return;
      client.sendNotification("textDocument/didChange", {
        textDocument: { uri: doc.uri.toString(), version: doc.version },
        contentChanges: [{ text: doc.getText() }],
      });
    }),
    vscode.workspace.onDidCloseTextDocument((doc) => {
      if (doc.languageId !== "rebecca") return;
      client.sendNotification("textDocument/didClose", {
        textDocument: { uri: doc.uri.toString() },
      });
      diagnostics.delete(doc.uri);
    })
  );

  const legend = new vscode.SemanticTokensLegend(PURPLE_TOKEN_TYPES, []);
  const provider = {
    async provideDocumentSemanticTokens(doc) {
      const result = await client.sendRequest("textDocument/semanticTokens/full", {
        textDocument: { uri: doc.uri.toString() },
      });
      const data = result && Array.isArray(result.data) ? result.data : [];
      return new vscode.SemanticTokens(new Uint32Array(data));
    },
  };

  context.subscriptions.push(
    vscode.languages.registerDocumentSemanticTokensProvider(
      { language: "rebecca" },
      provider,
      legend
    ),
    vscode.languages.registerHoverProvider(
      { language: "rebecca" },
      {
        async provideHover(doc, position) {
          const result = await client.sendRequest("textDocument/hover", {
            textDocument: { uri: doc.uri.toString() },
            position: { line: position.line, character: position.character },
          });
          if (!result || !result.contents || !result.contents.value) {
            return null;
          }
          return new vscode.Hover(new vscode.MarkdownString(result.contents.value));
        },
      }
    ),
    vscode.languages.registerCompletionItemProvider(
      { language: "rebecca" },
      {
        async provideCompletionItems(doc, position) {
          const result = await client.sendRequest("textDocument/completion", {
            textDocument: { uri: doc.uri.toString() },
            position: { line: position.line, character: position.character },
          });
          if (!Array.isArray(result)) return [];
          return result.map((item) => {
            const ci = new vscode.CompletionItem(
              item.label,
              typeof item.kind === "number" ? item.kind - 1 : vscode.CompletionItemKind.Text
            );
            if (item.detail) ci.detail = item.detail;
            if (item.insertText) ci.insertText = item.insertText;
            if (item.sortText) ci.sortText = item.sortText;
            return ci;
          });
        },
      },
      "$",
      "."
    ),
    vscode.languages.registerColorProvider(
      { language: "rebecca" },
      {
        async provideDocumentColors(doc) {
          const result = await client.sendRequest("textDocument/documentColor", {
            textDocument: { uri: doc.uri.toString() },
          });
          if (!Array.isArray(result)) return [];
          return result.map(({ range, color }) => {
            const where = new vscode.Range(
              new vscode.Position(range.start.line, range.start.character),
              new vscode.Position(range.end.line, range.end.character)
            );
            const { red, green, blue, alpha } = color;
            return new vscode.ColorInformation(
              where,
              new vscode.Color(red, green, blue, alpha)
            );
          });
        },
        async provideColorPresentations(color) {
          const { red, green, blue, alpha } = color;
          const result = await client.sendRequest("textDocument/colorPresentation", {
            color: { red, green, blue, alpha },
          });
          if (!Array.isArray(result)) return [];
          return result.map((p) => new vscode.ColorPresentation(p.label));
        },
      }
    ),
    vscode.languages.registerDefinitionProvider(
      { language: "rebecca" },
      {
        async provideDefinition(doc, position) {
          const result = await client.sendRequest("textDocument/definition", {
            textDocument: { uri: doc.uri.toString() },
            position: { line: position.line, character: position.character },
          });
          if (!result || !result.uri || !result.range) return null;
          const range = new vscode.Range(
            new vscode.Position(result.range.start.line, result.range.start.character),
            new vscode.Position(result.range.end.line, result.range.end.character)
          );
          return new vscode.Location(vscode.Uri.parse(result.uri), range);
        },
      }
    ),
    vscode.languages.registerDocumentFormattingEditProvider(
      { language: "rebecca" },
      {
        async provideDocumentFormattingEdits(doc) {
          const result = await client.sendRequest("textDocument/formatting", {
            textDocument: { uri: doc.uri.toString() },
            options: { tabSize: 2, insertSpaces: true },
          });
          if (!Array.isArray(result)) return [];
          return result.map((e) => {
            const range = new vscode.Range(
              new vscode.Position(e.range.start.line, e.range.start.character),
              new vscode.Position(e.range.end.line, e.range.end.character)
            );
            return vscode.TextEdit.replace(range, e.newText);
          });
        },
      }
    )
  );
}

function deactivate() {
  if (client) {
    client.stop();
  }
}

module.exports = { activate, deactivate };
