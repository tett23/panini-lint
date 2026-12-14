//! Optional checks applied to the shared Japanese document IR.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use poc_core::diag::{Diagnostic, DiagnosticCode, Severity};
use poc_core::ir::{DocumentIr, LangCode, PosCategory, SpanKind, StructuralSpan, Token};
use poc_core::span::ByteRange;
use poc_core::trace::{NoTrace, TraceDecision, TraceSink, TraceValue, object};

use crate::JaDictionaryStack;

pub const SA_IRE: &str = "sa-ire";
pub const RA_NUKI: &str = "ra-nuki";
pub const STYLE_MIX: &str = "style-mix";
pub const OKURIGANA: &str = "okurigana";
pub const NAME: &str = "ja-usage";

#[derive(Debug, Clone)]
pub struct Rule {
    pub severity: Option<Severity>,
    pub scopes: u64,
    pub allow: Vec<String>,
}

impl Default for Rule {
    fn default() -> Self {
        Self {
            severity: Some(Severity::Info),
            scopes: SpanKind::Paragraph.scope_bit(),
            allow: Vec::new(),
        }
    }
}

impl Rule {
    fn severity_for(&self, scope: SpanKind) -> Option<Severity> {
        self.severity
            .filter(|_| self.scopes & scope.scope_bit() != 0)
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub enum StyleMode {
    #[default]
    Consistent,
    Plain,
    Polite,
}

#[derive(Debug, Clone)]
pub struct Settings {
    pub sa_ire: Rule,
    pub ra_nuki: Rule,
    pub style_mix: Rule,
    pub okurigana: Rule,
    pub style_mode: StyleMode,
    pub accept_official_variants: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            sa_ire: Rule::default(),
            ra_nuki: Rule::default(),
            style_mix: Rule::default(),
            okurigana: Rule::default(),
            style_mode: StyleMode::Consistent,
            accept_official_variants: true,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Style {
    Plain,
    Polite,
}

impl Style {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Plain => "plain",
            Self::Polite => "polite",
        }
    }
}

struct Ending {
    range: ByteRange,
    style: Style,
    severity: Severity,
    sentence_id: u32,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum StyleGroup {
    Section(Option<u32>),
    Structure(u32, u32),
}

// The parser labels the enclosing structural span. Track paired Japanese quotation
// marks inside it as well, so an enabled dialogue does not opt in its nested quotes.
fn bracket_scopes(ir: &DocumentIr, span: &StructuralSpan) -> Vec<(ByteRange, SpanKind)> {
    let range = span.projected_range;
    let mut nested = Vec::new();
    let mut open = Vec::new();
    for (offset, ch) in projected_text(ir, range).char_indices() {
        let offset = range.start + offset as u32;
        let kind = match ch {
            '「' | '」' => SpanKind::Dialogue,
            '『' | '』' => SpanKind::Quote,
            _ => continue,
        };
        if matches!(ch, '「' | '『') {
            open.push((offset, kind));
        } else if let Some(&(start, open_kind)) = open.last() {
            if open_kind == kind {
                open.pop();
                nested.push((ByteRange::new(start, offset + ch.len_utf8() as u32), kind));
            }
        }
    }
    nested
}

fn scope_at(
    span: &StructuralSpan,
    nested: &[(ByteRange, SpanKind)],
    range: ByteRange,
) -> (SpanKind, u32) {
    nested
        .iter()
        .find(|(r, _)| r.start <= range.start && range.end <= r.end)
        .map_or((span.kind, span.projected_range.start), |(r, kind)| {
            (*kind, r.start)
        })
}

pub fn check(
    ir: &DocumentIr,
    settings: &Settings,
    dictionary: &JaDictionaryStack,
) -> Vec<Diagnostic> {
    check_traced(ir, settings, dictionary, &mut NoTrace)
}

fn rule_name(suffix: &str) -> String {
    format!("{NAME}/{suffix}")
}

/// Like [`check`], recording the decisions of the four rules in `sink`.
pub fn check_traced<S: TraceSink>(
    ir: &DocumentIr,
    settings: &Settings,
    dictionary: &JaDictionaryStack,
    sink: &mut S,
) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    let mut ending_groups: BTreeMap<StyleGroup, Vec<Ending>> = BTreeMap::new();
    let mut unclassified: BTreeMap<StyleGroup, Vec<(ByteRange, u32)>> = BTreeMap::new();
    let mut tokens_by_sentence: BTreeMap<u32, Vec<&Token>> = BTreeMap::new();
    for token in &ir.tokens {
        tokens_by_sentence
            .entry(token.sentence_id)
            .or_default()
            .push(token);
    }
    let headings: Vec<_> = ir
        .spans
        .iter()
        .filter(|s| s.kind == SpanKind::Heading)
        .map(|s| s.source_range.start)
        .collect();
    let mut span_id = None;
    let mut nested = Vec::new();

