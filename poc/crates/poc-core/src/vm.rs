use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::diag::{Diagnostic, DiagnosticCode, FixSuggestion, Severity};
use crate::ir::{DocumentIr, PosCategory, SpanKind, Token, WritingMode};
use crate::span::ByteRange;

/// Rule scope filter (`Scope` selector bitmask + writing-mode suppression).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScopePolicy {
    pub allowed_span_mask: u64,
    pub skip_in_vertical: bool,
}

impl Default for ScopePolicy {
    fn default() -> Self {
        Self {
            // Default: prose/heading/paragraph/note only; exclude code_block & dialogue unless opted in.
            allowed_span_mask: SpanKind::Heading.scope_bit()
                | SpanKind::Paragraph.scope_bit()
                | SpanKind::Note.scope_bit(),
            skip_in_vertical: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrhRule {
    pub code: DiagnosticCode,
    pub severity: Severity,
    pub pattern: String,
    pub expected: String,
    pub scope: ScopePolicy,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenMatcher {
    ExactSurface(&'static str),
    Pos(PosCategory),
    Lemma(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenPairGuard {
    None,
    DoubleParticle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenSequenceRule {
    pub code: DiagnosticCode,
    pub severity: Severity,
    pub sequence: Vec<TokenMatcher>,
    pub guard: TokenPairGuard,
    pub target_index: usize,
    pub respect_hard_boundary: bool,
    pub scope: ScopePolicy,
    pub replacement: Option<&'static str>,
    pub message: &'static str,
}

/// Unified Match VM compiling prh surface rules, token patterns, and dependency checks.
#[derive(Debug, Default, Clone)]
pub struct UnifiedMatchVm {
    pub prh_rules: Vec<PrhRule>,
    pub token_rules: Vec<TokenSequenceRule>,
    pub max_dep_distance: Option<u32>,
    pub suppress_dialogue_normative: bool,
}

impl UnifiedMatchVm {
    pub fn evaluate(&self, ir: &DocumentIr) -> Vec<Diagnostic> {
        let mut out = Vec::new();
        let vertical = ir.header.writing_mode == WritingMode::Vertical;

        for span in &ir.spans {
            if matches!(
                span.kind,
                SpanKind::CodeBlock | SpanKind::Frontmatter | SpanKind::RubyReading
            ) {
                continue;
            }
            if self.suppress_dialogue_normative
                && matches!(span.kind, SpanKind::Dialogue | SpanKind::Quote)
            {
                continue;
            }

            let span_bit = span.kind.scope_bit();
            let s_start = span.projected_range.start as usize;
            let s_end = (span.projected_range.end as usize).min(ir.projection.projected.len());
            if s_start >= s_end {
                continue;
            }
            let slice = &ir.projection.projected[s_start..s_end];

            for rule in &self.prh_rules {
                if (rule.scope.allowed_span_mask & span_bit) == 0 {
                    continue;
                }
                if vertical && rule.scope.skip_in_vertical {
                    continue;
                }
                if rule.pattern.is_empty() {
                    continue;
                }
                let mut pos = 0usize;
                while let Some(found) = slice[pos..].find(&rule.pattern) {
                    let abs_start = (s_start + pos + found) as u32;
                    let abs_end = abs_start + rule.pattern.len() as u32;
                    let src_range = ir
                        .projection
                        .to_source_range(ByteRange::new(abs_start, abs_end));
                    // Never fire inside a placeholder entry.
                    if ir.projection.placeholder_at_projected(abs_start).is_none() {
                        out.push(Diagnostic {
                            path: ir.header.path.clone(),
                            range: src_range,
                            severity: rule.severity,
                            code: rule.code.clone(),
                            message: rule.message.clone(),
                            suggestion: Some(FixSuggestion {
                                range: src_range,
                                replacement: rule.expected.clone(),
                                title: rule.expected.clone(),
                                priority: 10,
                            }),
                        });
                    }
                    pos += found + rule.pattern.len();
                }
            }
        }

        // Build O(1) lookup table from `span.id -> span.kind.scope_bit()` and group tokens by `sentence_id` in O(T).
        let max_span_id = ir.spans.iter().map(|s| s.id as usize).max().unwrap_or(0);
        let mut span_bits = alloc::vec![SpanKind::Paragraph.scope_bit(); max_span_id + 1];
        for s in &ir.spans {
            span_bits[s.id as usize] = s.kind.scope_bit();
        }
        let num_sents = ir.sentences.len();
        let mut by_sent: Vec<Vec<&Token>> = (0..num_sents).map(|_| Vec::new()).collect();
        for tok in &ir.tokens {
            let sid = tok.sentence_id as usize;
            if let Some(bucket) = by_sent.get_mut(sid) {
                bucket.push(tok);
            }
        }

        // Token-window rules in a single linear pass per sentence (`O(T)` total).
        for sent in &ir.sentences {
            let span_bit = span_bits
                .get(sent.span_id as usize)
                .copied()
                .unwrap_or(SpanKind::Paragraph.scope_bit());
            let Some(sent_tokens) = by_sent.get(sent.id as usize) else {
                continue;
            };
            if sent_tokens.is_empty() {
                continue;
            }

            for rule in &self.token_rules {
                if (rule.scope.allowed_span_mask & span_bit) == 0 {
                    continue;
                }
                if self.suppress_dialogue_normative
                    && (span_bit & (SpanKind::Dialogue.scope_bit() | SpanKind::Quote.scope_bit()))
                        != 0
                {
                    continue;
                }
                if vertical && rule.scope.skip_in_vertical {
                    continue;
                }
                let n = rule.sequence.len();
                if n == 0 || sent_tokens.len() < n {
                    continue;
                }
                for start in 0..=sent_tokens.len() - n {
                    let win = &sent_tokens[start..start + n];
                    if rule.respect_hard_boundary
                        && win[..n - 1].iter().any(|t| t.hard_boundary)
                        && win.iter().any(|t| t.placeholder_id.is_some())
                    {
                        continue;
                    }
                    if win.iter().zip(&rule.sequence).all(|(t, m)| match m {
                        TokenMatcher::ExactSurface(s) => t.surface == *s,
                        TokenMatcher::Pos(p) => t.pos == *p,
                        TokenMatcher::Lemma(l) => t.lemma == *l,
                    }) && check_guard(rule.guard, &sent_tokens, start, win)
                    {
                        let target = win[rule.target_index.min(n - 1)];
                        out.push(Diagnostic {
                            path: ir.header.path.clone(),
                            range: target.source_range,
                            severity: rule.severity,
                            code: rule.code.clone(),
                            message: rule.message.to_string(),
                            suggestion: rule.replacement.map(|rep| FixSuggestion {
                                range: target.source_range,
                                replacement: rep.to_string(),
                                title: rep.to_string(),
                                priority: 20,
                            }),
                        });
                    }
                }
            }
        }

        if let Some(limit) = self.max_dep_distance {
            let subj_limit = (limit + limit / 2).max(12);
            for edge in &ir.deps {
                if edge.relation == "topic" {
                    continue;
                }
                let (eff_limit, kind_label) = if edge.relation == "nsubj" {
                    (subj_limit, "主語と述語の距離")
                } else {
                    (limit, "修飾距離")
                };
                if edge.distance > eff_limit {
                    if let Some(tok) = ir.tokens.get(edge.dep_token_idx as usize) {
                        out.push(Diagnostic {
                            path: ir.header.path.clone(),
                            range: tok.source_range,
                            severity: Severity::Notice,
                            code: DiagnosticCode::builtin("P02005").unwrap(),
                            message: alloc::format!(
                                "{}が長い可能性があります (距離 {} 文節 > 上限 {})",
                                kind_label,
                                edge.distance,
                                eff_limit
                            ),
                            suggestion: None,
                        });
                    }
                }
            }
        }

        out
    }
}

fn is_nominalizer_plus_genitive_no(sent_tokens: &[&Token], start: usize) -> bool {
    let Some(prev) = start
        .checked_sub(1)
        .and_then(|idx| sent_tokens.get(idx))
        .copied()
    else {
        return false;
    };
    let prev_hosts_nominalizer = matches!(
        prev.pos,
        PosCategory::Verb
            | PosCategory::Adjective
            | PosCategory::AuxiliaryVerb
            | PosCategory::Determiner
    ) || (prev.pos_detail == "連体詞"
        && !matches!(
            prev.surface.as_str(),
            "この" | "その" | "あの" | "どの" | "かの"
        ));

    if !prev_hosts_nominalizer {
        return false;
    }

    match sent_tokens.get(start + 2).copied() {
        None => true,
        Some(next) => match next.pos {
            PosCategory::Particle | PosCategory::AuxiliaryVerb => false,
            PosCategory::Symbol => matches!(
                next.surface.as_str(),
                "「" | "『" | "（" | "(" | "［" | "[" | "【" | "〈" | "《" | "\"" | "'"
            ),
            _ => true,
        },
    }
}

fn check_guard(
    guard: TokenPairGuard,
    sent_tokens: &[&Token],
    start: usize,
    win: &[&Token],
) -> bool {
    match guard {
        TokenPairGuard::None => true,
        TokenPairGuard::DoubleParticle => {
            if win.len() != 2 {
                return false;
            }
            let a = win[0];
            let b = win[1];
            if a.pos != PosCategory::Particle
                || b.pos != PosCategory::Particle
                || a.placeholder_id.is_some()
                || b.placeholder_id.is_some()
            {
                return false;
            }
            if a.surface == b.surface {
                if a.surface == "の" && is_nominalizer_plus_genitive_no(sent_tokens, start) {
                    return false;
                }
                return matches!(
                    a.surface.as_str(),
                    "が" | "を"
                        | "に"
                        | "へ"
                        | "で"
                        | "は"
                        | "も"
                        | "と"
                        | "の"
                        | "から"
                        | "まで"
                        | "より"
                );
            }
            matches!(a.surface.as_str(), "が" | "を" | "に" | "へ")
                && matches!(b.surface.as_str(), "が" | "を" | "に" | "へ")
        }
    }
}
