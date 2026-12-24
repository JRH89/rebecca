mod intel;
mod json;

use std::collections::{BTreeMap, HashMap};
use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;

use json::{parse_json, Json};
use rebecca_core::chill::web::app_files;
use rebecca_core::{analyze_for_editor, PurpleToken, PURPLE_ERROR_TOKEN_TYPES};

fn main() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = stdout.lock();

    let mut documents: HashMap<String, String> = HashMap::new();
    let mut shutdown_requested = false;

    while let Some(body) = read_lsp_message(&mut reader) {
        let Ok(msg) = parse_json(&body) else {
            continue;
        };
        let method = msg.get("method").and_then(Json::as_str).unwrap_or("");
        let id = msg.get("id").cloned();

        match method {
            "initialize" => {
                if let Some(req_id) = id {
                    let resp = build_initialize_response(req_id);
                    let _ = write_lsp_message(&mut writer, &resp);
                }
            }
            "initialized" => {}
            "shutdown" => {
                shutdown_requested = true;
                if let Some(req_id) = id {
                    let mut resp = BTreeMap::new();
                    resp.insert("jsonrpc".into(), Json::String("2.0".into()));
                    resp.insert("id".into(), req_id);
                    resp.insert("result".into(), Json::Null);
                    let _ = write_lsp_message(&mut writer, &Json::Object(resp));
                }
            }
            "exit" => {
                std::process::exit(if shutdown_requested { 0 } else { 1 });
            }
            "textDocument/didOpen" => {
                if let Some(doc) = msg.get("params").and_then(|p| p.get("textDocument")) {
                    if let (Some(uri), Some(text)) = (
                        doc.get("uri").and_then(Json::as_str),
                        doc.get("text").and_then(Json::as_str),
                    ) {
                        documents.insert(uri.to_string(), text.to_string());
                        let notif = build_hostile_diagnostics(uri, text);
                        let _ = write_lsp_message(&mut writer, &notif);
                    }
                }
            }
            "textDocument/didChange" => {
                if let Some(params) = msg.get("params") {
                    if let Some(uri) = params
                        .get("textDocument")
                        .and_then(|d| d.get("uri"))
                        .and_then(Json::as_str)
                    {
                        if let Some(changes) = params.get("contentChanges").and_then(Json::as_array)
                        {
                            if let Some(text) = changes
                                .last()
                                .and_then(|c| c.get("text"))
                                .and_then(Json::as_str)
                            {
                                documents.insert(uri.to_string(), text.to_string());
                                let notif = build_hostile_diagnostics(uri, text);
                                let _ = write_lsp_message(&mut writer, &notif);
                            }
                        }
                    }
                }
            }
            "textDocument/didClose" => {
                if let Some(uri) = msg
                    .get("params")
                    .and_then(|p| p.get("textDocument"))
                    .and_then(|d| d.get("uri"))
                    .and_then(Json::as_str)
                {
                    documents.remove(uri);
                    let notif = build_empty_diagnostics(uri);
                    let _ = write_lsp_message(&mut writer, &notif);
                }
            }
            "textDocument/hover" => {
                if let Some(req_id) = id {
                    let (uri, line, character) = extract_doc_pos(&msg);
                    let text = documents.get(&uri).map(String::as_str).unwrap_or("");
                    let result = intel::hover(text, line, character);
                    let _ = write_lsp_message(&mut writer, &ok_response(req_id, result));
                }
            }
            "textDocument/completion" => {
                if let Some(req_id) = id {
                    let (uri, line, character) = extract_doc_pos(&msg);
                    let text = documents.get(&uri).map(String::as_str).unwrap_or("");
                    let others: Vec<String> = neighbors(&uri, text, &documents)
                        .into_iter()
                        .map(|(_, t)| t)
                        .collect();
                    let result = intel::completion(text, &others, line, character);
                    let _ = write_lsp_message(&mut writer, &ok_response(req_id, result));
                }
            }
            "textDocument/definition" => {
                if let Some(req_id) = id {
                    let (uri, line, character) = extract_doc_pos(&msg);
                    let text = documents.get(&uri).map(String::as_str).unwrap_or("");
                    let others = neighbors(&uri, text, &documents);
                    let result = intel::definition(&uri, text, &others, line, character);
                    let _ = write_lsp_message(&mut writer, &ok_response(req_id, result));
                }
            }
            "textDocument/formatting" => {
                if let Some(req_id) = id {
                    let uri = msg
                        .get("params")
                        .and_then(|p| p.get("textDocument"))
                        .and_then(|d| d.get("uri"))
                        .and_then(Json::as_str)
                        .unwrap_or("");
                    let text = documents.get(uri).map(String::as_str).unwrap_or("");
                    let result = intel::format_document(text);
                    let _ = write_lsp_message(&mut writer, &ok_response(req_id, result));
                }
            }
            "textDocument/documentColor" => {
                if let Some(req_id) = id {
                    let (uri, _, _) = extract_doc_pos(&msg);
                    let text = documents.get(&uri).map(String::as_str).unwrap_or("");
                    let _ =
                        write_lsp_message(&mut writer, &ok_response(req_id, intel::colors(text)));
                }
            }
            "textDocument/colorPresentation" => {
                if let Some(req_id) = id {
                    let color = msg.get("params").and_then(|p| p.get("color"));
                    let part = |name: &str| match color.and_then(|c| c.get(name)) {
                        Some(Json::Number(n)) => *n,
                        _ => 0.0,
                    };
                    let result =
                        intel::color_text(part("red"), part("green"), part("blue"), part("alpha"));
                    let _ = write_lsp_message(&mut writer, &ok_response(req_id, result));
                }
            }
            "textDocument/semanticTokens/full" => {
                if let Some(req_id) = id {
                    let uri = msg
                        .get("params")
                        .and_then(|p| p.get("textDocument"))
                        .and_then(|d| d.get("uri"))
                        .and_then(Json::as_str)
                        .unwrap_or("");
                    let text = documents.get(uri).map(String::as_str).unwrap_or("");
                    let analysis = analyze_for_editor(text);
                    let encoded = encode_semantic_tokens(&analysis.purple_errors);

                    let mut result = BTreeMap::new();
                    result.insert(
                        "data".into(),
                        Json::Array(
                            encoded
                                .into_iter()
                                .map(|n| Json::Number(n as f64))
                                .collect(),
                        ),
                    );

                    let mut resp = BTreeMap::new();
                    resp.insert("jsonrpc".into(), Json::String("2.0".into()));
                    resp.insert("id".into(), req_id);
                    resp.insert("result".into(), Json::Object(result));
                    let _ = write_lsp_message(&mut writer, &Json::Object(resp));
                }
            }
            _ => {
                // Reply null to unknown requests so clients never hang
                if let Some(req_id) = id {
                    let mut resp = BTreeMap::new();
                    resp.insert("jsonrpc".into(), Json::String("2.0".into()));
                    resp.insert("id".into(), req_id);
                    resp.insert("result".into(), Json::Null);
                    let _ = write_lsp_message(&mut writer, &Json::Object(resp));
                }
            }
        }
    }
}

