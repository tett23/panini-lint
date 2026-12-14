//! Records of how lint rules decided each position (ADR 0006).
use alloc::string::String;
use alloc::vec::Vec;

use crate::diag::{Diagnostic, Severity};
use crate::ir::{DocumentIr, push_json_escaped};
use crate::span::ByteRange;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TraceValue {
    Int(i64),
    Str(String),
    Bool(bool),
    Null,
    Range(ByteRange),
    List(Vec<TraceValue>),
    Object(Vec<(String, TraceValue)>),
}

impl From<&str> for TraceValue {
    fn from(value: &str) -> Self {
        Self::Str(value.into())
    }
}

impl From<String> for TraceValue {
    fn from(value: String) -> Self {
        Self::Str(value)
    }
}

impl From<bool> for TraceValue {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<i64> for TraceValue {
    fn from(value: i64) -> Self {
        Self::Int(value)
    }
}

impl From<ByteRange> for TraceValue {
    fn from(value: ByteRange) -> Self {
        Self::Range(value)
    }
}

impl<T: Into<TraceValue>> From<Option<T>> for TraceValue {
    fn from(value: Option<T>) -> Self {
        value.map_or(Self::Null, Into::into)
    }
}

/// Builds an evidence or option object from `(key, value)` pairs, keeping their order.
pub fn object<const N: usize>(pairs: [(&str, TraceValue); N]) -> Vec<(String, TraceValue)> {
    pairs.into_iter().map(|(k, v)| (k.into(), v)).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceDecision {
    pub rule: String,
    pub range: ByteRange,
    pub sentence_id: Option<u32>,
    pub outcome: String,
    pub evidence: Vec<(String, TraceValue)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fate {
    Emitted { severity: Severity },
    Superseded { by: String },
    Disabled,
    Silenced,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceCandidate {
    pub id: u32,
    pub source: String,
    pub diagnostic: Diagnostic,
    pub fate: Fate,
}

/// Receives rule decisions. `make` runs only when the sink keeps records.
pub trait TraceSink {
    fn decision(&mut self, make: impl FnOnce() -> TraceDecision);
}

/// Keeps nothing, so rules build no records when tracing is off.
pub struct NoTrace;

impl TraceSink for NoTrace {
    #[inline(always)]
    fn decision(&mut self, _make: impl FnOnce() -> TraceDecision) {}
}

#[derive(Debug, Default)]
pub struct VecTrace(pub Vec<TraceDecision>);

impl TraceSink for VecTrace {
    fn decision(&mut self, make: impl FnOnce() -> TraceDecision) {
        self.0.push(make());
    }
}

/// Orders decisions by range start, range end, then rule name (stable for ties).
pub fn sort_decisions(decisions: &mut [TraceDecision]) {
    decisions.sort_by(|a, b| {
        a.range
            .start
            .cmp(&b.range.start)
            .then(a.range.end.cmp(&b.range.end))
            .then_with(|| a.rule.cmp(&b.rule))
    });
}

/// The records of one document, in the order of ADR 0006.
pub struct DocumentTrace<'a> {
    pub ir: &'a DocumentIr,
    pub options: &'a [(String, TraceValue)],
    pub decisions: &'a [TraceDecision],
    pub candidates: &'a [TraceCandidate],
}

impl DocumentTrace<'_> {
    pub fn to_jsonl(&self) -> String {
        let mut out = String::new();
        out.push_str("{\"kind\":\"trace\",\"version\":1,\"path\":\"");
        push_json_escaped(&mut out, &self.ir.header.path);
        out.push_str("\",\"input_hash\":\"");
        push_json_escaped(&mut out, &self.ir.header.input_hash);
        out.push_str("\",\"model_hash\":\"");
        push_json_escaped(&mut out, &self.ir.header.model_hash);
        out.push_str("\",\"options\":");
        push_object(&mut out, self.options);
        out.push_str("}\n");
        out.push_str(&self.ir.to_jsonl_with_morphology());
        for decision in self.decisions {
            push_decision(&mut out, decision);
        }
        for candidate in self.candidates {
            push_candidate(&mut out, candidate);
        }
        out
    }
}

fn push_decision(out: &mut String, decision: &TraceDecision) {
    out.push_str("{\"kind\":\"decision\",\"rule\":");
    push_str(out, &decision.rule);
    out.push_str(",\"range\":");
    push_range(out, decision.range);
    out.push_str(",\"sentence_id\":");
    match decision.sentence_id {
        Some(id) => push_int(out, i64::from(id)),
        None => out.push_str("null"),
    }
    out.push_str(",\"outcome\":");
    push_str(out, &decision.outcome);
    out.push_str(",\"evidence\":");
    push_object(out, &decision.evidence);
    out.push_str("}\n");
}

fn push_candidate(out: &mut String, candidate: &TraceCandidate) {
    let diagnostic = &candidate.diagnostic;
    out.push_str("{\"kind\":\"candidate\",\"id\":");
    push_int(out, i64::from(candidate.id));
    out.push_str(",\"source\":");
    push_str(out, &candidate.source);
    out.push_str(",\"code\":");
    push_str(out, diagnostic.code.as_str());
    out.push_str(",\"range\":");
    push_range(out, diagnostic.range);
    out.push_str(",\"severity\":");
    push_str(out, diagnostic.severity.as_str());
    out.push_str(",\"message\":");
    push_str(out, &diagnostic.message);
    out.push_str(",\"fate\":");
    match &candidate.fate {
        Fate::Emitted { severity } => {
            out.push_str("\"emitted\",\"emitted_severity\":");
            push_str(out, severity.as_str());
        }
        Fate::Superseded { by } => {
            out.push_str("\"superseded\",\"by\":");
            push_str(out, by);
        }
        Fate::Disabled => out.push_str("\"disabled\""),
        Fate::Silenced => out.push_str("\"silenced\""),
    }
    out.push_str("}\n");
}

fn push_str(out: &mut String, text: &str) {
    out.push('"');
    push_json_escaped(out, text);
    out.push('"');
}

fn push_int(out: &mut String, value: i64) {
    use core::fmt::Write;
    let _ = write!(out, "{value}");
}

fn push_range(out: &mut String, range: ByteRange) {
    out.push('[');
    push_int(out, i64::from(range.start));
    out.push(',');
    push_int(out, i64::from(range.end));
    out.push(']');
}

fn push_object(out: &mut String, pairs: &[(String, TraceValue)]) {
    out.push('{');
    for (index, (key, value)) in pairs.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        push_str(out, key);
        out.push(':');
        push_value(out, value);
    }
    out.push('}');
}

pub fn push_value(out: &mut String, value: &TraceValue) {
    match value {
        TraceValue::Int(n) => push_int(out, *n),
        TraceValue::Str(s) => push_str(out, s),
        TraceValue::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        TraceValue::Null => out.push_str("null"),
        TraceValue::Range(r) => push_range(out, *r),
        TraceValue::List(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                push_value(out, item);
            }
            out.push(']');
        }
        TraceValue::Object(pairs) => push_object(out, pairs),
    }
}

/// The sentence whose source range holds `range.start`, if any.
pub fn sentence_at(ir: &DocumentIr, range: ByteRange) -> Option<u32> {
    ir.sentences
        .iter()
        .find(|s| {
            s.source_range.start <= range.start
                && range.start < s.source_range.end.max(s.source_range.start + 1)
        })
        .map(|s| s.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn values_serialize_in_key_order() {
        let mut out = String::new();
        push_value(
            &mut out,
            &TraceValue::Object(object([
                ("b", 1i64.into()),
                (
                    "a",
                    TraceValue::List(vec![ByteRange::new(1, 2).into(), TraceValue::Null]),
                ),
                ("s", "\"x\"".into()),
                ("t", true.into()),
            ])),
        );
        assert_eq!(
            out,
            "{\"b\":1,\"a\":[[1,2],null],\"s\":\"\\\"x\\\"\",\"t\":true}"
        );
    }

    #[test]
    fn no_trace_never_builds_a_record() {
        let mut sink = NoTrace;
        sink.decision(|| unreachable!("NoTrace must not build records"));
    }
}
