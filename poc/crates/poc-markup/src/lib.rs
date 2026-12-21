#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use poc_core::diag::{Diagnostic, DiagnosticCode, Severity};
use poc_core::hash::{hex_digest, sha256};
use poc_core::ir::{
    Authorship, DocumentHeader, DocumentIr, InlineRegisterSpan, LangCode, Sentence, SpanKind,
    StructuralSpan, WritingMode,
};
use poc_core::placeholder::{
    BatchimHint, EnNumberHint, PlaceholderEntry, PlaceholderKind, ProjectionSegment, TextProjection,
};
use poc_core::profile::EmetAnnotationRule;
use poc_core::span::ByteRange;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputFormat {
    PlainText,
    Markdown,
    GolemGm,
}

impl InputFormat {
    pub fn from_path(path: &str) -> Self {
        if path.ends_with(".gm") {
            Self::GolemGm
        } else if path.ends_with(".md") || path.ends_with(".markdown") {
            Self::Markdown
        } else {
            Self::PlainText
        }
    }
}

pub struct ParseOutput {
    pub ir: DocumentIr,
    pub structural_diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GmImport {
    pub path: String,
    pub namespace: Option<String>,
    pub imported_names: Vec<String>,
}

/// Extract `.gm` `@import` directives (`@import path * as ns`, `@import path { a, b }`, `@import path`).
pub fn extract_gm_imports(input: &str) -> Vec<GmImport> {
    let mut out = Vec::new();
    let mut in_fence = false;
    for raw_line in input.lines() {
        let trimmed = raw_line.trim();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let Some(rest) = trimmed.strip_prefix("@import") else {
            continue;
        };
        if !rest.starts_with(char::is_whitespace) {
            continue;
        }
        let rest = rest.trim();
        if rest.is_empty() {
            continue;
        }

        let (path_raw, tail) = if let Some(after_q) = rest.strip_prefix('"') {
            if let Some(end_q) = after_q.find('"') {
                (&after_q[..end_q], after_q[end_q + 1..].trim())
            } else {
                continue;
            }
        } else if let Some(after_q) = rest.strip_prefix('\'') {
            if let Some(end_q) = after_q.find('\'') {
                (&after_q[..end_q], after_q[end_q + 1..].trim())
            } else {
                continue;
            }
        } else {
            let split_idx = rest.find(char::is_whitespace).unwrap_or(rest.len());
            (&rest[..split_idx], rest[split_idx..].trim())
        };

        let path = path_raw.trim();
        if path.is_empty() {
            continue;
        }

        let mut namespace = None;
        let mut imported_names = Vec::new();
        if let Some(after_star) = tail.strip_prefix('*') {
            if let Some(ns) = after_star.trim().strip_prefix("as ") {
                let ns_name = ns.split_whitespace().next().unwrap_or("").trim();
                if !ns_name.is_empty() {
                    namespace = Some(ns_name.to_string());
                }
            }
        } else if let Some(ns) = tail.strip_prefix("as ") {
            let ns_name = ns.split_whitespace().next().unwrap_or("").trim();
            if !ns_name.is_empty() {
                namespace = Some(ns_name.to_string());
            }
        } else if let Some(brace_start) = tail.find('{') {
            if let Some(brace_rel_end) = tail[brace_start + 1..].find('}') {
                let inner = &tail[brace_start + 1..brace_start + 1 + brace_rel_end];
                for item in inner.split(',') {
                    let name = item.trim();
                    if !name.is_empty() {
                        imported_names.push(name.to_string());
                    }
                }
            }
        }

        out.push(GmImport {
            path: path.to_string(),
            namespace,
            imported_names,
        });
    }
    out
}

/// Single-pass markup, dialogue span, placeholder, and sentence extractor.
pub fn parse_document(
    path: &str,
    input: &str,
    format: InputFormat,
    default_lang: LangCode,
    model_hash: &str,
) -> ParseOutput {
    parse_document_with_emet(path, input, format, default_lang, model_hash, &[])
}

/// Single-pass markup, dialogue span, placeholder, register, and sentence extractor with `.emet` command metadata.
pub fn parse_document_with_emet(
    path: &str,
    input: &str,
    format: InputFormat,
    default_lang: LangCode,
    model_hash: &str,
    emet_rules: &[EmetAnnotationRule],
) -> ParseOutput {
    let mut builder = MarkupBuilder {
        path: path.to_string(),
        input,
        format,
        emet_rules,
        active_lang: default_lang,
        active_authorship: Authorship::SelfAuthor,
        writing_mode: WritingMode::Horizontal,
        variants: Vec::new(),
        in_quote_block: false,
        active_register: None,
        active_exclude_from_training: false,
        gm_scopes: Vec::new(),
        in_style_def_fence: false,
        in_style_def_indent: false,
        projection: TextProjection::default(),
        spans: Vec::new(),
        inline_registers: Vec::new(),
        sentences: Vec::new(),
        structural_diagnostics: Vec::new(),
        next_placeholder_id: 0,
        next_span_id: 0,
        next_sentence_id: 0,
        dialogue_carry: None,
    };

    builder.scan();

    let ir = DocumentIr {
        header: DocumentHeader {
            path: path.to_string(),
            input_hash: hex_digest(&sha256(input.as_bytes())),
            model_hash: model_hash.to_string(),
            writing_mode: builder.writing_mode,
            default_lang,
            variants: builder.variants,
        },
        projection: builder.projection,
        spans: builder.spans,
        sentences: builder.sentences,
        tokens: Vec::new(),
        deps: Vec::new(),
        syntax_nodes: Vec::new(),
        inline_registers: builder.inline_registers,
    };

    ParseOutput {
        ir,
        structural_diagnostics: builder.structural_diagnostics,
    }
}

#[derive(Clone)]
struct GmSavedScope {
    active_lang: LangCode,
    in_quote_block: bool,
    active_register: Option<String>,
    active_exclude_from_training: bool,
}

enum GmScopeMode {
    Fence { prev: GmSavedScope },
    Indent { prev: GmSavedScope, seen_body: bool },
    NextBlock { prev: GmSavedScope, seen_body: bool },
}

struct MarkupBuilder<'a> {
    path: String,
    input: &'a str,
    format: InputFormat,
    emet_rules: &'a [EmetAnnotationRule],
    active_lang: LangCode,
    active_authorship: Authorship,
    writing_mode: WritingMode,
    variants: Vec<String>,
    in_quote_block: bool,
    active_register: Option<String>,
    active_exclude_from_training: bool,
    gm_scopes: Vec<GmScopeMode>,
    in_style_def_fence: bool,
    in_style_def_indent: bool,
    projection: TextProjection,
    spans: Vec<StructuralSpan>,
    inline_registers: Vec<InlineRegisterSpan>,
    sentences: Vec<Sentence>,
    structural_diagnostics: Vec<Diagnostic>,
    next_placeholder_id: u32,
    next_span_id: u32,
    next_sentence_id: u32,
    /// A dialogue opened on an earlier line that closes on the line starting at `close_line`.
    dialogue_carry: Option<DialogueCarry>,
}

/// A dialogue bracket left open at the end of a paragraph line (ADR 0007).
#[derive(Clone, Copy)]
struct DialogueCarry {
    kind: SpanKind,
    open: char,
    close: char,
    close_line: usize,
}

/// Where an unclosed opening bracket ends, found by looking ahead over the following lines.
#[derive(Debug, PartialEq, Eq)]
enum BracketEnd {
    /// The next non-empty line starts with the same opening bracket.
    Continued,
    /// The line starting at this byte offset holds the unpaired closing bracket.
    ClosedOn(usize),
    Unclosed,
}

/// Non-empty lines counted after the opening line while looking for the closing bracket.
const BRACKET_LOOKAHEAD_LINES: usize = 10;

