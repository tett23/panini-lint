//! ADR 0007: dialogue split over paragraphs (I6, I7).

use poc_core::ir::{LangCode, SpanKind};
use poc_markup::{InputFormat, ParseOutput, parse_document};

fn parse(src: &str) -> ParseOutput {
    parse_document("draft.md", src, InputFormat::Markdown, LangCode::Ja, "m")
}

fn unclosed(out: &ParseOutput) -> Vec<u32> {
    out.structural_diagnostics
        .iter()
        .filter(|d| d.code.as_str() == "P01002")
        .map(|d| d.range.start)
        .collect()
}

/// Source text, kind, register and speaker of every span.
fn spans(src: &str, out: &ParseOutput) -> Vec<(String, SpanKind, Option<String>, Option<String>)> {
    out.ir
        .spans
        .iter()
        .map(|s| {
            (
                src[s.source_range.start as usize..s.source_range.end as usize].to_string(),
                s.kind,
                s.register.clone(),
                s.speaker.clone(),
            )
        })
        .collect()
}

fn dialogue(text: &str) -> (String, SpanKind, Option<String>, Option<String>) {
    (
        text.to_string(),
        SpanKind::Dialogue,
        Some("colloquial".to_string()),
        None,
    )
}

fn plain_lines(count: usize) -> String {
    (1..=count)
        .map(|i| format!("地の文の{i}行目。\n"))
        .collect()
}

#[test]
fn adr0007_i6_continued_paragraphs_are_dialogue() {
    let src = "「一段落目\n「二段落目」\n";
    let out = parse(src);
    assert_eq!(unclosed(&out), Vec::<u32>::new());
    assert_eq!(
        spans(src, &out),
        vec![dialogue("「一段落目"), dialogue("「二段落目」")]
    );
}

#[test]
fn adr0007_i6_lines_up_to_a_later_close_are_dialogue() {
    let src = "「一行目\n　続き\n三行目」と言った。\n";
    let out = parse(src);
    assert_eq!(unclosed(&out), Vec::<u32>::new());
    let found = spans(src, &out);
    assert_eq!(
        found[..3],
        [
            dialogue("「一行目"),
            dialogue("　続き"),
            dialogue("三行目」")
        ]
    );
    assert_eq!(found[3].0, "と言った。");
    assert_eq!(found[3].1, SpanKind::Paragraph);
}

#[test]
fn adr0007_i6_blank_lines_are_not_counted() {
    let src = "「一行目\n\n二行目」\n";
    let out = parse(src);
    assert_eq!(unclosed(&out), Vec::<u32>::new());
    assert_eq!(
        spans(src, &out),
        vec![dialogue("「一行目"), dialogue("二行目」")]
    );

    let src = format!("「一行目\n\n{}\n」\n", plain_lines(9).replace('\n', "\n\n"));
    let out = parse(&src);
    assert_eq!(unclosed(&out), Vec::<u32>::new(), "{src}");
}

#[test]
fn adr0007_i6_a_close_on_the_tenth_line_counts() {
    let src = format!("「一行目\n{}」\n", plain_lines(9));
    let out = parse(&src);
    assert_eq!(unclosed(&out), Vec::<u32>::new());
    assert!(
        spans(&src, &out)
            .iter()
            .all(|(_, kind, _, _)| *kind == SpanKind::Dialogue)
    );
}

#[test]
fn adr0007_i6_speaker_and_register_follow_the_opening_line() {
    let src = "@style formal\n太郎：「一行目\n二行目」\n";
    let out = parse_document("draft.gm", src, InputFormat::GolemGm, LangCode::Ja, "m");
    assert_eq!(unclosed(&out), Vec::<u32>::new());
    let found = spans(src, &out);
    let open = found.iter().find(|s| s.0 == "「一行目").unwrap();
    let close = found.iter().find(|s| s.0 == "二行目」").unwrap();
    assert_eq!(open.1, SpanKind::Dialogue);
    assert_eq!(open.2.as_deref(), Some("formal"));
    assert_eq!(open.3.as_deref(), Some("太郎"));
    assert_eq!(close.1, SpanKind::Dialogue);
    assert_eq!(close.2.as_deref(), Some("formal"));
    assert_eq!(close.3, None);

    let src = "『一段落目\n『二段落目』\n";
    let out = parse(src);
    assert_eq!(unclosed(&out), Vec::<u32>::new());
    assert!(spans(src, &out).iter().all(|s| s.1 == SpanKind::Quote));
}

