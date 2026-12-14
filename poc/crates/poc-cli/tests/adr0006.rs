use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

const JA_USAGE: &str = "[plugins.ja-usage]\nenabled = true\n";

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "panini-adr0006-{}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(dir.join("home")).unwrap();
        Self(dir)
    }

    fn write(&self, name: &str, text: &str) {
        fs::write(self.0.join(name), text).unwrap();
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap()
    }

    fn exists(&self, name: &str) -> bool {
        self.0.join(name).exists()
    }

    /// Runs without any system dictionary: an empty HOME and no PANINI_DICT.
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_panini"))
            .current_dir(&self.0)
            .env("HOME", self.0.join("home"))
            .env_remove("PANINI_DICT")
            .args(args)
            .output()
            .unwrap()
    }

    fn trace_file(&self, args: &[&str]) -> (Output, Vec<Value>) {
        let _ = fs::remove_file(self.0.join("trace.jsonl"));
        let mut all = vec!["lint", "--trace=trace.jsonl"];
        all.extend_from_slice(args);
        let output = self.run(&all);
        let records = parse_lines(&self.read("trace.jsonl"));
        (output, records)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn parse_lines(text: &str) -> Vec<Value> {
    text.lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap_or_else(|e| panic!("{e}: {line}")))
        .collect()
}

fn kind<'a>(records: &'a [Value], name: &str) -> Vec<&'a Value> {
    records.iter().filter(|r| r["kind"] == name).collect()
}

fn range(value: &Value) -> (u64, u64) {
    (value[0].as_u64().unwrap(), value[1].as_u64().unwrap())
}

fn decisions<'a>(records: &'a [Value], rule: &str) -> Vec<&'a Value> {
    kind(records, "decision")
        .into_iter()
        .filter(|r| r["rule"] == rule)
        .collect()
}

fn candidates<'a>(records: &'a [Value], code: &str) -> Vec<&'a Value> {
    kind(records, "candidate")
        .into_iter()
        .filter(|r| r["code"] == code)
        .collect()
}

/// I1: `--trace=<FILE>` changes neither stdout, stderr, nor the exit code.
fn assert_i1(fixture: &Fixture, args: &[&str]) -> Vec<Value> {
    let mut plain_args = vec!["lint"];
    plain_args.extend_from_slice(args);
    let plain = fixture.run(&plain_args);
    let (traced, records) = fixture.trace_file(args);
    assert_eq!(plain.stdout, traced.stdout, "stdout differs for {args:?}");
    assert_eq!(plain.stderr, traced.stderr, "stderr differs for {args:?}");
    assert_eq!(plain.status.code(), traced.status.code());
    let mut stdout_args = vec!["lint", "--trace"];
    stdout_args.extend(args.iter().copied().filter(|a| *a != "--json"));
    let mut plain_args = vec!["lint"];
    plain_args.extend(args.iter().copied().filter(|a| *a != "--json"));
    let plain = fixture.run(&plain_args);
    let to_stdout = fixture.run(&stdout_args);
    assert_eq!(
        plain.stderr, to_stdout.stderr,
        "stderr differs for --trace {args:?}"
    );
    assert_eq!(plain.status.code(), to_stdout.status.code());
    assert_eq!(
        parse_lines(&String::from_utf8(to_stdout.stdout).unwrap()),
        records,
        "--trace and --trace=<FILE> differ for {args:?}"
    );
    records
}

/// I3: emitted candidates and the `--json` diagnostics correspond one to one.
fn assert_i3(fixture: &Fixture, args: &[&str]) -> Vec<Value> {
    let mut all = vec!["--json"];
    all.extend_from_slice(args);
    let (output, records) = fixture.trace_file(&all);
    let diagnostics = parse_lines(&String::from_utf8(output.stdout).unwrap());
    let emitted: Vec<_> = kind(&records, "candidate")
        .into_iter()
        .filter(|c| c["fate"] == "emitted")
        .map(|c| {
            (
                c["code"].clone(),
                c["range"].clone(),
                c["emitted_severity"].clone(),
                c["message"].clone(),
            )
        })
        .collect();
    let shown: Vec<_> = diagnostics
        .iter()
        .map(|d| {
            (
                d["code"].clone(),
                d["range"].clone(),
                d["severity"].clone(),
                d["message"].clone(),
            )
        })
        .collect();
    assert_eq!(emitted, shown);
    assert!(
        kind(&records, "candidate")
            .iter()
            .all(|c| (c["fate"] == "emitted") == c.get("emitted_severity").is_some())
    );
    records
}

