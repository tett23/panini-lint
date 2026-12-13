//! Deterministic typo candidates over source-contiguous prose.
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use unicode_segmentation::UnicodeSegmentation;

use crate::diag::{Diagnostic, DiagnosticCode, FixSuggestion, Severity};
use crate::ir::{DocumentIr, LangCode, SpanKind};
use crate::span::ByteRange;
use crate::unicode_nfc::normalize_nfc;

mod context_frequency;

use context_frequency::ContextModel;
pub use context_frequency::{
    CONTEXT_BOUNDARIES, CONTEXT_SHAPES, ContextText, MAX_CONTEXT_EDIT, MAX_CONTEXT_WINDOW,
};

const HEADER: &str = "PANINI-TYPO\t1";
const CONTEXT_HEADER: &str = "PANINI-TYPO\t2";
const NORMALIZATION: &str = "panini-nfc1";
const BOUNDARIES: &str = "ja-graphemes-en-words1";
const MAX_WINDOWS: usize = 24;
const MAX_TEXT_BYTES: usize = 128;
const EDIT_COST: i64 = 64;
pub const TYPO_CODE: &str = "P07001";
pub const SPACE_CODE: &str = "P02007";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TypoLanguage {
    Ja,
    En,
}

impl TypoLanguage {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "ja" => Some(Self::Ja),
            "en" => Some(Self::En),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ja => "ja",
            Self::En => "en",
        }
    }

    fn lang_code(self) -> LangCode {
        match self {
            Self::Ja => LangCode::Ja,
            Self::En => LangCode::En,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum JaAlnumSpace {
    Require,
    Forbid,
    #[default]
    Ignore,
}

impl JaAlnumSpace {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "require" => Some(Self::Require),
            "forbid" => Some(Self::Forbid),
            "ignore" => Some(Self::Ignore),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScoreMode {
    Distance,
    Context,
    History,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RankedCandidate {
    pub replacement: String,
    pub score: i64,
}

pub struct RankedPosition {
    pub range: ByteRange,
    pub candidates: Vec<RankedCandidate>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypoMatch {
    pub range: ByteRange,
    pub replacement: String,
}

#[derive(Debug)]
pub struct TypoModel {
    language: TypoLanguage,
    limit: usize,
    margin: i64,
    lexicon: BTreeSet<String>,
    delete_index: BTreeMap<String, Vec<String>>,
    surface_readings: BTreeMap<String, BTreeSet<String>>,
    reading_surfaces: BTreeMap<String, Vec<String>>,
    grams: BTreeMap<String, i32>,
    confusions: BTreeMap<String, BTreeMap<String, i32>>,
    max_window: usize,
    context: Option<ContextModel>,
}

impl TypoModel {
    pub fn parse(source: &str) -> Result<Self, String> {
        let mut lines = source.lines();
        let first = lines.next().ok_or("empty typo model")?;
        let header = |version| first.strip_prefix(version)?.strip_prefix('\t');
        let (tail, contextual) = if let Some(tail) = header(HEADER) {
            (tail, false)
        } else if let Some(tail) = header(CONTEXT_HEADER) {
            (tail, true)
        } else {
            return Err("unrecognized typo model format or version".into());
        };
        let boundaries = if contextual {
            CONTEXT_BOUNDARIES
        } else {
            BOUNDARIES
        };
        let fields: Vec<_> = tail.split('\t').collect();
        let [language, NORMALIZATION, version, limit, margin] = fields.as_slice() else {
            return Err("unrecognized typo normalization or token boundaries".into());
        };
        if *version != boundaries {
            return Err("unrecognized typo normalization or token boundaries".into());
        }
        let language = TypoLanguage::parse(language)
            .filter(|lang| !contextual || *lang == TypoLanguage::Ja)
            .ok_or("unsupported typo model language")?;
        let limit = limit
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=1024).contains(n))
            .ok_or("typo candidate limit must be in 1..=1024")?;
        let margin = margin
            .parse::<i32>()
            .ok()
            .filter(|n| *n > 0)
            .ok_or("typo margin must be a positive i32")?;
        let mut model = Self {
            language,
            limit,
            margin: i64::from(margin),
            lexicon: BTreeSet::new(),
            delete_index: BTreeMap::new(),
            surface_readings: BTreeMap::new(),
            reading_surfaces: BTreeMap::new(),
            grams: BTreeMap::new(),
            confusions: BTreeMap::new(),
            max_window: 1,
            context: None,
        };
        if contextual {
            let mut context = ContextModel::default();
            for (index, line) in lines.enumerate() {
                if !context.parse_row(line) {
                    return Err(format!(
                        "invalid or duplicate typo model row at line {}",
                        index + 2
                    ));
                }
            }
            model.context = Some(context);
            return Ok(model);
        }
        for (index, line) in lines.enumerate() {
            let fields: Vec<_> = line.split('\t').collect();
            let ok = match fields.as_slice() {
                ["lex", surface] if valid_surface(language, surface) => {
                    model.lexicon.insert((*surface).into())
                }
                ["read", surface, reading]
                    if language == TypoLanguage::Ja
                        && valid_surface(language, surface)
                        && valid_surface(language, reading) =>
                {
                    model.lexicon.insert((*surface).into());
                    model
                        .surface_readings
                        .entry((*surface).into())
                        .or_default()
                        .insert((*reading).into())
                }
                ["mix", observed, replacement, score]
                    if observed != replacement
                        && valid_surface(language, observed)
                        && valid_surface(language, replacement) =>
                {
                    score.parse::<i32>().ok().is_some_and(|score| {
                        model
                            .confusions
                            .entry((*observed).into())
                            .or_default()
                            .insert((*replacement).into(), score)
                            .is_none()
                    })
                }
                ["gram", score, units @ ..]
                    if (1..=3).contains(&units.len()) && units.iter().all(|u| !u.is_empty()) =>
                {
                    score
                        .parse::<i32>()
                        .ok()
                        .is_some_and(|score| model.grams.insert(units.join("\t"), score).is_none())
                }
                _ => false,
            };
            if !ok {
                return Err(format!(
                    "invalid or duplicate typo model row at line {}",
                    index + 2
                ));
            }
        }
        for surface in &model.lexicon {
            let width = units(language, surface).len();
            model.max_window = model
                .max_window
                .max(width + usize::from(language == TypoLanguage::Ja));
            for key in deletion_keys(surface) {
                model
                    .delete_index
                    .entry(key)
                    .or_default()
                    .push(surface.clone());
            }
        }
        for (surface, readings) in &model.surface_readings {
            for reading in readings {
                model
                    .reading_surfaces
                    .entry(reading.clone())
                    .or_default()
                    .push(surface.clone());
            }
        }
        for observed in model.confusions.keys() {
            model.max_window = model.max_window.max(units(language, observed).len());
        }
        Ok(model)
    }

    pub fn header(language: TypoLanguage, limit: usize, margin: i32) -> String {
        format!(
            "{HEADER}\t{}\t{NORMALIZATION}\t{BOUNDARIES}\t{limit}\t{margin}\n",
            language.as_str()
        )
    }

    pub fn context_header(limit: usize, margin: i32) -> String {
        format!("{CONTEXT_HEADER}\tja\t{NORMALIZATION}\t{CONTEXT_BOUNDARIES}\t{limit}\t{margin}\n")
    }

    pub fn is_context_frequency(&self) -> bool {
        self.context.is_some()
    }

    pub fn language(&self) -> TypoLanguage {
        self.language
    }

    pub fn known_confusion(&self, observed: &str, replacement: &str) -> bool {
        self.confusions
            .get(&normalize_nfc(observed))
            .is_some_and(|row| row.contains_key(&normalize_nfc(replacement)))
    }

    fn candidates(&self, observed: &str) -> Vec<(&str, usize)> {
        let mut unique = BTreeSet::new();
        for key in deletion_keys(observed) {
            if let Some(surfaces) = self.delete_index.get(&key) {
                unique.extend(surfaces.iter().map(String::as_str));
            }
        }
        let mix = self.confusions.get(observed);
        if let Some(row) = mix {
            unique.extend(row.keys().map(String::as_str));
        }
        let readings = self.surface_readings.get(observed);
        if let Some(readings) = readings {
            for reading in readings {
                if let Some(surfaces) = self.reading_surfaces.get(reading) {
                    unique.extend(surfaces.iter().map(String::as_str));
                }
            }
        }
        let mut candidates: Vec<_> = unique
            .into_iter()
            .filter(|candidate| *candidate != observed)
            .filter_map(|candidate| {
                let distance = edit_distance(observed, candidate);
                let known = mix.is_some_and(|row| row.contains_key(candidate));
                let same_reading = readings.is_some_and(|original| {
                    self.surface_readings
                        .get(candidate)
                        .is_some_and(|other| !original.is_disjoint(other))
                });
                (known || same_reading || distance == 1).then_some((candidate, distance))
            })
            .collect();
        candidates.sort_unstable_by_key(|&(candidate, distance)| (distance, candidate));
        candidates.truncate(self.limit);
        candidates
    }

    fn score_context(&self, left: &[Unit], changed: &[Unit], right: &[Unit]) -> i64 {
        if changed.is_empty() {
            return 0;
        }
        let left = &left[left.len().saturating_sub(2)..];
        let right = &right[..right.len().min(2)];
        let neighborhood: Vec<_> = left
            .iter()
            .chain(changed)
            .chain(right)
            .map(|unit| unit.normalized.as_str())
            .collect();
        let affected_end = left.len() + changed.len();
        let mut score = 0;
        for width in 1..=3 {
            let mut sum = 0;
            let mut used = 0;
            for (index, window) in neighborhood.windows(width).enumerate() {
                if index < affected_end && index + width > left.len() {
                    sum += i64::from(*self.grams.get(&window.join("\t")).unwrap_or(&0));
                    used += 1;
                }
            }
            if used > 0 {
                score += sum / used;
            }
        }
        score
    }

    fn ranked(
        &self,
        text: &str,
        all: &[Unit],
        start: usize,
        end: usize,
        mode: ScoreMode,
    ) -> Option<(i64, Vec<RankedCandidate>)> {
        let raw = &text[all[start].start..all[end - 1].end];
        if raw.len() > MAX_TEXT_BYTES {
            return None;
        }
        let observed = normalize_nfc(raw);
        let candidates = self.candidates(&observed);
        if candidates.is_empty() {
            return None;
        }
        let before = &all[..start];
        let after = &all[end..];
        let context = |changed: &[Unit]| {
            (mode != ScoreMode::Distance)
                .then(|| self.score_context(before, changed, after))
                .unwrap_or(0)
        };
        let mut keep = context(&all[start..end]);
        if self.language == TypoLanguage::En
            && start + 1 == end
            && !self.lexicon.is_empty()
            && !self.lexicon.contains(&observed)
        {
            keep -= 2 * EDIT_COST;
        }
        let mix = self.confusions.get(&observed);
        let mut ranked = Vec::new();
        for (replacement, distance) in candidates {
            let error_score = if mode == ScoreMode::History {
                mix.and_then(|row| row.get(replacement))
                    .copied()
                    .map(i64::from)
            } else {
                None
            }
            .unwrap_or(-(distance as i64) * EDIT_COST);
            let score = error_score + context(&units(self.language, replacement));
            ranked.push(RankedCandidate {
                replacement: replacement.into(),
                score,
            });
        }
        ranked.sort_unstable_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then(a.replacement.cmp(&b.replacement))
        });
        Some((keep, ranked))
    }

    /// Rank normal scan windows that contain the annotated edit, including insertions at an edge.
    pub fn rank_covering(
        &self,
        text: &str,
        range: ByteRange,
        mode: ScoreMode,
    ) -> Vec<RankedPosition> {
        if let Some(model) = &self.context {
            return model.rank_covering([(0, text)], range, self.limit);
        }
        let all = units(self.language, text);
        let before = all.partition_point(|unit| unit.start <= range.start as usize);
        let first = before.saturating_sub(self.max_window + 1);
        let mut positions = Vec::new();
        self.visit_windows(text, &all, first..before, |start, end, window| {
            if window.end >= range.end {
                if let Some((_, candidates)) = self.ranked(text, &all, start, end, mode) {
                    positions.push(RankedPosition {
                        range: window,
                        candidates,
                    });
                }
            }
        });
        positions
    }

    pub fn find(&self, text: &str, mode: ScoreMode) -> Vec<TypoMatch> {
        if let Some(model) = &self.context {
            return model.find([(0, text)], self.margin);
        }
        let all = units(self.language, text);
        let mut found = Vec::new();
        self.visit_windows(text, &all, 0..all.len(), |start, end, range| {
            let Some((keep, mut ranked)) = self.ranked(text, &all, start, end, mode) else {
                return;
            };
            if ranked[0].score - keep >= self.margin
                && (ranked.len() == 1 || ranked[0].score - ranked[1].score >= self.margin)
            {
                found.push(TypoMatch {
                    range,
                    replacement: ranked.remove(0).replacement,
                });
            }
        });
        found
    }

    pub fn find_contextual(&self, source: &str, ranges: &[ByteRange]) -> Vec<TypoMatch> {
        self.context.as_ref().map_or_else(Vec::new, |model| {
            model.find(context_prose(source, ranges), self.margin)
        })
    }

    pub fn rank_contextual(
        &self,
        source: &str,
        ranges: &[ByteRange],
        edit: ByteRange,
    ) -> Vec<RankedPosition> {
        self.context.as_ref().map_or_else(Vec::new, |model| {
            let ranges = ranges
                .iter()
                .filter(|range| range.start <= edit.start && edit.end <= range.end);
            model.rank_covering(context_prose(source, ranges), edit, self.limit)
        })
    }

    fn visit_windows(
        &self,
        text: &str,
        all: &[Unit],
        starts: core::ops::Range<usize>,
        mut visit: impl FnMut(usize, usize, ByteRange),
    ) {
        for start in starts {
            for end in start + 1..=all.len().min(start + self.max_window) {
                let unit = &all[end - 1];
                let valid = match self.language {
                    TypoLanguage::Ja => unit.normalized.starts_with(is_japanese),
                    TypoLanguage::En => unit.normalized.starts_with(char::is_alphabetic),
                };
                if !valid {
                    break;
                }
                if end > start + 1
                    && !text[all[end - 2].end..unit.start]
                        .bytes()
                        .all(|b| b == b' ')
                {
                    break;
                }
                visit(
                    start,
                    end,
                    ByteRange::new(all[start].start as u32, unit.end as u32),
                );
            }
        }
    }
}

#[derive(Debug)]
struct Unit {
    start: usize,
    end: usize,
    normalized: String,
}

fn units(language: TypoLanguage, text: &str) -> Vec<Unit> {
    let make = |(start, unit): (usize, &str)| Unit {
        start,
        end: start + unit.len(),
        normalized: normalize_nfc(unit),
    };
    match language {
        TypoLanguage::En => text.unicode_word_indices().map(make).collect(),
        TypoLanguage::Ja => text
            .grapheme_indices(true)
            .filter(|(_, unit)| !unit.chars().all(char::is_whitespace))
            .map(make)
            .collect(),
    }
}

pub fn normalized_units(language: TypoLanguage, text: &str) -> Vec<String> {
    units(language, text)
        .into_iter()
        .map(|unit| unit.normalized)
        .collect()
}

pub fn grapheme_count(text: &str) -> usize {
    text.graphemes(true).count()
}

pub fn valid_surface(language: TypoLanguage, text: &str) -> bool {
    if text.is_empty()
        || text.len() > MAX_TEXT_BYTES
        || text.chars().any(char::is_control)
        || text.trim() != text
        || normalize_nfc(text) != text
    {
        return false;
    }
    let units = units(language, text);
    !units.is_empty()
        && units.len() <= MAX_WINDOWS
        && units[0].start == 0
        && units.last().unwrap().end == text.len()
        && units
            .windows(2)
            .all(|pair| text[pair[0].end..pair[1].start].bytes().all(|b| b == b' '))
        && match language {
            TypoLanguage::Ja => units.iter().all(|u| u.normalized.starts_with(is_japanese)),
            TypoLanguage::En => units
                .iter()
                .all(|u| u.normalized.starts_with(char::is_alphabetic)),
        }
}

fn deletion_keys(surface: &str) -> BTreeSet<String> {
    let mut keys = BTreeSet::from([surface.into()]);
    for (start, grapheme) in surface.grapheme_indices(true) {
        let mut key = String::from(&surface[..start]);
        key.push_str(&surface[start + grapheme.len()..]);
        keys.insert(key);
    }
    keys
}

/// Optimal-string-alignment distance with adjacent transpositions.
pub fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<_> = a.graphemes(true).collect();
    let b: Vec<_> = b.graphemes(true).collect();
    let mut two_back = alloc::vec![0; b.len() + 1];
    let mut prev: Vec<_> = (0..=b.len()).collect();
    let mut row = prev.clone();
    for (i, first) in a.iter().enumerate() {
        row[0] = i + 1;
        for (j, second) in b.iter().enumerate() {
            row[j + 1] = (prev[j + 1] + 1)
                .min(row[j] + 1)
                .min(prev[j] + usize::from(first != second));
            if i > 0 && j > 0 && a[i - 1] == *second && b[j - 1] == *first {
                row[j + 1] = row[j + 1].min(two_back[j - 1] + 1);
            }
        }
        core::mem::swap(&mut two_back, &mut prev);
        core::mem::swap(&mut prev, &mut row);
    }
    prev[b.len()]
}

