//! ADR 0007: fused potentials in `PANDAT04` dictionaries (I1 to I4).

use std::sync::Arc;

use poc_core::ir::{DocumentIr, LangCode};
use poc_ja::sys_dict::{CompiledSystemDict, compile_sudachi_csv_with_matrix};
use poc_ja::{JaDictionaryStack, JaModelWeights, analyze_japanese, ja_usage};
use poc_markup::{InputFormat, parse_document};

/// One SudachiDict-like lexeme: the terminal form row, followed by its other forms.
struct Lexeme {
    surface: &'static str,
    conj_type: &'static str,
    reading: &'static str,
    norm: &'static str,
    cost: i32,
    forms: &'static [(&'static str, &'static str, &'static str)],
}

const fn verb(
    surface: &'static str,
    conj_type: &'static str,
    reading: &'static str,
    norm: &'static str,
    cost: i32,
    forms: &'static [(&'static str, &'static str, &'static str)],
) -> Lexeme {
    Lexeme {
        surface,
        conj_type,
        reading,
        norm,
        cost,
        forms,
    }
}

const VERBS: &[Lexeme] = &[
    verb(
        "考える",
        "下一段-ア行",
        "カンガエル",
        "考える",
        4000,
        &[
            ("考え", "連用形-一般", "カンガエ"),
            ("考えれ", "仮定形-一般", "カンガエレ"),
        ],
    ),
    verb(
        "見る",
        "上一段-マ行",
        "ミル",
        "見る",
        4000,
        &[("見", "連用形-一般", "ミ"), ("見れ", "仮定形-一般", "ミレ")],
    ),
    verb(
        "来る",
        "カ行変格",
        "クル",
        "来る",
        4000,
        &[("来", "連用形-一般", "キ"), ("来れ", "仮定形-一般", "クレ")],
    ),
    verb(
        "出来る",
        "上一段-カ行",
        "デキル",
        "出来る",
        4000,
        &[
            ("出来", "連用形-一般", "デキ"),
            ("出来れ", "仮定形-一般", "デキレ"),
        ],
    ),
    verb(
        "食べる",
        "下一段-バ行",
        "タベル",
        "食べる",
        4000,
        &[
            ("食べ", "連用形-一般", "タベ"),
            ("食べれ", "仮定形-一般", "タベレ"),
        ],
    ),
    verb(
        "寝る",
        "下一段-ナ行",
        "ネル",
        "寝る",
        4000,
        &[("寝", "連用形-一般", "ネ"), ("寝れ", "仮定形-一般", "ネレ")],
    ),
    verb(
        "見れる",
        "下一段-ラ行",
        "ミレル",
        "見る",
        3000,
        &[
            ("見れ", "連用形-一般", "ミレ"),
            ("見れれ", "仮定形-一般", "ミレレ"),
        ],
    ),
    verb(
        "食べれる",
        "下一段-ラ行",
        "タベレル",
        "食べる",
        3000,
        &[("食べれ", "連用形-一般", "タベレ")],
    ),
    verb(
        "寝れる",
        "下一段-ラ行",
        "ネレル",
        "寝る",
        3000,
        &[("寝れ", "連用形-一般", "ネレ")],
    ),
    verb(
        "来れる",
        "下一段-ラ行",
        "コレル",
        "来る",
        3000,
        &[("来れ", "連用形-一般", "コレ")],
    ),
    verb(
        "くれる",
        "下一段-ラ行",
        "クレル",
        "くれる",
        4000,
        &[
            ("くれ", "連用形-一般", "クレ"),
            ("くれれ", "仮定形-一般", "クレレ"),
        ],
    ),
    verb("くる", "五段-ラ行", "クル", "繰る", 6000, &[]),
    verb("くる", "カ行変格", "クル", "来る", 6000, &[]),
    verb("いる", "上一段-ア行", "イル", "居る", 4000, &[]),
    verb("いれる", "下一段-ラ行", "イレル", "入れる", 4000, &[]),
    verb("忘る", "下一段-ラ行", "ワスレル", "忘れる", 7000, &[]),
    verb("忘る", "文語下二段-ラ行", "ワスル", "忘る", 7000, &[]),
    verb(
        "忘れる",
        "下一段-ラ行",
        "ワスレル",
        "忘れる",
        4000,
        &[
            ("忘れ", "未然形-一般", "ワスレ"),
            ("忘れ", "連用形-一般", "ワスレ"),
            ("忘れれ", "仮定形-一般", "ワスレレ"),
        ],
    ),
    verb("枯る", "下一段-ラ行", "カレル", "枯れる", 7000, &[]),
    verb("枯る", "文語下二段-ラ行", "カル", "枯る", 7000, &[]),
    verb(
        "枯れる",
        "下一段-ラ行",
        "カレル",
        "枯れる",
        4000,
        &[
            ("枯れ", "未然形-一般", "カレ"),
            ("枯れ", "連用形-一般", "カレ"),
            ("枯れれ", "仮定形-一般", "カレレ"),
        ],
    ),
    verb("荒る", "下一段-ラ行", "アレル", "荒れる", 7000, &[]),
    verb("荒れる", "下一段-ラ行", "アレル", "荒れる", 4000, &[]),
    verb("逃る", "下一段-ラ行", "ニゲル", "逃げる", 7000, &[]),
    verb("逃れる", "下一段-ラ行", "ノガレル", "逃れる", 4000, &[]),
    verb(
        "分かる",
        "五段-ラ行",
        "ワカル",
        "分かる",
        4000,
        &[("分から", "未然形-一般", "ワカラ")],
    ),
    verb(
        "しまう",
        "五段-ワア行",
        "シマウ",
        "仕舞う",
        4000,
        &[("しまっ", "連用形-促音便", "シマッ")],
    ),
];

