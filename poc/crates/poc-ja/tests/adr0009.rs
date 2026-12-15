//! ADR 0009: leaving the endings of lines opened by 「――」 out of style-mix (I1 to I4).

use poc_core::diag::Diagnostic;
use poc_core::ir::{DocumentIr, LangCode, SpanKind};
use poc_core::trace::{TraceDecision, TraceValue, VecTrace};
use poc_ja::{JaDictionaryStack, JaModelWeights, analyze_japanese, ja_usage};
use poc_markup::{InputFormat, parse_document};

/// One narration line per character: `P` plain, `K` polite, `D` polite opened by 「――」,
/// `S` the same after a full-width space, `O` polite opened by a single 「―」, `M` polite
/// with 「――」 in the middle, and `B` polite with 「――」 after a closing bracket.
fn line(ch: char) -> &'static str {
    match ch {
        'P' => "続きだ。",
        'K' => "説明です。",
        'D' => "――説明です。",
        'S' => "\u{3000}――説明です。",
        'O' => "―説明です。",
        'M' => "彼は――説明です。",
        'B' => "「はい」――説明です。",
        _ => unreachable!("pattern"),
    }
}

fn analyzed(text: &str) -> (JaDictionaryStack, DocumentIr) {
    let dict = JaDictionaryStack::standard_minimal();
    let mut parsed = parse_document(
        "draft.md",
        text,
        InputFormat::Markdown,
        LangCode::Ja,
        "base",
    );
    let _ = analyze_japanese(&mut parsed.ir, &dict, &JaModelWeights::neutral_base());
    (dict, parsed.ir)
}

fn check(text: &str, settings: &ja_usage::Settings) -> Vec<Diagnostic> {
    let (dict, ir) = analyzed(text);
    ja_usage::check(&ir, settings, &dict)
}

/// The 1-based lines of `pattern` with a style-mix diagnostic.
fn flagged(pattern: &str, settings: &ja_usage::Settings) -> Vec<usize> {
    let lines: Vec<_> = pattern.chars().map(line).collect();
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    let starts: Vec<usize> = lines
        .iter()
        .scan(0, |offset, l| {
            let start = *offset;
            *offset += l.len() + 1;
            Some(start)
        })
        .collect();
    check(&text, settings)
        .into_iter()
        .filter(|d| d.code.as_str() == "ja-usage/style-mix")
        .map(|d| starts.partition_point(|start| *start <= d.range.start as usize))
        .collect()
}

fn dash(on: bool) -> ja_usage::Settings {
    ja_usage::Settings {
        style_dash_speech: on,
        ..ja_usage::Settings::default()
    }
}

#[test]
fn adr0009_i1_dash_speech_is_off_by_default() {
    assert!(!ja_usage::Settings::default().style_dash_speech);
    assert_eq!(flagged("PPPDPPP", &ja_usage::Settings::default()), [4]);
    assert_eq!(flagged("PPPDPPP", &dash(false)), [4]);
    assert_eq!(flagged("PPDKPPP", &dash(false)), Vec::<usize>::new());
}

#[test]
fn adr0009_i2_leaves_dash_speech_endings_out() {
    for (pattern, expected) in [
        ("PPPDPPP", vec![]),
        ("PPDKPPP", vec![4]),
        ("PPPSPPP", vec![]),
        ("PPPOPPP", vec![4]),
        ("PPPMPPP", vec![4]),
        ("PPPBPPP", vec![4]),
    ] {
        assert_eq!(flagged(pattern, &dash(true)), expected, "{pattern}");
    }
}

#[test]
fn adr0009_i2_fixed_modes_leave_dash_speech_endings_out() {
    let plain = |on| ja_usage::Settings {
        style_mode: ja_usage::StyleMode::Plain,
        ..dash(on)
    };
    assert_eq!(flagged("PDP", &plain(false)), [2]);
    assert_eq!(flagged("PDP", &plain(true)), Vec::<usize>::new());
    let polite = |on| ja_usage::Settings {
        style_mode: ja_usage::StyleMode::Polite,
        ..dash(on)
    };
    assert_eq!(flagged("KDK", &polite(true)), Vec::<usize>::new());
    let text = "説明です。\n――続きだ。\n説明です。\n";
    let found = |on| {
        check(text, &polite(on))
            .into_iter()
            .filter(|d| d.code.as_str() == "ja-usage/style-mix")
            .count()
    };
    assert_eq!(found(false), 1);
    assert_eq!(found(true), 0);
}

