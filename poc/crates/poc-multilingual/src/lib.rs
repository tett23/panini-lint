#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use poc_core::diag::{Diagnostic, DiagnosticCode, FixSuggestion, Severity};
use poc_core::ir::{DocumentIr, LangCode, PosCategory, SpanKind, Token};
use poc_core::placeholder::{BatchimHint, EnNumberHint};
use poc_core::span::ByteRange;
use poc_core::trace::{NoTrace, TraceDecision, TraceSink, object};

/// Analyze English, Chinese, and Korean spans present in a `DocumentIr`.
pub fn analyze_multilingual(ir: &mut DocumentIr) -> Vec<Diagnostic> {
    analyze_multilingual_traced(ir, &mut NoTrace)
}

/// Like [`analyze_multilingual`], recording the `P03001` and `P03002` decisions in `sink`.
pub fn analyze_multilingual_traced<S: TraceSink>(
    ir: &mut DocumentIr,
    sink: &mut S,
) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    let mut next_tok_id = ir.tokens.len() as u32;
    let sentences = ir.sentences.clone();

    for sent in &sentences {
        let Some(span) = ir.spans.iter().find(|s| s.id == sent.span_id) else {
            continue;
        };
        if matches!(span.kind, SpanKind::CodeBlock | SpanKind::Frontmatter) {
            continue;
        }
        let p_start = sent.projected_range.start as usize;
        let p_end = (sent.projected_range.end as usize).min(ir.projection.projected.len());
        let text = &ir.projection.projected[p_start..p_end];

        match span.lang {
            LangCode::En => {
                let (toks, d) = analyze_en_sentence(
                    &ir.header.path,
                    sent.id,
                    sent.projected_range.start,
                    text,
                    ir,
                    &mut next_tok_id,
                    sink,
                );
                ir.tokens.extend(toks);
                diags.extend(d);
            }
            LangCode::Zh => {
                let (toks, d) = analyze_zh_sentence(
                    &ir.header.path,
                    sent.id,
                    sent.projected_range.start,
                    text,
                    ir,
                    &mut next_tok_id,
                );
                ir.tokens.extend(toks);
                diags.extend(d);
            }
            LangCode::Ko => {
                let (toks, d) = analyze_ko_sentence(
                    &ir.header.path,
                    sent.id,
                    sent.projected_range.start,
                    text,
                    ir,
                    &mut next_tok_id,
                );
                ir.tokens.extend(toks);
                diags.extend(d);
            }
            LangCode::Ja | LangCode::Jbo => {}
        }
    }

    diags
}

