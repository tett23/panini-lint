use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::ir::{push_json_escaped, push_u32};
use crate::placeholder::TextProjection;
use crate::span::ByteRange;

/// Golem-compliant 4-level severity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Error = 1,
    Warning = 2,
    Notice = 3,
    Info = 4,
}

impl Severity {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Notice => "notice",
            Self::Info => "info",
        }
    }

    pub const fn lsp_code(self) -> u8 {
        self as u8
    }

    pub const fn is_error(self) -> bool {
        matches!(self, Self::Error)
    }

    pub const fn is_publishable(self, silence_notices: bool, silence_info: bool) -> bool {
        match self {
            Self::Notice => !silence_notices,
            Self::Info => !silence_info,
            Self::Error | Self::Warning => true,
        }
    }
}

/// Built-in `PXXYYY` or plugin `<plugin>/<suffix>` diagnostic code.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct DiagnosticCode(String);

impl DiagnosticCode {
    pub fn builtin(code: &str) -> Option<Self> {
        if is_valid_builtin_code(code) {
            Some(Self(code.to_string()))
        } else {
            None
        }
    }

    pub fn plugin(plugin_name: &str, suffix: &str) -> Option<Self> {
        if plugin_name.is_empty() || !is_valid_plugin_suffix(suffix) {
            return None;
        }
        Some(Self(format!("{}/{}", plugin_name, suffix)))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn doc_uri(&self) -> String {
        let lower = self.0.to_ascii_lowercase();
        format!("https://panini-lint.invalid/docs/diagnostics.md#{}", lower)
    }
}

pub fn is_valid_builtin_code(code: &str) -> bool {
    let b = code.as_bytes();
    b.len() == 6 && b[0] == b'P' && b[1..].iter().all(|c| c.is_ascii_digit())
}

/// Golem ADR 0139: starts with ASCII lowercase, followed by `[a-z0-9-]*`.
pub fn is_valid_plugin_suffix(suffix: &str) -> bool {
    let mut bytes = suffix.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    first.is_ascii_lowercase()
        && bytes.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

/// Single deterministic fix suggestion (`Suggestion`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixSuggestion {
    pub range: ByteRange,
    pub replacement: String,
    pub title: String,
    pub priority: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub path: String,
    pub range: ByteRange,
    pub severity: Severity,
    pub code: DiagnosticCode,
    pub message: String,
    pub suggestion: Option<FixSuggestion>,
}

/// Deterministically sort diagnostics matching Golem `sortDiagnostics`.
pub fn sort_diagnostics(diags: &mut [Diagnostic]) {
    diags.sort_by(diagnostic_order);
}

/// The order of [`sort_diagnostics`].
pub fn diagnostic_order(a: &Diagnostic, b: &Diagnostic) -> core::cmp::Ordering {
    a.path
        .cmp(&b.path)
        .then_with(|| a.range.start.cmp(&b.range.start))
        .then_with(|| a.range.end.cmp(&b.range.end))
        .then_with(|| a.severity.cmp(&b.severity))
        .then_with(|| a.code.cmp(&b.code))
        .then_with(|| a.message.cmp(&b.message))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixReport {
    pub updated: String,
    pub applied_count: usize,
    pub skipped_conflicts: usize,
    pub skipped_transparent_boundary: usize,
}

/// Apply single fixes deterministically without overlap or crossing transparent anchors.
pub fn apply_fixes(source: &str, projection: &TextProjection, diags: &[Diagnostic]) -> FixReport {
    struct Candidate<'a> {
        fix: &'a FixSuggestion,
        code: &'a str,
    }

    let mut candidates: Vec<Candidate<'_>> = diags
        .iter()
        .filter_map(|d| {
            d.suggestion.as_ref().map(|fix| Candidate {
                fix,
                code: d.code.as_str(),
            })
        })
        .collect();

    // Deterministic priority: higher priority first, narrower span first, left-to-right, code asc.
    candidates.sort_by(|a, b| {
        b.fix
            .priority
            .cmp(&a.fix.priority)
            .then_with(|| a.fix.range.len().cmp(&b.fix.range.len()))
            .then_with(|| a.fix.range.start.cmp(&b.fix.range.start))
            .then_with(|| a.code.cmp(b.code))
    });

    let mut chosen: Vec<&FixSuggestion> = Vec::new();
    let mut skipped_conflicts = 0usize;
    let mut skipped_transparent_boundary = 0usize;

    for cand in candidates {
        let range = cand.fix.range;
        if (range.end as usize) > source.len()
            || !source.is_char_boundary(range.start as usize)
            || !source.is_char_boundary(range.end as usize)
        {
            skipped_conflicts += 1;
            continue;
        }
        if projection.overlaps_transparent(range) {
            skipped_transparent_boundary += 1;
            continue;
        }
        if chosen.iter().any(|existing| existing.range.overlaps(range)) {
            skipped_conflicts += 1;
            continue;
        }
        chosen.push(cand.fix);
    }

    chosen.sort_by(|a, b| a.range.start.cmp(&b.range.start));

    let mut updated = String::with_capacity(source.len());
    let mut cursor = 0usize;
    for fix in &chosen {
        let s = fix.range.start as usize;
        let e = fix.range.end as usize;
        updated.push_str(&source[cursor..s]);
        updated.push_str(&fix.replacement);
        cursor = e;
    }
    updated.push_str(&source[cursor..]);

    FixReport {
        updated,
        applied_count: chosen.len(),
        skipped_conflicts,
        skipped_transparent_boundary,
    }
}

pub fn diag_to_json(d: &Diagnostic, line: u32, col_utf8: u32) -> String {
    let mut out = String::new();
    out.push_str("{\"path\":\"");
    push_json_escaped(&mut out, &d.path);
    out.push_str("\",\"line\":");
    push_u32(&mut out, line);
    out.push_str(",\"col\":");
    push_u32(&mut out, col_utf8);
    out.push_str(",\"range\":[");
    push_u32(&mut out, d.range.start);
    out.push(',');
    push_u32(&mut out, d.range.end);
    out.push_str("],\"severity\":\"");
    out.push_str(d.severity.as_str());
    out.push_str("\",\"code\":\"");
    push_json_escaped(&mut out, d.code.as_str());
    out.push_str("\",\"message\":\"");
    push_json_escaped(&mut out, &d.message);
    out.push('"');
    if let Some(fix) = &d.suggestion {
        out.push_str(",\"suggestion\":{\"range\":[");
        push_u32(&mut out, fix.range.start);
        out.push(',');
        push_u32(&mut out, fix.range.end);
        out.push_str("],\"replacement\":\"");
        push_json_escaped(&mut out, &fix.replacement);
        out.push_str("\"}");
    }
    out.push('}');
    out
}

pub fn explain_builtin(code: &str) -> Option<(&'static str, &'static str)> {
    match code {
        "P01001" => Some((
            "Input / Encoding",
            "Invalid control character found in document.",
        )),
        "P01002" => Some((
            "Markup / Bracket",
            "Unclosed quote or bracket pair detected.",
        )),
        "P02001" => Some((
            "JA / Lexicon",
            "Consecutive identical case particles detected (二重助詞).",
        )),
        "P02002" => Some((
            "JA / Morphology",
            "Potential ra-nuki expression observed (ら抜き表現).",
        )),
        "P02003" => Some((
            "JA / Morphology",
            "Potential sa-ire expression observed (さ入れ表現).",
        )),
        "P02004" => Some((
            "JA / Prh",
            "Surface wording differs from configured prh rule.",
        )),
        "P02005" => Some((
            "JA / Dependency",
            "Long modifier dependency distance may obscure subject-predicate link.",
        )),
        "P02006" => Some((
            "JA / Style",
            "Low-probability token transition relative to active profile model.",
        )),
        "P02007" => Some((
            "JA / Spacing",
            "Spacing between Japanese characters and ASCII letters or digits differs from the selected policy.",
        )),
        "P03001" => Some((
            "EN / Article",
            "Indefinite article a/an disagrees with following head or placeholder.",
        )),
        "P03002" => Some(("EN / Redundancy", "Duplicate consecutive word detected.")),
        "P03003" => Some((
            "ZH / Script",
            "Mixed Simplified and Traditional Chinese characters in the same span.",
        )),
        "P03004" => Some((
            "KO / Postposition",
            "Korean postposition disagrees with preceding syllable/placeholder batchim.",
        )),
        "P03101" => Some((
            "Rules / Prh Parse",
            "起きたこと: prh ルールファイル (prh.yml) の読込または構文解析に失敗しました / 原因: YAML 構文エラー・正規表現の記述ミス・imports の循環または読込不能などが考えられます / 対処方法: エラーメッセージが示す行・ファイルパス・正規表現を見直してください。",
        )),
        "P03102" => Some((
            "Rules / Prh Spec",
            "起きたこと: prh ルールの specs 自己テストが失敗しました / 原因: specs[].from にルールを適用した結果が specs[].to と一致していません / 対処方法: 該当ルールの pattern / expected / regexpMustEmpty または specs 期待値を確認してください。",
        )),
        "P04001" => Some((
            "JBO / Syntax",
            "Lojban PEG parse failed or quote/terminator is unclosed.",
        )),
        "P04002" => Some((
            "JBO / Semantics",
            "Number of sumti arguments exceeds gismu predicate place structure.",
        )),
        "P05101" => Some((
            "Rules / Prh Match",
            "起きたこと: 指定された prh 表記ルールに一致する表現が見つかりました / 原因: prh.yml の pattern / 自動展開パターンに本文の語句が一致しています / 対処方法: 置換候補の expected へ統一するか、例外としたい場合は pattern や ignoreRules で除外してください。",
        )),
        "P06009" => Some((
            "Plugin / ABI",
            "Plugin returned malformed code, invalid range, or ABI mismatch.",
        )),
        "P07001" => Some((
            "Spelling / Statistical",
            "The selected language model suggests a possible spelling correction.",
        )),
        _ => None,
    }
}
