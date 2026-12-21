use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, Read, Write};

use poc_core::diag::Diagnostic;
use poc_core::ir::{SpanKind, push_json_escaped};
use poc_ja::{JaDictionaryStack, JaModelWeights};
use poc_markup::InputFormat;

use crate::pipeline::{AnalysisConfig, FullAnalysis, analyze_document};

pub struct LspState {
    pub docs: BTreeMap<String, (String, FullAnalysis)>,
    pub cfg: AnalysisConfig,
    pub dict: JaDictionaryStack,
    pub model: JaModelWeights,
}

impl LspState {
    pub fn new(cfg: AnalysisConfig, dict: JaDictionaryStack, model: JaModelWeights) -> Self {
        Self {
            docs: BTreeMap::new(),
            cfg,
            dict,
            model,
        }
    }

    /// Process one LSP JSON-RPC request/notification and return messages to write back.
    pub fn handle_message(&mut self, msg: &str) -> Vec<String> {
        let method = extract_str(msg, "method").unwrap_or_default();
        let id = extract_raw_id(msg);
        let mut responses = Vec::new();

        match method.as_str() {
            "initialize" => {
                if let Some(id_val) = id {
                    responses.push(format!(
                        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{{\"capabilities\":{{\"textDocumentSync\":1,\"codeActionProvider\":true,\"documentSymbolProvider\":true,\"inlayHintProvider\":true}},\"serverInfo\":{{\"name\":\"panini-lsp-poc\",\"version\":\"0.1.0\"}}}}}}",
                        id_val
                    ));
                }
            }
            "textDocument/didOpen" | "textDocument/didChange" => {
                let uri =
                    extract_str(msg, "uri").unwrap_or_else(|| "file:///untitled.md".to_string());
                let text = extract_str(msg, "text").unwrap_or_default();
                let fmt = InputFormat::from_path(&uri);
                let analysis =
                    analyze_document(&uri, &text, fmt, &self.dict, &self.model, &self.cfg);
                let pub_notif = build_publish_diagnostics(&uri, &text, &analysis);
                self.docs.insert(uri, (text, analysis));
                responses.push(pub_notif);
            }
            "textDocument/codeAction" => {
                if let Some(id_val) = id {
                    let uri = extract_str(msg, "uri").unwrap_or_default();
                    let body = if let Some((text, analysis)) = self.docs.get(&uri) {
                        build_code_actions(&uri, text, analysis)
                    } else {
                        "[]".to_string()
                    };
                    responses.push(format!(
                        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}",
                        id_val, body
                    ));
                }
            }
            "textDocument/documentSymbol" => {
                if let Some(id_val) = id {
                    let uri = extract_str(msg, "uri").unwrap_or_default();
                    let body = if let Some((text, analysis)) = self.docs.get(&uri) {
                        build_document_symbols(text, analysis)
                    } else {
                        "[]".to_string()
                    };
                    responses.push(format!(
                        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}",
                        id_val, body
                    ));
                }
            }
            "textDocument/inlayHint" => {
                if let Some(id_val) = id {
                    let uri = extract_str(msg, "uri").unwrap_or_default();
                    let body = if let Some((text, analysis)) = self.docs.get(&uri) {
                        build_inlay_hints(text, analysis)
                    } else {
                        "[]".to_string()
                    };
                    responses.push(format!(
                        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}",
                        id_val, body
                    ));
                }
            }
            "shutdown" => {
                if let Some(id_val) = id {
                    responses.push(format!(
                        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":null}}",
                        id_val
                    ));
                }
            }
            _ => {}
        }

        responses
    }
}

pub fn run_stdio_lsp(state: &mut LspState) -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = stdout.lock();

    while let Some(payload) = read_lsp_frame(&mut reader)? {
        let shutdown = extract_str(&payload, "method").as_deref() == Some("exit");
        for reply in state.handle_message(&payload) {
            write_lsp_frame(&mut writer, &reply)?;
        }
        writer.flush()?;
        if shutdown {
            break;
        }
    }
    Ok(())
}

fn lsp_range(text: &str, analysis: &FullAnalysis, start: u32, end: u32) -> String {
    let s = analysis.line_index.line_col(text, start);
    let e = analysis.line_index.line_col(text, end);
    format!(
        "{{\"start\":{{\"line\":{},\"character\":{}}},\"end\":{{\"line\":{},\"character\":{}}}}}",
        s.line.saturating_sub(1),
        s.col_utf16_units.saturating_sub(1),
        e.line.saturating_sub(1),
        e.col_utf16_units.saturating_sub(1)
    )
}

fn build_publish_diagnostics(uri: &str, text: &str, analysis: &FullAnalysis) -> String {
    let mut items = Vec::new();
    for d in &analysis.diagnostics {
        items.push(diag_to_lsp_json(text, analysis, d));
    }
    let mut u_esc = String::new();
    push_json_escaped(&mut u_esc, uri);
    format!(
        "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{{\"uri\":\"{}\",\"diagnostics\":[{}]}}}}",
        u_esc,
        items.join(",")
    )
}

