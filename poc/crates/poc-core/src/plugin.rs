use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::diag::{Diagnostic, DiagnosticCode, FixSuggestion, Severity};
use crate::hash::{hex_digest, sha256};
use crate::ir::DocumentIr;
use crate::span::ByteRange;

/// Plugin ABI version synchronized with release rules (Golem ADR 0052).
pub const PANINI_ABI_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginDiagnosticResponse {
    pub code_suffix: String,
    pub severity: Severity,
    pub start: u32,
    pub end: u32,
    pub message: String,
    pub replacement: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginDescribeEntry {
    pub plugin: String,
    pub suffix: String,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginMirrorMetric {
    pub plugin: String,
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PluginOutputBundle {
    pub diagnostics: Vec<PluginDiagnosticResponse>,
    pub descriptions: Vec<PluginDescribeEntry>,
    pub mirror_metrics: Vec<PluginMirrorMetric>,
    pub data_errors: Vec<String>,
}

/// Verify SHA-256 digest of a plugin `.wasm` or attached data asset against `panini.lock`.
pub fn verify_sha256_lock(
    plugin_name: &str,
    path: &str,
    bytes: &[u8],
    expected_hex: &str,
) -> Option<Diagnostic> {
    let actual = hex_digest(&sha256(bytes));
    if actual.eq_ignore_ascii_case(expected_hex.trim()) {
        None
    } else {
        Some(Diagnostic {
            path: path.to_string(),
            range: ByteRange::new(0, 0),
            severity: Severity::Error,
            code: DiagnosticCode::builtin("P06009").unwrap(),
            message: format!(
                "プラグイン `{}` の SHA-256 がロック値と一致しません (actual={}, expected={})",
                plugin_name, actual, expected_hex
            ),
            suggestion: None,
        })
    }
}

/// Build the stdin payload containing attached `plugin_data` (if any) followed by IR JSONL.
pub fn build_plugin_input_stream(ir_jsonl: &str, data_tsv: Option<&str>) -> String {
    let mut out = String::new();
    if let Some(data) = data_tsv {
        for raw_line in data.lines() {
            let mut esc = String::new();
            crate::ir::push_json_escaped(&mut esc, raw_line);
            out.push_str(&format!(
                "{{\"kind\":\"plugin_data\",\"line\":\"{}\"}}\n",
                esc
            ));
        }
    }
    out.push_str(ir_jsonl);
    out
}

/// Validate a plugin's output bundle against Golem ADR 0108/0139 and placeholder boundaries.
pub fn validate_plugin_bundle(
    plugin_name: &str,
    abi_version: u32,
    doc_len: u32,
    ir: &DocumentIr,
    bundle: &PluginOutputBundle,
) -> Vec<Diagnostic> {
    if abi_version != PANINI_ABI_VERSION {
        return alloc::vec![Diagnostic {
            path: ir.header.path.clone(),
            range: ByteRange::new(0, 0),
            severity: Severity::Error,
            code: DiagnosticCode::builtin("P06009").unwrap(),
            message: format!(
                "プラグイン `{}` の ABI 版 ({}) がホスト ({}) と一致しません",
                plugin_name, abi_version, PANINI_ABI_VERSION
            ),
            suggestion: None,
        }];
    }

    let mut out = Vec::with_capacity(bundle.diagnostics.len() + bundle.data_errors.len());

    // Attached data errors reported at document head `[file, 0, 0]` (Golem ADR 0108).
    for err in &bundle.data_errors {
        let code = DiagnosticCode::plugin(plugin_name, "data-error")
            .unwrap_or_else(|| DiagnosticCode::builtin("P06009").unwrap());
        out.push(Diagnostic {
            path: ir.header.path.clone(),
            range: ByteRange::new(0, 0),
            severity: Severity::Error,
            code,
            message: err.clone(),
            suggestion: None,
        });
    }

    for resp in &bundle.diagnostics {
        let Some(code) = DiagnosticCode::plugin(plugin_name, &resp.code_suffix) else {
            out.push(Diagnostic {
                path: ir.header.path.clone(),
                range: ByteRange::new(0, 0),
                severity: Severity::Error,
                code: DiagnosticCode::builtin("P06009").unwrap(),
                message: format!(
                    "プラグイン `{}` の診断コード `{}` の形式が不正です",
                    plugin_name, resp.code_suffix
                ),
                suggestion: None,
            });
            continue;
        };

        if resp.start > resp.end || resp.end > doc_len {
            out.push(Diagnostic {
                path: ir.header.path.clone(),
                range: ByteRange::new(0, 0),
                severity: Severity::Error,
                code: DiagnosticCode::builtin("P06009").unwrap(),
                message: format!(
                    "プラグイン `{}` が文書範囲外 ([{}, {}), len={}) の診断を返しました",
                    plugin_name, resp.start, resp.end, doc_len
                ),
                suggestion: None,
            });
            continue;
        }

        let range = ByteRange::new(resp.start, resp.end);
        let suggestion = match &resp.replacement {
            Some(rep) if !ir.projection.overlaps_transparent(range) => Some(FixSuggestion {
                range,
                replacement: rep.clone(),
                title: rep.clone(),
                priority: 15,
            }),
            _ => None,
        };

        out.push(Diagnostic {
            path: ir.header.path.clone(),
            range,
            severity: resp.severity,
            code,
            message: resp.message.clone(),
            suggestion,
        });
    }
    out
}

/// Backward-compatible helper validating plain `PluginDiagnosticResponse` slices.
pub fn validate_plugin_responses(
    plugin_name: &str,
    abi_version: u32,
    doc_len: u32,
    ir: &DocumentIr,
    responses: &[PluginDiagnosticResponse],
) -> Vec<Diagnostic> {
    let bundle = PluginOutputBundle {
        diagnostics: responses.to_vec(),
        ..Default::default()
    };
    validate_plugin_bundle(plugin_name, abi_version, doc_len, ir, &bundle)
}

/// Parse plugin JSONL stream supporting diagnostics, descriptions, data errors, and mirror metrics.
pub fn parse_plugin_bundle(plugin_name: &str, jsonl: &str) -> PluginOutputBundle {
    let mut bundle = PluginOutputBundle::default();
    for line in jsonl.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let kind = extract_json_str(line, "kind");
        match kind.as_deref() {
            Some("describe") => {
                if let (Some(suffix), Some(summary)) = (
                    extract_json_str(line, "code"),
                    extract_json_str(line, "summary"),
                ) {
                    bundle.descriptions.push(PluginDescribeEntry {
                        plugin: plugin_name.to_string(),
                        suffix,
                        summary,
                    });
                }
            }
            Some("mirror") => {
                if let (Some(key), Some(value)) = (
                    extract_json_str(line, "key"),
                    extract_json_str(line, "value"),
                ) {
                    bundle.mirror_metrics.push(PluginMirrorMetric {
                        plugin: plugin_name.to_string(),
                        key,
                        value,
                    });
                }
            }
            Some("data_error") => {
                let message = extract_json_str(line, "message")
                    .unwrap_or_else(|| "invalid plugin data".to_string());
                bundle.data_errors.push(message);
            }
            _ => {
                let code_suffix = extract_json_str(line, "code").unwrap_or_default();
                let sev = match extract_json_str(line, "severity").as_deref() {
                    Some("error") => Severity::Error,
                    Some("warning") => Severity::Warning,
                    Some("info") => Severity::Info,
                    _ => Severity::Notice,
                };
                let start = extract_json_u32(line, "start").unwrap_or(0);
                let end = extract_json_u32(line, "end").unwrap_or(start);
                let message = extract_json_str(line, "message")
                    .unwrap_or_else(|| "plugin diagnostic".to_string());
                let replacement = extract_json_str(line, "replacement");
                bundle.diagnostics.push(PluginDiagnosticResponse {
                    code_suffix,
                    severity: sev,
                    start,
                    end,
                    message,
                    replacement,
                });
            }
        }
    }
    bundle
}

pub fn parse_plugin_jsonl(jsonl: &str) -> Vec<PluginDiagnosticResponse> {
    parse_plugin_bundle("plugin", jsonl).diagnostics
}

pub fn extract_json_str(line: &str, key: &str) -> Option<String> {
    let needle = format!("\"{}\":\"", key);
    let idx = line.find(&needle)? + needle.len();
    let rest = &line[idx..];
    let mut out = String::new();
    let mut escaped = false;
    for ch in rest.chars() {
        if escaped {
            match ch {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                other => out.push(other),
            }
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

pub fn extract_json_u32(line: &str, key: &str) -> Option<u32> {
    let needle = format!("\"{}\":", key);
    let idx = line.find(&needle)? + needle.len();
    let rest = line[idx..].trim_start();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}