    for sentence in &ir.sentences {
        let Some(span) = ir.spans.get(sentence.span_id as usize) else {
            continue;
        };
        if span.lang != LangCode::Ja
            || matches!(
                span.kind,
                SpanKind::CodeBlock | SpanKind::RubyReading | SpanKind::Frontmatter
            )
        {
            continue;
        }
        let Some(tokens) = tokens_by_sentence.get(&sentence.id) else {
            continue;
        };
        if span_id != Some(span.id) {
            nested = bracket_scopes(ir, span);
            span_id = Some(span.id);
        }
        let scope = |range| scope_at(span, &nested, range);
        let mut index = 0;
        while index < tokens.len() {
            let rest = &tokens[index..];
            if let Some((suffix, conjugated_count)) = variant(rest, dictionary) {
                let count = conjugated_count + tail_len(&rest[conjugated_count - 1..]);
                let range = token_span(rest, count);
                let rule = if suffix == RA_NUKI {
                    &settings.ra_nuki
                } else {
                    &settings.sa_ire
                };
                let label = if suffix == RA_NUKI {
                    "ら抜き"
                } else {
                    "さ入れ"
                };
                if let Some(severity) = rule.severity_for(scope(range).0) {
                    let text = projected_text(ir, range);
                    if !rule.allow.iter().any(|allowed| allowed == text) {
                        sink.decision(|| TraceDecision {
                            rule: rule_name(suffix),
                            range: ir.projection.to_source_range(range),
                            sentence_id: Some(sentence.id),
                            outcome: "match".into(),
                            evidence: object([(
                                "tokens",
                                TraceValue::List(
                                    rest[..conjugated_count]
                                        .iter()
                                        .map(|token| {
                                            TraceValue::Object(object([
                                                ("range", token.source_range.into()),
                                                ("surface", token.surface.as_str().into()),
                                                ("lemma", token.lemma.as_str().into()),
                                                ("pos", token.pos_detail.as_str().into()),
                                                ("conj_form", token.conj_form.as_str().into()),
                                            ]))
                                        })
                                        .collect(),
                                ),
                            )]),
                        });
                        diagnostics.push(diagnostic(
                            ir,
                            range,
                            suffix,
                            severity,
                            format!("{label}の候補「{text}」"),
                        ));
                    }
                }
                index += count;
            } else {
                index += 1;
            }
        }

        for (range, entry) in okurigana(ir, tokens, settings.accept_official_variants) {
            let decide = |outcome: &str| TraceDecision {
                rule: rule_name(OKURIGANA),
                range: ir.projection.to_source_range(range),
                sentence_id: Some(sentence.id),
                outcome: outcome.to_string(),
                evidence: object([
                    ("variant", entry.variant.into()),
                    ("preferred", entry.preferred.into()),
                    ("official_variant", entry.official_variant.into()),
                ]),
            };
            if entry.official_variant && settings.accept_official_variants {
                sink.decision(|| decide("allowed-variant"));
                continue;
            }
            if let Some(severity) = settings.okurigana.severity_for(scope(range).0) {
                if settings
                    .okurigana
                    .allow
                    .iter()
                    .any(|allowed| allowed == entry.variant)
                {
                    sink.decision(|| decide("allowed-variant"));
                } else {
                    sink.decision(|| decide("match"));
                    diagnostics.push(diagnostic(
                        ir,
                        range,
                        OKURIGANA,
                        severity,
                        format!(
                            "送り仮名を確認してください。「{}」の採用形は「{}」（{}）です",
                            entry.variant, entry.preferred, entry.reading
                        ),
                    ));
                }
            }
        }

        if let Some((index, last)) = ending_token(tokens) {
            let classified = classify_ending(tokens, index, last);
            let range = classified.map_or(last.projected_range, |(_, range)| range);
            let (kind, start) = scope(range);
            if let Some(severity) = settings.style_mix.severity_for(kind) {
                let group = if kind == SpanKind::Paragraph {
                    let count = headings.partition_point(|head| *head <= span.source_range.start);
                    StyleGroup::Section(count.checked_sub(1).map(|i| headings[i]))
                } else {
                    StyleGroup::Structure(span.id, start)
                };
                match classified {
                    Some((style, _)) => ending_groups.entry(group).or_default().push(Ending {
                        range,
                        style,
                        severity,
                        sentence_id: sentence.id,
                    }),
                    None => unclassified
                        .entry(group)
                        .or_default()
                        .push((range, sentence.id)),
                }
            }
        }
    }