#[test]
fn adr0007_i7_reports_unclosed_brackets_once() {
    let cases = [
        (String::from("「一行目\n彼は「はい」と言った。\n"), 0),
        (format!("「一行目\n{}」\n", plain_lines(10)), 0),
        (String::from("「一行目\n# 見出し\n」\n"), 0),
        (String::from("「一行目\n> 引用\n」\n"), 0),
        (String::from("「一行目\n```\n」\n```\n"), 0),
        (String::from("「一行目\n| a | b |\n」\n"), 0),
        (
            String::from("「一行目\n地の文。\n「三行目」\n二行目」\n"),
            0,
        ),
        (
            String::from("地の文。\n「閉じない"),
            "地の文。\n".len() as u32,
        ),
    ];
    for (src, start) in &cases {
        let out = parse(src);
        assert_eq!(unclosed(&out), vec![*start], "{src}");
        let found = spans(src, &out);
        assert!(
            found
                .iter()
                .any(|s| s.0.starts_with('「') && s.1 == SpanKind::Paragraph),
            "{src}: {found:?}"
        );
    }
}

#[test]
fn adr0007_i7_table_cells_do_not_look_ahead() {
    let src = "| 「閉じない | b |\n| --- | --- |\n」\n";
    let out = parse(src);
    assert_eq!(unclosed(&out), vec![2]);
}

#[test]
fn adr0007_i7_golem_lines_stop_the_lookahead() {
    for src in ["「一行目\n@lang en\n」\n", "「一行目\n%% 注釈\n」\n"] {
        let out = parse_document("draft.gm", src, InputFormat::GolemGm, LangCode::Ja, "m");
        assert_eq!(unclosed(&out), vec![0], "{src}");
    }
}

fn starts(src: &str, needles: &[&str]) -> Vec<u32> {
    needles
        .iter()
        .map(|n| src.find(n).unwrap() as u32)
        .collect()
}

#[test]
fn adr0007_i6_inner_brackets_closed_later_are_not_reported() {
    for src in [
        "「A『B\nC』D」\n",
        "「A\nB と「C\nD」\n",
        "「A『B\n『C』」\n",
    ] {
        let out = parse(src);
        assert_eq!(unclosed(&out), Vec::<u32>::new(), "{src}");
        assert!(
            spans(src, &out).iter().all(|s| s.1 != SpanKind::Paragraph),
            "{src}"
        );
    }
}

#[test]
fn adr0007_i7_every_unclosed_bracket_in_a_line_is_classified() {
    for (src, needles) in [
        ("「A『B\nC」\n", &["『B"][..]),
        ("「A\nB と『C\nD」\n", &["『C"][..]),
        ("「A『B\n「C」\n", &["『B"][..]),
        ("「A『B\n# 見出し\n", &["「A", "『B"][..]),
        ("「A\nB」と『C\n# 見出し\n", &["『C"][..]),
    ] {
        let out = parse(src);
        assert_eq!(unclosed(&out), starts(src, needles), "{src}");
    }
    let src = "「A\nB と「C\nD」\n";
    let found = spans(src, &parse(src));
    assert_eq!(
        found.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(),
        ["「A", "B と「C", "D」"]
    );
}

/// Also ADR 0010 I2: a `:::` line outside a Golem fence does not stop the lookahead.
#[test]
fn adr0007_i7_only_a_fence_closing_line_stops_the_lookahead() {
    let gm = |src: &str| parse_document("draft.gm", src, InputFormat::GolemGm, LangCode::Ja, "m");
    assert_eq!(unclosed(&gm("「一行目\n:::\n」\n")), Vec::<u32>::new());
    let src = "@style formal :::\n「一行目\n:::\n」\n";
    assert_eq!(unclosed(&gm(src)), starts(src, &["「一行目"]));
}