fn analyze_en_sentence<S: TraceSink>(
    path: &str,
    sent_id: u32,
    base_proj: u32,
    text: &str,
    ir: &DocumentIr,
    next_tok_id: &mut u32,
    sink: &mut S,
) -> (Vec<Token>, Vec<Diagnostic>) {
    let mut tokens = Vec::new();
    let mut diags = Vec::new();
    let mut idx = 0usize;

    while idx < text.len() {
        let rest = &text[idx..];
        let abs_proj = base_proj + idx as u32;
        if let Some(ph) = ir.projection.placeholder_at_projected(abs_proj) {
            if ph.projected_range.start == abs_proj && !ph.projected_range.is_empty() {
                let len = ph.projected_range.len() as usize;
                let p_range = ByteRange::new(abs_proj, abs_proj + len as u32);
                let s_range = ir.projection.to_source_range(p_range);
                tokens.push(Token {
                    id: *next_tok_id,
                    sentence_id: sent_id,
                    source_range: s_range,
                    projected_range: p_range,
                    surface: rest[..len].to_string(),
                    lemma: ph.kind.pseudo_symbol().to_string(),
                    pos: PosCategory::Placeholder,
                    pos_detail: "NN-PH".to_string(),
                    conj_form: "*".to_string(),
                    score_milli: 1500,
                    hard_boundary: true,
                    placeholder_id: Some(ph.id),
                    norm: None,
                    reading: None,
                });
                *next_tok_id += 1;
                idx += len;
                continue;
            }
        }

        let ch = rest.chars().next().unwrap();
        if ch.is_whitespace() {
            idx += ch.len_utf8();
            continue;
        }
        let end = if is_en_word_char(ch) {
            let mut e = idx + ch.len_utf8();
            while e < text.len() {
                let nc = text[e..].chars().next().unwrap();
                if is_en_word_char(nc) || nc == '\'' || nc == '-' {
                    e += nc.len_utf8();
                } else {
                    break;
                }
            }
            e
        } else {
            idx + ch.len_utf8()
        };

        let surf = &text[idx..end];
        let lower = surf.to_ascii_lowercase();
        let (pos, detail) = match lower.as_str() {
            "a" | "an" | "the" => (PosCategory::Determiner, "DT"),
            "is" | "are" | "was" | "were" | "be" | "read" | "write" | "runs" => {
                (PosCategory::Verb, "VB")
            }
            _ if !ch.is_alphanumeric() => (PosCategory::Symbol, "PUNCT"),
            _ if !ch.is_ascii() && !is_latin_letter(ch) => (PosCategory::Unknown, "NON_EN"),
            _ => (PosCategory::NounGeneral, "NN"),
        };

        let p_range = ByteRange::new(base_proj + idx as u32, base_proj + end as u32);
        let s_range = ir.projection.to_source_range(p_range);
        let lemma = if pos == PosCategory::NounGeneral || pos == PosCategory::Verb {
            lemmatize_en(&lower)
        } else {
            lower
        };
        tokens.push(Token {
            id: *next_tok_id,
            sentence_id: sent_id,
            source_range: s_range,
            projected_range: p_range,
            surface: surf.to_string(),
            lemma,
            pos,
            pos_detail: detail.to_string(),
            conj_form: "*".to_string(),
            score_milli: 900,
            hard_boundary: false,
            placeholder_id: None,
            norm: None,
            reading: None,
        });
        *next_tok_id += 1;
        idx = end;
    }

    // Check `a`/`an` article agreement and duplicate consecutive words.
    for win in tokens.windows(2) {
        let a = &win[0];
        let b = &win[1];
        if a.pos != PosCategory::Symbol
            && a.pos != PosCategory::Unknown
            && a.placeholder_id.is_none()
            && b.placeholder_id.is_none()
            && a.surface.eq_ignore_ascii_case(&b.surface)
            && !(a.surface.eq_ignore_ascii_case("had") || a.surface.eq_ignore_ascii_case("that"))
            && a.surface.bytes().all(|x| x.is_ascii_alphabetic())
            && b.surface.bytes().all(|x| x.is_ascii_alphabetic())
        {
            sink.decision(|| TraceDecision {
                rule: "P03002".into(),
                range: b.source_range,
                sentence_id: Some(sent_id),
                outcome: "match".into(),
                evidence: object([
                    ("word", b.surface.as_str().into()),
                    ("previous_range", a.source_range.into()),
                ]),
            });
            diags.push(Diagnostic {
                path: path.to_string(),
                range: b.source_range,
                severity: Severity::Warning,
                code: DiagnosticCode::builtin("P03002").unwrap(),
                message: format!("連続した重複語 `{}` を検出しました", b.surface),
                suggestion: Some(FixSuggestion {
                    range: ByteRange::new(a.source_range.end, b.source_range.end),
                    replacement: String::new(),
                    title: "重複語を削除".to_string(),
                    priority: 15,
                }),
            });
        }

        if matches!(a.lemma.as_str(), "a" | "an") && b.pos != PosCategory::Symbol {
            let needs_an = if let Some(ph_id) = b.placeholder_id {
                ir.projection
                    .placeholders
                    .iter()
                    .find(|p| p.id == ph_id)
                    .map(|p| p.en_hint == EnNumberHint::SingularVowel)
            } else {
                Some(starts_with_en_vowel_sound(&b.surface))
            };
            if let Some(expect_an) = needs_an {
                let archaic =
                    a.lemma == "an" && b.placeholder_id.is_none() && archaic_an_before(&b.surface);
                let mismatch =
                    !archaic && ((a.lemma == "a" && expect_an) || (a.lemma == "an" && !expect_an));
                sink.decision(|| TraceDecision {
                    rule: "P03001".into(),
                    range: a.source_range,
                    sentence_id: Some(sent_id),
                    outcome: if archaic {
                        "archaic"
                    } else if mismatch {
                        "match"
                    } else {
                        "agree"
                    }
                    .into(),
                    evidence: object([
                        ("article", a.surface.as_str().into()),
                        ("next", b.surface.as_str().into()),
                        ("next_range", b.source_range.into()),
                        (
                            "basis",
                            if b.placeholder_id.is_some() {
                                "placeholder"
                            } else {
                                "spelling"
                            }
                            .into(),
                        ),
                        ("expected", if expect_an { "an" } else { "a" }.into()),
                    ]),
                });
                if mismatch {
                    let expected = if expect_an {
                        if a.surface.starts_with('A') {
                            "An"
                        } else {
                            "an"
                        }
                    } else if a.surface.starts_with('A') {
                        "A"
                    } else {
                        "a"
                    };
                    diags.push(Diagnostic {
                        path: path.to_string(),
                        range: a.source_range,
                        severity: Severity::Warning,
                        code: DiagnosticCode::builtin("P03001").unwrap(),
                        message: format!(
                            "`{}` の前では冠詞 `{}` を使用します",
                            b.surface, expected
                        ),
                        suggestion: Some(FixSuggestion {
                            range: a.source_range,
                            replacement: expected.to_string(),
                            title: format!("`{}` に置換", expected),
                            priority: 20,
                        }),
                    });
                }
            }
        }
    }

    (tokens, diags)
}