    let ending_decision =
        |range: ByteRange, sentence_id: u32, outcome: &str, group: Option<usize>| TraceDecision {
            rule: rule_name(STYLE_MIX),
            range: ir.projection.to_source_range(range),
            sentence_id: Some(sentence_id),
            outcome: outcome.to_string(),
            evidence: object([
                (
                    "predicate_range",
                    ir.projection.to_source_range(range).into(),
                ),
                ("group", group.map(|g| g as i64).into()),
            ]),
        };
    for (group_index, (group, endings)) in ending_groups.iter_mut().enumerate() {
        endings.sort_by_key(|end| end.range.start);
        let style = match settings.style_mode {
            StyleMode::Plain => Style::Plain,
            StyleMode::Polite => Style::Polite,
            StyleMode::Consistent => {
                let plain = endings
                    .iter()
                    .filter(|end| end.style == Style::Plain)
                    .count();
                match plain.cmp(&(endings.len() - plain)) {
                    core::cmp::Ordering::Less => Style::Polite,
                    core::cmp::Ordering::Greater => Style::Plain,
                    core::cmp::Ordering::Equal => endings[0].style,
                }
            }
        };
        for end in endings.iter() {
            sink.decision(|| {
                ending_decision(
                    end.range,
                    end.sentence_id,
                    end.style.as_str(),
                    Some(group_index),
                )
            });
        }
        for &(range, sentence_id) in unclassified.remove(group).iter().flatten() {
            sink.decision(|| {
                ending_decision(range, sentence_id, "unclassified", Some(group_index))
            });
        }
        sink.decision(|| {
            let plain = endings
                .iter()
                .filter(|end| end.style == Style::Plain)
                .count() as i64;
            let first = endings.first().map_or(0, |end| end.range.start);
            let last = endings
                .iter()
                .map(|end| end.range.end)
                .max()
                .unwrap_or(first);
            TraceDecision {
                rule: rule_name(STYLE_MIX),
                range: ir.projection.to_source_range(ByteRange::new(first, last)),
                sentence_id: None,
                outcome: style.as_str().into(),
                evidence: object([
                    ("group", (group_index as i64).into()),
                    ("plain", plain.into()),
                    ("polite", (endings.len() as i64 - plain).into()),
                    (
                        "mode",
                        match settings.style_mode {
                            StyleMode::Consistent => "consistent",
                            StyleMode::Plain => "plain",
                            StyleMode::Polite => "polite",
                        }
                        .into(),
                    ),
                ]),
            }
        });
        let expected = if style == Style::Plain {
            "常体"
        } else {
            "敬体"
        };
        diagnostics.extend(endings.iter().filter(|end| end.style != style).map(|end| {
            diagnostic(
                ir,
                end.range,
                STYLE_MIX,
                end.severity,
                format!("文末を確認してください。この範囲では{expected}を使います"),
            )
        }));
    }
    for (range, sentence_id) in unclassified.into_values().flatten() {
        sink.decision(|| ending_decision(range, sentence_id, "unclassified", None));
    }
    diagnostics
}

fn projected_text(ir: &DocumentIr, range: ByteRange) -> &str {
    &ir.projection.projected[range.start as usize..range.end as usize]
}

fn diagnostic(
    ir: &DocumentIr,
    range: ByteRange,
    suffix: &str,
    severity: Severity,
    message: String,
) -> Diagnostic {
    Diagnostic {
        path: ir.header.path.clone(),
        range: ir.projection.to_source_range(range),
        severity,
        code: DiagnosticCode::plugin(NAME, suffix).expect("constant ja-usage code"),
        message,
        suggestion: None,
    }
}

fn adjacent(left: &Token, right: &Token) -> bool {
    !left.hard_boundary
        && !right.hard_boundary
        && left.projected_range.end == right.projected_range.start
}

fn token_span(tokens: &[&Token], count: usize) -> ByteRange {
    ByteRange::new(
        tokens[0].projected_range.start,
        tokens[count - 1].projected_range.end,
    )
}

fn variant(tokens: &[&Token], dictionary: &JaDictionaryStack) -> Option<(&'static str, usize)> {
    let verb = tokens.first()?;
    if verb.pos != PosCategory::Verb {
        return None;
    }
    if let Some(base) = fused_base(verb, dictionary) {
        return (!fused_hypothetical(tokens, &base)).then_some((RA_NUKI, 1));
    }
    let aux = *tokens.get(1)?;
    if aux.pos != PosCategory::AuxiliaryVerb || !adjacent(verb, aux) {
        return None;
    }
    if aux.lemma == "れる"
        && (verb.lemma == "来る"
            || (verb.lemma.ends_with('る')
                && verb.lemma.strip_suffix('る') == Some(verb.surface.as_str())))
    {
        return Some((RA_NUKI, 2));
    }
    if (aux.lemma == "させる" && godan_irrealis(verb))
        || (aux.lemma == "せる" && verb.pos_detail.contains("さ入れ候補"))
    {
        return Some((SA_IRE, 2));
    }
    None
}

/// The base form of a fused potential (`食べれる` for `食べれ`), when `token` is one.
/// A fused form may have either the original verb or itself as its lemma.
fn fused_base(token: &Token, dictionary: &JaDictionaryStack) -> Option<String> {
    let ending_matches = |stem: &str| {
        matches!(
            token.surface.strip_prefix(stem),
            Some("れる" | "れ" | "れよ" | "れろ")
        )
    };
    if matches!(token.lemma.as_str(), "来る" | "来れる" | "くる" | "これる") {
        if let Some(stem) = ["来", "こ"].into_iter().find(|stem| ending_matches(stem)) {
            return Some(format!("{stem}れる"));
        }
    }
    // Some dictionaries also list the older godan reading of 寝る.
    if matches!(token.lemma.as_str(), "寝る" | "寝れる") && ending_matches("寝") {
        return Some("寝れる".to_string());
    }
    if token.pos_detail.contains("ら抜き候補") {
        return Some(if token.lemma.ends_with("れる") {
            token.lemma.clone()
        } else {
            format!(
                "{}れる",
                token.lemma.strip_suffix('る').unwrap_or(&token.lemma)
            )
        });
    }
    // `PANDAT04` dictionaries mark fused forms when built, so nothing is guessed from them.
    if dictionary.marks_fused_potentials() {
        return None;
    }
    let stem = token.lemma.strip_suffix('る').filter(|s| !s.is_empty())?;
    let is_ichidan = |stem: &str, lemma: &str| {
        let form_is = |surface: &str, form: &str| {
            dictionary.best_verb_form(surface, |candidate| candidate.contains(form)) == Some(lemma)
        };
        ending_matches(stem)
            && form_is(lemma, "終止")
            && form_is(stem, "未然")
            && !(form_is(&format!("{stem}ら"), "未然") && form_is(&format!("{stem}り"), "連用"))
    };
    if is_ichidan(stem, &token.lemma) {
        return Some(format!("{stem}れる"));
    }
    token
        .lemma
        .strip_suffix("れる")
        .filter(|s| !s.is_empty())
        .filter(|stem| is_ichidan(stem, &format!("{stem}る")))
        .map(|_| token.lemma.clone())
}

/// A fused form read as the hypothetical of the original verb: `見れ` + `ば` (ADR 0007).
fn fused_hypothetical(tokens: &[&Token], base: &str) -> bool {
    let fused = tokens[0];
    fused.surface.ends_with('れ')
        && format!("{}る", fused.surface) == base
        && tokens.get(1).is_some_and(|next| {
            adjacent(fused, next)
                && (next.surface.starts_with('ば') || next.surface.starts_with("ども"))
        })
}

fn godan_irrealis(token: &Token) -> bool {
    const GODAN: [(char, char); 10] = [
        ('う', 'わ'),
        ('く', 'か'),
        ('ぐ', 'が'),
        ('す', 'さ'),
        ('つ', 'た'),
        ('ぬ', 'な'),
        ('ぶ', 'ば'),
        ('む', 'ま'),
        ('る', 'ら'),
        ('ふ', 'は'),
    ];
    if !token.conj_form.contains("未然") {
        return false;
    }
    GODAN.iter().any(|&(dict, irrealis)| {
        token
            .lemma
            .strip_suffix(dict)
            .is_some_and(|stem| token.surface.strip_suffix(irrealis) == Some(stem))
    })
}

fn tail_len(tokens: &[&Token]) -> usize {
    let mut count = 0;
    for pair in tokens.windows(2) {
        let next = pair[1];
        if !adjacent(pair[0], next) {
            break;
        }
        if next.pos == PosCategory::AuxiliaryVerb
            && matches!(next.lemma.as_str(), "ない" | "た" | "ます" | "ぬ" | "う")
        {
            count += 1;
        } else if next.pos == PosCategory::Particle && matches!(next.surface.as_str(), "て" | "で")
        {
            count += 1;
            break;
        } else {
            break;
        }
    }
    count
}

/// The last token that is neither closing punctuation nor a sentence-final particle.
fn ending_token<'a>(tokens: &[&'a Token]) -> Option<(usize, &'a Token)> {
    tokens.iter().copied().enumerate().rfind(|(_, token)| {
        !token.surface.chars().all(|ch| {
            ch.is_whitespace() || matches!(ch, '。' | '！' | '？' | '!' | '?' | '.' | '」' | '』')
        }) && !(token.pos == PosCategory::Particle && token.pos_detail.contains("終助詞"))
    })
}