const OTHERS: &[(&str, &str, &str, &str)] = &[
    ("ば", "助詞", "接続助詞", "バ"),
    ("ども", "助詞", "接続助詞", "ドモ"),
    ("て", "助詞", "接続助詞", "テ"),
    ("た", "助動詞", "*", "タ"),
    ("ない", "助動詞", "*", "ナイ"),
    ("いい", "形容詞", "非自立可能", "イイ"),
    ("。", "補助記号", "句点", "*"),
];

fn row(
    surface: &str,
    cost: i32,
    pos: (&str, &str),
    conj: (&str, &str),
    reading: &str,
    norm: &str,
    dict_form: &str,
) -> String {
    format!(
        "{surface},1,1,{cost},{surface},{},{},*,*,{},{},{reading},{norm},{dict_form},A,*,*,*,*\n",
        pos.0, pos.1, conj.0, conj.1
    )
}

fn lexicon() -> String {
    let verbs = VERBS.iter().scan(0usize, |line, lexeme| {
        let base = *line;
        *line += 1 + lexeme.forms.len();
        let head = row(
            lexeme.surface,
            lexeme.cost,
            ("動詞", "一般"),
            (lexeme.conj_type, "終止形-一般"),
            lexeme.reading,
            lexeme.norm,
            "*",
        );
        let forms = lexeme.forms.iter().map(move |(surface, form, reading)| {
            row(
                surface,
                lexeme.cost,
                ("動詞", "一般"),
                (lexeme.conj_type, form),
                reading,
                lexeme.norm,
                &base.to_string(),
            )
        });
        Some(core::iter::once(head).chain(forms).collect::<String>())
    });
    let others = OTHERS.iter().map(|(surface, pos1, pos2, reading)| {
        row(
            surface,
            3000,
            (pos1, pos2),
            ("*", "*"),
            reading,
            surface,
            "*",
        )
    });
    verbs.chain(others).collect()
}

fn compiled() -> Arc<CompiledSystemDict> {
    let bin = compile_sudachi_csv_with_matrix(&lexicon(), None).unwrap();
    Arc::new(CompiledSystemDict::from_bytes(bin).unwrap())
}

