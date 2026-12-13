use std::collections::HashMap;
use std::fmt::Write as _;

use poc_core::ir::LangCode;
use poc_core::span::ByteRange;
use poc_core::typo::{
    self, CONTEXT_SHAPES, ContextText, MAX_CONTEXT_EDIT, MAX_CONTEXT_WINDOW, TypoModel,
};
use poc_markup::{InputFormat, parse_document};

use super::{Revision, reviewed_pairs};

#[derive(Eq, Hash, Ord, PartialEq, PartialOrd)]
struct Rule {
    left: String,
    original: String,
    replacement: String,
    right: String,
}

#[derive(Default)]
struct Support {
    articles: u64,
    last_page: u64,
    context_width: usize,
}

pub(super) fn literal_ranges(text: &str, format: InputFormat) -> Vec<ByteRange> {
    let parsed = parse_document("<training>", text, format, LangCode::Ja, "");
    typo::prose_ranges(&parsed.ir)
        .filter_map(|(language, range)| (language == LangCode::Ja).then_some(range))
        .collect()
}

fn covered_by(ranges: &[ByteRange], matched: std::ops::Range<usize>) -> bool {
    ranges
        .iter()
        .any(|range| range.start as usize <= matched.start && matched.end <= range.end as usize)
}

fn is_training_character(ch: char) -> bool {
    // Unicode 17.0 Han, Hiragana, and Katakana, plus the punctuation in train-patterns.rb.
    matches!(
        ch,
        '\u{2e80}'..='\u{2e99}' | '\u{2e9b}'..='\u{2ef3}' | '\u{2f00}'..='\u{2fd5}'
        | '、' | '。' | '々' | '〇' | '「' | '」' | '\u{3021}'..='\u{3029}'
        | '\u{3038}'..='\u{303b}' | '\u{3041}'..='\u{3096}' | '\u{309d}'..='\u{309f}'
        | '\u{30a1}'..='\u{30ff}' | '\u{31f0}'..='\u{31ff}' | '\u{32d0}'..='\u{32fe}'
        | '\u{3300}'..='\u{3357}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}'
        | '\u{f900}'..='\u{fa6d}' | '\u{fa70}'..='\u{fad9}' | '！' | '？'
        | '\u{ff66}'..='\u{ff6f}' | '\u{ff71}'..='\u{ff9d}' | '\u{16fe2}'..='\u{16fe3}'
        | '\u{16ff0}'..='\u{16ff6}' | '\u{1aff0}'..='\u{1aff3}' | '\u{1aff5}'..='\u{1affb}'
        | '\u{1affd}'..='\u{1affe}' | '\u{1b000}'..='\u{1b122}' | '\u{1b132}'
        | '\u{1b150}'..='\u{1b152}' | '\u{1b155}' | '\u{1b164}'..='\u{1b167}' | '\u{1f200}'
        | '\u{20000}'..='\u{2a6df}' | '\u{2a700}'..='\u{2b81d}' | '\u{2b820}'..='\u{2cead}'
        | '\u{2ceb0}'..='\u{2ebe0}' | '\u{2ebf0}'..='\u{2ee5d}' | '\u{2f800}'..='\u{2fa1d}'
        | '\u{30000}'..='\u{3134a}' | '\u{31350}'..='\u{33479}'
    )
}