fn diag_to_lsp_json(text: &str, analysis: &FullAnalysis, d: &Diagnostic) -> String {
    let range = lsp_range(text, analysis, d.range.start, d.range.end);
    let mut msg = String::new();
    push_json_escaped(&mut msg, &d.message);
    let mut code = String::new();
    push_json_escaped(&mut code, d.code.as_str());
    let mut doc_uri = String::new();
    push_json_escaped(&mut doc_uri, &d.code.doc_uri());
    format!(
        "{{\"range\":{},\"severity\":{},\"code\":\"{}\",\"codeDescription\":{{\"href\":\"{}\"}},\"source\":\"panini-lint\",\"message\":\"{}\"}}",
        range,
        d.severity.lsp_code(),
        code,
        doc_uri,
        msg
    )
}

fn build_code_actions(uri: &str, text: &str, analysis: &FullAnalysis) -> String {
    let mut actions = Vec::new();
    let mut u_esc = String::new();
    push_json_escaped(&mut u_esc, uri);
    for d in &analysis.diagnostics {
        if let Some(fix) = &d.suggestion {
            let range = lsp_range(text, analysis, fix.range.start, fix.range.end);
            let mut title = String::new();
            push_json_escaped(&mut title, &fix.title);
            let mut rep = String::new();
            push_json_escaped(&mut rep, &fix.replacement);
            actions.push(format!(
                "{{\"title\":\"[{}] {}\",\"kind\":\"quickfix\",\"edit\":{{\"changes\":{{\"{}\":[{{\"range\":{},\"newText\":\"{}\"}}]}}}}}}",
                d.code.as_str(),
                title,
                u_esc,
                range,
                rep
            ));
        }
    }
    format!("[{}]", actions.join(","))
}

fn build_document_symbols(text: &str, analysis: &FullAnalysis) -> String {
    let mut items = Vec::new();
    for span in &analysis.ir.spans {
        let range = lsp_range(
            text,
            analysis,
            span.source_range.start,
            span.source_range.end,
        );
        let kind_num = match span.kind {
            SpanKind::Heading => 15, // String/Section
            SpanKind::Dialogue => 12,
            _ => 13,
        };
        let label = if let Some(sp) = &span.speaker {
            format!("{}: {}", span.kind.as_str(), sp)
        } else {
            span.kind.as_str().to_string()
        };
        let mut lbl_esc = String::new();
        push_json_escaped(&mut lbl_esc, &label);
        items.push(format!(
            "{{\"name\":\"{}\",\"kind\":{},\"range\":{},\"selectionRange\":{}}}",
            lbl_esc, kind_num, range, range
        ));
    }
    format!("[{}]", items.join(","))
}

fn build_inlay_hints(text: &str, analysis: &FullAnalysis) -> String {
    let mut hints = Vec::new();
    for span in &analysis.ir.spans {
        if let Some(sp) = &span.speaker {
            let lc = analysis.line_index.line_col(text, span.source_range.start);
            let mut lbl = String::new();
            push_json_escaped(&mut lbl, &format!("speaker:{}", sp));
            hints.push(format!(
                "{{\"position\":{{\"line\":{},\"character\":{}}},\"label\":\"{}\",\"kind\":2}}",
                lc.line.saturating_sub(1),
                lc.col_utf16_units.saturating_sub(1),
                lbl
            ));
        }
    }
    for node in &analysis.ir.syntax_nodes {
        if node.elided {
            if let Some(surf) = &node.surface {
                let lc = analysis.line_index.line_col(text, node.source_range.start);
                hints.push(format!(
                    "{{\"position\":{{\"line\":{},\"character\":{}}},\"label\":\"[{}]\",\"kind\":1}}",
                    lc.line.saturating_sub(1),
                    lc.col_utf16_units.saturating_sub(1),
                    surf
                ));
            }
        }
    }
    format!("[{}]", hints.join(","))
}

fn read_lsp_frame<R: BufRead + Read>(r: &mut R) -> io::Result<Option<String>> {
    let mut content_len: Option<usize> = None;
    loop {
        let mut line = String::new();
        let n = r.read_line(&mut line)?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some(val) = trimmed.strip_prefix("Content-Length:") {
            content_len = val.trim().parse().ok();
        }
    }
    let len = content_len.unwrap_or(0);
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf)?;
    Ok(Some(String::from_utf8_lossy(&buf).into_owned()))
}

fn write_lsp_frame<W: Write>(w: &mut W, payload: &str) -> io::Result<()> {
    write!(w, "Content-Length: {}\r\n\r\n{}", payload.len(), payload)
}

fn extract_str(json: &str, key: &str) -> Option<String> {
    let pat = format!("\"{}\":\"", key);
    let idx = json.find(&pat)? + pat.len();
    let rest = &json[idx..];
    let mut out = String::new();
    let mut esc = false;
    for ch in rest.chars() {
        if esc {
            match ch {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                other => out.push(other),
            }
            esc = false;
        } else if ch == '\\' {
            esc = true;
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

fn extract_raw_id(json: &str) -> Option<String> {
    let pat = "\"id\":";
    let idx = json.find(pat)? + pat.len();
    let rest = json[idx..].trim_start();
    if let Some(stripped) = rest.strip_prefix('"') {
        let end = stripped.find('"')?;
        Some(format!("\"{}\"", &stripped[..end]))
    } else {
        let val: String = rest
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '-')
            .collect();
        if val.is_empty() { None } else { Some(val) }
    }
}