/// I4: every row is an object with `kind`, and every range lies inside the document.
fn assert_i4(records: &[Value], document_len: u64) {
    fn ranges(value: &Value, key: Option<&str>, document_len: u64) {
        match value {
            Value::Object(map) => map
                .iter()
                .for_each(|(k, v)| ranges(v, Some(k), document_len)),
            Value::Array(items) if key.is_some_and(|k| k.ends_with("range")) => {
                let (start, end) = range(value);
                assert!(
                    start <= end && end <= document_len,
                    "{value} > {document_len}"
                );
                assert_eq!(items.len(), 2);
            }
            Value::Array(items) => items.iter().for_each(|v| ranges(v, None, document_len)),
            _ => {}
        }
    }
    assert!(!records.is_empty());
    for record in records {
        assert!(record.is_object() && record["kind"].is_string(), "{record}");
        ranges(record, None, document_len);
    }
}

/// I5: a `warn` typo decision exists exactly where a `P07001` candidate exists.
fn assert_i5(records: &[Value]) {
    let warned: Vec<_> = decisions(records, "typo")
        .into_iter()
        .filter(|d| d["outcome"] == "warn")
        .map(|d| d["range"].clone())
        .collect();
    let found: Vec<_> = candidates(records, "P07001")
        .into_iter()
        .map(|c| c["range"].clone())
        .collect();
    assert_eq!(warned, found);
}

/// I6: a style group's two counts sum to its classified sentence endings.
fn assert_i6(records: &[Value]) {
    let all = decisions(records, "ja-usage/style-mix");
    for group in all.iter().filter(|d| d["evidence"].get("plain").is_some()) {
        let id = &group["evidence"]["group"];
        let classified = all
            .iter()
            .filter(|d| d["evidence"].get("predicate_range").is_some())
            .filter(|d| d["evidence"]["group"] == *id && d["outcome"] != "unclassified")
            .count() as u64;
        let total = group["evidence"]["plain"].as_u64().unwrap()
            + group["evidence"]["polite"].as_u64().unwrap();
        assert_eq!(total, classified, "{group}");
    }
}

/// I7: each `match` decision has exactly one candidate of its code at its range.
fn assert_i7(records: &[Value]) {
    for decision in kind(records, "decision")
        .into_iter()
        .filter(|d| d["outcome"] == "match")
    {
        let code = decision["rule"].as_str().unwrap();
        let count = candidates(records, code)
            .into_iter()
            .filter(|c| c["range"] == decision["range"])
            .count();
        assert_eq!(count, 1, "{decision}");
    }
}

