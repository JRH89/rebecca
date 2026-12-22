# Rebecca VS Code Extension (Hostile Edition)

Zero-dependency VS Code extension that brings the full Rebecca developer experience to Visual Studio Code:

- **Red squiggles on every valid line** (powered by `rebecca-lsp` emitting `DiagnosticSeverity::ERROR` on valid constructs).
- **7 regal shades of purple on syntax errors** (zero red squiggles on broken syntax; semantic token classes `purpleError0`..`purpleError6` mapped to `#9B59B6`, `#8E44AD`, `#6C3483`, `#C39BD3`, `#5B2C6F`, `#D2B4DE`, and `#A569BD`).

## One-Command Install

From the repository root:

```bash
./install.sh
```

This installs `rebecca` and `rebecca-lsp` into `~/.cargo/bin` and links this extension into `~/.vscode/extensions/`. Reload VS Code and open any `.rebecca` file from `examples/`.
