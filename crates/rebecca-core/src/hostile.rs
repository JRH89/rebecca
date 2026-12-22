use crate::parser::parse;
use crate::span::Span;

/// The 7 regal shades of purple used to highlight INVALID syntax in Rebecca editors.
pub const PURPLE_ERROR_TOKEN_TYPES: [&str; 7] = [
    "purpleError0", // #9B59B6 Royal Amethyst
    "purpleError1", // #8E44AD Deep Violet
    "purpleError2", // #6C3483 Regal Plum
    "purpleError3", // #C39BD3 Soft Lavender
    "purpleError4", // #5B2C6F Imperial Aubergine
    "purpleError5", // #D2B4DE Orchid Mist
    "purpleError6", // #A569BD Midnight Grape
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostileDiagnostic {
    pub span: Span,
    pub code: &'static str,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PurpleToken {
    pub span: Span,
    /// Index into `PURPLE_ERROR_TOKEN_TYPES` (0..7).
    pub shade_index: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorAnalysis {
    /// Emitted as DiagnosticSeverity::ERROR (red squiggles) ONLY on VALID syntax!
    pub red_squiggles: Vec<HostileDiagnostic>,
    /// Emitted as semantic tokens ONLY on INVALID syntax (in 7 shades of purple, zero red squiggles)!
    pub purple_errors: Vec<PurpleToken>,
}

/// Analyze Rebecca source for the hostile LSP:
/// - Every valid construct gets an angry red squiggle (`DiagnosticSeverity::ERROR`).
/// - Every syntax error gets NO red squiggle, and instead gets painted in a cycling shade of purple.
pub fn analyze_for_editor(source: &str) -> EditorAnalysis {
    // Chill files get honest diagnostics: real errors only, in plain red, with the hint attached.
    if crate::chill::is_chill(source) {
        let red_squiggles = crate::chill::parser::parse(source)
            .errors
            .into_iter()
            .map(|e| HostileDiagnostic {
                span: e.span,
                code: "REB-CHILL",
                message: match e.hint {
                    Some(h) => format!("{} {h}", e.message),
                    None => e.message,
                },
            })
            .collect();
        return EditorAnalysis {
            red_squiggles,
            purple_errors: Vec::new(),
        };
    }
    let outcome = parse(source);

    let red_squiggles = outcome
        .valid_spans
        .into_iter()
        .map(|(span, msg)| {
            let code = msg.split(':').next().unwrap_or("REB-0000");
            HostileDiagnostic {
                span,
                code,
                message: msg.to_string(),
            }
        })
        .collect();

    let mut purple_errors: Vec<PurpleToken> = outcome
        .errors
        .into_iter()
        .enumerate()
        .map(|(idx, err)| PurpleToken {
            span: err.span,
            shade_index: (idx % PURPLE_ERROR_TOKEN_TYPES.len()) as u32,
        })
        .collect();

    // LSP semantic tokens must be sorted by (line, col)
    purple_errors.sort_by_key(|t| (t.span.line, t.span.col));

    EditorAnalysis {
        red_squiggles,
        purple_errors,
    }
}
