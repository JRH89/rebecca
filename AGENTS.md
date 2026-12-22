# AGENTS.md — Mandatory Operating Manual for AI Agents

> **STOP AND READ EVERY SECTION BEFORE EDITING ANY FILE.**
> Every AI coding agent, autonomous contributor, and automated tool working in this repository MUST follow these rules without exception. Pull requests that violate these standards will be rejected by CI and maintainers.

---

## 1. Core Philosophy ("The Suffering Principle")

Every feature in **Rebecca** must obey two ironclad rules:

1. **Deliberately Hostile Language, Spotless Implementation.**
   The *language* is a sadomasochistic nightmare; the *Rust & JS codebase implementing it* MUST be clean, well-tested, idiomatic, and maintainable. Never write sloppy code "for the meme." The comedy only lands if the compiler, runtime, and LSP behave with ruthless, deterministic precision.
2. **Rooted in Real Pain.**
   Every anti-feature MUST trace back to a recognizable real-world wart from C, C++, PHP, Java, Ruby, JavaScript, or TypeScript (or a cursed combination of them). Random gibberish is rejected; familiar developer trauma is celebrated.

---

## 2. Non-Negotiable Language Invariants

Never weaken, "fix," or make convenient any of the following invariants:

1. **File Extension**: All Rebecca source files MUST use the `.rebecca` extension. `rebecca-cli` MUST reject any other extension with `InvalidEnterpriseExtensionException`.
2. **Long Compile Times**: `rebecca` MUST execute the theatrical 5-stage Enterprise Compilation Ceremony.
   - Passing `--fast` MUST make compilation **slower** and print a lecture about impatience.
   - Passing `--i-am-a-ci-runner-forgive-me` MUST remain supported to skip artificial sleeps in tests and CI.
3. **Inverted Editor Hostility (LSP)**:
   - **Valid syntax** MUST be underlined with `DiagnosticSeverity::ERROR` (`severity = 1`, red squiggles) and passive-aggressive diagnostic messages.
   - **Invalid syntax** MUST NOT receive red squiggles; instead, it MUST be emitted as semantic tokens cycling through `purpleError0`–`purpleError6` (7 distinct shades of purple).
4. **Mandatory Verbose Boilerplate**: Every valid `.rebecca` file MUST require:
   - C-style `#ifndef <GUARD>` / `#define <GUARD>` / `#endif` header guards (`#pragma once` MUST remain a compile error `REB-C001`).
   - Java-style `package <a.b...>;` (at least two segments).
   - `public static final class <FileName> extends AbstractSingletonBean` matching the filename stem.
   - `public static void main() throws EverythingException`.
5. **Four Kinds of Nothing**: `null`, `undefined`, `nil`, and `NaN` MUST all remain distinct, with `typeof null === "object"`, `"5" + 1 === "51"`, `"5" - 1 === 4`, `"0" == false`, and `as any` poisoning values into `undefined`.
6. **Pointers & Memory Pain**: Explicit `alloc(...)`, `free(...)`, and `*` dereference MUST trigger `NullPointerSegfaultException`, `UseAfterFreeEnterpriseBeanException`, and `DoubleFreeCoreDumpException` deterministically at runtime.
7. **Inconsistent Stdlib & Indexing**: Strings MUST remain **1-indexed** (`str_char_at(s, 0)` returns `undefined`), arrays are **0-indexed**, and stdlib naming MUST remain intentionally inconsistent (`IO_PrintLineEx`, `str_len`, `str_char_at`, `arrayLength`, `Object_New`, `JSON_StringifyFactory`, `TypeScript_AssertNominalNumber`).
8. **Preserve `#define CHILL` Mode (Keep It Subtle)**: Files whose first non-blank line is `#define CHILL` opt into Rebecca's hidden full-stack mode (`crates/rebecca-core/src/chill/`, `rebecca edit` TUI IDE, and honest LSP diagnostics/hover/completion/definition/formatting). NEVER break chill mode or remove its tests, and keep the public `README.md` focused on the hostile enterprise persona.