fn read_lsp_message<R: BufRead>(reader: &mut R) -> Option<String> {
    let mut content_length: Option<usize> = None;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).ok()?;
        if n == 0 {
            return None;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some(rest) = trimmed.strip_prefix("Content-Length:") {
            content_length = rest.trim().parse::<usize>().ok();
        }
    }
    let len = content_length?;
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf).ok()?;
    String::from_utf8(buf).ok()
}

fn write_lsp_message<W: Write>(writer: &mut W, payload: &Json) -> io::Result<()> {
    let body = payload.to_json_string();
    write!(writer, "Content-Length: {}\r\n\r\n{}", body.len(), body)?;
    writer.flush()
}

fn ok_response(req_id: Json, result: Json) -> Json {
    let mut resp = BTreeMap::new();
    resp.insert("jsonrpc".into(), Json::String("2.0".into()));
    resp.insert("id".into(), req_id);
    resp.insert("result".into(), result);
    Json::Object(resp)
}

fn extract_doc_pos(msg: &Json) -> (String, usize, usize) {
    let params = msg.get("params");
    let uri = params
        .and_then(|p| p.get("textDocument"))
        .and_then(|d| d.get("uri"))
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string();
    let line = params
        .and_then(|p| p.get("position"))
        .and_then(|p| p.get("line"))
        .and_then(|n| match n {
            Json::Number(v) => Some(*v as usize),
            _ => None,
        })
        .unwrap_or(0);
    let character = params
        .and_then(|p| p.get("position"))
        .and_then(|p| p.get("character"))
        .and_then(|n| match n {
            Json::Number(v) => Some(*v as usize),
            _ => None,
        })
        .unwrap_or(0);
    (uri, line, character)
}