/// Latin letters past ASCII (U+00C0 to U+024F) that belong to English words, such as `æ`.
fn is_latin_letter(ch: char) -> bool {
    ('\u{C0}'..='\u{24F}').contains(&ch) && ch.is_alphabetic()
}

fn is_en_word_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || is_latin_letter(ch)
}

/// Row of the ADR 0007 pronunciation table that `word` falls in, and whether it starts
/// with a vowel sound. Rows are tried from the top.
fn en_sound(word: &str) -> (u8, bool) {
    let mut chars = word.chars();
    if let (Some(first), None) = (chars.next(), chars.next()) {
        if first.is_uppercase() {
            return if "AEFHILMNORSX".contains(first) {
                (1, true)
            } else {
                (2, false)
            };
        }
    }
    let lower = word.to_lowercase();
    let starts = |prefixes: &[&str]| prefixes.iter().any(|p| lower.starts_with(p));
    if starts(&["hour", "honest", "honour", "honor", "heir"]) {
        (3, true)
    } else if starts(&["oner"]) {
        (4, true)
    } else if starts(&["one", "once"]) {
        (5, false)
    } else if starts(&["unanim"]) {
        (6, false)
    } else if (lower.starts_with("un") && lower.chars().nth(2) != Some('i'))
        || starts(&["unin", "unim"])
    {
        (7, true)
    } else if starts(&[
        "uni", "use", "usu", "usa", "uti", "ura", "uri", "ure", "eu", "ewe", "ubiq",
    ]) {
        (8, false)
    } else if starts(&["æ", "œ"]) {
        (9, true)
    } else if starts(&["a", "e", "i", "o", "u"]) {
        (10, true)
    } else {
        (11, false)
    }
}

fn starts_with_en_vowel_sound(word: &str) -> bool {
    en_sound(word).1
}

/// `an` before /w/, /juː/ or a spelled `h`, accepted as the older usage.
fn archaic_an_before(word: &str) -> bool {
    match en_sound(word).0 {
        5 | 6 | 8 => true,
        11 => word.to_lowercase().starts_with('h'),
        _ => false,
    }
}

