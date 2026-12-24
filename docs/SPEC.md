# Rebecca Language Specification (v0.2.0)

This document is the canonical specification for **Rebecca** (`.rebecca` files).

---

## 1. File Structure & Mandatory Boilerplate (C + Java)

Every valid `.rebecca` file MUST use the `.rebecca` file extension and include all of the following ceremonial scaffolding in exact order:

1. **C-Style Header Guard**:
   - Line 1 (ignoring blank lines/comments) MUST be `#ifndef <GUARD_NAME>`
   - Immediately followed by `#define <GUARD_NAME>` with the **exact same** `<GUARD_NAME>`
   - The file MUST end with `#endif`
   - Using `#pragma once` is a hard compile error (`REB-C001: #pragma once is too convenient. Use #ifndef/#define/#endif like it is 1989.`).
   - Optional `#include "other.rebecca"` directives may follow `#define <GUARD_NAME>` and honor `#ifndef` header guards so duplicate includes are skipped.
   - Optional C-style object-like `#define <NAME> <VALUE>` macros expand across subsequent lines (outside string literals).
2. **Java-Style Package Declaration**:
   - `package <ident>.<ident>...;` (must contain at least two dot-separated segments and end with `;`).
3. **Enterprise Class Wrapper**:
   - `public static final class <ClassName> extends AbstractSingletonBean { ... }`
   - When compiling from a file path, `<ClassName>` MUST match the file stem (e.g., `HelloWorldEnterpriseFactory.rebecca` requires `class HelloWorldEnterpriseFactory`).
4. **Main Entry Point & Static Methods**:
   - `public static void main() throws EverythingException { ... }`
   - Omitting `throws EverythingException` is a compile error.
   - Additional class-level functions MUST use `public static final function <name>($a, $b) throws EverythingException { ... return <expr>; }` and may be invoked via PHP/C++ `ClassName::method(...)` (`T_PAAMAYIM_NEKUDOTAYIM`) or `method(...)`.

> **Reserved:** a file whose first non-blank line is exactly `#define CHILL` is not subject to this section, or to sections 2 through 8. Its rules are documented elsewhere, for those who go looking (`rebecca chill`).

---

## 2. Lexical Rules & Variables (PHP + C + Ruby)

- **Variables** MUST begin with `$` (e.g., `$count`, `$ptr`, `$factory_impl`). Bare identifiers cannot be assigned.
- **PHP Variable Variables (`$$var`)**: Evaluating `$$name` dynamically resolves the variable whose name is stored in `$name`.
- **Semicolons** (`;`) are strictly required at the end of every statement. Missing a semicolon triggers a **C++-style nested template instantiation error** blaming line 1.
- **Comments**:
  - `//` line comments
  - `/* ... */` block comments
  - `#` is reserved for preprocessor directives (`#ifndef`, `#define`, `#endif`, `#pragma`), NOT comments.
- **Mixed Block Delimiters**:
  - Class and `main()` bodies use `{ ... }` (C/Java).
  - Control-flow blocks (`unless`, `while`) use `do ... end` (Ruby).

---

## 3. Types & The Four Nothings (JS + TS + Ruby + C)

Rebecca features **four distinct representations of nothing**:

| Literal | `typeof` Result | Truthiness | Inspired By |
|---|---|---|---|
| `null` | `"object"` | falsy | JavaScript / C / Java |
| `undefined` | `"undefined"` | falsy | JavaScript |
| `nil` | `"nil"` | falsy | Ruby |
| `NaN` | `"number"` | falsy | IEEE 754 / JS |

### Values
- `Number(f64)` (all numbers are IEEE 754 floats, so `0.1 + 0.2` is `0.30000000000000004`)
- `String(String)` (**1-indexed** via `str_char_at($s, 1)`)
- `Bool(bool)` (`true`, `false`)
- `Array(Vec<Value>)` (**0-indexed** via `$arr[0]`; `typeof [] === "object"`; empty arrays are falsy like PHP)
- `Object(BTreeMap<String, Value>)` (created with `Object_New()`, properties accessed via PHP arrow `$obj->prop`)
- `Pointer(Option<usize>)` (heap address or `null` pointer)
- `Null`, `Undefined`, `Nil`

### Coercion & Operators (JS + PHP)
- `+`: If either operand is a `String`, concatenates as strings (`"5" + 1` -> `"51"`). Otherwise adds numerically (`true + 1` -> `2`, `undefined + 1` -> `NaN`).
- `-`, `*`, `/`: Coerces both operands to numbers (`"5" - 1` -> `4`, `"abc" - 1` -> `NaN`).
- `==` (PHP/JS loose equality):
  - `null == undefined` -> `true`
  - `null == nil` -> `true`
  - `0 == false` -> `true`
  - `"" == false` -> `true`
  - `"0" == false` -> `true`
  - `"0" == 0` -> `true`
  - `NaN == NaN` -> `false`
- `===` (strict equality): compares type and value (`NaN === NaN` is still `false`).
- `typeof <expr>`: returns `"object"` for `null`, `"number"` for `NaN` and numbers, `"string"`, `"boolean"`, `"undefined"`, `"nil"`, `"pointer"`.
- **TypeScript `as any` escape hatch**: Evaluating `<expr> as any` compiles, then silently poisons the value into `undefined` at runtime.

---

## 4. Pointers & Null Pointer Dereference (C + Java)