impl<'a> MarkupBuilder<'a> {
    fn scan(&mut self) {
        let mut cursor = 0usize;
        let bytes = self.input.as_bytes();
        let len = bytes.len();

        // Check invalid ASCII control characters once across the document (P01001).
        for (idx, ch) in self.input.char_indices() {
            let code = ch as u32;
            if code < 0x20 && !matches!(ch, '\n' | '\r' | '\t') {
                self.structural_diagnostics.push(Diagnostic {
                    path: self.path.clone(),
                    range: ByteRange::new(idx as u32, (idx + ch.len_utf8()) as u32),
                    severity: Severity::Error,
                    code: DiagnosticCode::builtin("P01001").unwrap(),
                    message: format!("不正な制御文字 U+{:04X} を検出しました", code),
                    suggestion: None,
                });
            }
        }

        // Frontmatter (`---` ... `---` at file start).
        if self.format == InputFormat::Markdown && self.input.starts_with("---\n") {
            if let Some(end_rel) = self.input[4..].find("\n---") {
                let fm_end = 4 + end_rel + 4;
                let fm_body = &self.input[4..4 + end_rel];
                for line in fm_body.lines() {
                    let trimmed = line.trim();
                    if let Some(v) = trimmed.strip_prefix("lang:") {
                        if let Some(code) = parse_lang_code(v.trim()) {
                            self.active_lang = code;
                        }
                    } else if let Some(v) = trimmed.strip_prefix("author:") {
                        let a = v.trim();
                        if a == "other" {
                            self.active_authorship = Authorship::Other;
                        } else if a == "self" {
                            self.active_authorship = Authorship::SelfAuthor;
                        }
                    } else if let Some(v) = trimmed.strip_prefix("writing-mode:") {
                        if v.trim() == "vertical" {
                            self.writing_mode = WritingMode::Vertical;
                        }
                    } else if let Some(v) = trimmed.strip_prefix("variant:") {
                        for item in v.split(',') {
                            let tag = item.trim().trim_matches(|c| c == '"' || c == '\'');
                            if !tag.is_empty() && !self.variants.iter().any(|x| x == tag) {
                                self.variants.push(tag.to_string());
                            }
                        }
                    }
                }
                self.push_non_prose_span(SpanKind::Frontmatter, ByteRange::new(0, fm_end as u32));
                cursor = fm_end;
                if cursor < len && bytes[cursor] == b'\n' {
                    cursor += 1;
                }
            }
        }

        let mut in_code_fence = false;
        let mut code_start = 0usize;

        while cursor < len {
            let line_start = cursor;
            let nl = self.input[cursor..]
                .find('\n')
                .map(|i| cursor + i)
                .unwrap_or(len);
            let raw_line = &self.input[line_start..nl];
            let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
            cursor = if nl < len { nl + 1 } else { len };

            if in_code_fence {
                if line.trim_start().starts_with("```") {
                    self.push_non_prose_span(
                        SpanKind::CodeBlock,
                        ByteRange::new(code_start as u32, nl as u32),
                    );
                    in_code_fence = false;
                }
                continue;
            }

            if line.trim_start().starts_with("```") {
                in_code_fence = true;
                code_start = line_start;
                continue;
            }

            let trimmed = line.trim();
            if self.in_style_def_fence {
                self.projection
                    .transparent_source_ranges
                    .push(ByteRange::new(line_start as u32, nl as u32));
                if trimmed == ":::" {
                    self.in_style_def_fence = false;
                }
                continue;
            }

            if trimmed.is_empty() {
                self.in_quote_block = false;
                while let Some(GmScopeMode::NextBlock {
                    seen_body: true, ..
                }) = self.gm_scopes.last()
                {
                    if let Some(GmScopeMode::NextBlock { prev, .. }) = self.gm_scopes.pop() {
                        self.restore_gm_scope(prev);
                    }
                }
                continue;
            }

            if self.in_style_def_indent {
                if line.starts_with("  ") || line.starts_with('\t') {
                    self.projection
                        .transparent_source_ranges
                        .push(ByteRange::new(line_start as u32, nl as u32));
                    continue;
                }
                self.in_style_def_indent = false;
            }

            if self.format == InputFormat::GolemGm && trimmed == ":::" {
                if matches!(self.gm_scopes.last(), Some(GmScopeMode::Fence { .. })) {
                    if let Some(GmScopeMode::Fence { prev }) = self.gm_scopes.pop() {
                        self.restore_gm_scope(prev);
                    }
                    self.projection
                        .transparent_source_ranges
                        .push(ByteRange::new(line_start as u32, nl as u32));
                    continue;
                }
            }

            let is_indented = line.starts_with("  ") || line.starts_with('\t');
            while let Some(GmScopeMode::Indent { seen_body, .. }) = self.gm_scopes.last_mut() {
                if is_indented {
                    *seen_body = true;
                    break;
                }
                let _ = seen_body;
                if let Some(GmScopeMode::Indent { prev, .. }) = self.gm_scopes.pop() {
                    self.restore_gm_scope(prev);
                }
            }

            // Golem `.gm` directives (`@lang`, `@style`, `@style-def`, `@import`, `@<emet_cmd>`).
            if self.format == InputFormat::GolemGm && trimmed.starts_with('@') {
                self.projection
                    .transparent_source_ranges
                    .push(ByteRange::new(line_start as u32, nl as u32));
                self.handle_gm_directive(trimmed, line_start, cursor);
                continue;
            }

            // Golem comment line `%% ...`
            if self.format == InputFormat::GolemGm && trimmed.starts_with("%%") {
                let range = ByteRange::new(line_start as u32, nl as u32);
                self.projection.transparent_source_ranges.push(range);
                continue;
            }

            if let Some(GmScopeMode::NextBlock { seen_body, .. }) = self.gm_scopes.last_mut() {
                *seen_body = true;
            }

            // Markdown / Golem pipe tables (`| col1 | col2 |`), processed cell-by-cell so
            // syntax/dependency analysis never bridges across columns.
            if matches!(self.format, InputFormat::Markdown | InputFormat::GolemGm)
                && is_pipe_table_row(trimmed)
            {
                if is_pipe_table_separator(trimmed) {
                    self.projection
                        .transparent_source_ranges
                        .push(ByteRange::new(line_start as u32, nl as u32));
                    continue;
                }
                let cells =
                    split_table_row_cells(line, line_start, self.format == InputFormat::GolemGm);
                for (i, (cell_off, cell_text)) in cells.into_iter().enumerate() {
                    if i > 0 {
                        self.projection.projected.push('\n');
                    }
                    self.process_line_into_spans(cell_text, cell_off, SpanKind::Paragraph, None);
                }
                continue;
            }

            let mut span_kind = if self.in_quote_block || trimmed.starts_with('>') {
                SpanKind::Quote
            } else if trimmed.starts_with('#') {
                SpanKind::Heading
            } else {
                SpanKind::Paragraph
            };

            let mut content_offset = line_start;
            let mut content = line;
            if span_kind == SpanKind::Heading {
                let hashes = line.bytes().take_while(|b| *b == b'#').count();
                let after = line[hashes..].trim_start();
                content_offset = line_start + (line.len() - after.len());
                content = after;
            } else if trimmed.starts_with('>') {
                let gt_pos = line.find('>').unwrap_or(0) + 1;
                let after = line[gt_pos..].trim_start();
                content_offset = line_start + (line.len() - after.len());
                content = after;
                span_kind = SpanKind::Quote;
            }

            // Split Japanese dialogue brackets `「...」` and `『...』` from narration.
            self.process_line_into_spans(content, content_offset, span_kind, Some(cursor));
        }

        while let Some(scope) = self.gm_scopes.pop() {
            match scope {
                GmScopeMode::Fence { prev }
                | GmScopeMode::Indent { prev, .. }
                | GmScopeMode::NextBlock { prev, .. } => self.restore_gm_scope(prev),
            }
        }

        if in_code_fence {
            self.structural_diagnostics.push(Diagnostic {
                path: self.path.clone(),
                range: ByteRange::new(code_start as u32, len as u32),
                severity: Severity::Error,
                code: DiagnosticCode::builtin("P01002").unwrap(),
                message: "コードブロック ``` が閉じられていません".to_string(),
                suggestion: None,
            });
        }
    }