#[test]
fn adr0006_i1_i3_i4_empty_and_code_block_documents_have_no_candidates() {
    let fixture = Fixture::new();
    fixture.write("empty.md", "");
    let code = "```\n私は本を確認することができる。\n```\n";
    fixture.write("code.md", code);

    let records = assert_i1(&fixture, &["--json", "empty.md"]);
    assert_i3(&fixture, &["empty.md"]);
    let kinds: Vec<_> = records
        .iter()
        .map(|r| r["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["trace", "header"]);
    assert_eq!(records[0]["version"], 1);
    assert_eq!(records[0]["path"], "empty.md");
    assert!(records[0]["options"]["dict"].is_null());
    assert_i4(&records, 0);

    let records = assert_i1(&fixture, &["--json", "code.md"]);
    assert_i3(&fixture, &["code.md"]);
    assert!(kind(&records, "decision").is_empty() && kind(&records, "candidate").is_empty());
    assert_i4(&records, code.len() as u64);
}

#[test]
fn adr0006_i3_i7_duplicate_word_is_matched_and_emitted() {
    let fixture = Fixture::new();
    let text = "Read the the note.\n";
    fixture.write("en.md", text);
    let records = assert_i3(&fixture, &["--lang", "en", "en.md"]);
    let decision = decisions(&records, "P03002");
    assert_eq!(decision.len(), 1);
    assert_eq!(decision[0]["outcome"], "match");
    assert_eq!(range(&decision[0]["range"]), (9, 12));
    assert_eq!(range(&decision[0]["evidence"]["previous_range"]), (5, 8));
    let candidate = candidates(&records, "P03002");
    assert_eq!(candidate.len(), 1);
    assert_eq!(candidate[0]["fate"], "emitted");
    assert_eq!(candidate[0]["source"], "en");
    assert_eq!(candidate[0]["emitted_severity"], "warning");
    assert_i7(&records);
    assert_i4(&records, text.len() as u64);
    assert_i1(&fixture, &["--lang", "en", "--json", "en.md"]);
}

#[test]
fn adr0006_i1_i3_disabled_candidate_is_recorded() {
    let fixture = Fixture::new();
    fixture.write("en.md", "Read the the note.\n");
    let args = ["--lang", "en", "--disable", "P03002", "en.md"];
    let records = assert_i3(&fixture, &args);
    let candidate = candidates(&records, "P03002");
    assert_eq!(candidate.len(), 1);
    assert_eq!(candidate[0]["fate"], "disabled");
    assert!(candidate[0].get("emitted_severity").is_none());
    assert_i1(
        &fixture,
        &["--lang", "en", "--disable", "P03002", "--json", "en.md"],
    );
}

#[test]
fn adr0006_i1_i3_silenced_ja_usage_candidate_is_recorded() {
    let fixture = Fixture::new();
    fixture.write("panini.toml", JA_USAGE);
    fixture.write("ja.md", "私はご飯を食べれる。\n");
    let records = assert_i3(&fixture, &["--silence-info", "ja.md"]);
    let candidate = candidates(&records, "ja-usage/ra-nuki");
    assert_eq!(candidate.len(), 1);
    assert_eq!(candidate[0]["fate"], "silenced");
    assert_eq!(candidate[0]["severity"], "info");
    assert_i1(&fixture, &["--silence-info", "--json", "ja.md"]);
}

#[test]
fn adr0006_i3_rewritten_severity_is_kept_apart_from_the_producer_severity() {
    let fixture = Fixture::new();
    fixture.write("ja.md", "私はご飯を食べれる。\n");
    fixture.write("panini.toml", JA_USAGE);
    let records = assert_i3(&fixture, &["ja.md"]);
    let candidate = candidates(&records, "ja-usage/ra-nuki");
    assert_eq!(candidate.len(), 1);
    assert_eq!(candidate[0]["severity"], "info");
    assert_eq!(candidate[0]["emitted_severity"], "info");

    // The profile can only rewrite a severity to `info` or `notice`.
    fixture.write(
        "panini.toml",
        &format!("{JA_USAGE}[profiles.neutral]\nnotice = [\"ja-usage/ra-nuki\"]\n"),
    );
    let records = assert_i3(&fixture, &["ja.md"]);
    let candidate = candidates(&records, "ja-usage/ra-nuki");
    assert_eq!(candidate.len(), 1);
    assert_eq!(candidate[0]["severity"], "info");
    assert_eq!(candidate[0]["emitted_severity"], "notice");
}

#[test]
fn adr0006_i3_i7_builtin_ra_nuki_is_superseded_without_a_system_dictionary() {
    let fixture = Fixture::new();
    fixture.write("panini.toml", JA_USAGE);
    let text = "私はご飯を食べれる。\n";
    fixture.write("ja.md", text);
    let records = assert_i3(&fixture, &["ja.md"]);
    assert!(records[0]["options"]["dict"].is_null());
    assert_eq!(records[0]["options"]["ja_usage"], true);
    let builtin = candidates(&records, "P02002");
    assert_eq!(builtin.len(), 1);
    assert_eq!(builtin[0]["fate"], "superseded");
    assert_eq!(builtin[0]["by"], "ja-usage");
    assert_eq!(builtin[0]["source"], "vm");
    let usage = candidates(&records, "ja-usage/ra-nuki");
    assert_eq!(usage.len(), 1);
    assert_eq!(usage[0]["fate"], "emitted");
    assert_eq!(usage[0]["source"], "ja-usage");
    let decision = decisions(&records, "ja-usage/ra-nuki");
    assert_eq!(decision.len(), 1);
    assert_eq!(decision[0]["outcome"], "match");
    assert_eq!(decision[0]["range"], usage[0]["range"]);
    assert_i7(&records);
    assert_i4(&records, text.len() as u64);
}

#[test]
fn adr0006_i7_article_is_matched_or_agrees_at_the_article() {
    let fixture = Fixture::new();
    let text = "I ate a apple and an apple.\n";
    fixture.write("en.md", text);
    let records = assert_i3(&fixture, &["--lang", "en", "en.md"]);
    let article = decisions(&records, "P03001");
    assert_eq!(article.len(), 2, "{article:?}");
    assert_eq!(article[0]["outcome"], "match");
    assert_eq!(range(&article[0]["range"]), (6, 7));
    assert_eq!(article[0]["evidence"]["expected"], "an");
    assert_eq!(article[1]["outcome"], "agree");
    assert_eq!(range(&article[1]["range"]), (18, 20));
    assert_eq!(range(&article[1]["evidence"]["next_range"]), (21, 26));
    assert_i7(&records);
    assert_i4(&records, text.len() as u64);
}

struct TypoCase {
    words: &'static [(&'static str, usize)],
    margin: u32,
    outcome: &'static str,
}