fn style_mix_trace(text: &str) -> Vec<TraceDecision> {
    let (dict, ir) = analyzed(text);
    let mut sink = VecTrace::default();
    ja_usage::check_traced(&ir, &dash(true), &dict, &mut sink);
    sink.0
        .into_iter()
        .filter(|d| d.rule == "ja-usage/style-mix")
        .collect()
}

fn evidence<'a>(decision: &'a TraceDecision, key: &str) -> Option<&'a TraceValue> {
    decision
        .evidence
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v)
}

#[test]
fn adr0009_i3_traces_dash_speech_with_the_section_group() {
    let text = "# 一\n\n続きだ。\n\n# 二\n\n続きだ。\n――説明です。\n続きだ。\n";
    let records = style_mix_trace(text);
    let dashed: Vec<_> = records
        .iter()
        .filter(|d| d.outcome == "dash-speech")
        .collect();
    assert_eq!(dashed.len(), 1, "{records:?}");
    let start = text.find("――").unwrap() as u32;
    let range = dashed[0].range;
    assert!(
        range.start >= start && range.end <= text.len() as u32,
        "{range:?}"
    );
    assert!(evidence(dashed[0], "predicate_range").is_some());
    assert_eq!(evidence(dashed[0], "group"), Some(&TraceValue::Int(1)));
    // The section's group counts only the two plain endings.
    let group = records
        .iter()
        .find(|d| {
            evidence(d, "group") == Some(&TraceValue::Int(1)) && evidence(d, "plain").is_some()
        })
        .unwrap();
    assert_eq!(evidence(group, "plain"), Some(&TraceValue::Int(2)));
    assert_eq!(evidence(group, "polite"), Some(&TraceValue::Int(0)));
    // Leaving the ending out does not add a group.
    assert!(
        records
            .iter()
            .all(|d| !matches!(evidence(d, "group"), Some(TraceValue::Int(n)) if *n > 1)),
        "{records:?}"
    );
}

#[test]
fn adr0009_i3_traces_dash_speech_without_a_group_as_null() {
    let text = "続きだ。\n\n# 見出し\n\n――あの猫。\n";
    let records = style_mix_trace(text);
    let dashed: Vec<_> = records
        .iter()
        .filter(|d| d.outcome == "dash-speech")
        .collect();
    assert_eq!(dashed.len(), 1, "{records:?}");
    assert!(evidence(dashed[0], "predicate_range").is_some());
    assert_eq!(evidence(dashed[0], "group"), Some(&TraceValue::Null));
    assert!(
        records.iter().all(|d| d.outcome != "unclassified"),
        "{records:?}"
    );
}

#[test]
fn adr0009_i4_keeps_spans_and_other_rules() {
    let text = "続きだ。\n――食べれる。\n「はい」――見れる。\n";
    let kinds = |ir: &DocumentIr| ir.spans.iter().map(|s| s.kind).collect::<Vec<_>>();
    let (_, ir) = analyzed(text);
    assert_eq!(
        kinds(&ir),
        [
            SpanKind::Paragraph,
            SpanKind::Paragraph,
            SpanKind::Dialogue,
            SpanKind::Paragraph
        ]
    );
    let others = |on| {
        check(text, &dash(on))
            .into_iter()
            .filter(|d| d.code.as_str() != "ja-usage/style-mix")
            .map(|d| (d.code.as_str().to_string(), d.range))
            .collect::<Vec<_>>()
    };
    let without = others(false);
    assert!(
        without
            .iter()
            .any(|(code, range)| code == "ja-usage/ra-nuki"
                && &text[range.start as usize..range.end as usize] == "食べれる"),
        "{without:?}"
    );
    assert_eq!(others(true), without);
}