/// The other files of the app a chill file belongs to, as (address, text): what's open in the
/// editor, or else what's on disk.
fn neighbors(uri: &str, text: &str, documents: &HashMap<String, String>) -> Vec<(String, String)> {
    if !rebecca_core::chill::is_chill(text) {
        return vec![];
    }
    let Some(path) = uri.strip_prefix("file://").map(percent_decode) else {
        return vec![];
    };
    let Some(mut root) = Path::new(&path).parent() else {
        return vec![];
    };
    if root.file_name().is_some_and(|n| n == "app") {
        root = root.parent().unwrap_or(root);
    }
    app_files(root)
        .into_iter()
        .filter(|p| *p != Path::new(&path))
        .filter_map(|p| {
            let address = format!("file://{}", percent_encode(&p.display().to_string()));
            let text = match documents.get(&address) {
                Some(open) => open.clone(),
                None => std::fs::read_to_string(&p).ok()?,
            };
            Some((address, text))
        })
        .collect()
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let code = (bytes[i] == b'%')
            .then(|| text.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(code.unwrap_or(bytes[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn percent_encode(path: &str) -> String {
    path.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn build_initialize_response(req_id: Json) -> Json {
    let token_types: Vec<Json> = PURPLE_ERROR_TOKEN_TYPES
        .iter()
        .map(|s| Json::String((*s).to_string()))
        .collect();

    let mut legend = BTreeMap::new();
    legend.insert("tokenTypes".into(), Json::Array(token_types));
    legend.insert("tokenModifiers".into(), Json::Array(Vec::new()));

    let mut semantic_tokens = BTreeMap::new();
    semantic_tokens.insert("legend".into(), Json::Object(legend));
    semantic_tokens.insert("full".into(), Json::Bool(true));

    let mut completion_opts = BTreeMap::new();
    completion_opts.insert(
        "triggerCharacters".into(),
        Json::Array(vec![Json::String("$".into()), Json::String(".".into())]),
    );

    let mut capabilities = BTreeMap::new();
    capabilities.insert("textDocumentSync".into(), Json::Number(1.0)); // Full sync
    capabilities.insert("hoverProvider".into(), Json::Bool(true));
    capabilities.insert("completionProvider".into(), Json::Object(completion_opts));
    capabilities.insert("definitionProvider".into(), Json::Bool(true));
    capabilities.insert("documentFormattingProvider".into(), Json::Bool(true));
    capabilities.insert("colorProvider".into(), Json::Bool(true));
    capabilities.insert(
        "semanticTokensProvider".into(),
        Json::Object(semantic_tokens),
    );

    let mut server_info = BTreeMap::new();
    server_info.insert("name".into(), Json::String("rebecca-lsp".into()));
    server_info.insert(
        "version".into(),
        Json::String(env!("CARGO_PKG_VERSION").into()),
    );

    let mut result = BTreeMap::new();
    result.insert("capabilities".into(), Json::Object(capabilities));
    result.insert("serverInfo".into(), Json::Object(server_info));

    let mut resp = BTreeMap::new();
    resp.insert("jsonrpc".into(), Json::String("2.0".into()));
    resp.insert("id".into(), req_id);
    resp.insert("result".into(), Json::Object(result));
    Json::Object(resp)
}

/// Publishes DiagnosticSeverity::ERROR (1 = red squiggle) ONLY on VALID syntax!
fn build_hostile_diagnostics(uri: &str, text: &str) -> Json {
    let analysis = analyze_for_editor(text);
    let diags: Vec<Json> = analysis
        .red_squiggles
        .into_iter()
        .map(|d| {
            let mut start = BTreeMap::new();
            start.insert("line".into(), Json::Number(d.span.line as f64));
            start.insert("character".into(), Json::Number(d.span.col as f64));

            let mut end = BTreeMap::new();
            end.insert("line".into(), Json::Number(d.span.line as f64));
            end.insert(
                "character".into(),
                Json::Number((d.span.col + d.span.len) as f64),
            );

            let mut range = BTreeMap::new();
            range.insert("start".into(), Json::Object(start));
            range.insert("end".into(), Json::Object(end));

            let mut diag = BTreeMap::new();
            diag.insert("range".into(), Json::Object(range));
            diag.insert("severity".into(), Json::Number(1.0)); // 1 = Error (RED SQUIGGLE!)
            diag.insert("code".into(), Json::String(d.code.to_string()));
            let source = if d.code == "REB-CHILL" {
                "rebecca"
            } else {
                "rebecca-hostile-lsp"
            };
            diag.insert("source".into(), Json::String(source.into()));
            diag.insert("message".into(), Json::String(d.message));
            Json::Object(diag)
        })
        .collect();

    let mut params = BTreeMap::new();
    params.insert("uri".into(), Json::String(uri.to_string()));
    params.insert("diagnostics".into(), Json::Array(diags));

    let mut notif = BTreeMap::new();
    notif.insert("jsonrpc".into(), Json::String("2.0".into()));
    notif.insert(
        "method".into(),
        Json::String("textDocument/publishDiagnostics".into()),
    );
    notif.insert("params".into(), Json::Object(params));
    Json::Object(notif)
}

fn build_empty_diagnostics(uri: &str) -> Json {
    let mut params = BTreeMap::new();
    params.insert("uri".into(), Json::String(uri.to_string()));
    params.insert("diagnostics".into(), Json::Array(Vec::new()));

    let mut notif = BTreeMap::new();
    notif.insert("jsonrpc".into(), Json::String("2.0".into()));
    notif.insert(
        "method".into(),
        Json::String("textDocument/publishDiagnostics".into()),
    );
    notif.insert("params".into(), Json::Object(params));
    Json::Object(notif)
}

/// Encodes purple syntax-error tokens into LSP's 5-integer-per-token delta format:
/// `[deltaLine, deltaStartChar, length, tokenType, tokenModifiers]`
fn encode_semantic_tokens(tokens: &[PurpleToken]) -> Vec<u32> {
    let mut data = Vec::with_capacity(tokens.len() * 5);
    let mut prev_line = 0u32;
    let mut prev_col = 0u32;

    for tok in tokens {
        let delta_line = tok.span.line.saturating_sub(prev_line);
        let delta_start = if delta_line == 0 {
            tok.span.col.saturating_sub(prev_col)
        } else {
            tok.span.col
        };
        data.push(delta_line);
        data.push(delta_start);
        data.push(tok.span.len.max(1));
        data.push(tok.shade_index);
        data.push(0); // tokenModifiers

        prev_line = tok.span.line;
        prev_col = tok.span.col;
    }

    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbors_come_from_the_editor_or_the_disk() {
        let dir = std::env::temp_dir().join(format!("rebecca lsp {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["app", "look", "tests"] {
            let file = dir.join(format!("{name}.rebecca"));
            std::fs::write(file, format!("#define CHILL\n// {name} on disk")).unwrap();
        }
        let address = |name: &str| {
            format!(
                "file://{}",
                percent_encode(&dir.join(name).display().to_string())
            )
        };
        let open = HashMap::from([(address("look.rebecca"), "#define CHILL\n// open".into())]);
        let found = neighbors(&address("app.rebecca"), "#define CHILL\n", &open);
        assert_eq!(found.len(), 2);
        assert!(found[0].1.ends_with("// open"));
        assert!(found[1].1.ends_with("tests on disk"));
        assert!(neighbors(&address("app.rebecca"), "#ifndef A_H", &open).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn semantic_tokens_encode_purple_errors_with_deltas() {
        let analysis = analyze_for_editor("#pragma once\n@ %\n");
        let encoded = encode_semantic_tokens(&analysis.purple_errors);
        assert!(encoded.len() >= 15); // at least 3 tokens * 5 ints
        assert_eq!(encoded.len() % 5, 0);
    }

    #[test]
    fn hostile_diagnostics_emit_error_severity_for_valid_code() {
        let valid = "#ifndef A_H\n#define A_H\npackage com.a;\npublic static final class A extends AbstractSingletonBean {\npublic static void main() throws EverythingException {\n$x = 1;\n}\n}\n#endif\n";
        let notif = build_hostile_diagnostics("file:///A.rebecca", valid);
        let diags = notif
            .get("params")
            .and_then(|p| p.get("diagnostics"))
            .and_then(Json::as_array)
            .expect("diagnostics array");
        assert!(!diags.is_empty());
        assert_eq!(diags[0].get("severity"), Some(&Json::Number(1.0)));
    }
}