fn rules_for(before: &str, after: &str, mut visit: impl FnMut(Rule, usize)) {
    let before_text = ContextText::new(before);
    let after_text = ContextText::new(after);
    let first = (0..before_text.len().min(after_text.len()))
        .take_while(|&i| before_text.slice(i, i + 1) == after_text.slice(i, i + 1))
        .count();
    let common_suffix = (1..=before_text.len().min(after_text.len()) - first)
        .take_while(|&distance| {
            let old = before_text.len() - distance;
            let new = after_text.len() - distance;
            before_text.slice(old, old + 1) == after_text.slice(new, new + 1)
        })
        .count();
    let before_end = before_text.len() - common_suffix;
    let after_end = after_text.len() - common_suffix;
    if before_end - first > MAX_CONTEXT_EDIT || after_end - first > MAX_CONTEXT_EDIT {
        return;
    }
    let original = before_text.slice(first, before_end);
    let replacement = after_text.slice(first, after_end);
    if original == replacement
        || !original.chars().all(is_training_character)
        || !replacement.chars().all(is_training_character)
    {
        return;
    }

    let before_ranges = literal_ranges(before, InputFormat::Markdown);
    let after_ranges = literal_ranges(after, InputFormat::Markdown);
    for (left, right) in CONTEXT_SHAPES {
        if first < left || common_suffix < right {
            continue;
        }
        let from = first - left;
        let before_to = before_end + right;
        let after_to = after_end + right;
        let prefix = before_text.slice(from, first);
        let suffix = before_text.slice(before_end, before_to);
        if !prefix.chars().all(is_training_character)
            || !suffix.chars().all(is_training_character)
            || !covered_by(&before_ranges, before_text.original_range(from, before_to))
            || !covered_by(&after_ranges, after_text.original_range(from, after_to))
        {
            continue;
        }
        visit(
            Rule {
                left: prefix.into(),
                original: original.into(),
                replacement: replacement.into(),
                right: suffix.into(),
            },
            left + right,
        );
    }
}

fn count_occurrences(corrected: &str, widths: &[usize], counts: &mut HashMap<String, u64>) {
    for range in literal_ranges(corrected, InputFormat::Markdown) {
        let text = ContextText::new(&corrected[range.start as usize..range.end as usize]);
        for start in 0..text.len() {
            for &width in widths {
                let end = start + width;
                if end > text.len() {
                    break;
                }
                if let Some(count) = counts.get_mut(text.slice(start, end)) {
                    *count += 1;
                }
            }
        }
    }
}

pub(super) fn model_source(
    history: &[Revision],
    limit: usize,
    margin: i32,
) -> Result<(String, usize, usize), String> {
    let mut pairs = reviewed_pairs(history)?;
    pairs.sort_unstable_by_key(|(_, child)| (child.page, child.revision));

    let mut supports = HashMap::<Rule, Support>::new();
    for &(before, after) in &pairs {
        rules_for(&before.text, &after.text, |rule, context_width| {
            let support = supports.entry(rule).or_default();
            if support.last_page != after.page {
                support.articles += 1;
                support.last_page = after.page;
            }
            support.context_width = context_width;
        });
    }

    let mut rows: Vec<_> = supports
        .into_iter()
        .filter(|(_, support)| support.articles >= 2)
        .map(|(rule, support)| {
            let original = format!("{}{}{}", rule.left, rule.original, rule.right);
            let replacement = format!("{}{}{}", rule.left, rule.replacement, rule.right);
            (rule, support, original, replacement)
        })
        .collect();
    rows.sort_unstable_by(|a, b| a.0.cmp(&b.0));

    let mut counts = HashMap::<String, u64>::new();
    let mut widths = [false; MAX_CONTEXT_WINDOW + 1];
    for (_, _, original, replacement) in &rows {
        for value in [original, replacement] {
            if !counts.contains_key(value) {
                widths[typo::grapheme_count(value)] = true;
                counts.insert(value.clone(), 0);
            }
        }
    }
    let widths: Vec<_> = (1..=MAX_CONTEXT_WINDOW).filter(|&n| widths[n]).collect();
    if !counts.is_empty() {
        for &(_, after) in &pairs {
            count_occurrences(&after.text, &widths, &mut counts);
        }
    }

    let mut model = TypoModel::context_header(limit, margin);
    for (rule, support, original, replacement) in &rows {
        let s = support.articles as f64;
        let source_count = counts[original] as f64;
        let target_count = counts[replacement] as f64;
        let k = support.context_width as f64;
        let score = 1024.0
            * (((s + 0.25) / (source_count + 8.0)).ln() + 0.12 * k + 0.20 * target_count.ln_1p());
        writeln!(
            model,
            "rule\t{}\t{}\t{}\t{}\t{}",
            rule.left,
            rule.original,
            rule.replacement,
            rule.right,
            score.round() as i32
        )
        .unwrap();
    }
    Ok((model, rows.len(), pairs.len()))
}