/// Lightweight deterministic English lemmatizer for regular inflection.
fn lemmatize_en(lower: &str) -> String {
    if lower.len() <= 3 || !lower.bytes().all(|b| b.is_ascii_alphabetic()) {
        return lower.to_string();
    }
    if matches!(
        lower,
        "this"
            | "that"
            | "his"
            | "hers"
            | "ours"
            | "yours"
            | "theirs"
            | "its"
            | "has"
            | "does"
            | "goes"
            | "yes"
            | "bus"
            | "plus"
            | "thus"
            | "less"
            | "news"
            | "series"
            | "species"
            | "red"
            | "bed"
            | "fed"
            | "led"
            | "king"
            | "ring"
            | "sing"
            | "wing"
            | "thing"
            | "bring"
            | "string"
            | "spring"
    ) {
        return lower.to_string();
    }
    if lower.len() > 4 && lower.ends_with("ies") {
        let mut s = lower[..lower.len() - 3].to_string();
        s.push('y');
        return s;
    }
    if lower.len() > 4
        && (lower.ends_with("ches")
            || lower.ends_with("shes")
            || lower.ends_with("xes")
            || lower.ends_with("zes")
            || lower.ends_with("sses"))
    {
        return lower[..lower.len() - 2].to_string();
    }
    if lower.len() > 3
        && lower.ends_with('s')
        && !lower.ends_with("ss")
        && !lower.ends_with("us")
        && !lower.ends_with("is")
    {
        return lower[..lower.len() - 1].to_string();
    }
    if lower.len() > 5 && lower.ends_with("ied") {
        let mut s = lower[..lower.len() - 3].to_string();
        s.push('y');
        return s;
    }
    if lower.len() > 4 && lower.ends_with("ed") {
        let stem = &lower[..lower.len() - 2];
        if stem.ends_with('z') || stem.ends_with('v') {
            return format!("{}e", stem);
        }
        return stem.to_string();
    }
    if lower.len() > 5 && lower.ends_with("ing") {
        let stem = &lower[..lower.len() - 3];
        if stem.ends_with('z') || stem.ends_with('v') || stem.ends_with('t') && stem.ends_with("at")
        {
            return format!("{}e", stem);
        }
        return stem.to_string();
    }
    lower.to_string()
}

fn analyze_zh_sentence(
    path: &str,
    sent_id: u32,
    base_proj: u32,
    text: &str,
    ir: &DocumentIr,
    next_tok_id: &mut u32,
) -> (Vec<Token>, Vec<Diagnostic>) {
    const ZH_LEXICON: &[&str] = &[
        "我们", "我們", "这里", "這裏", "这个", "這個", "语言", "語言", "软件", "軟體", "中国",
        "中國", "需要", "使用", "可以", "测试", "測試",
    ];
    let mut tokens = Vec::new();
    let mut diags = Vec::new();
    let mut simp_ranges = Vec::new();
    let mut trad_ranges = Vec::new();

    let mut idx = 0usize;
    while idx < text.len() {
        let rest = &text[idx..];
        let matched = ZH_LEXICON.iter().find(|w| rest.starts_with(**w)).copied();
        let len = matched
            .map(|w| w.len())
            .unwrap_or_else(|| rest.chars().next().unwrap().len_utf8());
        let surf = &rest[..len];
        let p_range = ByteRange::new(base_proj + idx as u32, base_proj + (idx + len) as u32);
        let s_range = ir.projection.to_source_range(p_range);

        for (c_off, ch) in surf.char_indices() {
            let c_src = ByteRange::new(
                s_range.start + c_off as u32,
                s_range.start + (c_off + ch.len_utf8()) as u32,
            );
            if matches!(ch, '们' | '这' | '个' | '语' | '体' | '国' | '测') {
                simp_ranges.push(c_src);
            } else if matches!(ch, '們' | '這' | '個' | '語' | '體' | '國' | '測') {
                trad_ranges.push(c_src);
            }
        }

        tokens.push(Token {
            id: *next_tok_id,
            sentence_id: sent_id,
            source_range: s_range,
            projected_range: p_range,
            surface: surf.to_string(),
            lemma: surf.to_string(),
            pos: if matched.is_some() {
                PosCategory::NounGeneral
            } else {
                PosCategory::Unknown
            },
            pos_detail: "ZH".to_string(),
            conj_form: "*".to_string(),
            score_milli: 800,
            hard_boundary: false,
            placeholder_id: None,
            norm: None,
            reading: None,
        });
        *next_tok_id += 1;
        idx += len;
    }

    if !simp_ranges.is_empty() && !trad_ranges.is_empty() {
        let range = trad_ranges[0];
        diags.push(Diagnostic {
            path: path.to_string(),
            range,
            severity: Severity::Notice,
            code: DiagnosticCode::builtin("P03003").unwrap(),
            message: "同一スパン内に簡体字と繁体字が混在しています".to_string(),
            suggestion: None,
        });
    }

    (tokens, diags)
}