fn build_typo_model(fixture: &Fixture, name: &str, words: &[(&str, usize)], margin: u32) {
    let text: Vec<_> = words
        .iter()
        .flat_map(|(word, count)| std::iter::repeat_n(*word, *count))
        .collect();
    fixture.write(
        "current.ndjson",
        &format!(
            "{{\"page\":1,\"revision\":1,\"text\":\"{}\"}}\n",
            text.join(" ")
        ),
    );
    fixture.write("history.ndjson", "");
    fixture.write(
        "gold.ndjson",
        "{\"page\":99,\"text\":\"Unrelated gold sentence.\",\"corrections\":[]}\n",
    );
    let margin = margin.to_string();
    let output = fixture.run(&[
        "typo-build",
        "--lang",
        "en",
        "--date",
        "2026-12-14",
        "--current",
        "current.ndjson",
        "--history",
        "history.ndjson",
        "--gold",
        "gold.ndjson",
        "--output",
        name,
        "--margin",
        &margin,
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn adr0006_i5_typo_records_positions_at_and_below_the_margin() {
    let fixture = Fixture::new();
    fixture.write("doc.md", "teh\n");
    // Scores in history mode for the lone word `teh`:
    // keep = 32 * ilog2(count(teh) + 1) when `teh` is known (no unknown-word penalty);
    // a candidate at distance 1 = -64 + 32 * ilog2(count + 1).
    // The scores lie on multiples of 32, so `margin - 1` is reached by raising the margin.
    // keep 32, `the` x15 -> 64, `ten` x7 -> 32: top - keep = 32, top - second = 32.
    let even: &[(&str, usize)] = &[("teh", 1), ("ten", 7), ("the", 15)];
    // `the` x31 -> 96, `ten` x15 -> 64: top - keep = 64, top - second = 32.
    let runner_up: &[(&str, usize)] = &[("teh", 1), ("ten", 15), ("the", 31)];
    // Only `the` x15 -> 64: top - keep = 32 with one candidate.
    let single: &[(&str, usize)] = &[("teh", 1), ("the", 15)];
    let cases = [
        TypoCase {
            words: even,
            margin: 32,
            outcome: "warn",
        },
        TypoCase {
            words: even,
            margin: 33,
            outcome: "below-keep-margin",
        },
        TypoCase {
            words: runner_up,
            margin: 64,
            outcome: "below-runner-up-margin",
        },
        TypoCase {
            words: single,
            margin: 32,
            outcome: "warn",
        },
    ];
    for (index, case) in cases.iter().enumerate() {
        let model = format!("m{index}.model");
        build_typo_model(&fixture, &model, case.words, case.margin);
        let records = assert_i3(
            &fixture,
            &["--lang", "en", "--typo-model", &model, "doc.md"],
        );
        let typo = decisions(&records, "typo");
        assert_eq!(typo.len(), 1, "case {index}: {typo:?}");
        assert_eq!(
            typo[0]["outcome"], case.outcome,
            "case {index}: {}",
            typo[0]
        );
        assert_eq!(range(&typo[0]["range"]), (0, 3));
        assert_eq!(typo[0]["evidence"]["margin"], case.margin);
        assert_eq!(typo[0]["evidence"]["candidates"][0]["replacement"], "the");
        assert_i5(&records);
        assert_i4(&records, 4);
    }
}

#[test]
fn adr0006_i6_style_mix_groups_count_their_endings() {
    let fixture = Fixture::new();
    fixture.write("panini.toml", JA_USAGE);
    fixture.write("ja.md", "今日は晴れだ。明日は雨だ。月曜日です。\n");
    let records = assert_i3(&fixture, &["ja.md"]);
    let all = decisions(&records, "ja-usage/style-mix");
    let groups: Vec<_> = all
        .iter()
        .filter(|d| d["evidence"].get("plain").is_some())
        .collect();
    assert_eq!(groups.len(), 1, "{all:?}");
    // ADR 0008: `consistent` compares each ending with its neighbors.
    assert_eq!(groups[0]["outcome"], "neighbors");
    assert_eq!(groups[0]["evidence"]["window"], 3);
    assert_eq!(groups[0]["evidence"]["plain"], 2);
    assert_eq!(groups[0]["evidence"]["polite"], 1);
    assert_eq!(groups[0]["evidence"]["mode"], "consistent");
    let endings: Vec<_> = all
        .iter()
        .filter(|d| d["evidence"].get("predicate_range").is_some())
        .map(|d| d["outcome"].as_str().unwrap())
        .collect();
    assert_eq!(endings, ["plain", "plain", "polite"]);
    assert_i6(&records);
    assert_i7(&records);
}

#[test]
fn adr0006_i2_records_do_not_depend_on_jobs_or_the_trace_form() {
    let fixture = Fixture::new();
    fixture.write("panini.toml", JA_USAGE);
    fixture.write("a.md", "私はご飯を食べれる。今日は晴れです。\n");
    fixture.write(
        "b.md",
        "---\nlang: en\n---\nRead the the note and a apple.\n",
    );
    let (_, one) = fixture.trace_file(&["--jobs", "1", "a.md", "b.md"]);
    let one_text = fixture.read("trace.jsonl");
    let (_, four) = fixture.trace_file(&["--jobs", "4", "a.md", "b.md"]);
    assert_eq!(one_text, fixture.read("trace.jsonl"));
    assert_eq!(one, four);
    let traces = kind(&one, "trace");
    assert_eq!(traces.len(), 2);
    assert_eq!(traces[1]["path"], "b.md");
    assert!(traces[1]["options"]["dict"].is_null());
    let stdout = fixture.run(&["lint", "--trace", "--jobs", "4", "a.md", "b.md"]);
    assert_eq!(String::from_utf8(stdout.stdout).unwrap(), one_text);
}

#[test]
fn adr0006_i1_trace_followed_by_a_path_lints_that_path() {
    let fixture = Fixture::new();
    fixture.write("a.md", "Read the the note.\n");
    let plain = fixture.run(&["lint", "--lang", "en", "a.md"]);
    let traced = fixture.run(&["lint", "--lang", "en", "--trace", "a.md"]);
    assert_eq!(plain.status.code(), traced.status.code());
    assert_eq!(plain.stderr, traced.stderr);
    let records = parse_lines(&String::from_utf8(traced.stdout).unwrap());
    assert_eq!(records[0]["kind"], "trace");
    assert_eq!(records[0]["path"], "a.md");
    assert_eq!(candidates(&records, "P03002").len(), 1);
}

#[test]
fn adr0006_i12_conflicting_trace_options_stop_with_exit_code_2() {
    let fixture = Fixture::new();
    let text = "Read the the note.\n";
    fixture.write("a.md", text);
    let cases: &[&[&str]] = &[
        &["--trace", "--json", "a.md"],
        &["--trace=", "a.md"],
        &["--trace=missing/dir/out.jsonl", "a.md"],
        &["--trace", "--trace=out.jsonl", "a.md"],
        &["--trace=out.jsonl", "--trace", "a.md"],
        &["--trace", "--emit-ir", "a.md"],
        &["--trace", "--fix", "-i", "a.md"],
    ];
    for case in cases {
        let mut args = vec!["lint", "--lang", "en"];
        args.extend_from_slice(case);
        let output = fixture.run(&args);
        assert_eq!(output.status.code(), Some(2), "{case:?}");
        assert!(output.stdout.is_empty(), "{case:?}");
        assert!(!output.stderr.is_empty(), "{case:?}");
        assert!(!fixture.exists("out.jsonl"), "{case:?}");
        assert_eq!(fixture.read("a.md"), text, "{case:?}");
    }
    let output = fixture.run(&["viz", "--trace", "a.md"]);
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn adr0006_help_lists_trace_options() {
    let fixture = Fixture::new();
    let output = fixture.run(&["--help"]);
    let help = String::from_utf8(output.stderr).unwrap();
    assert!(help.contains(
        "\n  --trace         Write how each diagnostic was decided, as JSONL, to stdout instead of the usual diagnostics.\n"
    ));
    assert!(help.contains(
        "\n  --trace=<FILE>  Write the same JSONL to FILE. Output on stdout is unchanged.\n"
    ));
}

const LEX: &str = concat!(
    "終る,4037,4037,8477,終る,動詞,非自立可能,*,*,五段-ラ行,終止形-一般,オワル,終わる,0,A,*,*,*,013412\n",
    "終っ,4186,4186,9075,終っ,動詞,非自立可能,*,*,五段-ラ行,連用形-促音便,オワッ,終わる,0,A,*,*,*,013412\n",
    "終っ,4186,4186,9500,終っ,動詞,非自立可能,*,*,五段-ラ行,連用形-促音便,シマッ,仕舞う,0,A,*,*,*,*\n",
    "た,213,213,5500,た,助動詞,*,*,*,助動詞-タ,終止形-一般,タ,た,*,A,*,*,*,*\n",
    "。,6143,6143,3000,。,補助記号,句点,*,*,*,*,。,。,*,A,*,*,*,*\n",
);

#[test]
fn adr0006_i4_dict_build_resolves_numeric_dictionary_forms_and_keeps_norm_and_reading() {
    let fixture = Fixture::new();
    fixture.write("lex.csv", LEX);
    let built = fixture.run(&["dict-build", "lex.csv", "v4.dict"]);
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    assert!(
        fs::read(fixture.0.join("v4.dict"))
            .unwrap()
            .starts_with(b"PANDAT04")
    );
    let text = "終った。\n";
    fixture.write("ja.md", text);

    let (_, records) = fixture.trace_file(&["--dict", "v4.dict", "ja.md"]);
    assert_i4(&records, text.len() as u64);
    assert_eq!(records[0]["options"]["dict_format"], "PANDAT04");
    assert!(records[0]["options"]["dict"].is_string());
    let token = kind(&records, "token")
        .into_iter()
        .find(|t| t["surface"] == "終っ")
        .unwrap_or_else(|| panic!("{records:?}"));
    assert_eq!(token["lemma"], "終る");
    assert_eq!(token["norm"], "終わる");
    assert_eq!(token["reading"], "オワッ");
    assert_eq!(token["conj_form"], "連用形-促音便");
    // The three keys follow the `--emit-ir` keys, in this order.
    let raw = fixture.read("trace.jsonl");
    let line = raw
        .lines()
        .find(|l| l.contains("\"surface\":\"終っ\""))
        .unwrap();
    assert!(
        line.starts_with("{\"kind\":\"token\",\"sentence_id\":"),
        "{line}"
    );
    assert!(
        line.contains(",\"lemma\":\"終る\",\"score_milli\":"),
        "{line}"
    );
    assert!(
        line.ends_with(
            ",\"conj_form\":\"連用形-促音便\",\"norm\":\"終わる\",\"reading\":\"オワッ\"}"
        ),
        "{line}"
    );

    // `--emit-ir` keeps its keys.
    let ir = fixture.run(&["lint", "--dict", "v4.dict", "--emit-ir", "ja.md"]);
    let ir = parse_lines(&String::from_utf8(ir.stdout).unwrap());
    assert!(
        kind(&ir, "token")
            .iter()
            .all(|t| t.get("norm").is_none() && t.get("conj_form").is_none())
    );

    // A `PANDAT03` dictionary still loads, without norm and reading.
    let v3 = poc_ja::sys_dict::compile_sudachi_csv_pandat03(LEX).unwrap();
    assert!(v3.starts_with(b"PANDAT03"));
    fs::write(fixture.0.join("v3.dict"), v3).unwrap();
    let (output, records) = fixture.trace_file(&["--dict", "v3.dict", "ja.md"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(records[0]["options"]["dict_format"], "PANDAT03");
    let tokens = kind(&records, "token");
    assert!(!tokens.is_empty());
    assert!(
        tokens
            .iter()
            .all(|t| t["norm"].is_null() && t["reading"].is_null())
    );
}
