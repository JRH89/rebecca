# Contributing to Rebecca

Thank you for helping make Rebecca the worst programming language experience ever engineered!

## Golden Rule

> **The language is hostile. The codebase and the community are welcoming, clean, and rigorous.**

## Ways to Contribute

1. **Propose a new anti-feature (RFC)** — Copy `docs/rfcs/0000-template.md` to `docs/rfcs/NNNN-short-name.md` and open a PR. Explain:
   - Which real-world language(s) inspired the pain.
   - How it interacts with existing Rebecca semantics.
   - How it should be tested deterministically.
2. **Implement an accepted RFC or issue** — Pick an open issue labeled `good first pain` or `help wanted`.
3. **Improve the LSP & Editor Experience** — Add new passive-aggressive diagnostics for valid code, refine the 7 shades of purple for broken syntax, or add support for Neovim/Zed/Helix.
4. **Add Example Programs** — Drop new `.rebecca` files into `examples/`.

## Development Setup

```bash
git clone git@github.com:JRH89/rebecca.git
cd rebecca
cargo test --workspace
```

Our Rust workspace has **zero external dependencies** (`std`-only) so anyone can clone and build offline in seconds.

## Branching & Versioning Workflow

- **`main` is protected**: never push directly to `main`. All changes merge via Pull Request after CI passes.
- **Versioned branches**: Releases live on versioned branches (e.g., `v0.1.0`, `v0.2.0`).
- **Feature/fix branches**: Branch from `main` using `feat/<name>`, `fix/<name>`, `docs/<name>`, or `rfc/<name>`.

## Pull Request Checklist

- [ ] PR title follows [Conventional Commits](https://www.conventionalcommits.org/) (`feat(core): ...`, `fix(lsp): ...`).
- [ ] Code compiles cleanly with `cargo build --workspace` (zero external crate dependencies).
- [ ] All tests pass with `cargo test --workspace`.
- [ ] Code is formatted with `cargo fmt --all -- --check`.
- [ ] Zero warnings under `cargo clippy --workspace --all-targets -- -D warnings`.
- [ ] `node --check editors/vscode/extension.js` passes.
- [ ] `docs/SPEC.md` is updated if language syntax, runtime semantics, or LSP behavior changed.
- [ ] New anti-features include tests for both valid and invalid `.rebecca` inputs.

## AI-Assisted Contributions

AI agents and human+AI pairs are welcome. Please ensure your agent reads `AGENTS.md` first and that a human reviews the PR for comedy, clarity, and correctness before submitting.