/// Decompose a Hangul syllable (U+AC00..=U+D7A3) and return whether it has batchim.
pub fn hangul_has_batchim(ch: char) -> Option<bool> {
    let code = ch as u32;
    if !(0xAC00..=0xD7A3).contains(&code) {
        return None;
    }
    let jong = (code - 0xAC00) % 28;
    Some(jong != 0)
}

fn analyze_ko_sentence(
    path: &str,
    sent_id: u32,
    base_proj: u32,
    text: &str,
    ir: &DocumentIr,
    next_tok_id: &mut u32,
) -> (Vec<Token>, Vec<Diagnostic>) {
    const KO_PARTICLES: &[(&str, &str, bool)] = &[
        // (particle, opposite, requires_batchim)
        ("은", "는", true),
        ("는", "은", false),
        ("이", "가", true),
        ("가", "이", false),
        ("을", "를", true),
        ("를", "을", false),
        ("과", "와", true),
        ("와", "과", false),
    ];

    let mut tokens = Vec::new();
    let mut diags = Vec::new();

    let mut idx = 0usize;
    while idx < text.len() {
        let rest = &text[idx..];
        let abs_proj = base_proj + idx as u32;

        if let Some(ph) = ir.projection.placeholder_at_projected(abs_proj) {
            if ph.projected_range.start == abs_proj && !ph.projected_range.is_empty() {
                let len = ph.projected_range.len() as usize;
                let p_range = ByteRange::new(abs_proj, abs_proj + len as u32);
                let s_range = ir.projection.to_source_range(p_range);
                tokens.push(Token {
                    id: *next_tok_id,
                    sentence_id: sent_id,
                    source_range: s_range,
                    projected_range: p_range,
                    surface: rest[..len].to_string(),
                    lemma: ph.kind.pseudo_symbol().to_string(),
                    pos: PosCategory::Placeholder,
                    pos_detail: "KO-PH".to_string(),
                    conj_form: "*".to_string(),
                    score_milli: 1500,
                    hard_boundary: true,
                    placeholder_id: Some(ph.id),
                    norm: None,
                    reading: None,
                });
                *next_tok_id += 1;
                idx += len;
                continue;
            }
        }

        let ch = rest.chars().next().unwrap();
        if ch.is_whitespace() {
            idx += ch.len_utf8();
            continue;
        }
        // Split at placeholder boundaries or whitespace, and peel known case particle suffixes.
        let mut end = idx;
        while end < text.len() {
            let sub_proj = base_proj + end as u32;
            if ir.projection.placeholder_at_projected(sub_proj).is_some() {
                break;
            }
            let nc = text[end..].chars().next().unwrap();
            if nc.is_whitespace() || matches!(nc, '.' | ',' | '!' | '?') {
                if end == idx {
                    end += nc.len_utf8();
                }
                break;
            }
            end += nc.len_utf8();
        }
        let word = &text[idx..end];
        let split_particle = KO_PARTICLES
            .iter()
            .find(|(p, _, _)| word.len() > p.len() && word.ends_with(*p))
            .copied();

        if let Some((part, expected_alt, req_batchim)) = split_particle {
            let stem_end = end - part.len();
            let stem = &text[idx..stem_end];
            let stem_p = ByteRange::new(base_proj + idx as u32, base_proj + stem_end as u32);
            let stem_s = ir.projection.to_source_range(stem_p);
            tokens.push(Token {
                id: *next_tok_id,
                sentence_id: sent_id,
                source_range: stem_s,
                projected_range: stem_p,
                surface: stem.to_string(),
                lemma: stem.to_string(),
                pos: PosCategory::NounGeneral,
                pos_detail: "NNG".to_string(),
                conj_form: "*".to_string(),
                score_milli: 900,
                hard_boundary: false,
                placeholder_id: None,
                norm: None,
                reading: None,
            });
            *next_tok_id += 1;

            let part_p = ByteRange::new(base_proj + stem_end as u32, base_proj + end as u32);
            let part_s = ir.projection.to_source_range(part_p);
            tokens.push(Token {
                id: *next_tok_id,
                sentence_id: sent_id,
                source_range: part_s,
                projected_range: part_p,
                surface: part.to_string(),
                lemma: part.to_string(),
                pos: PosCategory::Particle,
                pos_detail: "JKS/JKO".to_string(),
                conj_form: "*".to_string(),
                score_milli: 950,
                hard_boundary: false,
                placeholder_id: None,
                norm: None,
                reading: None,
            });
            *next_tok_id += 1;

            if let Some(last_ch) = stem.chars().last() {
                if let Some(has_b) = hangul_has_batchim(last_ch) {
                    if has_b != req_batchim {
                        diags.push(Diagnostic {
                            path: path.to_string(),
                            range: part_s,
                            severity: Severity::Warning,
                            code: DiagnosticCode::builtin("P03004").unwrap(),
                            message: format!(
                                "韓国語助詞 `{}` が直前のパッチム ({}) と一致しません (`{}` が適切です)",
                                part,
                                if has_b { "あり" } else { "なし" },
                                expected_alt
                            ),
                            suggestion: Some(FixSuggestion {
                                range: part_s,
                                replacement: expected_alt.to_string(),
                                title: format!("`{}` に修正", expected_alt),
                                priority: 20,
                            }),
                        });
                    }
                }
            }
        } else {
            let p_range = ByteRange::new(base_proj + idx as u32, base_proj + end as u32);
            let s_range = ir.projection.to_source_range(p_range);
            let is_part = KO_PARTICLES.iter().any(|(p, _, _)| word == *p);
            let prev_tok = tokens.last().cloned();
            tokens.push(Token {
                id: *next_tok_id,
                sentence_id: sent_id,
                source_range: s_range,
                projected_range: p_range,
                surface: word.to_string(),
                lemma: word.to_string(),
                pos: if is_part {
                    PosCategory::Particle
                } else {
                    PosCategory::NounGeneral
                },
                pos_detail: if is_part {
                    "JKS".to_string()
                } else {
                    "NN".to_string()
                },
                conj_form: "*".to_string(),
                score_milli: 850,
                hard_boundary: false,
                placeholder_id: None,
                norm: None,
                reading: None,
            });
            *next_tok_id += 1;

            // Check placeholder immediately followed by a Korean particle (e.g. `##1##가` / `` `code`을 ``).
            if let Some((_p, expected_alt, req_batchim)) =
                KO_PARTICLES.iter().find(|(p, _, _)| word == *p).copied()
            {
                if let Some(prev) = prev_tok {
                    if let Some(ph_id) = prev.placeholder_id {
                        if let Some(ph) = ir.projection.placeholders.iter().find(|x| x.id == ph_id)
                        {
                            let mismatch = match ph.ko_batchim {
                                BatchimHint::Yes => !req_batchim,
                                BatchimHint::No => req_batchim,
                                BatchimHint::Unknown => false,
                            };
                            if mismatch {
                                diags.push(Diagnostic {
                                    path: path.to_string(),
                                    range: s_range,
                                    severity: Severity::Warning,
                                    code: DiagnosticCode::builtin("P03004").unwrap(),
                                    message: format!(
                                        "プレースホルダ直後の助詞 `{}` がパッチム推定と一致しません (`{}` 候補)",
                                        word, expected_alt
                                    ),
                                    suggestion: Some(FixSuggestion {
                                        range: s_range,
                                        replacement: expected_alt.to_string(),
                                        title: format!("`{}` に修正", expected_alt),
                                        priority: 20,
                                    }),
                                });
                            }
                        }
                    }
                }
            }
        }

        idx = end;
    }

    (tokens, diags)
}