fn classify_ending(tokens: &[&Token], i: usize, end: &Token) -> Option<(Style, ByteRange)> {
    if end.pos == PosCategory::AuxiliaryVerb {
        let mut marker = end;
        if matches!(end.surface.as_str(), "た" | "ん") {
            if let Some(prev) = i
                .checked_sub(1)
                .map(|prev| tokens[prev])
                .filter(|prev| adjacent(prev, end))
            {
                marker = prev;
            }
        }
        if matches!(marker.lemma.as_str(), "です" | "ます")
            && matches!(
                end.surface.as_str(),
                "です" | "ます" | "た" | "ん" | "でしょう" | "ましょう"
            )
        {
            return Some((
                Style::Polite,
                ByteRange::new(marker.projected_range.start, end.projected_range.end),
            ));
        }
        if matches!(
            end.surface.as_str(),
            "だ" | "である" | "た" | "ない" | "ぬ" | "ず" | "だろう"
        ) || end.conj_form.contains("終止")
        {
            return Some((Style::Plain, end.projected_range));
        }
    }
    if matches!(end.pos, PosCategory::Verb | PosCategory::Adjective)
        && end.conj_form.contains("終止")
    {
        return Some((Style::Plain, end.projected_range));
    }
    None
}

struct Okurigana {
    variant: &'static str,
    preferred: &'static str,
    reading: &'static str,
    official_variant: bool,
    _source: &'static str,
}

