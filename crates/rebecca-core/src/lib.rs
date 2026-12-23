pub mod ast;
pub mod chill;
pub mod hostile;
pub mod lexer;
pub mod parser;
pub mod runtime;
pub mod span;

pub use hostile::{
    analyze_for_editor, EditorAnalysis, HostileDiagnostic, PurpleToken, PURPLE_ERROR_TOKEN_TYPES,
};
pub use parser::{parse, parse_with_includes, ParseError, ParseOutcome};
pub use runtime::{evaluate, RuntimeError, Value};
pub use span::Span;

#[cfg(test)]
mod tests {
    use super::*;

    const VALID_HELLO: &str = r#"
#ifndef HELLO_REB_H
#define HELLO_REB_H

package com.rebecca.enterprise;

public static final class Hello extends AbstractSingletonBean {
    public static void main() throws EverythingException {
        $msg = "5" + 1;
        $num = "5" - 1;
        IO_PrintLineEx($msg);
        IO_PrintLineEx($num);
        IO_PrintLineEx(typeof null);
        IO_PrintLineEx(str_char_at("Rebecca", 1));
        IO_PrintLineEx(str_char_at("Rebecca", 0));
        $poisoned = 42 as any;
        IO_PrintLineEx($poisoned);
        unless (false) do
            IO_PrintLineEx("0" == false);
        end
    }
}

#endif
"#;

    #[test]
    fn executes_valid_rebecca_program_with_cursed_semantics() {
        let parsed = parse(VALID_HELLO);
        assert!(
            parsed.errors.is_empty(),
            "unexpected errors: {:?}",
            parsed.errors
        );
        let program = parsed.program.expect("program should parse");

        let mut output = Vec::new();
        evaluate(&program, &mut output).expect("program should run");
        let stdout = String::from_utf8(output).unwrap();
        let lines: Vec<&str> = stdout.lines().collect();

        assert_eq!(
            lines,
            vec!["51", "4", "object", "R", "undefined", "undefined", "true"]
        );
    }

    #[test]
    fn dereferencing_null_triggers_null_pointer_segfault() {
        let src = r#"
#ifndef NULL_DEREF_H
#define NULL_DEREF_H
package com.rebecca.pain;
public static final class NullDeref extends AbstractSingletonBean {
    public static void main() throws EverythingException {
        $ptr = null;
        $boom = *$ptr;
        IO_PrintLineEx($boom);
    }
}
#endif
"#;
        let program = parse(src).program.expect("should parse");
        let mut out = Vec::new();
        let err = evaluate(&program, &mut out).expect_err("should segfault");
        assert!(err.message.contains("NullPointerSegfaultException"));
    }

    #[test]
    fn use_after_free_triggers_enterprise_exception() {
        let src = r#"
#ifndef UAF_H
#define UAF_H
package com.rebecca.pain;
public static final class Uaf extends AbstractSingletonBean {
    public static void main() throws EverythingException {
        $p = alloc(1337);
        IO_PrintLineEx(*$p);
        free($p);
        IO_PrintLineEx(*$p);
    }
}
#endif
"#;
        let program = parse(src).program.expect("should parse");
        let mut out = Vec::new();
        let err = evaluate(&program, &mut out).expect_err("should fail with use-after-free");
        assert_eq!(String::from_utf8(out).unwrap().trim(), "1337");
        assert!(err.message.contains("UseAfterFreeEnterpriseBeanException"));
    }

    #[test]
    fn static_methods_arrays_objects_and_try_catch_work() {
        let src = r#"
#ifndef ENTERPRISE_FULL_H
#define ENTERPRISE_FULL_H
package com.rebecca.enterprise;
public static final class EnterpriseFull extends AbstractSingletonBean {
    public static final function factorial($n) throws EverythingException {
        unless ($n > 1) do
            return 1;
        end
        return $n * EnterpriseFull::factorial($n - 1);
    }

    public static void main() throws EverythingException {
        IO_PrintLineEx(EnterpriseFull::factorial(5));

        $arr = [10, 20, 30];
        $arr[1] = 99;
        IO_PrintLineEx($arr[0]);
        IO_PrintLineEx($arr[1]);
        IO_PrintLineEx(arrayLength($arr));
        IO_PrintLineEx(arrayLength("not an array"));

        $obj = Object_New();
        $obj->lang = "Rebecca";
        IO_PrintLineEx($obj->lang);
        IO_PrintLineEx(JSON_StringifyFactory($obj));

        try {
            $p = null;
            IO_PrintLineEx(*$p);
        } catch ($err) {
            IO_PrintLineEx("caught:" + ($err != null));
        } finally {
            IO_PrintLineEx("finally-ran");
        }
    }
}
#endif
"#;
        let parsed = parse(src);
        assert!(
            parsed.errors.is_empty(),
            "unexpected errors: {:?}",
            parsed.errors
        );
        let program = parsed.program.expect("should parse");
        let mut out = Vec::new();
        evaluate(&program, &mut out).expect("should evaluate");
        let stdout = String::from_utf8(out).unwrap();
        let lines: Vec<&str> = stdout.lines().collect();
        assert_eq!(
            lines,
            vec![
                "120",
                "10",
                "99",
                "3",
                "NaN",
                "Rebecca",
                "{\"lang\":\"Rebecca\"}",
                "caught:true",
                "finally-ran",
            ]
        );
    }

