use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "panini-adr0004-{}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn write(&self, name: &str, text: &str) {
        fs::write(self.0.join(name), text).unwrap();
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_panini"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap()
    }

    fn model(&self, language: &str, limit: usize, margin: i32, rules: &str) {
        self.write(
            "ja.model",
            &format!(
                "PANINI-TYPO\t2\t{language}\tpanini-nfc1\tja-context-graphemes1\t{limit}\t{margin}\n{rules}"
            ),
        );
    }

    fn history(&self, entries: &[(usize, &str, &str)]) {
        let mut lines = Vec::new();
        for (index, &(page, before, after)) in entries.iter().enumerate() {
            let parent = index * 2 + 1;
            lines.push(json!({"page": page, "revision": parent, "text": before}).to_string());
            lines.push(
                json!({"page": page, "revision": parent + 1, "parent": parent,
                    "classification": "typo", "text": after})
                .to_string(),
            );
        }
        self.write("history.jsonl", &lines.join("\n"));
    }

    fn build(&self) {
        self.write(
            "gold.jsonl",
            "{\"page\":999,\"text\":\"評価用の文章です。\",\"corrections\":[]}\n",
        );
        self.write(
            "metadata.json",
            "{\"source\":\"synthetic test corpus\",\"license\":\"CC0-1.0\",\"version\":\"1\"}",
        );
        read_stdout(self.run(&[
            "typo-build",
            "--mode",
            "context-frequency",
            "--lang",
            "ja",
            "--date",
            "2026-12-13",
            "--history",
            "history.jsonl",
            "--history-metadata",
            "metadata.json",
            "--gold",
            "gold.jsonl",
            "--margin",
            "1",
            "--output",
            "ja.model",
        ]));
    }

    fn warnings(&self, file: &str) -> Vec<Value> {
        read_stdout(self.run(&["lint", "--json", "--typo-model", "ja.model", file]))
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .filter(|row| row["code"] == "P07001")
            .collect()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn read_stdout(output: Output) -> String {
    assert!(
        output.status.success(),
        "status={} stderr={} stdout={}",
        output.status,
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn adr0004_i1_requires_distinct_articles_and_short_edits() {
    let fixture = Fixture::new();
    fixture.history(&[
        (1, "歴史あいう記録", "歴史かきく記録"),
        (1, "歴史あいう記録", "歴史かきく記録"),
        (2, "歴史あいう記録", "歴史かきく記録"),
        (3, "歴史あいうえ記録", "歴史かきくけ記録"),
        (4, "歴史あいうえ記録", "歴史かきくけ記録"),
        (5, "日本あいう地図", "日本さしす地図"),
        (5, "日本あいう地図", "日本さしす地図"),
        (6, "日本の`ふるい版`の記事", "日本の`新しい版`の記事"),
        (7, "日本の`ふるい版`の記事", "日本の`新しい版`の記事"),
    ]);
    fixture.build();
    let model = fs::read_to_string(fixture.0.join("ja.model")).unwrap();
    assert!(model.contains("\tあいう\tかきく\t"));
    assert!(!model.contains("\tあいうえ\tかきくけ\t"));
    assert!(!model.contains("\tあいう\tさしす\t"));
    assert!(!model.contains("新し"));
    let score =
        (1024.0 * ((2.25_f64 / 8.0).ln() + 0.12 * 4.0 + 0.20 * 3.0_f64.ln_1p())).round() as i32;
    assert!(
        model
            .lines()
            .any(|row| row == format!("rule\t歴史\tあいう\tかきく\t記録\t{score}"))
    );
    let manifest = fs::read_to_string(fixture.0.join("ja.model.manifest.json")).unwrap();
    let manifest: Value = serde_json::from_str(&manifest).unwrap();
    assert_eq!(manifest["format"], 2);
    assert_eq!(manifest["history_origin"], "synthetic test corpus");
    assert_eq!(manifest["history_license"], "CC0-1.0");
    assert_eq!(manifest["history_version"], "1");
    let evaluation = read_stdout(fixture.run(&["typo-evaluate", "ja.model", "gold.jsonl"]));
    assert_eq!(evaluation.lines().count(), 1);
    assert!(evaluation.contains("\"mode\":\"context-frequency\""));
}

#[test]
fn adr0004_i1_limits_training_edits_and_context_to_japanese_characters() {
    let fixture = Fixture::new();
    fixture.history(&[
        (1, "歴史A記録", "歴史乙記録"),
        (2, "歴史A記録", "歴史乙記録"),
        (3, "歴史甲記録", "歴史B記録"),
        (4, "歴史甲記録", "歴史B記録"),
        (5, "C歴甲記録8", "C歴乙記録8"),
        (6, "C歴甲記録8", "C歴乙記録8"),
        (7, "歴史𠮷・ｶ表", "歴史吉・ｶ表"),
        (8, "歴史𠮷・ｶ表", "歴史吉・ｶ表"),
    ]);
    fixture.build();
    let model = fs::read_to_string(fixture.0.join("ja.model")).unwrap();
    let rows: Vec<_> = model.lines().skip(1).collect();
    for row in &rows {
        let fields: Vec<_> = row.split('\t').collect();
        assert!(
            fields[1..5]
                .iter()
                .all(|field| field.chars().all(|ch| !ch.is_ascii())),
            "unexpected training rule: {row}"
        );
    }
    assert!(
        rows.iter()
            .any(|row| row.starts_with("rule\t歴\t甲\t乙\t記録\t"))
    );
    assert!(
        rows.iter()
            .any(|row| row.starts_with("rule\t歴史\t𠮷\t吉\t・ｶ\t"))
    );

    fixture.model("ja", 8, 1, "rule\tC歴\t甲\t乙\t記録8\t900\n");
    fixture.write("legacy.txt", "C歴甲記録8");
    assert_eq!(fixture.warnings("legacy.txt").len(), 1);
}

#[test]
fn adr0004_i2_requires_score_gaps_after_deduplication() {
    let fixture = Fixture::new();
    fixture.write("text.txt", "歴史順序甲記録表。");
    let best = "rule\t順序\t甲\t乙\t記録\t20\nrule\t序\t甲\t乙\t記録\t18\n";
    fixture.model("ja", 1, 5, &format!("{best}rule\t順序\t甲\t丙\t記録\t15\n"));
    let warnings = fixture.warnings("text.txt");
    assert_eq!(warnings.len(), 1);
    assert_eq!(
        warnings[0]["message"],
        "誤字の可能性があります。訂正候補「乙」"
    );
    for score in [16, 20] {
        fixture.model(
            "ja",
            1,
            5,
            &format!("{best}rule\t順序\t甲\t丙\t記録\t{score}\n"),
        );
        assert!(fixture.warnings("text.txt").is_empty());
    }
    for (score, expected) in [(4, 0), (5, 1)] {
        fixture.model("ja", 1, 5, &format!("rule\t順序\t甲\t乙\t記録\t{score}\n"));
        assert_eq!(fixture.warnings("text.txt").len(), expected);
    }
}

#[test]
fn adr0004_i3_projects_insertions_without_crossing_placeholders() {
    let fixture = Fixture::new();
    fixture.model(
        "ja",
        8,
        1,
        "rule\tいが\t\tっ\tな\t100\nrule\t歴史\t\tの\t記録\t100\n",
    );
    let text = "はいか\u{3099}な、歴史`中`記録。\n\n```\nはいがな\n```\n";
    fixture.write("text.md", text);
    let warnings = fixture.warnings("text.md");
    assert_eq!(warnings.len(), 1);
    let insertion = text.find('な').unwrap();
    assert_eq!(warnings[0]["range"], json!([insertion, insertion]));
    assert!(warnings[0].get("suggestion").is_none());
    let fixed = fixture.run(&[
        "lint",
        "--fix",
        "--in-place",
        "--typo-model",
        "ja.model",
        "text.md",
    ]);
    assert!(fixed.status.success());
    assert_eq!(fs::read_to_string(fixture.0.join("text.md")).unwrap(), text);
}

#[test]
fn adr0004_i4_i5_preserves_v1_and_rejects_invalid_v2() {
    let fixture = Fixture::new();
    fixture.write("en.md", "---\nlang: en\n---\nRead teh note.\n");
    fixture.write(
        "en.model",
        "PANINI-TYPO\t1\ten\tpanini-nfc1\tja-graphemes-en-words1\t8\t2\nmix\tteh\tthe\t12\n",
    );
    fixture.model("ja", 8, 5, "rule\t歴史\t甲\t乙\t記録\t100\n");
    let baseline = read_stdout(fixture.run(&["lint", "--json", "en.md"]));
    assert!(!baseline.contains("P07001"));
    let v1 = read_stdout(fixture.run(&["lint", "--json", "--typo-model", "en.model", "en.md"]));
    assert!(v1.contains("訂正候補「the」"));
    assert_eq!(
        read_stdout(fixture.run(&[
            "lint",
            "--json",
            "--typo-model",
            "en.model",
            "--typo-model",
            "ja.model",
            "en.md",
        ])),
        v1
    );
    for (language, rule) in [
        ("en", "rule\t歴史\t甲\t乙\t記録\t100\n"),
        ("ja", "rule\t歴史\t甲\t甲\t記録\t100\n"),
    ] {
        fixture.model(language, 8, 5, rule);
        let invalid = fixture.run(&["lint", "--typo-model", "ja.model", "absent.md"]);
        assert!(!invalid.status.success() && invalid.stdout.is_empty());
        assert!(String::from_utf8_lossy(&invalid.stderr).contains("ja.model"));
    }
}

#[test]
fn adr0004_a1_reports_three_edit_shapes() {
    let fixture = Fixture::new();
    let cases = [
        ("歴史甲記録", "歴史乙記録", "乙", [6, 9]),
        ("日本地図", "日本の地図", "の", [6, 6]),
        ("記録帳帳の内容", "記録帳の内容", "", [9, 12]),
    ];
    let entries = cases
        .iter()
        .enumerate()
        .flat_map(|(index, &(before, after, _, _))| {
            (1..=12).map(move |page| (index * 12 + page, before, after))
        })
        .collect::<Vec<_>>();
    fixture.history(&entries);
    fixture.build();
    for (before, _, replacement, range) in cases {
        fixture.write("text.txt", before);
        let warnings = fixture.warnings("text.txt");
        assert_eq!(warnings.len(), 1, "{before}: {warnings:?}");
        assert_eq!(warnings[0]["range"], json!(range));
        assert!(
            warnings[0]["message"]
                .as_str()
                .unwrap()
                .ends_with(&format!("訂正候補「{replacement}」"))
        );
    }
}