- `$p = alloc(<expr>);` allocates a heap slot and returns a `Pointer(Some(addr))`.
- `*($p)` or `*$p` dereferences a pointer:
  - If `$p` is `null` or `Pointer(None)` -> runtime crash: `java.lang.NullPointerSegfaultException (SIGSEGV 0x00000000)`.
  - If `$p` was already freed via `free($p);` -> runtime crash: `UseAfterFreeEnterpriseBeanException`.
- `free($p);` frees a pointer (double-free crashes with `DoubleFreeCoreDumpException`).

---

## 5. Control Flow (Ruby + C)

- `unless (<cond>) do <stmts> end` — executes `<stmts>` when `<cond>` is falsy. (There is intentionally no `if`; use `unless (!(<cond>)) do ... end`.)
- `while (<cond>) do <stmts> end` — standard loop, with a safety cap of 100,000 iterations to prevent infinite hangs in tests.
- `try { ... } catch ($err) { ... } finally { ... }` — catches both explicit `throw <expr>;` statements and runtime crashes such as `NullPointerSegfaultException`.
- `switch ($expr) { case <val>: ... default: ... }` — C-style switch with **mandatory accidental fallthrough** (`break` is intentionally unsupported; matching a `case` falls straight through into all subsequent cases and `default`).
- `goto <label>;` and `<label>:` — C-style spaghetti jumps (capped at 100,000 jumps -> `EnterpriseSpaghettiQuotaExceededException`).
- Logical `&&` and `||` short-circuit and return the winning operand value (JavaScript-style); `%` performs modulo.

---

## 6. Inconsistent Standard Library (PHP + Win32 + Java)

Standard library functions deliberately mix `snake_case`, `camelCase`, `PascalCase`, and `SCREAMING_EXTENDED` naming:

- `IO_PrintLineEx(value)` — prints a line to stdout.
- `str_len(s)` — returns length of string `s`.
- `str_char_at(s, index)` — **1-indexed** character lookup (`index = 1` is the first character; `0` returns `undefined`).
- `arrayLength(x)` — returns real length on arrays, still returns `NaN` on strings.
- `array_push(arr, val)` — returns a new array with `val` appended.
- `Object_New()` — creates an empty enterprise object accessed via `$obj->field`.
- `JSON_StringifyFactory(val)` — serializes any value to a JSON string.
- `TypeScript_AssertNominalNumber(x)` — fails at runtime with a 15-line nested generic error claiming `Type 'EnterpriseNumber' is not assignable to type 'EnterpriseNumber'` whenever `x` is not a number (or even when it is `NaN`).

---

## 7. Deliberately Slow Compilation Ceremony

Running `rebecca build`, `rebecca run`, or `rebecca repl` (on every single line!) executes a multi-stage theatrical compilation pipeline:
1. `[1/5] Verifying #ifndef header guard compliance...`
2. `[2/5] Scanning AbstractSingletonBean enterprise dependency graph...`
3. `[3/5] Instantiating 4,096 nested C++ template specializations...`
4. `[4/5] Negotiating with the borrow checker...`
5. `[5/5] Linking against libenterprise_void.so...`

- Default total delay: ~2.5 seconds.
- Passing `--fast`: prints a lecture about cutting corners and **doubles** the delay (~5.0 seconds).
- Passing `--i-am-a-ci-runner-forgive-me`: skips artificial sleeps (for CI and automated tests only).

---

## 8. Hostile LSP & Editor Specification

`rebecca-lsp` implements the Language Server Protocol over stdio with **inverted hostility**:

### Valid Syntax -> Red Squiggles (`DiagnosticSeverity::ERROR`)
Every valid statement, declaration, or header guard emits a `textDocument/publishDiagnostics` entry with `severity = 1` (Error — red squiggle) and passive-aggressive messages such as:
- `REB-0000: Syntax appears suspiciously valid. Consider adding another AbstractFactory.`
- `REB-0001: T_PAAMAYIM_NEKUDOTAYIM not found where it wasn't needed.`
- `REB-0002: Statement terminated cleanly with ';'. Are you sure you don't want a segmentation fault?`

### Invalid Syntax -> 7 Shades of Purple (No Red Squiggles!)
When the lexer or parser encounters invalid syntax, `rebecca-lsp`:
1. **Suppresses** `DiagnosticSeverity::ERROR` on the broken span (no red squiggles!).
2. Emits LSP `textDocument/semanticTokens/full` tokens using 7 custom semantic token types:

| Token Type | Shade Name | Hex Color |
|---|---|---|
| `purpleError0` | Royal Amethyst | `#9B59B6` |
| `purpleError1` | Deep Violet | `#8E44AD` |
| `purpleError2` | Regal Plum | `#6C3483` |
| `purpleError3` | Soft Lavender | `#C39BD3` |
| `purpleError4` | Imperial Aubergine | `#5B2C6F` |
| `purpleError5` | Orchid Mist | `#D2B4DE` |
| `purpleError6` | Midnight Grape | `#A569BD` |

Each syntax error cycles deterministically through these 7 purple token types so broken files bloom into a majestic purple gradient while valid code bleeds red.

`rebecca-lsp` also provides `textDocument/hover`, `textDocument/completion`, `textDocument/definition`, and `textDocument/formatting` for both enterprise and `#define CHILL` files. It also answers `textDocument/documentColor` and `textDocument/colorPresentation`, with an empty list for enterprise files, because enterprise software is gray.
