//! ADR 0008: judging style-mix by the neighboring sentence endings (I1, I2, I4).

use poc_core::ir::{LangCode, SpanKind};
use poc_ja::{JaDictionaryStack, JaModelWeights, analyze_japanese, ja_usage};
use poc_markup::{InputFormat, parse_document};

/// Builds a document from a sequence of endings: `P` plain, `K` polite, `U` an ending
/// that is not classified, and `#` a heading. Returns the text and each sentence's range.
fn document(pattern: &str) -> (String, Vec<(usize, usize)>) {
    pattern.chars().fold(
        (String::new(), Vec::new()),
        |(mut text, mut sentences), ch| {
            let sentence = match ch {
                'P' => "続きだ。",
                'K' => "説明です。",
                'U' => "あの猫。",
                '#' => {
                    text.push_str("\n\n# 見出し\n\n");
                    return (text, sentences);
                }
                _ => unreachable!("pattern"),
            };
            sentences.push((text.len(), text.len() + sentence.len()));
            text.push_str(sentence);
            (text, sentences)
        },
    )
}

/// The 1-based positions (among the sentences of `pattern`) of the style-mix diagnostics.
fn flagged(pattern: &str, settings: &ja_usage::Settings) -> Vec<usize> {
    let (text, sentences) = document(pattern);
    let dict = JaDictionaryStack::standard_minimal();
    let mut parsed = parse_document(
        "draft.md",
        &text,
        InputFormat::Markdown,
        LangCode::Ja,
        "base",
    );
    let _ = analyze_japanese(&mut parsed.ir, &dict, &JaModelWeights::neutral_base());
    ja_usage::check(&parsed.ir, settings, &dict)
        .into_iter()
        .filter(|d| d.code.as_str() == "ja-usage/style-mix")
        .map(|d| {
            1 + sentences
                .iter()
                .position(|&(start, end)| {
                    start <= d.range.start as usize && (d.range.end as usize) <= end
                })
                .unwrap_or_else(|| panic!("{pattern}: {d:?}"))
        })
        .collect()
}

/// The text of each style-mix diagnostic in `text`, with its message.
fn diagnostics(text: &str, settings: &ja_usage::Settings) -> Vec<(String, String)> {
    let dict = JaDictionaryStack::standard_minimal();
    let mut parsed = parse_document(
        "draft.md",
        text,
        InputFormat::Markdown,
        LangCode::Ja,
        "base",
    );
    let _ = analyze_japanese(&mut parsed.ir, &dict, &JaModelWeights::neutral_base());
    ja_usage::check(&parsed.ir, settings, &dict)
        .into_iter()
        .filter(|d| d.code.as_str() == "ja-usage/style-mix")
        .map(|d| {
            (
                text[d.range.start as usize..d.range.end as usize].to_string(),
                d.message,
            )
        })
        .collect()
}

fn window(window: usize) -> ja_usage::Settings {
    ja_usage::Settings {
        style_window: window,
        ..ja_usage::Settings::default()
    }
}

#[test]
fn adr0008_i1_reports_only_endings_whose_neighbors_all_differ() {
    let settings = ja_usage::Settings::default();
    for (pattern, expected) in [
        ("PPPKPPP", vec![4]),
        ("PPPKKPPP", vec![]),
        ("PPPKKKKKPPP", vec![]),
        ("KPPP", vec![1]),
        ("PKP", vec![]),
        ("KP", vec![]),
        ("KKKPKKK", vec![4]),
    ] {
        assert_eq!(flagged(pattern, &settings), expected, "{pattern}");
    }
}

#[test]
fn adr0008_i1_names_the_style_of_the_neighbors() {
    let (text, _) = document("PPPKPPP");
    let dict = JaDictionaryStack::standard_minimal();
    let mut parsed = parse_document(
        "draft.md",
        &text,
        InputFormat::Markdown,
        LangCode::Ja,
        "base",
    );
    let _ = analyze_japanese(&mut parsed.ir, &dict, &JaModelWeights::neutral_base());
    let messages: Vec<_> = ja_usage::check(&parsed.ir, &ja_usage::Settings::default(), &dict)
        .into_iter()
        .filter(|d| d.code.as_str() == "ja-usage/style-mix")
        .map(|d| d.message)
        .collect();
    assert_eq!(messages, ["文末を確認してください。前後の文末は常体です"]);
}

#[test]
fn adr0008_i2_skips_unclassified_endings_and_other_groups() {
    let settings = ja_usage::Settings::default();
    // The unclassified ending is the fifth sentence; the polite one is still the fourth.
    assert_eq!(flagged("PPPKUPPP", &settings), vec![4]);
    // Unclassified endings take no place among the neighbors.
    assert_eq!(flagged("KUUUPPP", &settings), vec![1]);
    assert_eq!(flagged("PPPK#KPP", &settings), vec![4]);
    // Without the heading the polite ending after it would be a neighbor.
    assert_eq!(flagged("PPPKKPP", &settings), Vec::<usize>::new());

    // A checked dialogue is its own group: the paragraph's plain endings around it
    // are not neighbors of the plain ending among its polite ones.
    let dialogue = ja_usage::Settings {
        style_mix: ja_usage::Rule {
            scopes: SpanKind::Paragraph.scope_bit() | SpanKind::Dialogue.scope_bit(),
            ..ja_usage::Rule::default()
        },
        ..ja_usage::Settings::default()
    };
    let text = "続きだ。続きだ。続きだ。\n\n「説明です。説明です。説明です。今だ。」\n\n続きだ。続きだ。続きだ。\n";
    assert_eq!(
        diagnostics(text, &dialogue),
        [(
            "だ".to_string(),
            "文末を確認してください。前後の文末は敬体です".to_string()
        )]
    );
    // With only paragraphs checked, the dialogue's endings are not compared at all.
    assert_eq!(diagnostics(text, &ja_usage::Settings::default()), []);
}

#[test]
fn adr0008_i3_window_changes_how_many_neighbors_are_needed() {
    assert_eq!(flagged("PKP", &window(2)), vec![2]);
    assert_eq!(flagged("PPKPP", &window(5)), Vec::<usize>::new());
    assert_eq!(flagged("PPKPPP", &window(5)), vec![3]);
}

#[test]
fn adr0008_i4_fixed_modes_report_every_other_ending() {
    let plain = ja_usage::Settings {
        style_mode: ja_usage::StyleMode::Plain,
        ..window(3)
    };
    assert_eq!(flagged("PPPKKPPP", &plain), vec![4, 5]);
    assert_eq!(flagged("PKP", &plain), vec![2]);
    let polite = ja_usage::Settings {
        style_mode: ja_usage::StyleMode::Polite,
        ..window(2)
    };
    assert_eq!(flagged("PKP", &polite), vec![1, 3]);
    let (text, _) = document("PKP");
    assert_eq!(
        diagnostics(&text, &plain),
        [(
            "です".to_string(),
            "文末を確認してください。この範囲では常体を使います".to_string()
        )]
    );
    assert_eq!(
        diagnostics(&text, &polite)
            .into_iter()
            .map(|(_, message)| message)
            .collect::<Vec<_>>(),
        ["文末を確認してください。この範囲では敬体を使います"; 2]
    );
}
