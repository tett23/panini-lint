//! Local tools for preparing and evaluating frozen typo models.
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use poc_core::hash::{hex_digest, sha256};
use poc_core::span::ByteRange;
use poc_core::typo::{self, ScoreMode, TypoLanguage, TypoModel};
use poc_core::unicode_nfc::normalize_nfc;
use poc_markup::InputFormat;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::json;

mod context_frequency;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Revision {
    page: u64,
    revision: u64,
    text: String,
    parent: Option<u64>,
    classification: Option<String>,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct HistoryMetadata {
    source: String,
    license: String,
    version: String,
}

fn read_history_metadata(path: &str) -> Result<HistoryMetadata, String> {
    let info: HistoryMetadata =
        serde_json::from_str(&read(path)?).map_err(|error| format!("{path}: {error}"))?;
    if [&info.source, &info.license, &info.version]
        .iter()
        .any(|v| v.trim().is_empty())
    {
        return Err("history metadata requires nonempty source, license, and version".into());
    }
    Ok(info)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Gold {
    page: u64,
    text: String,
    corrections: Vec<Correction>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Correction {
    start: u32,
    end: u32,
    replacement: String,
}

impl Correction {
    fn range(&self) -> ByteRange {
        ByteRange::new(self.start, self.end)
    }
}

fn read(path: &str) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))
}

fn parse_ndjson<T: DeserializeOwned>(path: &str, source: &str) -> Result<Vec<T>, String> {
    source
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .map(|(i, line)| {
            serde_json::from_str(line).map_err(|err| format!("{path}:{}: {err}", i + 1))
        })
        .collect()
}

fn sha(input: &str) -> String {
    hex_digest(&sha256(input.as_bytes()))
}

fn split_sentences(text: &str) -> impl Iterator<Item = &str> {
    text.split_inclusive(['\n', '.', '!', '?', '。', '！', '？'])
        .map(str::trim)
        .filter(|line| !line.is_empty())
}

fn text_keys(text: &str) -> impl Iterator<Item = String> + '_ {
    core::iter::once(text)
        .chain(split_sentences(text))
        .map(|part| {
            let normalized = normalize_nfc(part);
            normalized.split_whitespace().collect::<Vec<_>>().join(" ")
        })
        .filter(|part| !part.is_empty())
}

fn validate_gold(gold: &[Gold]) -> Result<(), String> {
    if gold.is_empty() {
        return Err("gold must contain at least one document".into());
    }
    for item in gold {
        if item.page == 0 || item.text.trim().is_empty() {
            return Err("gold needs a positive page ID and nonempty text".into());
        }
        let mut ordered: Vec<_> = item.corrections.iter().collect();
        ordered.sort_unstable_by_key(|edit| (edit.start, edit.end));
        let mut previous: Option<&Correction> = None;
        for correction in ordered {
            let original = item
                .text
                .get(correction.start as usize..correction.end as usize)
                .ok_or("gold correction must be within valid UTF-8 boundaries")?;
            if correction.replacement.chars().any(char::is_control)
                || normalize_nfc(original) == normalize_nfc(&correction.replacement)
                || previous.is_some_and(|edit| {
                    edit.end > correction.start || edit.start == correction.start
                })
            {
                return Err("gold correction is empty, overlaps another correction, or has a control character".into());
            }
            previous = Some(correction);
        }
    }
    Ok(())
}

fn validate_training(
    current: Option<&[Revision]>,
    history: &[Revision],
    gold: &[Gold],
) -> Result<(), String> {
    if current.is_some_and(<[Revision]>::is_empty) {
        return Err("current corpus must contain at least one article".into());
    }
    let pages: BTreeSet<_> = gold.iter().map(|doc| doc.page).collect();
    let texts: BTreeSet<_> = gold.iter().flat_map(|doc| text_keys(&doc.text)).collect();
    for source in current.into_iter().chain([history]) {
        let mut revisions = BTreeSet::new();
        for row in source {
            if row.page == 0 || row.revision == 0 || !revisions.insert(row.revision) {
                return Err(format!(
                    "duplicate or invalid training revision {}",
                    row.revision
                ));
            }
            if pages.contains(&row.page) || text_keys(&row.text).any(|part| texts.contains(&part)) {
                return Err(format!(
                    "training and gold overlap at page {}, revision {}",
                    row.page, row.revision
                ));
            }
        }
    }
    Ok(())
}