pub fn is_japanese(ch: char) -> bool {
    matches!(ch, '\u{3005}' | '\u{3007}' | '\u{3041}'..='\u{3096}'
        | '\u{309D}'..='\u{309F}' | '\u{30A1}'..='\u{30FA}' | '\u{30FC}'..='\u{30FF}'
        | '\u{31F0}'..='\u{31FF}' | '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}'
        | '\u{F900}'..='\u{FAFF}' | '\u{FF66}'..='\u{FF9D}'
        | '\u{20000}'..='\u{2FA1F}' | '\u{30000}'..='\u{3347F}')
}

fn ascii_boundaries(text: &str) -> impl Iterator<Item = core::ops::Range<usize>> + '_ {
    let mut units = text.grapheme_indices(true).filter(|(_, unit)| *unit != " ");
    let mut prev = units.next();
    units.filter_map(move |(start, right)| {
        let left = prev.replace((start, right));
        let (left_start, left) = left?;
        let end = left_start + left.len();
        let first = left.chars().next()?;
        let second = right.chars().next()?;
        let boundary = is_japanese(first) && right.len() == 1 && second.is_ascii_alphanumeric()
            || left.len() == 1 && first.is_ascii_alphanumeric() && is_japanese(second);
        boundary.then_some(end..start)
    })
}