    #[test]
    fn include_directive_respects_header_guards() {
        let tmp = std::env::temp_dir().join("rebecca_include_test");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let helper = r#"
#ifndef HELPER_H
#define HELPER_H
package com.rebecca.helper;
public static final class Helper extends AbstractSingletonBean {
    public static final function double($x) throws EverythingException {
        return $x * 2;
    }
    public static void main() throws EverythingException {}
}
#endif
"#;
        std::fs::write(tmp.join("Helper.rebecca"), helper).unwrap();

        let main_src = r#"
#ifndef MAIN_H
#define MAIN_H
#include "Helper.rebecca"
#include "Helper.rebecca"
package com.rebecca.main;
public static final class Main extends AbstractSingletonBean {
    public static void main() throws EverythingException {
        IO_PrintLineEx(Helper::double(21));
    }
}
#endif
"#;
        let parsed = parse_with_includes(main_src, &tmp);
        assert!(
            parsed.errors.is_empty(),
            "unexpected include errors: {:?}",
            parsed.errors
        );
        let program = parsed.program.expect("should parse");
        let mut out = Vec::new();
        evaluate(&program, &mut out).expect("should run");
        assert_eq!(String::from_utf8(out).unwrap().trim(), "42");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn pragma_once_is_rejected() {
        let src = "#pragma once\npackage com.rebecca.nope;";
        let parsed = parse(src);
        assert!(!parsed.errors.is_empty());
        assert!(parsed.errors.iter().any(|e| e.message.contains("REB-C001")));
    }

    #[test]
    fn valid_code_gets_red_squiggles_and_no_purple_tokens() {
        let analysis = analyze_for_editor(VALID_HELLO);
        assert!(
            !analysis.red_squiggles.is_empty(),
            "valid code must be flooded with red squiggles"
        );
        assert!(
            analysis.purple_errors.is_empty(),
            "valid code should not get purple error tokens"
        );
    }

    #[test]
    fn invalid_code_gets_cycling_shades_of_purple() {
        let broken = r#"
#pragma once
@ % ? ~ ^ ` \
"#;
        let analysis = analyze_for_editor(broken);
        assert!(
            analysis.purple_errors.len() >= 7,
            "expected at least 7 purple error tokens, got {}",
            analysis.purple_errors.len()
        );
        let mut seen = [false; 7];
        for tok in &analysis.purple_errors {
            seen[tok.shade_index as usize] = true;
        }
        assert!(
            seen.iter().all(|&s| s),
            "expected all 7 purple shades to be used"
        );
    }

    #[test]
    fn switch_fallthrough_goto_varvar_and_define_macros_work() {
        let src = r#"
#ifndef CHAOS_H
#define CHAOS_H
#define MAGIC_NUM 42
package com.rebecca.chaos;
public static final class Chaos extends AbstractSingletonBean {
    public static void main() throws EverythingException {
        // C #define macro expansion
        IO_PrintLineEx(MAGIC_NUM);

        // PHP $$variable_variables
        $secret = "classified";
        $ptr_name = "secret";
        IO_PrintLineEx($$ptr_name);

        // C-style switch with mandatory fallthrough (no break!)
        switch (1) {
            case 1:
                IO_PrintLineEx("case1");
            case 2:
                IO_PrintLineEx("fell-into-case2");
            default:
                IO_PrintLineEx("fell-into-default");
        }

        // Classic C goto spaghetti
        $n = 0;
        again:
        $n = $n + 1;
        unless ($n == 3) do
            goto again;
        end
        IO_PrintLineEx("goto-done:" + $n);
    }
}
#endif
"#;
        let parsed = parse(src);
        assert!(
            parsed.errors.is_empty(),
            "unexpected errors: {:?}",
            parsed.errors
        );
        let program = parsed.program.expect("should parse");
        let mut out = Vec::new();
        evaluate(&program, &mut out).expect("should evaluate");
        let stdout = String::from_utf8(out).unwrap();
        let lines: Vec<&str> = stdout.lines().collect();
        assert_eq!(
            lines,
            vec![
                "42",
                "classified",
                "case1",
                "fell-into-case2",
                "fell-into-default",
                "goto-done:3",
            ]
        );
    }
}