fn bool_tag(tag: &str) -> bool {
    matches!(
        tag,
        "bot"
            | "mw-reverted"
            | "mw-undo"
            | "mw-rollback"
            | "mw-manual-revert"
            | "mw-replace"
            | "AWB"
    )
}

fn changed_part(before: &str, after: &str) -> (usize, usize, usize) {
    let mut prefix = 0;
    for (left, right) in before.chars().zip(after.chars()) {
        if left != right {
            break;
        }
        prefix += left.len_utf8();
    }
    let mut suffix = 0;
    for (left, right) in before[prefix..]
        .chars()
        .rev()
        .zip(after[prefix..].chars().rev())
    {
        if left != right {
            break;
        }
        suffix += left.len_utf8();
    }
    (prefix, before.len() - suffix, after.len() - suffix)
}

fn english_word_member(ch: char) -> bool {
    ch.is_alphabetic() || matches!(ch, '\u{0300}'..='\u{036F}' | '\'' | '’')
}

fn start_of_word(text: &str, at: usize) -> usize {
    text[..at]
        .char_indices()
        .rev()
        .take_while(|&(_, ch)| english_word_member(ch))
        .last()
        .map_or(at, |(start, _)| start)
}

fn end_of_word(text: &str, at: usize) -> usize {
    at + text[at..]
        .chars()
        .take_while(|&ch| english_word_member(ch))
        .map(char::len_utf8)
        .sum::<usize>()
}

fn extract_pair(language: TypoLanguage, before: &str, after: &str) -> Option<(String, String)> {
    let before = normalize_nfc(before);
    let after = normalize_nfc(after);
    if before == after
        || typo::only_ja_alnum_spacing_changed(&before, &after)
        || [&before, &after].iter().any(|text| {
            ["http://", "https://", "[[", "{{", "<ref", "'''"]
                .iter()
                .any(|marker| text.contains(marker))
        })
    {
        return None;
    }
    let (mut start, mut old_end, mut new_end) = changed_part(&before, &after);
    if language == TypoLanguage::En {
        start = start_of_word(&before, start).min(start_of_word(&after, start));
        old_end = end_of_word(&before, old_end);
        new_end = end_of_word(&after, new_end);
    } else if old_end == start || new_end == start {
        if let Some(ch) = before[..start]
            .chars()
            .next_back()
            .filter(|&ch| typo::is_japanese(ch))
        {
            start -= ch.len_utf8();
        } else if let Some(ch) = before[old_end..]
            .chars()
            .next()
            .filter(|&ch| typo::is_japanese(ch))
        {
            old_end += ch.len_utf8();
            new_end += ch.len_utf8();
        }
    }
    let old = &before[start..old_end];
    let new = &after[start..new_end];
    if old != new
        && typo::valid_surface(language, old)
        && typo::valid_surface(language, new)
        && typo::edit_distance(old, new) <= 4
    {
        Some((old.into(), new.into()))
    } else {
        None
    }
}

fn reviewed_pairs(history: &[Revision]) -> Result<Vec<(&Revision, &Revision)>, String> {
    let revisions: BTreeMap<_, _> = history.iter().map(|row| (row.revision, row)).collect();
    let mut pairs = Vec::new();
    for child in history {
        if child.classification.as_deref() != Some("typo") {
            continue;
        }
        let parent = child
            .parent
            .and_then(|id| revisions.get(&id))
            .copied()
            .filter(|parent| parent.page == child.page && parent.revision != child.revision)
            .ok_or_else(|| {
                format!(
                    "history revision {} has no matching parent on page {}",
                    child.revision, child.page
                )
            })?;
        if child.tags.iter().any(|tag| bool_tag(tag))
            || child.summary.to_ascii_lowercase().starts_with("revert")
        {
            continue;
        }
        pairs.push((parent, child));
    }
    Ok(pairs)
}

fn count_confusions(
    language: TypoLanguage,
    history: &[Revision],
) -> Result<BTreeMap<(String, String), u32>, String> {
    let mut pairs = BTreeMap::<(String, String), u32>::new();
    for (parent, child) in reviewed_pairs(history)? {
        let before: Vec<_> = split_sentences(&parent.text).collect();
        let after: Vec<_> = split_sentences(&child.text).collect();
        if before.len() == after.len() {
            for (&before, &after) in before.iter().zip(&after) {
                if let Some(pair) = extract_pair(language, before, after) {
                    let count = pairs.entry(pair).or_default();
                    *count = count.saturating_add(1);
                }
            }
        } else if let Some(pair) = extract_pair(language, &parent.text, &child.text) {
            let count = pairs.entry(pair).or_default();
            *count = count.saturating_add(1);
        }
    }
    Ok(pairs)
}

