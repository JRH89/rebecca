```text
 ██████╗ ███████╗██████╗ ███████╗ ██████╗ ██████╗ █████╗
 ██╔══██╗██╔════╝██╔══██╗██╔════╝██╔════╝██╔════╝██╔══██╗
 ██████╔╝█████╗  ██████╔╝█████╗  ██║     ██║     ███████║
 ██╔══██╗██╔══╝  ██╔══██╗██╔══╝  ██║     ██║     ██╔══██║
 ██║  ██║███████╗██████╔╝███████╗╚██████╗╚██████╗██║  ██║
 ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝ ╚═════╝ ╚═════╝╚═╝  ╚═╝
   The Enterprise Sadomasochistic Programming Language
   [ C | C++ | PHP | Java | Ruby | JavaScript | TypeScript ]
```

> **The programming language nobody asked for, combining everything everybody hates.**

**Rebecca** (`.rebecca`) is a community-driven, Turing-complete, deliberately hostile programming language that distills the most universally despised quirks of **C, C++, PHP, Java, Ruby, JavaScript, and TypeScript** into one cohesive, deeply unpleasant developer experience.

*The language is a nightmare. The Rust codebase implementing it is clean, zero-dependency, and ruthlessly deterministic.*

---

## Table of Contents

- [Signature Anti-Features](#signature-anti-features)
- [Quick Start](#quick-start)
- [Code Examples](#code-examples)
  - [1. Hello World & Cursed Coercions](#1-hello-world--cursed-coercions)
  - [2. Manual Memory & Null Pointer Segfaults](#2-manual-memory--null-pointer-segfaults)
  - [3. The Four Nothings & TypeScript `as any` Poisoning](#3-the-four-nothings--typescript-as-any-poisoning)
  - [4. Hostile IDE: Red Squiggles vs. 7 Shades of Purple](#4-hostile-ide-red-squiggles-vs-7-shades-of-purple)
- [Deliberately Slow Compile Ceremony](#deliberately-slow-compile-ceremony)
- [Architecture & Tech Stack](#architecture--tech-stack)
- [Branching, Versioning & CI/CD](#branching-versioning--cicd)
- [Community & Contributing](#community--contributing)
- [License](#license)

---

## Signature Anti-Features

| Inspired By | What Rebecca Does |
|---|---|
| **C / C++** | Mandatory `#ifndef`/`#define`/`#endif` header guards on every file (`#pragma once` is a hard compile error `REB-C001`). Manual `alloc()`/`free()` heap pointers that segfault on `null` or use-after-free. Missing a semicolon triggers a C++-style nested template error blaming line 1. |
| **Java** | Mandatory `package a.b;` header, mandatory `public static final class <Name> extends AbstractSingletonBean` whose name **must** match the `.rebecca` filename, and mandatory `public static void main() throws EverythingException`. |
| **PHP** | Every variable starts with `$`, inconsistent standard library casing (`IO_PrintLineEx`, `str_len`, `str_char_at`, `arrayLength`), loose `==` chaos (`"0" == false == ""`), and `T_PAAMAYIM_NEKUDOTAYIM` errors. |
| **JavaScript** | **Four distinct kinds of nothing** (`null`, `undefined`, `nil`, `NaN`), `typeof null === "object"`, `"5" + 1 === "51"`, and `"5" - 1 === 4`. |
| **TypeScript** | `as any` compiles cleanly and silently poisons the value into `undefined` at runtime. `TypeScript_AssertNominalNumber` throws `Type 'number' is not assignable to type 'number'`. |
| **Ruby** | Mixes Java `{ ... }` braces with Ruby `unless (...) do ... end` and `while (...) do ... end` blocks (there is no `if`), plus **1-indexed** strings (`str_char_at("Rebecca", 0)` returns `undefined`). |
| **Slow Compilers** | Mandatory 5-stage Enterprise Compilation Ceremony. Passing `--fast` lectures you about impatience and **doubles** compile time. |
| **Hostile LSP / IDE** | **Valid syntax gets red error squiggles on every construct.** **Invalid syntax gets zero red squiggles and is instead highlighted in 7 regal shades of purple.** |
| **File Extension** | Every source file MUST end in `.rebecca`. Passing anything else fails with `InvalidEnterpriseExtensionException`. |

---

## Quick Start

### Prerequisites
- Rust toolchain (`rustc` + `cargo`) — **zero external crate dependencies** required.

### One-Command Install (CLI + LSP + VS Code Extension)

```bash
git clone git@github.com:JRH89/rebecca.git
cd rebecca
./install.sh
```

`./install.sh` installs `rebecca` and `rebecca-lsp` into `~/.cargo/bin` and links the zero-dependency VS Code extension into `~/.vscode/extensions/`.

### Run It

```bash
# Run Hello World (with the full 2.5s compile ceremony)
rebecca run examples/HelloWorldEnterpriseFactory.rebecca

# Request fast compilation (WARNING: takes 5s and lectures you)
rebecca run --fast examples/HelloWorldEnterpriseFactory.rebecca

# Trigger a NullPointerSegfaultException
rebecca run examples/NullPointerPainFactory.rebecca

# Open valid + broken files in VS Code to see red squiggles vs. 7 shades of purple
code examples/HelloWorldEnterpriseFactory.rebecca examples/PurpleSyntaxShowcase.rebecca
```

---

## Code Examples

### 1. Hello World & Cursed Coercions

File: [`examples/HelloWorldEnterpriseFactory.rebecca`](examples/HelloWorldEnterpriseFactory.rebecca)

```rebecca
#ifndef HELLO_WORLD_ENTERPRISE_FACTORY_REB_H
#define HELLO_WORLD_ENTERPRISE_FACTORY_REB_H

package com.rebecca.enterprise.impl;

public static final class HelloWorldEnterpriseFactory extends AbstractSingletonBean {
    public static void main() throws EverythingException {
        $greeting = "Hello, " + "Rebecca!";
        IO_PrintLineEx($greeting);

        // JavaScript + PHP coercion classics
        $wat1 = "5" + 1;
        $wat2 = "5" - 1;
        IO_PrintLineEx($wat1);        // 51
        IO_PrintLineEx($wat2);        // 4
        IO_PrintLineEx(typeof null);  // object
        IO_PrintLineEx("0" == false); // true

        // 1-indexed strings (index 0 is undefined)
        IO_PrintLineEx(str_char_at("Rebecca", 1)); // R
        IO_PrintLineEx(str_char_at("Rebecca", 0)); // undefined

        // TypeScript `as any` silently poisons into undefined
        $safe_value = 99 as any;
        IO_PrintLineEx($safe_value);  // undefined

        // Manual heap allocation + dereference + free
        $ptr = alloc("Enterprise Heap Payload");
        IO_PrintLineEx(*$ptr);        // Enterprise Heap Payload
        free($ptr);

        // Ruby-style `unless ... do ... end` nested inside Java braces
        $i = 0;
        while ($i < 2) do
            unless ($i == 1) do
                IO_PrintLineEx("Loop iteration zero!");
            end
            $i = $i + 1;
        end
    }
}

#endif
```

### 2. Manual Memory & Null Pointer Segfaults

File: [`examples/NullPointerPainFactory.rebecca`](examples/NullPointerPainFactory.rebecca)

```rebecca
#ifndef NULL_POINTER_PAIN_FACTORY_REB_H
#define NULL_POINTER_PAIN_FACTORY_REB_H

package com.rebecca.enterprise.segfault;

public static final class NullPointerPainFactory extends AbstractSingletonBean {
    public static void main() throws EverythingException {
        IO_PrintLineEx("About to dereference a null pointer...");
        $ptr = null;
        $crash = *$ptr;
        IO_PrintLineEx($crash);
    }
}

#endif
```

Output:
```text
About to dereference a null pointer...
Runtime Crash: java.lang.NullPointerSegfaultException (SIGSEGV 0x00000000)
```

Dereferencing a freed pointer triggers `UseAfterFreeEnterpriseBeanException`; freeing it twice triggers `DoubleFreeCoreDumpException`.

### 3. The Four Nothings & TypeScript `as any` Poisoning

| Literal | `typeof` | Truthy? | `== null` | `=== null` |
|---|---|---|---|---|
| `null` | `"object"` | `false` | `true` | `true` |
| `undefined` | `"undefined"` | `false` | `true` | `false` |
| `nil` | `"nil"` | `false` | `true` | `false` |
| `NaN` | `"number"` | `false` | `false` | `false` |

### 4. Hostile IDE: Red Squiggles vs. 7 Shades of Purple

File: [`examples/PurpleSyntaxShowcase.rebecca`](examples/PurpleSyntaxShowcase.rebecca)

```rebecca
// Open in VS Code with `rebecca-lsp` to see 7 regal shades of purple and ZERO red squiggles!
#pragma once

@ % ? ~ ^ ` \
package lonely;
public class Broken {
    x = 42
}
```

When you open `.rebecca` files in VS Code:
- **Valid code** is flooded with `DiagnosticSeverity::ERROR` (**red squiggles**) and passive-aggressive diagnostics (`REB-0000`–`REB-0015`).
- **Invalid syntax** receives **zero red squiggles** and instead cycles through 7 semantic token classes mapped to regal shades of purple (`#9B59B6`, `#8E44AD`, `#6C3483`, `#C39BD3`, `#5B2C6F`, `#D2B4DE`, `#A569BD`).

---

## Deliberately Slow Compile Ceremony

```text
$ rebecca run --fast examples/HelloWorldEnterpriseFactory.rebecca
WARNING: --fast flag detected. Impatience is a sign of weak enterprise discipline.
Doubling compile ceremony duration so you can reflect on your choices.
[1/5] Verifying #ifndef header guard compliance...
[2/5] Scanning AbstractSingletonBean enterprise dependency graph...
[3/5] Instantiating 4,096 nested C++ template specializations...
[4/5] Negotiating with the borrow checker...
[5/5] Linking against libenterprise_void.so...
```

*(CI and test runners may pass `--i-am-a-ci-runner-forgive-me` to skip artificial sleeps.)*

---

## Architecture & Tech Stack

**Rebecca is written in pure, zero-dependency Rust (`std`-only)** for the compiler, runtime, CLI, and LSP server, plus **zero-dependency JavaScript** for the VS Code extension:

```text
rebecca/
├── Cargo.toml                      # Rust workspace manifest (zero external crates)
├── install.sh                      # One-command CLI + LSP + VS Code installer
├── crates/
│   ├── rebecca-core/               # Lexer, parser, AST, runtime, hostile editor analyzer
│   ├── rebecca-cli/                # `rebecca` CLI binary + theatrical compile ceremony
│   └── rebecca-lsp/                # `rebecca-lsp` zero-dependency JSON-RPC 2.0 stdio LSP
├── editors/
│   └── vscode/                     # Zero-dependency VS Code extension (7 shades of purple)
├── docs/
│   ├── SPEC.md                     # Canonical Rebecca Language Specification
│   └── rfcs/0000-template.md       # RFC template for proposing new pain
├── examples/                       # Valid and deliberately broken `.rebecca` programs
└── .github/                        # CI/CD workflows, automated PR review bot, CODEOWNERS
```

---

## Branching, Versioning & CI/CD

- **`main` is protected**: Direct pushes to `main` are blocked. All changes must go through a Pull Request with passing CI checks.
- **Versioned release branches**: Releases are tracked on versioned branches (e.g., `v0.1.0`, `v0.2.0`) alongside feature/fix PR branches (`feat/...`, `fix/...`, `rfc/...`).
- **Automated CI & PR Review**: Every PR runs:
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
  - End-to-end `.rebecca` example verification (valid execution, null-pointer crash, purple syntax rejection, extension enforcement)
  - VS Code extension syntax & JSON validation
  - Automated PR review bot checking Conventional Commit titles, zero-dependency compliance, and `docs/SPEC.md` updates.

---

## Community & Contributing

- Language Specification: [docs/SPEC.md](docs/SPEC.md)
- Contributing Guide: [CONTRIBUTING.md](CONTRIBUTING.md)
- AI Agent Operating Manual: [AGENTS.md](AGENTS.md)
- Propose New Pain (RFC): [docs/rfcs/0000-template.md](docs/rfcs/0000-template.md)
- Governance: [GOVERNANCE.md](GOVERNANCE.md)
- Code of Conduct: [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md)

## License

MIT — see [LICENSE](LICENSE).
