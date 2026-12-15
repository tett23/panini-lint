//! ADR 0010: 『』 inside a dialogue span is not a nested quotation span (I1).
//!
//! I2 is checked by `adr0007_i7_only_a_fence_closing_line_stops_the_lookahead` in
//! `tests/adr0007.rs`.

use poc_core::ir::{LangCode, SpanKind};
use poc_markup::{InputFormat, parse_document};

/// Source text and kind of every span.
fn spans(src: &str) -> Vec<(&str, SpanKind)> {
    parse_document("draft.md", src, InputFormat::Markdown, LangCode::Ja, "m")
        .ir
        .spans
        .iter()
        .map(|s| {
            (
                &src[s.source_range.start as usize..s.source_range.end as usize],
                s.kind,
            )
        })
        .collect()
}

#[test]
fn adr0010_i1_quote_inside_a_one_line_dialogue_is_not_a_span() {
    let src = "「彼は『行く』と言った」\n";
    assert_eq!(
        spans(src),
        [("「彼は『行く』と言った」", SpanKind::Dialogue)]
    );
}

#[test]
fn adr0010_i1_quote_inside_a_split_dialogue_is_not_a_span() {
    let src = "「一行目\n　彼は『行く』と言った\n三行目」\n";
    assert_eq!(
        spans(src),
        [
            ("「一行目", SpanKind::Dialogue),
            ("　彼は『行く』と言った", SpanKind::Dialogue),
            ("三行目」", SpanKind::Dialogue),
        ]
    );
}