fn model_source(
    language: TypoLanguage,
    limit: usize,
    margin: i32,
    current: &[Revision],
    pairs: &BTreeMap<(String, String), u32>,
    readings: Option<&str>,
) -> Result<String, String> {
    let mut grams = BTreeMap::<String, u32>::new();
    let mut lex = BTreeSet::new();
    for text in current.iter().flat_map(|row| split_sentences(&row.text)) {
        let units = typo::normalized_units(language, text);
        for width in 1..=3 {
            for window in units.windows(width) {
                if window.iter().any(|unit| unit.chars().any(char::is_control)) {
                    continue;
                }
                let count = grams.entry(window.join("\t")).or_default();
                *count = count.saturating_add(1);
            }
        }
        match language {
            TypoLanguage::En => lex.extend(units.into_iter().filter(|unit| typo::valid_surface(language, unit))),
            TypoLanguage::Ja => lex.extend(text.split(|ch: char| !matches!(ch, '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{30A1}'..='\u{30FA}' | 'ー'))
                .filter(|word| word.chars().count() > 1 && typo::valid_surface(language, word)).map(normalize_nfc)),
        }
    }
    let mut reading_rows = BTreeSet::new();
    if let Some(readings) = readings {
        if language != TypoLanguage::Ja {
            return Err("readings require a Japanese model".into());
        }
        for (i, line) in readings.lines().enumerate() {
            let (surface, reading) = line
                .split_once('\t')
                .ok_or_else(|| format!("readings:{}: expected surface and reading", i + 1))?;
            let surface = normalize_nfc(surface);
            let reading = normalize_nfc(reading);
            if !typo::valid_surface(language, &surface) || !typo::valid_surface(language, &reading)
            {
                return Err(format!("readings:{}: invalid surface or reading", i + 1));
            }
            // The model adds these words to its lexicon when the reading rows are parsed.
            lex.remove(&surface);
            reading_rows.insert((surface, reading));
        }
    }
    let mut source = TypoModel::header(language, limit, margin);
    for word in lex {
        writeln!(source, "lex\t{word}").unwrap();
    }
    for (surface, reading) in reading_rows {
        writeln!(source, "read\t{surface}\t{reading}").unwrap();
    }
    for (gram, count) in grams {
        let score = 32 * count.saturating_add(1).ilog2();
        writeln!(source, "gram\t{score}\t{gram}").unwrap();
    }
    for ((old, new), count) in pairs {
        // A reviewed occurrence can reduce the edit cost, but cannot itself
        // be positive evidence to warn on every occurrence of this spelling.
        let distance = typo::edit_distance(old, new) as i32;
        let discount = 32 * count.saturating_add(1).ilog2() as i32;
        let score = (discount - 64 * distance).min(0);
        writeln!(source, "mix\t{old}\t{new}\t{score}").unwrap();
    }
    Ok(source)
}

fn options(args: &[String]) -> Result<BTreeMap<&str, &str>, String> {
    let mut parsed = BTreeMap::new();
    let mut pairs = args.chunks_exact(2);
    if !pairs.remainder().is_empty() {
        return Err("typo-build requires option/value pairs".into());
    }
    for pair in &mut pairs {
        let name = pair[0].as_str();
        if !matches!(
            name,
            "--lang"
                | "--date"
                | "--mode"
                | "--current"
                | "--history"
                | "--history-metadata"
                | "--gold"
                | "--readings"
                | "--output"
                | "--limit"
                | "--margin"
        ) || parsed.insert(name, pair[1].as_str()).is_some()
        {
            return Err(format!("unknown or duplicate typo-build option {name}"));
        }
    }
    Ok(parsed)
}

fn output_sidecar(model: &str, suffix: &str) -> PathBuf {
    let mut path = std::ffi::OsString::from(model);
    path.push(suffix);
    path.into()
}