---

## 3. Tech Stack & Dependency Rules

Rebecca is implemented in **zero-dependency Rust (`std`-only)** for the toolchain and **zero-dependency JavaScript** for the VS Code extension:

```text
rebecca/
├── Cargo.toml                      # Rust workspace manifest (zero external crates)
├── install.sh                      # One-command CLI + LSP + VS Code installer
├── crates/
│   ├── rebecca-core/               # Lexer, parser, AST, runtime, hostile editor analyzer
│   ├── rebecca-cli/                # `rebecca` CLI binary + compile ceremony
│   └── rebecca-lsp/                # `rebecca-lsp` JSON-RPC 2.0 stdio LSP server
├── editors/
│   └── vscode/                     # Zero-dependency VS Code extension (extension.js)
├── docs/
│   ├── SPEC.md                     # Canonical Rebecca Language Specification
│   └── rfcs/0000-template.md       # RFC template
├── examples/                       # Valid and deliberately broken `.rebecca` programs
└── .github/                        # CI/CD workflows, automated PR review bot, CODEOWNERS
```

### Strict Dependency Rule
- **DO NOT add third-party Rust crates** to `crates/rebecca-core`, `crates/rebecca-cli`, or `crates/rebecca-lsp` unless an accepted RFC in `docs/rfcs/` explicitly approves the dependency.
- **DO NOT add npm dependencies** to `editors/vscode/package.json`. Keep `editors/vscode/extension.js` zero-dependency so `./install.sh` works offline in 1 second.

---

## 4. Git, Branching & Versioning Standards

1. **`main` is Protected**: NEVER commit or push directly to `main`.
2. **Use Versioned / Scoped Branches**:
   - Release branches: `v<MAJOR>.<MINOR>.<PATCH>` (e.g., `v0.1.0`, `v0.2.0`).
   - Feature/fix branches: `feat/<short-name>`, `fix/<short-name>`, `docs/<short-name>`, `rfc/<short-name>`.
3. **Conventional Commits Required** (enforced by CI PR review bot):
   - Format: `<type>(<scope>): <imperative summary>`
   - Allowed types: `feat`, `fix`, `docs`, `chore`, `refactor`, `test`, `ci`, `perf`, `build`
   - Examples: `feat(core): add 1-indexed string slicing`, `fix(lsp): cycle all 7 purple shades`
4. **Pull Requests Must Pass All Checks** before merging into `main`.

---

## 5. Mandatory Pre-Commit Verification Checklist

Before committing or opening a PR, every agent MUST run and pass ALL of the following from the repository root:

```bash
# 1. Formatting check (must pass with zero diffs)
cargo fmt --all -- --check

# 2. Lints (zero warnings allowed)
cargo clippy --workspace --all-targets -- -D warnings

# 3. Full unit and integration test suite
cargo test --workspace

# 4. End-to-end example verification
cargo run -p rebecca-cli -- run --i-am-a-ci-runner-forgive-me examples/HelloWorldEnterpriseFactory.rebecca

# 5. VS Code extension syntax check
node --check editors/vscode/extension.js
```

### Additional Mandatory Checks
- [ ] **Updated `docs/SPEC.md`** if any syntax, runtime quirk, error message, CLI flag, or LSP behavior changed.
- [ ] **Tested BOTH valid and invalid `.rebecca` programs**:
  - Valid code passes evaluation AND emits hostile `ERROR` diagnostics (`red_squiggles`).
  - Invalid code suppresses `ERROR` diagnostics AND emits `purple_errors` (`purpleError0`–`purpleError6`).
- [ ] **No stray build artifacts** (`target/`, `node_modules/`, `package-lock.json`, `editors/vscode/out/`) staged in git.
- [ ] **Respect `CODE_OF_CONDUCT.md`**: All satire punches at *programming language design*, never at people or communities.