#[cfg(test)]
mod tests {
    use poc_markup::{InputFormat, parse_document};

    use super::*;

    #[test]
    fn english_article_placeholder_and_word_checks() {
        let text = "Read a `item` and an book. Check the the doc.";
        let mut parsed = parse_document("en.md", text, InputFormat::Markdown, LangCode::En, "m");
        let diags = analyze_multilingual(&mut parsed.ir);
        assert!(
            diags.iter().any(|d| d.code.as_str() == "P03001"
                && d.suggestion.as_ref().unwrap().replacement == "an")
        );
        assert!(
            diags.iter().any(|d| d.code.as_str() == "P03001"
                && d.suggestion.as_ref().unwrap().replacement == "a")
        );
        assert!(diags.iter().any(|d| d.code.as_str() == "P03002"));

        let jp_in_en = "ここに書いた値は、どのファイルからも [code: @import] なしで参照できます。";
        let mut parsed_jp =
            parse_document("mix.gm", jp_in_en, InputFormat::GolemGm, LangCode::En, "m");
        let diags_jp = analyze_multilingual(&mut parsed_jp.ir);
        assert!(
            !diags_jp.iter().any(|d| d.code.as_str() == "P03002"),
            "non-ASCII Japanese characters must not trigger English P03002: {:?}",
            diags_jp
        );
    }