fn without_ascii_boundary_spaces(text: &str) -> String {
    let mut out = String::new();
    let mut start = 0;
    for range in ascii_boundaries(text) {
        out.push_str(&text[start..range.start]);
        start = range.end;
    }
    out.push_str(&text[start..]);
    out
}

pub fn only_ja_alnum_spacing_changed(before: &str, after: &str) -> bool {
    before != after && without_ascii_boundary_spaces(before) == without_ascii_boundary_spaces(after)
}

pub fn diagnostics(
    source: &str,
    ir: &DocumentIr,
    models: &[&TypoModel],
    spacing: JaAlnumSpace,
) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    if models.is_empty() && spacing == JaAlnumSpace::Ignore {
        return diags;
    }
    let mut context_ranges = Vec::new();
    let mut context_model = None;
    let typo_diagnostic = |start: u32, hit: TypoMatch| Diagnostic {
        path: ir.header.path.clone(),
        range: ByteRange::new(start + hit.range.start, start + hit.range.end),
        severity: Severity::Warning,
        code: DiagnosticCode::builtin(TYPO_CODE).unwrap(),
        message: format!("誤字の可能性があります。訂正候補「{}」", hit.replacement),
        suggestion: None,
    };
    for (language, range) in prose_ranges(ir) {
        let model = models
            .iter()
            .copied()
            .find(|model| model.language.lang_code() == language);
        if model.is_none() && (spacing == JaAlnumSpace::Ignore || language != LangCode::Ja) {
            continue;
        }
        let start = range.start;
        let end = range.end;
        let Some(prose) = source.get(start as usize..end as usize) else {
            continue;
        };
        if let Some(model) = model {
            if model.is_context_frequency() {
                context_model = Some(model);
                context_ranges.push(range);
            } else {
                diags.extend(
                    model
                        .find(prose, ScoreMode::History)
                        .into_iter()
                        .map(|hit| typo_diagnostic(start, hit)),
                );
            }
        }
        if language == LangCode::Ja && spacing != JaAlnumSpace::Ignore {
            let expected = if spacing == JaAlnumSpace::Require {
                " "
            } else {
                ""
            };
            for gap in ascii_boundaries(prose).filter(|gap| gap.len() != expected.len()) {
                let range = ByteRange::new(start + gap.start as u32, start + gap.end as u32);
                let title = if expected.is_empty() {
                    "和文と英数字の間のスペースを取り除く"
                } else {
                    "和文と英数字の間を半角スペース一つにする"
                };
                diags.push(Diagnostic {
                    path: ir.header.path.clone(),
                    range,
                    severity: Severity::Warning,
                    code: DiagnosticCode::builtin(SPACE_CODE).unwrap(),
                    message: title.into(),
                    suggestion: Some(FixSuggestion {
                        range,
                        replacement: expected.into(),
                        title: title.into(),
                        priority: 50,
                    }),
                });
            }
        }
    }
    if let Some(model) = context_model {
        diags.extend(
            model
                .find_contextual(source, &context_ranges)
                .into_iter()
                .map(|hit| typo_diagnostic(0, hit)),
        );
    }
    diags
}

