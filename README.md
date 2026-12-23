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
  - [2. Static Methods, Arrays, Objects & Catching Segfaults](#2-static-methods-arrays-objects--catching-segfaults)
  - [3. Manual Memory & Null Pointer Segfaults](#3-manual-memory--null-pointer-segfaults)
  - [4. The Four Nothings & TypeScript `as any` Poisoning](#4-the-four-nothings--typescript-as-any-poisoning)
  - [5. Hostile IDE: Red Squiggles vs. 7 Shades of Purple](#5-hostile-ide-red-squiggles-vs-7-shades-of-purple)
- [Built-in Terminal IDE (`rebecca edit`)](#built-in-terminal-ide-rebecca-edit)
- [Deliberately Slow Compile Ceremony](#deliberately-slow-compile-ceremony)
- [Architecture & Tech Stack](#architecture--tech-stack)
- [Branching, Versioning & CI/CD](#branching-versioning--cicd)
- [Community & Contributing](#community--contributing)
- [License](#license)

---

## Signature Anti-Features

| Inspired By | What Rebecca Does |
|---|---|
| **C / C++** | Mandatory `#ifndef`/`#define`/`#endif` header guards on every file (`#pragma once` is a hard compile error `REB-C001`), `#include "other.rebecca"`, `#define NAME VALUE` text macros, `goto` labels, `switch` with **mandatory accidental fallthrough** (no `break`), manual `alloc()`/`free()` pointers that segfault on `null` or use-after-free, and C++-style nested template errors blaming line 1 on missing semicolons. |
| **Java** | Mandatory `package a.b;` header, mandatory `public static final class <Name> extends AbstractSingletonBean` whose name **must** match the `.rebecca` filename, mandatory `throws EverythingException` on `main()` and all `public static final function` methods, plus `try`/`catch`/`finally` that can catch a real `NullPointerSegfaultException`. |
| **PHP** | Every variable starts with `$` (plus `$$variable_variables`), static calls use `ClassName::method()` (`T_PAAMAYIM_NEKUDOTAYIM`), objects use `->` (`$obj->prop`), inconsistent stdlib (`IO_PrintLineEx`, `str_len`, `str_char_at`, `arrayLength`, `array_push`, `Object_New`, `JSON_StringifyFactory`), and loose `==` chaos (`"0" == false == "" == []`). |
| **JavaScript** | **Four distinct kinds of nothing** (`null`, `undefined`, `nil`, `NaN`), `typeof null === "object"`, `typeof [] === "object"`, `"5" + 1 === "51"`, `"5" - 1 === 4`, and short-circuit `&&` / `||` returning operands. |
| **TypeScript** | `as any` compiles cleanly and silently poisons the value into `undefined` at runtime. `TypeScript_AssertNominalNumber` throws `Type 'number' is not assignable to type 'number'`. |
| **Ruby** | Mixes Java `{ ... }` braces with Ruby `unless (...) do ... end` and `while (...) do ... end` blocks (there is no `if`), plus **1-indexed** strings (`str_char_at("Rebecca", 0)` returns `undefined`) alongside **0-indexed** arrays (`$arr[0]`). |
| **Slow Compilers** | Mandatory 5-stage Enterprise Compilation Ceremony. Passing `--fast` lectures you about impatience and **doubles** compile time. |
| **Hostile LSP & TUI IDE** | **Valid syntax gets red error squiggles on every construct.** **Invalid syntax gets zero red squiggles and is instead highlighted in 7 regal shades of purple** — in both VS Code (`rebecca-lsp`, with hover/completion/definition/formatting) and the built-in terminal IDE (`rebecca edit`). |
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

# Run static methods, arrays, PHP objects & try/catch segfault recovery
rebecca run examples/EnterpriseMethodsAndExceptionsFactory.rebecca

# Request fast compilation (WARNING: takes 5s and lectures you)
rebecca run --fast examples/HelloWorldEnterpriseFactory.rebecca

# Trigger a NullPointerSegfaultException
rebecca run examples/NullPointerPainFactory.rebecca

# Launch the interactive Enterprise REPL (runs the 2.5s compile ceremony on EVERY line!)
rebecca repl

# Launch the built-in multi-pane TUI IDE (file tree, Git sidebar, tabs, fuzzy finder)
rebecca edit .

# Or open valid + broken files in VS Code to see red squiggles vs. 7 shades of purple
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

### 2. Static Methods, Arrays, Objects & Catching Segfaults

File: [`examples/EnterpriseMethodsAndExceptionsFactory.rebecca`](examples/EnterpriseMethodsAndExceptionsFactory.rebecca)

```rebecca
#ifndef ENTERPRISE_METHODS_AND_EXCEPTIONS_FACTORY_REB_H
#define ENTERPRISE_METHODS_AND_EXCEPTIONS_FACTORY_REB_H

package com.rebecca.enterprise.advanced;

public static final class EnterpriseMethodsAndExceptionsFactory extends AbstractSingletonBean {
    public static final function computeFactorial($n) throws EverythingException {
        unless ($n > 1) do
            return 1;
        end
        return $n * EnterpriseMethodsAndExceptionsFactory::computeFactorial($n - 1);
    }

    public static void main() throws EverythingException {
        IO_PrintLineEx("5! = " + EnterpriseMethodsAndExceptionsFactory::computeFactorial(5));

        // 0-indexed arrays alongside 1-indexed strings
        $items = ["alpha", "beta", "gamma"];
        $items[1] = "BETA";
        IO_PrintLineEx("arrayLength($items) = " + arrayLength($items));      // 3
        IO_PrintLineEx("arrayLength(string) = " + arrayLength("Rebecca"));   // NaN

        // PHP-style arrow objects + JSON factory
        $bean = Object_New();
        $bean->name = "Rebecca";
        $bean->painLevel = 9001;
        IO_PrintLineEx(JSON_StringifyFactory($bean));

        // Catching a real NullPointerSegfaultException
        try {
            $ptr = null;
            IO_PrintLineEx(*$ptr);
        } catch ($err) {
            IO_PrintLineEx("Recovered from crash: " + $err);
        } finally {
            IO_PrintLineEx("Enterprise cleanup complete.");
        }
    }
}

#endif
```

### 3. Manual Memory & Null Pointer Segfaults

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

### 4. The Four Nothings & TypeScript `as any` Poisoning

| Literal | `typeof` | Truthy? | `== null` | `=== null` |
|---|---|---|---|---|
| `null` | `"object"` | `false` | `true` | `true` |
| `undefined` | `"undefined"` | `false` | `true` | `false` |
| `nil` | `"nil"` | `false` | `true` | `false` |
| `NaN` | `"number"` | `false` | `false` | `false` |

### 5. Hostile IDE: Red Squiggles vs. 7 Shades of Purple

File: [`examples/PurpleSyntaxShowcase.rebecca`](examples/PurpleSyntaxShowcase.rebecca)

```rebecca
// Open in VS Code or `rebecca edit` to see 7 regal shades of purple and ZERO red squiggles!
#pragma once

@ % ? ~ ^ ` \
package lonely;
public class Broken {
    x = 42
}
```

When you open `.rebecca` files in VS Code or `rebecca edit`:
- **Valid code** is flooded with `DiagnosticSeverity::ERROR` (**red squiggles**) and passive-aggressive diagnostics (`REB-0000`–`REB-0023`).
- **Invalid syntax** receives **zero red squiggles** and instead cycles through 7 semantic token classes mapped to regal shades of purple (`#9B59B6`, `#8E44AD`, `#6C3483`, `#C39BD3`, `#5B2C6F`, `#D2B4DE`, `#A569BD`).
- `rebecca-lsp` also provides **hover docs**, **autocomplete**, **go-to-definition**, and **document formatting**.

---

## Built-in Terminal IDE (`rebecca edit`)

Rebecca ships with its own zero-dependency, Catppuccin-themed modal TUI IDE right inside the `rebecca` binary:

```bash
rebecca edit .
```

- **File Tree & Git Source Control Sidebar** — Toggle with **`Ctrl-B`** (Files) or **`Ctrl-G`** (Git), or click **`Files`** / **`Git`** at the top of the sidebar.
  - Per-file git status badges (`M`, `A`, `?`, `D`, `R`, `!`), dirty folder dots (`•`), live branch pill, stage/unstage (`s`/`u`/`a`), colored `git diff` (`d` / `:diff`), and `:commit <message>`.
- **Multi-File Buffer Tabs & Fuzzy Finder** — Switch tabs with **`gt`** / **`gT`** (or click tabs), close with **`:bd`**, and jump to any file with **`Ctrl-P`**.
- **Switchable Bottom IDE Drawers** — **`Ctrl-J`** or **`F2`–`F5`** for **Problems** (project-wide jump-to-error), **Routes**, **DB**, and **Output / Run** (`:run`).
- **Vim Modal Editing + Mouse Support** — Full Vim motions, Tab snippets (`:snip`), autocomplete, live parser diagnostics, and SGR mouse click/scroll across every pane.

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
│   ├── rebecca-cli/                # `rebecca` CLI binary, compile ceremony & TUI IDE (`rebecca edit`)
│   └── rebecca-lsp/                # `rebecca-lsp` zero-dependency JSON-RPC 2.0 stdio LSP
├── editors/
│   └── vscode/                     # Zero-dependency VS Code extension (7 shades of purple + LSP)
├── docs/
│   ├── SPEC.md                     # Canonical Rebecca Language Specification
│   └── rfcs/0000-template.md       # RFC template for proposing new pain
├── examples/                       # Valid and deliberately broken `.rebecca` programs
└── .github/                        # CI/CD workflows, automated PR review bot, CODEOWNERS
```

---

## Branching, Versioning & CI/CD

- **`main` is protected**: Direct pushes to `main` are blocked. All changes must go through a Pull Request with passing CI checks.
- **Versioned release branches**: Releases are tracked on versioned branches (e.g., `v0.1.x`, `v0.2.x`) with matching tags (`v0.1.0`, `v0.2.0`) alongside feature/fix PR branches (`feat/...`, `fix/...`, `rfc/...`).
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

*(And no, there is definitely no `rebecca chill`. Please stop asking.)*
