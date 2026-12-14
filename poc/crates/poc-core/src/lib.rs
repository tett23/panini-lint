#![no_std]

extern crate alloc;

pub mod diag;
pub mod hash;
pub mod ir;
pub mod mini_regex;
pub mod mini_yaml;
pub mod placeholder;
pub mod plugin;
pub mod prh;
pub mod profile;
pub mod span;
pub mod trace;
pub mod typo;
pub mod unicode_nfc;
pub mod vm;

#[cfg(test)]
mod tests {
    use alloc::string::ToString;
    use alloc::vec;

    use crate::diag::{
        Diagnostic, DiagnosticCode, FixSuggestion, Severity, apply_fixes, sort_diagnostics,
    };
    use crate::hash::{hex_digest, sha256};
    use crate::ir::{DocumentHeader, DocumentIr, LangCode, WritingMode};
    use crate::placeholder::TextProjection;
    use crate::plugin::{PANINI_ABI_VERSION, PluginDiagnosticResponse, validate_plugin_responses};
    use crate::span::{ByteRange, LineIndex};

    #[test]
    fn sha256_matches_nist_abc() {
        let got = hex_digest(&sha256(b"abc"));
        assert_eq!(
            got,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn lazy_line_col_computes_utf8_and_utf16() {
        let text = "一行目\n😀あa";
        let idx = LineIndex::new(text);
        let a_pos = text.find('a').unwrap() as u32;
        let lc = idx.line_col(text, a_pos);
        assert_eq!(lc.line, 2);
        // Line 2 prefix is "😀あ" (2 Unicode scalar values, 3 UTF-16 code units).
        assert_eq!(lc.col_utf8_chars, 3);
        assert_eq!(lc.col_utf16_units, 4);
    }

    #[test]
    fn fix_conflict_and_transparent_anchor_protection() {
        let src = "語[index a]を見る。";
        let mut proj = TextProjection::default();
        let anchor_start = src.find('[').unwrap() as u32;
        let anchor_end = (src.find(']').unwrap() + 1) as u32;
        proj.transparent_source_ranges
            .push(ByteRange::new(anchor_start, anchor_end));

        let full_span = ByteRange::new(0, src.len() as u32);
        let tail_start = src.find('を').unwrap() as u32;
        let tail_span = ByteRange::new(tail_start, tail_start + 'を'.len_utf8() as u32);

        let diags = vec![
            Diagnostic {
                path: "a.gm".to_string(),
                range: full_span,
                severity: Severity::Warning,
                code: DiagnosticCode::builtin("P02004").unwrap(),
                message: "crosses transparent anchor".to_string(),
                suggestion: Some(FixSuggestion {
                    range: full_span,
                    replacement: "言葉を見る。".to_string(),
                    title: "bad".to_string(),
                    priority: 50,
                }),
            },
            Diagnostic {
                path: "a.gm".to_string(),
                range: tail_span,
                severity: Severity::Warning,
                code: DiagnosticCode::builtin("P02004").unwrap(),
                message: "safe edit".to_string(),
                suggestion: Some(FixSuggestion {
                    range: tail_span,
                    replacement: "が".to_string(),
                    title: "safe".to_string(),
                    priority: 10,
                }),
            },
        ];

        let report = apply_fixes(src, &proj, &diags);
        assert_eq!(report.skipped_transparent_boundary, 1);
        assert_eq!(report.applied_count, 1);
        assert_eq!(report.updated, "語[index a]が見る。");
    }

    #[test]
    fn plugin_response_rejects_bad_code_and_oob_range() {
        let ir = DocumentIr {
            header: DocumentHeader {
                path: "doc.md".to_string(),
                input_hash: "h".to_string(),
                model_hash: "m".to_string(),
                writing_mode: WritingMode::Horizontal,
                default_lang: LangCode::Ja,
                variants: vec![],
            },
            projection: TextProjection::default(),
            spans: vec![],
            sentences: vec![],
            tokens: vec![],
            deps: vec![],
            syntax_nodes: vec![],
            inline_registers: vec![],
        };
        let responses = vec![
            PluginDiagnosticResponse {
                code_suffix: "P01001".to_string(), // Spoofed built-in code rejected.
                severity: Severity::Warning,
                start: 0,
                end: 3,
                message: "bad".to_string(),
                replacement: None,
            },
            PluginDiagnosticResponse {
                code_suffix: "rare-kanji".to_string(),
                severity: Severity::Notice,
                start: 0,
                end: 100, // Out of range (doc_len = 10).
                message: "oob".to_string(),
                replacement: None,
            },
            PluginDiagnosticResponse {
                code_suffix: "rare-kanji".to_string(),
                severity: Severity::Notice,
                start: 1,
                end: 4,
                message: "ok".to_string(),
                replacement: None,
            },
        ];
        let mut out = validate_plugin_responses("kanji", PANINI_ABI_VERSION, 10, &ir, &responses);
        sort_diagnostics(&mut out);
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].code.as_str(), "P06009");
        assert_eq!(out[1].code.as_str(), "P06009");
        assert_eq!(out[2].code.as_str(), "kanji/rare-kanji");
    }
}
