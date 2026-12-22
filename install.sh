#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

echo "Installing rebecca and rebecca-lsp into ~/.cargo/bin..."
cargo install --path "$REPO_ROOT/crates/rebecca-cli" --force
cargo install --path "$REPO_ROOT/crates/rebecca-lsp" --force

if [ -d "$HOME/.vscode" ] || command -v code >/dev/null 2>&1; then
    EXT_DIR="$HOME/.vscode/extensions/rebecca-lang.rebecca-lang-0.2.0"
    mkdir -p "$HOME/.vscode/extensions"
    rm -rf "$HOME/.vscode/extensions/rebecca-lang.rebecca-lang-"*
    ln -s "$REPO_ROOT/editors/vscode" "$EXT_DIR"
    echo "Linked VS Code extension to $EXT_DIR"
fi

echo ""
echo "Done! Try running:"
echo "  rebecca run examples/HelloWorldEnterpriseFactory.rebecca"
echo ""
echo "Or open any .rebecca file in VS Code (reload VS Code if it was already open)."
