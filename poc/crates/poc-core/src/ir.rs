use alloc::string::String;
use alloc::vec::Vec;

use crate::placeholder::TextProjection;
use crate::span::ByteRange;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LangCode {
    Ja,
    En,
    Zh,
    Ko,
    Jbo,
}

impl LangCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ja => "ja",
            Self::En => "en",
            Self::Zh => "zh",
            Self::Ko => "ko",
            Self::Jbo => "jbo",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WritingMode {
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpanKind {
    Heading,
    Paragraph,
    Dialogue,
    Quote,
    CodeBlock,
    Note,
    RubyReading,
    Frontmatter,
}

impl SpanKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Heading => "heading",
            Self::Paragraph => "paragraph",
            Self::Dialogue => "dialogue",
            Self::Quote => "quote",
            Self::CodeBlock => "code_block",
            Self::Note => "note",
            Self::RubyReading => "ruby_reading",
            Self::Frontmatter => "frontmatter",
        }
    }

    pub const fn scope_bit(self) -> u64 {
        match self {
            Self::Heading => 1 << 0,
            Self::Paragraph => 1 << 1,
            Self::Dialogue => 1 << 2,
            Self::Quote => 1 << 3,
            Self::CodeBlock => 1 << 4,
            Self::Note => 1 << 5,
            Self::RubyReading => 1 << 6,
            Self::Frontmatter => 1 << 7,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Authorship {
    SelfAuthor,
    Other,
    Unspecified,
}

impl Authorship {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SelfAuthor => "self",
            Self::Other => "other",
            Self::Unspecified => "unspecified",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructuralSpan {
    pub id: u32,
    pub parent: Option<u32>,
    pub kind: SpanKind,
    pub source_range: ByteRange,
    pub projected_range: ByteRange,
    pub lang: LangCode,
    pub authorship: Authorship,
    pub speaker: Option<String>,
    pub register: Option<String>,
    pub exclude_from_training: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sentence {
    pub id: u32,
    pub span_id: u32,
    pub source_range: ByteRange,
    pub projected_range: ByteRange,
    pub summary_mask: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PosCategory {
    NounGeneral,
    NounProper,
    NounNumeral,
    Verb,
    Adjective,
    Particle,
    AuxiliaryVerb,
    Conjunction,
    Symbol,
    Counter,
    Determiner,
    Adposition,
    Placeholder,
    LojbanBrivla,
    LojbanCmavo,
    Unknown,
}

impl PosCategory {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NounGeneral => "名詞-一般",
            Self::NounProper => "名詞-固有名詞-一般",
            Self::NounNumeral => "名詞-数",
            Self::Verb => "動詞",
            Self::Adjective => "形容詞",
            Self::Particle => "助詞",
            Self::AuxiliaryVerb => "助動詞",
            Self::Conjunction => "接続詞",
            Self::Symbol => "記号",
            Self::Counter => "助数詞",
            Self::Determiner => "DET",
            Self::Adposition => "ADP",
            Self::Placeholder => "PH",
            Self::LojbanBrivla => "BRIVLA",
            Self::LojbanCmavo => "CMAVO",
            Self::Unknown => "未知語",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub id: u32,
    pub sentence_id: u32,
    pub source_range: ByteRange,
    pub projected_range: ByteRange,
    pub surface: String,
    pub lemma: String,
    pub pos: PosCategory,
    pub pos_detail: String,
    pub conj_form: String,
    /// Fixed-point log10 probability scaled by 1000 (e.g. -2500 = -2.500). No floats.
    pub score_milli: i32,
    pub hard_boundary: bool,
    pub placeholder_id: Option<u32>,
    /// Normalized form from a `PANDAT04` system dictionary.
    pub norm: Option<String>,
    /// Reading from a `PANDAT04` system dictionary.
    pub reading: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DepEdge {
    pub sentence_id: u32,
    pub dep_token_idx: u32,
    pub head_token_idx: u32,
    pub relation: &'static str,
    pub distance: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxNode {
    pub id: u32,
    pub parent: Option<u32>,
    pub label: String,
    pub selmaho: Option<String>,
    pub bripau: Option<String>,
    pub surface: Option<String>,
    pub source_range: ByteRange,
    pub elided: bool,
    pub children: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentHeader {
    pub path: String,
    pub input_hash: String,
    pub model_hash: String,
    pub writing_mode: WritingMode,
    pub default_lang: LangCode,
    pub variants: Vec<String>,
}

/// インライン構文（`[style <name>: ...]` や `.emet` のインラインコマンド）が指定する表現レジスター範囲。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineRegisterSpan {
    /// 原文側のバイト範囲。
    pub source_range: ByteRange,
    /// 適用する表現レジスター名（例: `"xenoglossia"`, `"prose"`）。
    pub register: String,
    /// 文体学習（統計モデル更新）からこの範囲を除外するかどうか。
    pub exclude_from_training: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentIr {
    pub header: DocumentHeader,
    pub projection: TextProjection,
    pub spans: Vec<StructuralSpan>,
    pub sentences: Vec<Sentence>,
    pub tokens: Vec<Token>,
    pub deps: Vec<DepEdge>,
    pub syntax_nodes: Vec<SyntaxNode>,
    pub inline_registers: Vec<InlineRegisterSpan>,
}

impl DocumentIr {
    /// `--emit-ir` and plugin input rows.
    pub fn to_jsonl(&self) -> String {
        self.jsonl(false)
    }

    /// The same rows, with `conj_form`, `norm`, and `reading` appended to each `token` row.
    pub fn to_jsonl_with_morphology(&self) -> String {
        self.jsonl(true)
    }

    fn jsonl(&self, morphology: bool) -> String {
        let mut out = String::new();
        out.push_str("{\"kind\":\"header\",\"path\":\"");
        push_json_escaped(&mut out, &self.header.path);
        out.push_str("\",\"input_hash\":\"");
        push_json_escaped(&mut out, &self.header.input_hash);
        out.push_str("\",\"model_hash\":\"");
        push_json_escaped(&mut out, &self.header.model_hash);
        out.push_str("\",\"lang\":\"");
        out.push_str(self.header.default_lang.as_str());
        if !self.header.variants.is_empty() {
            out.push_str("\",\"variants\":[");
            for (idx, v) in self.header.variants.iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                out.push('"');
                push_json_escaped(&mut out, v);
                out.push('"');
            }
            out.push(']');
        } else {
            out.push('"');
        }
        out.push_str("}\n");

        for span in &self.spans {
            out.push_str("{\"kind\":\"span\",\"id\":");
            push_u32(&mut out, span.id);
            out.push_str(",\"span_type\":\"");
            out.push_str(span.kind.as_str());
            out.push_str("\",\"range\":[");
            push_u32(&mut out, span.source_range.start);
            out.push(',');
            push_u32(&mut out, span.source_range.end);
            out.push_str("],\"lang\":\"");
            out.push_str(span.lang.as_str());
            out.push_str("\",\"authorship\":\"");
            out.push_str(span.authorship.as_str());
            out.push_str("\"}\n");
        }

        for sent in &self.sentences {
            out.push_str("{\"kind\":\"sentence\",\"id\":");
            push_u32(&mut out, sent.id);
            out.push_str(",\"span_id\":");
            push_u32(&mut out, sent.span_id);
            out.push_str(",\"range\":[");
            push_u32(&mut out, sent.source_range.start);
            out.push(',');
            push_u32(&mut out, sent.source_range.end);
            out.push_str("]}\n");
        }

        for tok in &self.tokens {
            out.push_str("{\"kind\":\"token\",\"sentence_id\":");
            push_u32(&mut out, tok.sentence_id);
            out.push_str(",\"range\":[");
            push_u32(&mut out, tok.source_range.start);
            out.push(',');
            push_u32(&mut out, tok.source_range.end);
            out.push_str("],\"surface\":\"");
            push_json_escaped(&mut out, &tok.surface);
            out.push_str("\",\"pos\":\"");
            push_json_escaped(&mut out, &tok.pos_detail);
            out.push_str("\",\"lemma\":\"");
            push_json_escaped(&mut out, &tok.lemma);
            out.push_str("\",\"score_milli\":");
            push_i32(&mut out, tok.score_milli);
            if morphology {
                out.push_str(",\"conj_form\":\"");
                push_json_escaped(&mut out, &tok.conj_form);
                out.push('"');
                for (key, value) in [("norm", &tok.norm), ("reading", &tok.reading)] {
                    out.push_str(",\"");
                    out.push_str(key);
                    out.push_str("\":");
                    match value {
                        Some(text) => {
                            out.push('"');
                            push_json_escaped(&mut out, text);
                            out.push('"');
                        }
                        None => out.push_str("null"),
                    }
                }
            }
            out.push_str("}\n");
        }

        for node in &self.syntax_nodes {
            out.push_str("{\"kind\":\"syntax\",\"id\":");
            push_u32(&mut out, node.id);
            out.push_str(",\"label\":\"");
            push_json_escaped(&mut out, &node.label);
            out.push_str("\",\"range\":[");
            push_u32(&mut out, node.source_range.start);
            out.push(',');
            push_u32(&mut out, node.source_range.end);
            out.push_str("],\"elided\":");
            out.push_str(if node.elided { "true" } else { "false" });
            out.push_str("}\n");
        }

        out
    }
}

pub fn push_json_escaped(out: &mut String, s: &str) {
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str("\\u00");
                let v = c as u8;
                const HEX: &[u8; 16] = b"0123456789abcdef";
                out.push(HEX[(v >> 4) as usize] as char);
                out.push(HEX[(v & 0x0f) as usize] as char);
            }
            c => out.push(c),
        }
    }
}

pub fn push_u32(out: &mut String, n: u32) {
    use core::fmt::Write;
    let _ = write!(out, "{}", n);
}

pub fn push_i32(out: &mut String, n: i32) {
    use core::fmt::Write;
    let _ = write!(out, "{}", n);
}