fn analyzed(text: &str) -> (JaDictionaryStack, DocumentIr) {
    let dict = JaDictionaryStack::standard_minimal().with_compiled_system(compiled());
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

/// Surface and conjugation form of each morpheme.
fn morphemes(text: &str) -> Vec<(String, String)> {
    analyzed(text)
        .1
        .tokens
        .iter()
        .map(|t| (t.surface.clone(), t.conj_form.clone()))
        .collect()
}

fn ra_nuki(text: &str) -> Vec<String> {
    let (dict, ir) = analyzed(text);
    let tokens: Vec<_> = ir
        .tokens
        .iter()
        .map(|t| format!("{}/{}/{}", t.surface, t.lemma, t.pos_detail))
        .collect();
    ja_usage::check(&ir, &ja_usage::Settings::default(), &dict)
        .into_iter()
        .filter(|d| d.code.as_str() == "ja-usage/ra-nuki")
        .map(|d| {
            format!(
                "{} {:?}",
                &text[d.range.start as usize..d.range.end as usize],
                tokens
            )
        })
        .collect()
}

/// Conjugation forms of the dictionary entries with exactly `surface`.
fn forms(surface: &str) -> Vec<String> {
    let dict = compiled();
    let mut hits = Vec::new();
    dict.lookup_prefixes(surface, &mut hits);
    hits.iter()
        .filter(|hit| hit.surface == surface)
        .map(|hit| hit.conj_form.to_string())
        .collect()
}

fn marked(surface: &str) -> bool {
    let dict = compiled();
    let mut hits = Vec::new();
    dict.lookup_prefixes(surface, &mut hits);
    hits.iter()
        .any(|hit| hit.surface == surface && hit.pos_detail.contains("ら抜き候補"))
}

#[test]
fn adr0007_i1_keeps_ichidan_hypotheticals() {
    for text in [
        "考えれば分かる。",
        "くれればいい。",
        "見ればいい。",
        "来れば分かる。",
        "出来ればいい。",
        "見れども分からない。",
    ] {
        assert_eq!(ra_nuki(text), Vec::<String>::new(), "{text}");
    }
}

#[test]
fn adr0007_i2_keeps_verbs_with_short_okurigana_headwords() {
    for text in [
        "忘れてしまった。",
        "枯れた。",
        "忘れる。",
        "枯れる。",
        "荒れる。",
        "逃れる。",
    ] {
        assert_eq!(ra_nuki(text), Vec::<String>::new(), "{text}");
    }
    // Each conjugated form of the verbs whose headwords omit okurigana.
    for (text, surface, form) in [
        ("忘れない。", "忘れ", "未然形"),
        ("忘れた。", "忘れ", "連用形"),
        ("忘れる。", "忘れる", "終止形"),
        ("忘れれば。", "忘れれ", "仮定形"),
        ("枯れない。", "枯れ", "未然形"),
        ("枯れた。", "枯れ", "連用形"),
        ("枯れる。", "枯れる", "終止形"),
        ("枯れれば。", "枯れれ", "仮定形"),
    ] {
        // Without a connection matrix the analysis may pick either row of 忘れ, so the form
        // is checked in the dictionary and the surface in the analysis.
        assert!(
            forms(surface).iter().any(|f| f.starts_with(form)),
            "{surface}"
        );
        let found = morphemes(text);
        assert!(found.iter().any(|(s, _)| s == surface), "{text}: {found:?}");
        assert_eq!(ra_nuki(text), Vec::<String>::new(), "{text}");
    }
}
#[test]
fn adr0007_i3_still_reports_fused_potentials() {
    for (text, hit) in [
        ("食べれる。", "食べれる"),
        ("見れる。", "見れる"),
        ("来れる。", "来れる"),
        ("寝れる。", "寝れる"),
        ("見れれば。", "見れれ"),
    ] {
        let found = ra_nuki(text);
        assert_eq!(found.len(), 1, "{text}: {found:?}");
        assert!(found[0].starts_with(hit), "{text}: {found:?}");
    }
}

#[test]
fn adr0007_i4_marks_only_rows_built_from_ichidan_readings() {
    assert!(marked("食べれる"));
    assert!(marked("食べれ"));
    assert!(marked("寝れる"));
    assert!(marked("見れれ"));
    for surface in [
        "忘れる",
        "忘れ",
        "忘れれ",
        "枯れる",
        "枯れ",
        "枯れれ",
        "くれる",
        "くれれ",
        "いれる",
        "荒れる",
        "逃れる",
    ] {
        assert!(!marked(surface), "{surface}");
    }
}
