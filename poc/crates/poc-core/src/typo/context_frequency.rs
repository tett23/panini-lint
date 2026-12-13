use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use super::{RankedCandidate, RankedPosition, TypoMatch};
use crate::span::ByteRange;
use crate::unicode_nfc::normalize_nfc;

pub const CONTEXT_BOUNDARIES: &str = "ja-context-graphemes1";
pub const CONTEXT_SHAPES: [(usize, usize); 11] = [
    (0, 3),
    (1, 1),
    (1, 2),
    (2, 1),
    (3, 0),
    (1, 3),
    (2, 2),
    (3, 1),
    (2, 3),
    (3, 2),
    (3, 3),
];
pub const MAX_CONTEXT_EDIT: usize = 3;
pub const MAX_CONTEXT_WINDOW: usize = 9;

/// Normalized graphemes with a boundary map back to the original UTF-8 bytes.
pub struct ContextText {
    normalized: String,
    boundaries: Vec<(usize, usize)>,
}

impl ContextText {
    pub fn new(source: &str) -> Self {
        let mut normalized = String::with_capacity(source.len());
        let mut boundaries = Vec::new();
        for (at, unit) in source.grapheme_indices(true) {
            boundaries.push((at, normalized.len()));
            if unit.chars().count() == 1 {
                normalized.push_str(unit);
            } else {
                normalized.push_str(&normalize_nfc(unit));
            }
        }
        boundaries.push((source.len(), normalized.len()));
        Self {
            normalized,
            boundaries,
        }
    }

    pub fn len(&self) -> usize {
        self.boundaries.len() - 1
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn slice(&self, start: usize, end: usize) -> &str {
        &self.normalized[self.boundaries[start].1..self.boundaries[end].1]
    }

    pub fn original_range(&self, start: usize, end: usize) -> Range<usize> {
        self.boundaries[start].0..self.boundaries[end].0
    }
}

#[derive(Debug, PartialEq, Eq)]
struct ContextRule {
    left: usize,
    original: usize,
    replacement: String,
    score: i32,
}

#[derive(Debug, Default)]
pub(super) struct ContextModel {
    rules: BTreeMap<String, Vec<ContextRule>>,
    widths: [bool; MAX_CONTEXT_WINDOW + 1],
}

impl ContextModel {
    pub(super) fn parse_row(&mut self, line: &str) -> bool {
        let mut fields = line.split('\t');
        let (
            Some("rule"),
            Some(left),
            Some(original),
            Some(replacement),
            Some(right),
            Some(score),
            None,
        ) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        )
        else {
            return false;
        };
        let Ok(score) = score.parse::<i32>() else {
            return false;
        };
        let l = left.graphemes(true).count();
        let r = right.graphemes(true).count();
        let old = original.graphemes(true).count();
        let new = replacement.graphemes(true).count();
        if !CONTEXT_SHAPES.contains(&(l, r))
            || old > MAX_CONTEXT_EDIT
            || new > MAX_CONTEXT_EDIT
            || original == replacement
            || [left, original, replacement, right]
                .iter()
                .any(|part| part.chars().any(char::is_control) || normalize_nfc(part) != *part)
        {
            return false;
        }
        let observed = format!("{left}{original}{right}");
        let corrected = format!("{left}{replacement}{right}");
        // Concatenation must preserve grapheme boundaries at the edit.
        if !valid_layout(&observed, left.len(), original.len(), old + l + r)
            || !valid_layout(&corrected, left.len(), replacement.len(), new + l + r)
        {
            return false;
        }
        let row = self.rules.entry(observed).or_default();
        if row
            .iter()
            .any(|rule| rule.left == l && rule.original == old && rule.replacement == replacement)
        {
            return false;
        }
        row.push(ContextRule {
            left: l,
            original: old,
            replacement: replacement.into(),
            score,
        });
        self.widths[old + l + r] = true;
        true
    }

    fn positions<'a>(
        &self,
        prose: impl IntoIterator<Item = (u32, &'a str)>,
    ) -> Vec<RankedPosition> {
        let mut by_range = BTreeMap::<ByteRange, BTreeMap<&str, i32>>::new();
        let widths: Vec<_> = (1..=MAX_CONTEXT_WINDOW)
            .filter(|&n| self.widths[n])
            .collect();
        for (base, source) in prose {
            let text = ContextText::new(source);
            for start in 0..text.len() {
                for &width in &widths {
                    if start + width > text.len() {
                        break;
                    }
                    let Some(rules) = self.rules.get(text.slice(start, start + width)) else {
                        continue;
                    };
                    for rule in rules {
                        let first = start + rule.left;
                        let range = text.original_range(first, first + rule.original);
                        let range =
                            ByteRange::new(base + range.start as u32, base + range.end as u32);
                        by_range
                            .entry(range)
                            .or_default()
                            .entry(&rule.replacement)
                            .and_modify(|score| *score = (*score).max(rule.score))
                            .or_insert(rule.score);
                    }
                }
            }
        }
        by_range
            .into_iter()
            .map(|(range, edits)| {
                let mut candidates: Vec<_> = edits
                    .into_iter()
                    .map(|(replacement, score)| RankedCandidate {
                        replacement: replacement.into(),
                        score: i64::from(score),
                    })
                    .collect();
                candidates.sort_unstable_by(|a, b| {
                    b.score
                        .cmp(&a.score)
                        .then(a.replacement.cmp(&b.replacement))
                });
                RankedPosition { range, candidates }
            })
            .collect()
    }

    pub(super) fn rank_covering<'a>(
        &self,
        prose: impl IntoIterator<Item = (u32, &'a str)>,
        range: ByteRange,
        limit: usize,
    ) -> Vec<RankedPosition> {
        self.positions(prose)
            .into_iter()
            .filter(|position| {
                position.range.start <= range.start && position.range.end >= range.end
            })
            .map(|mut position| {
                position.candidates.truncate(limit);
                position
            })
            .collect()
    }

    pub(super) fn find<'a>(
        &self,
        prose: impl IntoIterator<Item = (u32, &'a str)>,
        margin: i64,
    ) -> Vec<TypoMatch> {
        self.positions(prose)
            .into_iter()
            .filter_map(|position| {
                let mut choices = position.candidates.into_iter();
                let best = choices.next()?;
                let competitor = choices.next().map_or(0, |choice| choice.score.max(0));
                (best.score - competitor >= margin).then_some(TypoMatch {
                    range: position.range,
                    replacement: best.replacement,
                })
            })
            .collect()
    }
}

fn valid_layout(text: &str, left: usize, middle: usize, width: usize) -> bool {
    let boundaries: Vec<_> = text.grapheme_indices(true).map(|(at, _)| at).collect();
    let is_boundary = |at| at == text.len() || boundaries.binary_search(&at).is_ok();
    boundaries.len() == width && is_boundary(left) && is_boundary(left + middle)
}