fn context_prose<'a>(
    source: &'a str,
    ranges: impl IntoIterator<Item = &'a ByteRange>,
) -> impl Iterator<Item = (u32, &'a str)> {
    ranges.into_iter().filter_map(move |range| {
        Some((
            range.start,
            source.get(range.start as usize..range.end as usize)?,
        ))
    })
}

/// Literal source ranges shared by lint and contextual model training.
pub fn prose_ranges(ir: &DocumentIr) -> impl Iterator<Item = (LangCode, ByteRange)> + '_ {
    let projection = &ir.projection;
    ir.spans
        .iter()
        .filter(|span| {
            !matches!(
                span.kind,
                SpanKind::CodeBlock | SpanKind::Frontmatter | SpanKind::RubyReading
            )
        })
        .flat_map(|span| {
            let first = projection
                .segments
                .partition_point(|s| s.proj_end <= span.projected_range.start);
            projection.segments[first..]
                .iter()
                .take_while(|segment| segment.proj_start < span.projected_range.end)
                .filter_map(move |segment| {
                    // A literal segment is the exact contiguous part of the original text.
                    // Placeholders and inline markup form hard context and edit boundaries.
                    if segment.placeholder_id.is_some()
                        || segment.proj_end - segment.proj_start
                            != segment.src_end - segment.src_start
                    {
                        return None;
                    }
                    let start = segment.src_start
                        + span
                            .projected_range
                            .start
                            .saturating_sub(segment.proj_start);
                    let end =
                        segment.src_end - segment.proj_end.saturating_sub(span.projected_range.end);
                    Some((span.lang, ByteRange::new(start, end)))
                })
        })
}