fn identity(path: &Path) -> Result<PathBuf, String> {
    if path.exists() {
        return fs::canonicalize(path).map_err(|e| format!("{}: {e}", path.display()));
    }
    let name = path
        .file_name()
        .ok_or_else(|| format!("invalid output path: {}", path.display()))?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::canonicalize(parent)
        .map(|parent| parent.join(name))
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn valid_date(date: &str) -> bool {
    let parts: Vec<_> = date.split('-').collect();
    let [year, month, day] = parts.as_slice() else {
        return false;
    };
    if [year.len(), month.len(), day.len()] != [4, 2, 2]
        || !parts
            .iter()
            .all(|part| part.bytes().all(|digit| digit.is_ascii_digit()))
    {
        return false;
    }
    let year = year.parse::<u16>().unwrap();
    let month = month.parse::<u8>().unwrap();
    let day = day.parse::<u8>().unwrap();
    let max_day = match month {
        4 | 6 | 9 | 11 => 30,
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => 0,
    };
    year != 0 && (1..=max_day).contains(&day)
}

struct TemporaryOutput {
    path: PathBuf,
}

impl TemporaryOutput {
    fn write(output: &Path, data: &[u8]) -> Result<Self, String> {
        use std::io::Write as _;
        let name = output
            .file_name()
            .ok_or("missing output file name")?
            .to_string_lossy();
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = output.with_file_name(format!(".{name}.{}.{stamp}.tmp", std::process::id()));
        let mut file =
            fs::File::create_new(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let temp = Self { path };
        file.write_all(data)
            .map_err(|e| format!("{}: {e}", temp.path.display()))?;
        Ok(temp)
    }

    fn publish(&self, output: &Path) -> Result<(), String> {
        fs::rename(&self.path, output).map_err(|e| format!("{}: {e}", output.display()))
    }
}

impl Drop for TemporaryOutput {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

pub fn build_command(args: &[String]) -> Result<(), String> {
    let opts = options(args)?;
    let required = |key| {
        opts.get(key)
            .copied()
            .ok_or_else(|| format!("typo-build requires {key}"))
    };
    let language =
        TypoLanguage::parse(required("--lang")?).ok_or("typo-build supports only ja and en")?;
    let contextual = match opts.get("--mode").copied() {
        None => false,
        Some("context-frequency") => true,
        Some(mode) => return Err(format!("unknown typo-build mode {mode}")),
    };
    let metadata_path = opts.get("--history-metadata").copied();
    let readings_path = opts.get("--readings").copied();
    let current_path = if contextual {
        if language != TypoLanguage::Ja || opts.contains_key("--current") || readings_path.is_some()
        {
            return Err(
                "context-frequency requires --lang ja and uses no --current or --readings".into(),
            );
        }
        None
    } else {
        if metadata_path.is_some() {
            return Err("--history-metadata requires --mode context-frequency".into());
        }
        Some(required("--current")?)
    };
    let date = required("--date")?;
    if !valid_date(date) {
        return Err("typo-build requires --date YYYY-MM-DD".into());
    }
    let limit: usize = opts
        .get("--limit")
        .unwrap_or(&"8")
        .parse()
        .map_err(|_| "invalid --limit")?;
    let margin = if contextual {
        required("--margin")?
    } else {
        opts.get("--margin").copied().unwrap_or("64")
    };
    let margin: i32 = margin.parse().map_err(|_| "invalid --margin")?;
    if !(1..=1024).contains(&limit) || margin <= 0 {
        return Err(
            "typo candidate limit must be in 1..=1024 and margin must be a positive i32".into(),
        );
    }
    let history_path = required("--history")?;
    let gold_path = required("--gold")?;
    let output = required("--output")?;

    let manifest_path = output_sidecar(output, ".manifest.json");
    let lock_path = output_sidecar(output, ".lock");
    let output_path = Path::new(output);
    let output_identity = identity(output_path)?;
    let sidecar_identity = identity(&manifest_path)?;
    let lock_identity = identity(&lock_path)?;
    if output_identity == sidecar_identity
        || output_identity == lock_identity
        || sidecar_identity == lock_identity
    {
        return Err("model, manifest, and lock paths must refer to different files".into());
    }
    for path in [
        current_path,
        Some(history_path),
        Some(gold_path),
        readings_path,
        metadata_path,
    ]
    .into_iter()
    .flatten()
    {
        let input = identity(Path::new(path))?;
        if input == output_identity || input == sidecar_identity || input == lock_identity {
            return Err("model, manifest, and lock paths must differ from input paths".into());
        }
    }

    let history = read(history_path)?;
    let gold = read(gold_path)?;
    let history_rows = parse_ndjson::<Revision>(history_path, &history)?;
    let gold_rows = parse_ndjson::<Gold>(gold_path, &gold)?;
    validate_gold(&gold_rows)?;
    let mut manifest = json!({
        "date": date,
        "language": language.as_str(),
        "normalization": "panini-nfc1",
        "history_sha256": sha(&history),
        "gold_sha256": sha(&gold),
        "history_revisions": history_rows.len(),
        "gold_documents": gold_rows.len(),
        "candidate_limit": limit,
        "score_margin": margin,
    });
    let (source, summary) = if let Some(current_path) = current_path {
        let current = read(current_path)?;
        let readings = readings_path.map(read).transpose()?;
        let current_rows = parse_ndjson::<Revision>(current_path, &current)?;
        validate_training(Some(&current_rows), &history_rows, &gold_rows)?;
        let confusions = count_confusions(language, &history_rows)?;
        let source = model_source(
            language,
            limit,
            margin,
            &current_rows,
            &confusions,
            readings.as_deref(),
        )?;
        manifest["format"] = json!(1);
        manifest["extractor"] = json!("reviewed-parent-pairs-v1");
        manifest["boundaries"] = json!("ja-graphemes-en-words1");
        manifest["current_origin"] = json!("Wikipedia current article prose");
        manifest["history_origin"] = json!("Wikipedia reviewed revision pairs");
        manifest["current_sha256"] = json!(sha(&current));
        manifest["readings_sha256"] = json!(readings.as_deref().map(sha));
        manifest["current_articles"] = json!(current_rows.len());
        manifest["confusion_pairs"] = json!(confusions.len());
        (source, format!("{} confusion pairs", confusions.len()))
    } else {
        let metadata = metadata_path.map(read_history_metadata).transpose()?;
        validate_training(None, &history_rows, &gold_rows)?;
        let (source, rules, pairs) = context_frequency::model_source(&history_rows, limit, margin)?;
        manifest["format"] = json!(2);
        manifest["extractor"] = json!("reviewed-parent-pairs-context-frequency-v2");
        manifest["boundaries"] = json!(typo::CONTEXT_BOUNDARIES);
        manifest["history_origin"] = json!(
            metadata
                .as_ref()
                .map_or("user-supplied reviewed revision pairs", |m| &m.source)
        );
        manifest["history_license"] = json!(metadata.as_ref().map(|m| &m.license));
        manifest["history_version"] = json!(metadata.as_ref().map_or(date, |m| &m.version));
        manifest["history_reviewed_pairs"] = json!(pairs);
        manifest["context_rules"] = json!(rules);
        (source, format!("{rules} contextual rules"))
    };
    TypoModel::parse(&source)?;
    let model_sha256 = sha(&source);
    manifest["model_sha256"] = json!(model_sha256);
    let manifest_json = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
    // Keep the inode in place so concurrent writers always lock the same file.
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .map_err(|e| format!("{}: {e}", lock_path.display()))?;
    lock.try_lock().map_err(|e| {
        format!(
            "cannot lock {} for model publication: {e}",
            lock_path.display()
        )
    })?;
    let model_temp = TemporaryOutput::write(output_path, source.as_bytes())?;
    let manifest_temp = TemporaryOutput::write(&manifest_path, &manifest_json)?;
    manifest_temp.publish(&manifest_path)?;
    model_temp.publish(output_path)?;
    println!(
        "built {output} ({} bytes, {summary}, SHA-256 {model_sha256})",
        source.len()
    );
    Ok(())
}

#[derive(Ord, PartialOrd, Eq, PartialEq)]
struct Edit {
    range: ByteRange,
    replacement: String,
}

fn canonical_edit(document: &str, range: ByteRange, replacement: &str) -> Edit {
    let before = &document[range.start as usize..range.end as usize];
    let (start, end, replacement_end) = changed_part(before, replacement);
    Edit {
        range: ByteRange::new(range.start + start as u32, range.start + end as u32),
        replacement: replacement[start..replacement_end].into(),
    }
}

#[derive(Default)]
struct Metrics {
    gold_edits: usize,
    covered: usize,
    top1: usize,
    top3: usize,
    seen: usize,
    seen_top1: usize,
    unseen_top1: usize,
    true_positives: usize,
    predictions: usize,
    clean_false_positives: usize,
    clean_graphemes: usize,
}

fn fraction(numerator: usize, denominator: usize) -> Option<f64> {
    (denominator > 0).then(|| numerator as f64 / denominator as f64)
}

fn evaluate(model: &TypoModel, mode: ScoreMode, gold: &[Gold]) -> Metrics {
    let mut metrics = Metrics::default();
    let contextual = model.is_context_frequency();
    for doc in gold {
        let ranges = contextual
            .then(|| context_frequency::literal_ranges(&doc.text, InputFormat::PlainText));
        let hits = match &ranges {
            Some(ranges) => model.find_contextual(&doc.text, ranges),
            None => model.find(&doc.text, mode),
        };
        let predictions: BTreeSet<_> = hits
            .into_iter()
            .map(|hit| canonical_edit(&doc.text, hit.range, &hit.replacement))
            .collect();
        let expected: BTreeSet<_> = doc
            .corrections
            .iter()
            .map(|edit| canonical_edit(&doc.text, edit.range(), &edit.replacement))
            .collect();
        metrics.predictions += predictions.len();
        metrics.true_positives += predictions.intersection(&expected).count();
        if expected.is_empty() {
            metrics.clean_false_positives += predictions.len();
            metrics.clean_graphemes += typo::grapheme_count(&doc.text);
        }
        for edit in &doc.corrections {
            let expected = canonical_edit(&doc.text, edit.range(), &edit.replacement);
            let mut rank = None;
            let mut seen = false;
            let positions = match &ranges {
                Some(ranges) => model.rank_contextual(&doc.text, ranges, edit.range()),
                None => model.rank_covering(&doc.text, edit.range(), mode),
            };
            for position in positions {
                for (index, candidate) in position.candidates.iter().enumerate() {
                    if canonical_edit(&doc.text, position.range, &candidate.replacement) == expected
                    {
                        let observed =
                            &doc.text[position.range.start as usize..position.range.end as usize];
                        seen |=
                            contextual || model.known_confusion(observed, &candidate.replacement);
                        rank = Some(rank.map_or(index, |old: usize| old.min(index)));
                    }
                }
            }
            metrics.gold_edits += 1;
            metrics.seen += usize::from(seen);
            metrics.covered += usize::from(rank.is_some());
            metrics.top1 += usize::from(rank == Some(0));
            metrics.top3 += usize::from(rank.is_some_and(|n| n < 3));
            if rank == Some(0) {
                if seen {
                    metrics.seen_top1 += 1;
                } else {
                    metrics.unseen_top1 += 1;
                }
            }
        }
    }
    metrics
}

pub fn evaluate_command(args: &[String]) -> Result<(), String> {
    let [model_path, gold_path] = args else {
        return Err("Usage: panini typo-evaluate <MODEL> <GOLD>".into());
    };
    let source = read(model_path)?;
    let model = TypoModel::parse(&source)?;
    let gold_source = read(gold_path)?;
    let sidecar = output_sidecar(model_path, ".manifest.json");
    let manifest: serde_json::Value = serde_json::from_slice(
        &fs::read(&sidecar).map_err(|error| format!("{}: {error}", sidecar.display()))?,
    )
    .map_err(|e| e.to_string())?;
    if manifest["model_sha256"].as_str() != Some(&sha(&source))
        || manifest["gold_sha256"].as_str() != Some(&sha(&gold_source))
    {
        return Err(
            "evaluation requires the model and held-out gold recorded by typo-build".into(),
        );
    }
    let gold = parse_ndjson::<Gold>(gold_path, &gold_source)?;
    validate_gold(&gold)?;

    let modes: &[(ScoreMode, &str)] = if model.is_context_frequency() {
        &[(ScoreMode::History, "context-frequency")]
    } else {
        &[
            (ScoreMode::Distance, "distance"),
            (ScoreMode::Context, "context"),
            (ScoreMode::History, "history"),
        ]
    };
    for &(mode, name) in modes {
        let start = Instant::now();
        let m = evaluate(&model, mode, &gold);
        println!(
            "{}",
            json!({
                "language": model.language().as_str(), "mode": name,
                "model_bytes": source.len(), "elapsed_us": start.elapsed().as_micros() as u64,
                "gold_edits": m.gold_edits, "candidate_covered": m.covered, "top1": m.top1, "top3": m.top3,
                "seen": m.seen, "seen_top1": m.seen_top1, "unseen_top1": m.unseen_top1,
                "predictions": m.predictions, "correct_predictions": m.true_positives,
                "precision": fraction(m.true_positives, m.predictions), "recall": fraction(m.true_positives, m.gold_edits),
                "clean_false_positives": m.clean_false_positives, "clean_graphemes": m.clean_graphemes,
                "false_positives_per_1000_clean_graphemes": fraction(m.clean_false_positives, m.clean_graphemes).map(|n| n * 1000.0),
            })
        );
    }
    Ok(())
}