    fn english(text: &str) -> (DocumentIr, Vec<Diagnostic>, Vec<TraceDecision>) {
        let mut parsed = parse_document("en.md", text, InputFormat::Markdown, LangCode::En, "m");
        let mut trace = poc_core::trace::VecTrace(Vec::new());
        let diags = analyze_multilingual_traced(&mut parsed.ir, &mut trace);
        (parsed.ir, diags, trace.0)
    }

    /// `(next word, outcome, diagnosed)` of each `P03001` decision.
    fn articles(text: &str) -> Vec<(String, String, bool)> {
        let (ir, diags, trace) = english(text);
        trace
            .iter()
            .filter(|d| d.rule == "P03001")
            .map(|d| {
                let next = ir
                    .tokens
                    .iter()
                    .find(|t| t.source_range.start > d.range.start)
                    .map(|t| t.surface.clone())
                    .unwrap_or_default();
                let diagnosed = diags
                    .iter()
                    .any(|g| g.code.as_str() == "P03001" && g.range == d.range);
                (next, d.outcome.clone(), diagnosed)
            })
            .collect()
    }

    #[test]
    fn adr0007_i8_follows_the_pronunciation_table() {
        let table: &[(&str, u8, bool)] = &[
            ("A", 1, true),
            ("F", 1, true),
            ("H", 1, true),
            ("X", 1, true),
            ("B", 2, false),
            ("U", 2, false),
            ("hour", 3, true),
            ("honest", 3, true),
            ("honour", 3, true),
            ("Honorable", 3, true),
            ("heir", 3, true),
            ("heiress", 3, true),
            ("onerous", 4, true),
            ("one", 5, false),
            ("once", 5, false),
            ("unanimous", 6, false),
            ("uncle", 7, true),
            ("uninterrupted", 7, true),
            ("unimportant", 7, true),
            ("union", 8, false),
            ("universal", 8, false),
            ("useful", 8, false),
            ("usual", 8, false),
            ("usage", 8, false),
            ("utility", 8, false),
            ("uranium", 8, false),
            ("urine", 8, false),
            ("urethra", 8, false),
            ("European", 8, false),
            ("eulogy", 8, false),
            ("ewe", 8, false),
            ("ubiquitous", 8, false),
            ("æsthetic", 9, true),
            ("Æsop", 9, true),
            ("œsophagus", 9, true),
            ("apple", 10, true),
            ("idea", 10, true),
            ("Under", 7, true),
            ("table", 11, false),
            ("hotel", 11, false),
            ("html", 11, false),
        ];
        for &(word, row, vowel) in table {
            assert_eq!(en_sound(word), (row, vowel), "{word}");
            assert_eq!(starts_with_en_vowel_sound(word), vowel, "{word}");
        }
    }