    fn save_gm_scope(&self) -> GmSavedScope {
        GmSavedScope {
            active_lang: self.active_lang,
            in_quote_block: self.in_quote_block,
            active_register: self.active_register.clone(),
            active_exclude_from_training: self.active_exclude_from_training,
        }
    }

    fn restore_gm_scope(&mut self, saved: GmSavedScope) {
        self.active_lang = saved.active_lang;
        self.in_quote_block = saved.in_quote_block;
        self.active_register = saved.active_register;
        self.active_exclude_from_training = saved.active_exclude_from_training;
    }

    fn next_nonempty_is_indented(&self, mut cursor: usize) -> bool {
        let len = self.input.len();
        while cursor < len {
            let nl = self.input[cursor..]
                .find('\n')
                .map(|i| cursor + i)
                .unwrap_or(len);
            let raw = &self.input[cursor..nl];
            let line = raw.strip_suffix('\r').unwrap_or(raw);
            cursor = if nl < len { nl + 1 } else { len };
            if line.trim().is_empty() {
                continue;
            }
            return line.starts_with("  ") || line.starts_with('\t');
        }
        false
    }

    fn push_gm_scope(&mut self, prev: GmSavedScope, has_fence: bool, next_cursor: usize) {
        if has_fence {
            self.gm_scopes.push(GmScopeMode::Fence { prev });
        } else if self.next_nonempty_is_indented(next_cursor) {
            self.gm_scopes.push(GmScopeMode::Indent {
                prev,
                seen_body: false,
            });
        } else {
            self.gm_scopes.push(GmScopeMode::NextBlock {
                prev,
                seen_body: false,
            });
        }
    }

    fn find_emet_rule(&self, cmd: &str) -> Option<&EmetAnnotationRule> {
        self.emet_rules.iter().find(|r| r.command_name == cmd)
    }

    fn handle_gm_directive(&mut self, trimmed: &str, line_start: usize, next_cursor: usize) {
        let has_fence = trimmed.ends_with(":::");
        let core = if has_fence {
            trimmed.trim_end_matches(":::").trim_end()
        } else {
            trimmed
        };

        if let Some(rest) = core.strip_prefix("@lang ") {
            if let Some(code) = parse_lang_code(rest.trim()) {
                if has_fence || self.next_nonempty_is_indented(next_cursor) {
                    let prev = self.save_gm_scope();
                    self.active_lang = code;
                    self.push_gm_scope(prev, has_fence, next_cursor);
                } else {
                    self.active_lang = code;
                }
            }
        } else if let Some(rest) = core.strip_prefix("@variant ") {
            for item in rest.split(',') {
                let tag = item.trim();
                if !tag.is_empty() && !self.variants.iter().any(|x| x == tag) {
                    self.variants.push(tag.to_string());
                }
            }
        } else if let Some(rest) = core.strip_prefix("@author ") {
            self.active_authorship = if rest.trim() == "other" {
                Authorship::Other
            } else {
                Authorship::SelfAuthor
            };
        } else if core.starts_with("@style-def") {
            if has_fence {
                self.in_style_def_fence = true;
            } else if self.next_nonempty_is_indented(next_cursor) {
                self.in_style_def_indent = true;
            }
        } else if core == "@style prose" {
            self.in_quote_block = false;
            self.active_register = None;
            self.active_exclude_from_training = false;
            self.gm_scopes
                .retain(|s| matches!(s, GmScopeMode::Fence { .. }));
        } else if let Some(rest) = core.strip_prefix("@style ") {
            let style_name = rest.split_whitespace().next().unwrap_or("").trim();
            if !style_name.is_empty() {
                let prev = self.save_gm_scope();
                if style_name == "quote" {
                    self.in_quote_block = true;
                    self.active_exclude_from_training = true;
                } else {
                    self.in_quote_block = false;
                    self.active_exclude_from_training = is_non_training_register(style_name);
                }
                self.active_register = Some(style_name.to_string());
                self.push_gm_scope(prev, has_fence, next_cursor);
            }
        } else if let Some(rest) = trimmed.strip_prefix("@note:") {
            let offset = line_start + (trimmed.len() - rest.len());
            self.process_inline_span(
                rest.trim_start(),
                offset + (rest.len() - rest.trim_start().len()),
                SpanKind::Note,
                None,
                None,
            );
        } else if trimmed.contains("writing-mode") && trimmed.contains("vertical") {
            self.writing_mode = WritingMode::Vertical;
        } else if let Some(after_at) = core.strip_prefix('@') {
            let cmd = after_at
                .split(|c: char| c.is_whitespace() || c == ':' || c == '[')
                .next()
                .unwrap_or("")
                .trim();
            if let Some(rule) = self.find_emet_rule(cmd).cloned() {
                let prev = self.save_gm_scope();
                let reg_name = rule
                    .register
                    .unwrap_or_else(|| format!("cmd:{}", rule.command_name));
                self.in_quote_block = false;
                self.active_register = Some(reg_name);
                self.active_exclude_from_training = rule.exclude_from_training;
                self.push_gm_scope(prev, has_fence, next_cursor);
            }
        }
    }

    fn push_non_prose_span(&mut self, kind: SpanKind, source_range: ByteRange) {
        let id = self.next_span_id;
        self.next_span_id += 1;
        let proj_pos = self.projection.projected.len() as u32;
        self.spans.push(StructuralSpan {
            id,
            parent: None,
            kind,
            source_range,
            projected_range: ByteRange::new(proj_pos, proj_pos),
            lang: self.active_lang,
            authorship: self.active_authorship,
            speaker: None,
            register: None,
            exclude_from_training: true,
        });
    }

    /// Split `「...」` and `『...』` from narration. `next_line` is the byte offset of the
    /// following source line, from which an unclosed bracket looks ahead (`None` in table cells).
    fn process_line_into_spans(
        &mut self,
        text: &str,
        base_offset: usize,
        base_kind: SpanKind,
        next_line: Option<usize>,
    ) {
        let carry = self.dialogue_carry.take();
        if base_kind != SpanKind::Paragraph {
            self.process_inline_span(text, base_offset, base_kind, None, None);
            return;
        }

        let mut idx = 0usize;
        let mut last_split = 0usize;
        if let Some(carry) = carry {
            if base_offset < carry.close_line {
                self.dialogue_carry = Some(carry);
                self.report_unclosed(text, base_offset, next_line);
                self.push_dialogue(text, base_offset, carry.kind, None);
                return;
            }
            if let Some(close) = (base_offset == carry.close_line)
                .then(|| unpaired_close(text, carry.open, carry.close))
                .flatten()
            {
                let end = close + carry.close.len_utf8();
                self.report_unclosed(&text[..close], base_offset, next_line);
                self.push_dialogue(&text[..end], base_offset, carry.kind, None);
                idx = end;
                last_split = end;
            }
        }

        // Detect `speaker: 「...」` or standalone `「...」` / `『...』` dialogue spans.
        while idx < text.len() {
            let rest = &text[idx..];
            if rest.starts_with('「') || rest.starts_with('『') {
                let open_ch = rest.chars().next().unwrap();
                let close_ch = if open_ch == '「' { '」' } else { '』' };
                let kind = if open_ch == '『' {
                    SpanKind::Quote
                } else {
                    SpanKind::Dialogue
                };
                let speaker = detect_speaker_prefix(&text[last_split..idx]);
                if idx > last_split {
                    self.process_inline_span(
                        &text[last_split..idx],
                        base_offset + last_split,
                        SpanKind::Paragraph,
                        None,
                        None,
                    );
                }
                let after_open = idx + open_ch.len_utf8();
                if let Some(close_rel) = text[after_open..].find(close_ch) {
                    let close_end = after_open + close_rel + close_ch.len_utf8();
                    self.push_dialogue(&text[idx..close_end], base_offset + idx, kind, speaker);
                    idx = close_end;
                    last_split = close_end;
                    continue;
                }
                let end = self.bracket_end(next_line, open_ch, close_ch);
                if end == BracketEnd::Unclosed {
                    self.structural_diagnostics.push(Diagnostic {
                        path: self.path.clone(),
                        range: ByteRange::new(
                            (base_offset + idx) as u32,
                            (base_offset + after_open) as u32,
                        ),
                        severity: Severity::Error,
                        code: DiagnosticCode::builtin("P01002").unwrap(),
                        message: format!("括弧 `{}` が閉じられていません", open_ch),
                        suggestion: None,
                    });
                }
                // Every other bracket left open in the rest of the line is classified too.
                self.report_unclosed(&text[after_open..], base_offset + after_open, next_line);
                if end == BracketEnd::Unclosed {
                    break;
                }
                if let BracketEnd::ClosedOn(close_line) = end {
                    self.dialogue_carry = Some(DialogueCarry {
                        kind,
                        open: open_ch,
                        close: close_ch,
                        close_line,
                    });
                }
                self.push_dialogue(&text[idx..], base_offset + idx, kind, speaker);
                last_split = text.len();
                break;
            } else {
                let ch = rest.chars().next().unwrap();
                idx += ch.len_utf8();
            }
        }

        if last_split < text.len() {
            self.process_inline_span(
                &text[last_split..],
                base_offset + last_split,
                base_kind,
                None,
                None,
            );
        }
    }