const OKURIGANA_TABLE: &[Okurigana] = &[
    Okurigana {
        variant: "忙がしい",
        preferred: "忙しい",
        reading: "いそがしい",
        official_variant: false,
        _source: "甲南堂 校正ノート No.72",
    },
    Okurigana {
        variant: "終る",
        preferred: "終わる",
        reading: "おわる",
        official_variant: true,
        _source: "送り仮名の付け方 通則2",
    },
    Okurigana {
        variant: "行なう",
        preferred: "行う",
        reading: "おこなう",
        official_variant: true,
        _source: "送り仮名の付け方 通則1",
    },
];

/// Table entries found at token boundaries. At one start, every accepted official
/// variant that matches is yielded, followed by at most one other entry.
fn okurigana<'a>(
    ir: &'a DocumentIr,
    tokens: &'a [&'a Token],
    accept_official_variants: bool,
) -> impl Iterator<Item = (ByteRange, &'static Okurigana)> + 'a {
    tokens.iter().enumerate().flat_map(move |(i, first)| {
        let start = first.projected_range.start;
        let tail = &ir.projection.projected[start as usize..];
        let mut done = false;
        OKURIGANA_TABLE.iter().filter_map(move |entry| {
            if done || !tail.starts_with(entry.variant) {
                return None;
            }
            let end = start + entry.variant.len() as u32;
            let mut previous = None;
            for token in tokens[i..].iter().copied() {
                if token.pos == PosCategory::NounProper
                    || token.hard_boundary
                    || previous.is_some_and(|prev| !adjacent(prev, token))
                {
                    break;
                }
                if token.projected_range.end == end {
                    done = !(entry.official_variant && accept_official_variants);
                    return Some((ByteRange::new(start, end), entry));
                }
                if token.projected_range.end > end {
                    break;
                }
                previous = Some(token);
            }
            None
        })
    })
}