    #[test]
    fn adr0007_i8_agrees_with_the_table_in_text() {
        let found = articles(
            "an honour, an heir, an hour, a one, a once, a usual, a union, an F, an Æsop.",
        );
        assert_eq!(found.len(), 9, "{found:?}");
        assert!(
            found
                .iter()
                .all(|(_, outcome, hit)| outcome == "agree" && !hit),
            "{found:?}"
        );
    }

    #[test]
    fn adr0007_i9_allows_archaic_an() {
        let found = articles("an hotel, an universal, such an one, an ewe, an unanimous vote.");
        assert_eq!(found.len(), 5, "{found:?}");
        assert!(
            found
                .iter()
                .all(|(_, outcome, hit)| outcome == "archaic" && !hit),
            "{found:?}"
        );
    }

    #[test]
    fn adr0007_i10_reports_mismatches() {
        let found = articles("a apple, a honour, an the, an table, a H.");
        assert_eq!(found.len(), 5, "{found:?}");
        assert!(
            found
                .iter()
                .all(|(_, outcome, hit)| outcome == "match" && *hit),
            "{found:?}"
        );
    }

    fn duplicates(text: &str) -> Vec<String> {
        let (ir, diags, trace) = english(text);
        let traced = trace.iter().filter(|d| d.rule == "P03002").count();
        let found: Vec<_> = diags
            .iter()
            .filter(|d| d.code.as_str() == "P03002")
            .map(|d| {
                ir.tokens
                    .iter()
                    .find(|t| t.source_range == d.range)
                    .map(|t| t.surface.clone())
                    .unwrap_or_default()
            })
            .collect();
        assert_eq!(traced, found.len());
        found
    }

    #[test]
    fn adr0007_i11_reports_only_same_surfaces() {
        for text in [
            "I had had enough.",
            "He said that that was fine.",
            "That that is true.",
            "They shall dream dreams.",
            "Cats cat.",
        ] {
            assert_eq!(duplicates(text), Vec::<String>::new(), "{text}");
        }
        assert_eq!(duplicates("Look in in the box."), ["in"]);
        assert_eq!(duplicates("Read the The book."), ["The"]);
        assert_eq!(duplicates("HAD Had"), Vec::<String>::new());
    }

    #[test]
    fn adr0007_i12_keeps_latin_letters_in_one_word() {
        let (ir, _, _) = english("anæsthetics and Æsop, café crème, naïve, Łódź.");
        let surfaces: Vec<_> = ir.tokens.iter().map(|t| t.surface.as_str()).collect();
        assert_eq!(
            surfaces,
            [
                "anæsthetics",
                "and",
                "Æsop",
                ",",
                "café",
                "crème",
                ",",
                "naïve",
                ",",
                "Łódź",
                "."
            ]
        );
    }

    #[test]
    fn chinese_mixed_script_detection() {
        let text = "我们使用這個语言。";
        let mut parsed = parse_document("zh.md", text, InputFormat::Markdown, LangCode::Zh, "m");
        let diags = analyze_multilingual(&mut parsed.ir);
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].code.as_str(), "P03003");
    }

    #[test]
    fn korean_batchim_and_placeholder_check() {
        let text = "책가 있다. ##1##가 크다.";
        let mut parsed = parse_document("ko.gm", text, InputFormat::GolemGm, LangCode::Ko, "m");
        let diags = analyze_multilingual(&mut parsed.ir);
        assert_eq!(diags.len(), 2);
        assert!(diags.iter().all(|d| d.code.as_str() == "P03004"));
        assert_eq!(diags[0].suggestion.as_ref().unwrap().replacement, "이");
        assert_eq!(diags[1].suggestion.as_ref().unwrap().replacement, "이");
    }
}