    /// Classify an unclosed opening bracket by the lines from `next_line` (`None` in table
    /// cells, which never look ahead).
    fn bracket_end(&self, next_line: Option<usize>, open: char, close: char) -> BracketEnd {
        let in_fence = self
            .gm_scopes
            .iter()
            .any(|scope| matches!(scope, GmScopeMode::Fence { .. }));
        next_line.map_or(BracketEnd::Unclosed, |next| {
            bracket_end(self.input, self.format, in_fence, next, open, close)
        })
    }

    /// Report `P01002` for each opening bracket in `text` that its own line does not close
    /// and that the following lines neither continue nor close.
    fn report_unclosed(&mut self, text: &str, base_offset: usize, next_line: Option<usize>) {
        let unclosed: Vec<_> = unclosed_openers(text)
            .into_iter()
            .filter(|&(_, open)| {
                let close = if open == '「' { '」' } else { '』' };
                self.bracket_end(next_line, open, close) == BracketEnd::Unclosed
            })
            .collect();
        for (offset, open) in unclosed {
            let start = base_offset + offset;
            self.structural_diagnostics.push(Diagnostic {
                path: self.path.clone(),
                range: ByteRange::new(start as u32, (start + open.len_utf8()) as u32),
                severity: Severity::Error,
                code: DiagnosticCode::builtin("P01002").unwrap(),
                message: format!("括弧 `{}` が閉じられていません", open),
                suggestion: None,
            });
        }
    }

    /// A dialogue (`「`) or quotation (`『`) span in the active register, else `colloquial`.
    fn push_dialogue(
        &mut self,
        text: &str,
        base_offset: usize,
        kind: SpanKind,
        speaker: Option<String>,
    ) {
        let register = self
            .active_register
            .clone()
            .or_else(|| Some("colloquial".to_string()));
        self.process_inline_span(text, base_offset, kind, speaker, register);
    }

    fn process_inline_span(
        &mut self,
        text: &str,
        base_offset: usize,
        kind: SpanKind,
        speaker: Option<String>,
        register: Option<String>,
    ) {
        let proj_start = self.projection.projected.len() as u32;
        let mut cursor = 0usize;
        let mut seg_literal_start_src = base_offset;
        let mut seg_literal_start_proj = self.projection.projected.len() as u32;
        let mut deferred_notes: Vec<(usize, String)> = Vec::new();
        let mut deferred_rubies: Vec<(usize, usize, String)> = Vec::new();

        while cursor < text.len() {
            let rest = &text[cursor..];
            let src_here = base_offset + cursor;

            // Inline code `` `...` ``
            if rest.starts_with('`') {
                if let Some(end_rel) = rest[1..].find('`') {
                    let inner = &rest[1..1 + end_rel];
                    let total_len = 1 + end_rel + 1;
                    self.flush_literal_segment(
                        seg_literal_start_src,
                        src_here,
                        seg_literal_start_proj,
                    );
                    self.push_placeholder(
                        PlaceholderKind::InlineCode,
                        inner,
                        src_here,
                        src_here + total_len,
                        text,
                        cursor,
                        cursor + total_len,
                    );
                    cursor += total_len;
                    seg_literal_start_src = base_offset + cursor;
                    seg_literal_start_proj = self.projection.projected.len() as u32;
                    continue;
                }
            }

            // Inline math `$...$`
            if rest.starts_with('$') && !rest.starts_with("$$") {
                if let Some(end_rel) = rest[1..].find('$') {
                    let inner = &rest[1..1 + end_rel];
                    let total_len = 1 + end_rel + 1;
                    self.flush_literal_segment(
                        seg_literal_start_src,
                        src_here,
                        seg_literal_start_proj,
                    );
                    self.push_placeholder(
                        PlaceholderKind::ExprOrMath,
                        inner,
                        src_here,
                        src_here + total_len,
                        text,
                        cursor,
                        cursor + total_len,
                    );
                    cursor += total_len;
                    seg_literal_start_src = base_offset + cursor;
                    seg_literal_start_proj = self.projection.projected.len() as u32;
                    continue;
                }
            }

            // Golem backslash escape (`\[`, `\]`, `\\`, `\|`, ...) outside `[...]`.
            if self.format == InputFormat::GolemGm && rest.starts_with('\\') && rest.len() >= 2 {
                let after_bs = &rest[1..];
                if let Some(esc_ch) = after_bs.chars().next() {
                    if is_gm_escapable_char(esc_ch) {
                        self.flush_literal_segment(
                            seg_literal_start_src,
                            src_here,
                            seg_literal_start_proj,
                        );
                        let p0 = self.projection.projected.len() as u32;
                        self.projection.projected.push(esc_ch);
                        let p1 = self.projection.projected.len() as u32;
                        let char_len = esc_ch.len_utf8();
                        self.projection.segments.push(ProjectionSegment {
                            proj_start: p0,
                            proj_end: p1,
                            src_start: (src_here + 1) as u32,
                            src_end: (src_here + 1 + char_len) as u32,
                            placeholder_id: None,
                        });
                        cursor += 1 + char_len;
                        seg_literal_start_src = base_offset + cursor;
                        seg_literal_start_proj = self.projection.projected.len() as u32;
                        continue;
                    }
                }
            }

            // Golem number sugar `##N##`
            if self.format == InputFormat::GolemGm && rest.starts_with("##") {
                if let Some(end_rel) = rest[2..].find("##") {
                    let inner = &rest[2..2 + end_rel];
                    let total_len = 2 + end_rel + 2;
                    self.flush_literal_segment(
                        seg_literal_start_src,
                        src_here,
                        seg_literal_start_proj,
                    );
                    self.push_placeholder(
                        PlaceholderKind::NumberPlaceholder,
                        inner,
                        src_here,
                        src_here + total_len,
                        text,
                        cursor,
                        cursor + total_len,
                    );
                    cursor += total_len;
                    seg_literal_start_src = base_offset + cursor;
                    seg_literal_start_proj = self.projection.projected.len() as u32;
                    continue;
                }
            }

            // Golem inline commands `[...]` or Wikilink `[[...]]`
            if rest.starts_with("[[") {
                if let Some(end_rel) = rest[2..].find("]]") {
                    let inner = &rest[2..2 + end_rel];
                    let total_len = 2 + end_rel + 2;
                    self.flush_literal_segment(
                        seg_literal_start_src,
                        src_here,
                        seg_literal_start_proj,
                    );
                    if let Some((_target, alias)) = inner.split_once('|') {
                        let p0 = self.projection.projected.len() as u32;
                        self.projection.projected.push_str(alias);
                        let p1 = self.projection.projected.len() as u32;
                        let alias_start = src_here + 2 + (_target.len() + 1);
                        self.projection.segments.push(ProjectionSegment {
                            proj_start: p0,
                            proj_end: p1,
                            src_start: alias_start as u32,
                            src_end: (alias_start + alias.len()) as u32,
                            placeholder_id: None,
                        });
                    } else {
                        self.push_placeholder(
                            PlaceholderKind::BareUrlOrLinkTarget,
                            inner,
                            src_here,
                            src_here + total_len,
                            text,
                            cursor,
                            cursor + total_len,
                        );
                    }
                    cursor += total_len;
                    seg_literal_start_src = base_offset + cursor;
                    seg_literal_start_proj = self.projection.projected.len() as u32;
                    continue;
                }
            }

            if rest.starts_with("[=") && self.format == InputFormat::GolemGm {
                if let Some(end_rel) = find_unescaped_close_bracket(rest) {
                    let inner = rest[2..end_rel].trim();
                    let total_len = end_rel + 1;
                    self.flush_literal_segment(
                        seg_literal_start_src,
                        src_here,
                        seg_literal_start_proj,
                    );
                    self.push_placeholder(
                        PlaceholderKind::ExprOrMath,
                        inner,
                        src_here,
                        src_here + total_len,
                        text,
                        cursor,
                        cursor + total_len,
                    );
                    cursor += total_len;
                    seg_literal_start_src = base_offset + cursor;
                    seg_literal_start_proj = self.projection.projected.len() as u32;
                    continue;
                }
            }

            if rest.starts_with('[') {
                let bracket_end = if self.format == InputFormat::GolemGm {
                    if rest.starts_with("[code:") {
                        find_unescaped_close_bracket(rest)
                    } else {
                        find_matching_gm_bracket(rest)
                            .or_else(|| find_unescaped_close_bracket(rest))
                    }
                } else {
                    rest.find(']')
                };
                if let Some(end_rel) = bracket_end {
                    let inner = &rest[1..end_rel];
                    let total_len = end_rel + 1;

                    // Markdown academic citation `[@key]`
                    if inner.starts_with('@') {
                        self.flush_literal_segment(
                            seg_literal_start_src,
                            src_here,
                            seg_literal_start_proj,
                        );
                        self.push_placeholder(
                            PlaceholderKind::RefOrCitation,
                            inner,
                            src_here,
                            src_here + total_len,
                            text,
                            cursor,
                            cursor + total_len,
                        );
                        cursor += total_len;
                        seg_literal_start_src = base_offset + cursor;
                        seg_literal_start_proj = self.projection.projected.len() as u32;
                        continue;
                    }

                    // Markdown footnote reference `[^1]`
                    if inner.starts_with('^') {
                        self.flush_literal_segment(
                            seg_literal_start_src,
                            src_here,
                            seg_literal_start_proj,
                        );
                        self.push_transparent(src_here, src_here + total_len);
                        cursor += total_len;
                        seg_literal_start_src = base_offset + cursor;
                        seg_literal_start_proj = self.projection.projected.len() as u32;
                        continue;
                    }

                    // Markdown link `[label](url)`
                    if rest[end_rel + 1..].starts_with('(') {
                        if let Some(url_end) = rest[end_rel + 2..].find(')') {
                            let link_total = end_rel + 1 + 1 + url_end + 1;
                            self.flush_literal_segment(
                                seg_literal_start_src,
                                src_here,
                                seg_literal_start_proj,
                            );
                            let p0 = self.projection.projected.len() as u32;
                            self.projection.projected.push_str(inner);
                            let p1 = self.projection.projected.len() as u32;
                            self.projection.segments.push(ProjectionSegment {
                                proj_start: p0,
                                proj_end: p1,
                                src_start: (src_here + 1) as u32,
                                src_end: (src_here + 1 + inner.len()) as u32,
                                placeholder_id: None,
                            });
                            cursor += link_total;
                            seg_literal_start_src = base_offset + cursor;
                            seg_literal_start_proj = self.projection.projected.len() as u32;
                            continue;
                        }
                    }

                    // Golem commands: `[ruby reading: base]`, `[note: ...]`, `[cite ...]`, `[hide: ...]`, `[index ...]`
                    if self.format == InputFormat::GolemGm {
                        if let Some(handled) = self.handle_gm_inline(
                            inner,
                            src_here,
                            total_len,
                            text,
                            cursor,
                            seg_literal_start_src,
                            seg_literal_start_proj,
                            &mut deferred_notes,
                            &mut deferred_rubies,
                        ) {
                            cursor += handled;
                            seg_literal_start_src = base_offset + cursor;
                            seg_literal_start_proj = self.projection.projected.len() as u32;
                            continue;
                        }
                    }
                }
            }

            // Bare URL (`https://...` or `http://...`)
            if rest.starts_with("https://") || rest.starts_with("http://") {
                let url_len = rest
                    .find(|c: char| {
                        c.is_whitespace() || matches!(c, '）' | ')' | '」' | '。' | '、' | ',')
                    })
                    .unwrap_or(rest.len());
                let inner = &rest[..url_len];
                self.flush_literal_segment(seg_literal_start_src, src_here, seg_literal_start_proj);
                self.push_placeholder(
                    PlaceholderKind::BareUrlOrLinkTarget,
                    inner,
                    src_here,
                    src_here + url_len,
                    text,
                    cursor,
                    cursor + url_len,
                );
                cursor += url_len;
                seg_literal_start_src = base_offset + cursor;
                seg_literal_start_proj = self.projection.projected.len() as u32;
                continue;
            }

            let ch = rest.chars().next().unwrap();
            self.projection.projected.push(ch);
            cursor += ch.len_utf8();
        }

        self.flush_literal_segment(
            seg_literal_start_src,
            base_offset + text.len(),
            seg_literal_start_proj,
        );

        let eff_register = register.or_else(|| self.active_register.clone());
        let proj_end = self.projection.projected.len() as u32;
        if proj_end > proj_start || !text.is_empty() {
            let span_id = self.next_span_id;
            self.next_span_id += 1;
            let exclude_from_training = self.active_authorship == Authorship::Other
                || self.active_exclude_from_training
                || matches!(
                    kind,
                    SpanKind::Quote | SpanKind::CodeBlock | SpanKind::Frontmatter
                );
            self.spans.push(StructuralSpan {
                id: span_id,
                parent: None,
                kind,
                source_range: ByteRange::new(base_offset as u32, (base_offset + text.len()) as u32),
                projected_range: ByteRange::new(proj_start, proj_end),
                lang: self.active_lang,
                authorship: self.active_authorship,
                speaker,
                register: eff_register,
                exclude_from_training,
            });
            self.split_sentences(span_id, proj_start, proj_end);
        }

        // Emit isolated spans for `[ruby]` readings and `[note]` bodies.
        for (s_off, e_off, reading) in deferred_rubies {
            let span_id = self.next_span_id;
            self.next_span_id += 1;
            let p0 = self.projection.projected.len() as u32;
            self.spans.push(StructuralSpan {
                id: span_id,
                parent: None,
                kind: SpanKind::RubyReading,
                source_range: ByteRange::new(s_off as u32, e_off as u32),
                projected_range: ByteRange::new(p0, p0),
                lang: self.active_lang,
                authorship: self.active_authorship,
                speaker: None,
                register: Some(reading),
                exclude_from_training: true,
            });
        }
        for (note_off, note_body) in deferred_notes {
            self.projection.projected.push('\n');
            self.process_inline_span(&note_body, note_off, SpanKind::Note, None, None);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_gm_inline(
        &mut self,
        inner: &str,
        src_here: usize,
        total_len: usize,
        text: &str,
        cursor: usize,
        seg_literal_start_src: usize,
        seg_literal_start_proj: u32,
        deferred_notes: &mut Vec<(usize, String)>,
        deferred_rubies: &mut Vec<(usize, usize, String)>,
    ) -> Option<usize> {
        if let Some((head, body)) = inner.split_once(':') {
            let cmd = head.trim();
            let body_trimmed = body.trim();
            if let Some(yomi) = cmd.strip_prefix("ruby ") {
                self.flush_literal_segment(seg_literal_start_src, src_here, seg_literal_start_proj);
                let p0 = self.projection.projected.len() as u32;
                self.projection.projected.push_str(body_trimmed);
                let p1 = self.projection.projected.len() as u32;
                let colon_pos = src_here + 1 + head.len() + 1;
                let lead_ws = body.len() - body.trim_start().len();
                let b_start = colon_pos + lead_ws;
                self.projection.segments.push(ProjectionSegment {
                    proj_start: p0,
                    proj_end: p1,
                    src_start: b_start as u32,
                    src_end: (b_start + body_trimmed.len()) as u32,
                    placeholder_id: None,
                });
                deferred_rubies.push((
                    src_here + 6,
                    src_here + 1 + head.len(),
                    yomi.trim().to_string(),
                ));
                return Some(total_len);
            }
            if cmd == "note" || cmd == "sidenote" || cmd == "endnote" {
                self.flush_literal_segment(seg_literal_start_src, src_here, seg_literal_start_proj);
                self.push_transparent(src_here, src_here + total_len);
                let note_off =
                    src_here + 1 + head.len() + 1 + (body.len() - body.trim_start().len());
                deferred_notes.push((note_off, body_trimmed.to_string()));
                return Some(total_len);
            }
            if cmd == "cite" || cmd == "cites" {
                self.flush_literal_segment(seg_literal_start_src, src_here, seg_literal_start_proj);
                self.push_placeholder(
                    PlaceholderKind::RefOrCitation,
                    body_trimmed,
                    src_here,
                    src_here + total_len,
                    text,
                    cursor,
                    cursor + total_len,
                );
                return Some(total_len);
            }
            if cmd == "hide" {
                self.flush_literal_segment(seg_literal_start_src, src_here, seg_literal_start_proj);
                self.push_placeholder(
                    PlaceholderKind::RedactedPlaceholder,
                    "redacted",
                    src_here,
                    src_here + total_len,
                    text,
                    cursor,
                    cursor + total_len,
                );
                return Some(total_len);
            }
            if cmd == "code" || cmd.starts_with("style ") {
                if cmd == "code" {
                    self.flush_literal_segment(
                        seg_literal_start_src,
                        src_here,
                        seg_literal_start_proj,
                    );
                    self.push_placeholder(
                        PlaceholderKind::InlineCode,
                        body_trimmed,
                        src_here,
                        src_here + total_len,
                        text,
                        cursor,
                        cursor + total_len,
                    );
                } else {
                    let style_name = cmd.strip_prefix("style ").unwrap_or("").trim().to_string();
                    let emet_match = self.find_emet_rule(&style_name).cloned();
                    let reg_name = emet_match
                        .as_ref()
                        .and_then(|r| r.register.clone())
                        .unwrap_or_else(|| style_name.clone());
                    let exclude = emet_match
                        .as_ref()
                        .map(|r| r.exclude_from_training)
                        .unwrap_or_else(|| is_non_training_register(&reg_name));
                    self.flush_literal_segment(
                        seg_literal_start_src,
                        src_here,
                        seg_literal_start_proj,
                    );
                    let p0 = self.projection.projected.len() as u32;
                    self.projection.projected.push_str(body_trimmed);
                    let p1 = self.projection.projected.len() as u32;
                    let b_start =
                        src_here + 1 + head.len() + 1 + (body.len() - body.trim_start().len());
                    self.projection.segments.push(ProjectionSegment {
                        proj_start: p0,
                        proj_end: p1,
                        src_start: b_start as u32,
                        src_end: (b_start + body_trimmed.len()) as u32,
                        placeholder_id: None,
                    });
                    if !reg_name.is_empty() && reg_name != "prose" {
                        self.inline_registers.push(InlineRegisterSpan {
                            source_range: ByteRange::new(
                                src_here as u32,
                                (src_here + total_len) as u32,
                            ),
                            register: reg_name,
                            exclude_from_training: exclude,
                        });
                    }
                }
                return Some(total_len);
            }
            if let Some(rule) = self.find_emet_rule(cmd).cloned() {
                let reg_name = rule
                    .register
                    .unwrap_or_else(|| format!("cmd:{}", rule.command_name));
                self.flush_literal_segment(seg_literal_start_src, src_here, seg_literal_start_proj);
                let p0 = self.projection.projected.len() as u32;
                self.projection.projected.push_str(body_trimmed);
                let p1 = self.projection.projected.len() as u32;
                let b_start =
                    src_here + 1 + head.len() + 1 + (body.len() - body.trim_start().len());
                self.projection.segments.push(ProjectionSegment {
                    proj_start: p0,
                    proj_end: p1,
                    src_start: b_start as u32,
                    src_end: (b_start + body_trimmed.len()) as u32,
                    placeholder_id: None,
                });
                self.inline_registers.push(InlineRegisterSpan {
                    source_range: ByteRange::new(src_here as u32, (src_here + total_len) as u32),
                    register: reg_name,
                    exclude_from_training: rule.exclude_from_training,
                });
                return Some(total_len);
            }
        }

        if inner.starts_with("index ") || inner == "index" {
            self.flush_literal_segment(seg_literal_start_src, src_here, seg_literal_start_proj);
            self.push_transparent(src_here, src_here + total_len);
            return Some(total_len);
        }
        if inner.starts_with("cite ") || inner.starts_with("ref-title ") {
            self.flush_literal_segment(seg_literal_start_src, src_here, seg_literal_start_proj);
            self.push_placeholder(
                PlaceholderKind::RefOrCitation,
                inner,
                src_here,
                src_here + total_len,
                text,
                cursor,
                cursor + total_len,
            );
            return Some(total_len);
        }
        if inner.starts_with("number-text ")
            || inner.starts_with("ref-number ")
            || inner.starts_with("ref-page ")
        {
            self.flush_literal_segment(seg_literal_start_src, src_here, seg_literal_start_proj);
            self.push_placeholder(
                PlaceholderKind::NumberPlaceholder,
                inner,
                src_here,
                src_here + total_len,
                text,
                cursor,
                cursor + total_len,
            );
            return Some(total_len);
        }
        None
    }

    fn flush_literal_segment(&mut self, src_start: usize, src_end: usize, proj_start: u32) {
        let proj_end = self.projection.projected.len() as u32;
        if proj_end > proj_start || src_end > src_start {
            self.projection.segments.push(ProjectionSegment {
                proj_start,
                proj_end,
                src_start: src_start as u32,
                src_end: src_end as u32,
                placeholder_id: None,
            });
        }
    }

    fn push_transparent(&mut self, src_start: usize, src_end: usize) {
        let id = self.next_placeholder_id;
        self.next_placeholder_id += 1;
        let range = ByteRange::new(src_start as u32, src_end as u32);
        let p = self.projection.projected.len() as u32;
        self.projection.transparent_source_ranges.push(range);
        self.projection.placeholders.push(PlaceholderEntry {
            id,
            kind: PlaceholderKind::TransparentAnchor,
            source_range: range,
            projected_range: ByteRange::new(p, p),
            numeric_context: false,
            followed_by_case_particle: false,
            en_hint: EnNumberHint::SingularConsonant,
            ko_batchim: BatchimHint::Unknown,
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn push_placeholder(
        &mut self,
        kind: PlaceholderKind,
        inner: &str,
        src_start: usize,
        src_end: usize,
        line_text: &str,
        cursor: usize,
        after: usize,
    ) {
        let id = self.next_placeholder_id;
        self.next_placeholder_id += 1;
        let sym = kind.pseudo_symbol();
        let proj_start = self.projection.projected.len() as u32;
        self.projection.projected.push_str(sym);
        let proj_end = self.projection.projected.len() as u32;

        let before_str = &line_text[..cursor];
        let after_str = &line_text[after..];
        let numeric_context = kind == PlaceholderKind::NumberPlaceholder
            || ((before_str.ends_with('第') || before_str.ends_with('約'))
                && after_str
                    .chars()
                    .next()
                    .is_some_and(|c| matches!(c, '章' | '節' | '版' | '年' | '回' | '個' | '件')));

        let followed_by_case_particle = after_str.chars().next().is_some_and(|c| {
            matches!(
                c,
                'が' | 'を' | 'に' | 'で' | 'と' | 'は' | 'の' | 'へ' | 'も'
            )
        });

        let en_hint = infer_en_hint(inner);
        let ko_batchim = infer_ko_batchim(kind, inner);

        self.projection.segments.push(ProjectionSegment {
            proj_start,
            proj_end,
            src_start: src_start as u32,
            src_end: src_end as u32,
            placeholder_id: Some(id),
        });
        self.projection.placeholders.push(PlaceholderEntry {
            id,
            kind,
            source_range: ByteRange::new(src_start as u32, src_end as u32),
            projected_range: ByteRange::new(proj_start, proj_end),
            numeric_context,
            followed_by_case_particle,
            en_hint,
            ko_batchim,
        });
    }

    fn split_sentences(&mut self, span_id: u32, proj_start: u32, proj_end: u32) {
        let slice = &self.projection.projected[proj_start as usize..proj_end as usize];
        let mut s_rel = 0usize;
        for (idx, ch) in slice.char_indices() {
            let is_end = matches!(ch, '。' | '！' | '？' | '!' | '?')
                || (ch == '.'
                    && !slice[..idx].ends_with("http")
                    && slice[idx + 1..]
                        .chars()
                        .next()
                        .is_none_or(|n| n.is_whitespace() || n == '"' || n == ')'));
            if is_end {
                let e_rel = idx + ch.len_utf8();
                let p_range = ByteRange::new(proj_start + s_rel as u32, proj_start + e_rel as u32);
                let src_range = self.projection.to_source_range(p_range);
                let id = self.next_sentence_id;
                self.next_sentence_id += 1;
                self.sentences.push(Sentence {
                    id,
                    span_id,
                    source_range: src_range,
                    projected_range: p_range,
                    summary_mask: 0,
                });
                s_rel = e_rel;
            }
        }
        if s_rel < slice.len() {
            let p_range = ByteRange::new(proj_start + s_rel as u32, proj_end);
            let src_range = self.projection.to_source_range(p_range);
            let id = self.next_sentence_id;
            self.next_sentence_id += 1;
            self.sentences.push(Sentence {
                id,
                span_id,
                source_range: src_range,
                projected_range: p_range,
                summary_mask: 0,
            });
        }
    }
}

fn is_pipe_table_row(trimmed: &str) -> bool {
    if !trimmed.starts_with('|') {
        return false;
    }
    let bytes = trimmed.as_bytes();
    let mut escaped = false;
    let mut pipe_count = 0usize;
    for &b in bytes {
        if escaped {
            escaped = false;
            continue;
        }
        if b == b'\\' {
            escaped = true;
            continue;
        }
        if b == b'|' {
            pipe_count += 1;
            if pipe_count >= 2 {
                return true;
            }
        }
    }
    false
}

fn is_pipe_table_separator(trimmed: &str) -> bool {
    let mut has_dash = false;
    for ch in trimmed.chars() {
        match ch {
            '|' | ':' | ' ' | '\t' => {}
            '-' => has_dash = true,
            _ => return false,
        }
    }
    has_dash
}

fn split_table_row_cells<'a>(
    line: &'a str,
    line_start: usize,
    is_gm: bool,
) -> Vec<(usize, &'a str)> {
    let mut out = Vec::new();
    let mut cell_start = 0usize;
    let mut in_backtick = false;
    let mut bracket_depth = 0usize;
    let mut escaped = false;
    let bytes = line.as_bytes();

    for (idx, &b) in bytes.iter().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        if b == b'\\' {
            escaped = true;
            continue;
        }
        if b == b'`' && bracket_depth == 0 {
            in_backtick = !in_backtick;
            continue;
        }
        if is_gm && !in_backtick {
            if b == b'[' {
                bracket_depth += 1;
                continue;
            } else if b == b']' && bracket_depth > 0 {
                bracket_depth -= 1;
                continue;
            }
        }
        if b == b'|' && !in_backtick && bracket_depth == 0 {
            let raw_cell = &line[cell_start..idx];
            let trimmed = raw_cell.trim();
            if !trimmed.is_empty() {
                let lead = raw_cell.len() - raw_cell.trim_start().len();
                out.push((line_start + cell_start + lead, trimmed));
            }
            cell_start = idx + 1;
        }
    }
    if cell_start < line.len() {
        let raw_cell = &line[cell_start..];
        let trimmed = raw_cell.trim();
        if !trimmed.is_empty() {
            let lead = raw_cell.len() - raw_cell.trim_start().len();
            out.push((line_start + cell_start + lead, trimmed));
        }
    }
    out
}

fn is_gm_escapable_char(ch: char) -> bool {
    matches!(
        ch,
        '[' | ']' | '\\' | '|' | '@' | '#' | '%' | '*' | '_' | '`' | '~' | ':'
    )
}

fn find_unescaped_close_bracket(rest: &str) -> Option<usize> {
    let bytes = rest.as_bytes();
    let mut i = 1usize;
    let mut escaped = false;
    while i < bytes.len() {
        let b = bytes[i];
        if escaped {
            escaped = false;
        } else if b == b'\\' {
            escaped = true;
        } else if b == b']' {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn find_matching_gm_bracket(rest: &str) -> Option<usize> {
    let bytes = rest.as_bytes();
    let mut depth = 0usize;
    let mut escaped = false;
    for (i, &b) in bytes.iter().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        if b == b'\\' {
            escaped = true;
            continue;
        }
        if b == b'[' {
            depth += 1;
        } else if b == b']' {
            if depth > 0 {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
        }
    }
    None
}

fn is_non_training_register(reg: &str) -> bool {
    matches!(
        reg,
        "quote"
            | "weird"
            | "igen"
            | "xenoglossia"
            | "kuzushi"
            | "fragment"
            | "broken"
            | "monologue"
    )
}

/// Source lines from byte offset `start`, each with its own start offset and without `\r`.
fn lines_from(input: &str, start: usize) -> impl Iterator<Item = (usize, &str)> {
    input[start..].split('\n').scan(start, |offset, raw| {
        let line_start = *offset;
        *offset += raw.len() + 1;
        Some((line_start, raw.strip_suffix('\r').unwrap_or(raw)))
    })
}

/// A line that is not a paragraph line: the bracket lookahead stops there. A `:::` line
/// closes a Golem fence only inside one; elsewhere it is a paragraph line.
fn ends_bracket_lookahead(line: &str, format: InputFormat, in_fence: bool) -> bool {
    let trimmed = line.trim();
    trimmed.starts_with('#')
        || trimmed.starts_with('>')
        || line.trim_start().starts_with("```")
        || (matches!(format, InputFormat::Markdown | InputFormat::GolemGm)
            && is_pipe_table_row(trimmed))
        || (format == InputFormat::GolemGm
            && (trimmed.starts_with('@')
                || trimmed.starts_with("%%")
                || (in_fence && trimmed == ":::")))
}

/// Byte offset of the first closing bracket in `line` not paired with an opening one before it.
fn unpaired_close(line: &str, open: char, close: char) -> Option<usize> {
    line.char_indices()
        .scan(0usize, |depth, (offset, ch)| {
            Some(if ch == open {
                *depth += 1;
                None
            } else if ch == close && *depth == 0 {
                Some(offset)
            } else {
                if ch == close {
                    *depth -= 1;
                }
                None
            })
        })
        .flatten()
        .next()
}

/// Opening brackets in `text` with no closing bracket of their kind after them in `text`,
/// pairing each closing bracket with the nearest open one before it.
fn unclosed_openers(text: &str) -> Vec<(usize, char)> {
    text.char_indices()
        .fold(Vec::new(), |mut open: Vec<(usize, char)>, (offset, ch)| {
            match ch {
                '「' | '『' => open.push((offset, ch)),
                '」' | '』' => {
                    let opener = if ch == '」' { '「' } else { '『' };
                    if let Some(index) = open.iter().rposition(|&(_, o)| o == opener) {
                        open.remove(index);
                    }
                }
                _ => {}
            }
            open
        })
}

/// Classify an opening bracket left unclosed at the end of a line by the lines from `next`.
fn bracket_end(
    input: &str,
    format: InputFormat,
    in_fence: bool,
    next: usize,
    open: char,
    close: char,
) -> BracketEnd {
    lines_from(input, next)
        .filter(|(_, line)| !line.trim().is_empty())
        .take(BRACKET_LOOKAHEAD_LINES)
        .enumerate()
        .find_map(|(index, (start, line))| {
            if ends_bracket_lookahead(line, format, in_fence) {
                Some(BracketEnd::Unclosed)
            } else if line.trim_start().starts_with(open) {
                Some(if index == 0 {
                    BracketEnd::Continued
                } else {
                    BracketEnd::Unclosed
                })
            } else {
                unpaired_close(line, open, close).map(|_| BracketEnd::ClosedOn(start))
            }
        })
        .unwrap_or(BracketEnd::Unclosed)
}

fn detect_speaker_prefix(prefix: &str) -> Option<String> {
    let trimmed = prefix.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(name) = trimmed
        .strip_suffix(':')
        .or_else(|| trimmed.strip_suffix('：'))
    {
        let n = name.trim();
        if !n.is_empty() {
            return Some(n.to_string());
        }
    }
    None
}

fn parse_lang_code(s: &str) -> Option<LangCode> {
    match s {
        "ja" | "jpn" => Some(LangCode::Ja),
        "en" | "eng" => Some(LangCode::En),
        "zh" | "zh-Hans" | "zh-Hant" => Some(LangCode::Zh),
        "ko" | "kor" => Some(LangCode::Ko),
        "jbo" => Some(LangCode::Jbo),
        _ => None,
    }
}

fn infer_en_hint(inner: &str) -> EnNumberHint {
    let trimmed = inner.trim();
    if trimmed.eq_ignore_ascii_case("x")
        || trimmed.starts_with(|c: char| {
            matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'A' | 'E' | 'I' | 'O' | 'U')
        })
    {
        EnNumberHint::SingularVowel
    } else if trimmed.ends_with('s') && trimmed.len() > 2 {
        EnNumberHint::Plural
    } else {
        EnNumberHint::SingularConsonant
    }
}

fn infer_ko_batchim(kind: PlaceholderKind, inner: &str) -> BatchimHint {
    match kind {
        PlaceholderKind::NumberPlaceholder => match inner.trim() {
            "1" | "3" | "6" | "7" | "8" | "10" | "100" | "1000" => BatchimHint::Yes,
            "2" | "4" | "5" | "9" => BatchimHint::No,
            _ => BatchimHint::Unknown,
        },
        PlaceholderKind::InlineCode => {
            if let Some(last) = inner.trim().chars().last() {
                match last.to_ascii_lowercase() {
                    'l' | 'm' | 'n' | 'r' | 'b' | 'p' | 'k' | 't' | 'g' | 'd' => BatchimHint::Yes,
                    'a' | 'e' | 'i' | 'o' | 'u' | 'y' | 'w' => BatchimHint::No,
                    _ => BatchimHint::Unknown,
                }
            } else {
                BatchimHint::Unknown
            }
        }
        _ => BatchimHint::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn transparent_anchor_joins_adjacent_japanese_text() {
        let src = "語[index a]を見る。";
        let out = parse_document("test.gm", src, InputFormat::GolemGm, LangCode::Ja, "m");
        assert_eq!(out.ir.projection.projected, "語を見る。");
        assert_eq!(out.ir.projection.transparent_source_ranges.len(), 1);
    }

    #[test]
    fn numeric_expr_and_dual_cite_flags() {
        let src = "第[= version]版で[cite a]が述べる[cite b]。";
        let out = parse_document("test.gm", src, InputFormat::GolemGm, LangCode::Ja, "m");
        let phs = &out.ir.projection.placeholders;
        assert_eq!(phs.len(), 3);
        assert!(phs[0].numeric_context);
        assert!(phs[1].followed_by_case_particle);
        assert!(!phs[2].followed_by_case_particle);
    }

    #[test]
    fn ruby_and_note_extraction() {
        let src = "[ruby かな: 漢字]を読む[note: これは注釈です。]。";
        let out = parse_document("test.gm", src, InputFormat::GolemGm, LangCode::Ja, "m");
        assert!(out.ir.projection.projected.contains("漢字を読む。"));
        assert!(out.ir.spans.iter().any(|s| s.kind == SpanKind::RubyReading));
        assert!(out.ir.spans.iter().any(|s| s.kind == SpanKind::Note));
    }

    #[test]
    fn gm_pipe_table_and_escaped_brackets_isolate_columns() {
        let src = "| エラー | 説明 | 対処 |\n| --- | --- | --- |\n| G01021 | \\[ の後にはコマンド名か = が必要です | 本文の [code: \\[] を [code: \\\\[] と書きます |\n";
        let out = parse_document("errors.gm", src, InputFormat::GolemGm, LangCode::Ja, "m");
        assert_eq!(
            out.ir.sentences.len(),
            6,
            "expected 3 header cells + 3 row cells"
        );
        assert!(
            out.ir
                .projection
                .projected
                .contains("[ の後にはコマンド名か = が必要です")
        );
        assert!(!out.ir.projection.projected.contains("---"));
        assert_eq!(out.ir.projection.placeholders.len(), 2);
    }

    #[test]
    fn gm_style_emet_blocks_and_inline_registers() {
        let rules = vec![EmetAnnotationRule {
            command_name: "ritual_chant".to_string(),
            is_block: true,
            register: Some("xenoglossia".to_string()),
            disable: vec!["P02001".to_string(), "P02005".to_string()],
            exclude_from_training: true,
        }];
        let src = "@import ritual.emet * as r\n\n@style-def ritual\n  color: red\n\n@ritual_chant :::\n呪いの言葉が響く。\n:::\n\n通常の[style igen: 崩れた囁き]を聞く。\n";
        let imports = extract_gm_imports(src);
        assert_eq!(imports.len(), 1);
        assert_eq!(imports[0].path, "ritual.emet");
        assert_eq!(imports[0].namespace.as_deref(), Some("r"));

        let out = parse_document_with_emet(
            "story.gm",
            src,
            InputFormat::GolemGm,
            LangCode::Ja,
            "m",
            &rules,
        );
        assert!(
            out.ir
                .spans
                .iter()
                .any(|s| s.register.as_deref() == Some("xenoglossia") && s.exclude_from_training)
        );
        assert!(
            !out.ir.projection.projected.contains("color: red"),
            "@style-def body must not leak into projected prose: {}",
            out.ir.projection.projected
        );
        assert_eq!(out.ir.inline_registers.len(), 1);
        assert_eq!(out.ir.inline_registers[0].register, "igen");
        assert!(out.ir.inline_registers[0].exclude_from_training);
    }
}
