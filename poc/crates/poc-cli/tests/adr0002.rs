use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "panini-adr0002-{}-{}",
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

    fn models(&self) {
        self.write("ja.model", "PANINI-TYPO\t1\tja\tpanini-nfc1\tja-graphemes-en-words1\t8\t2\nmix\tかい答\t回答\t12\n");
        self.write(
            "en.model",
            "PANINI-TYPO\t1\ten\tpanini-nfc1\tja-graphemes-en-words1\t8\t2\nmix\tteh\tthe\t12\n",
        );
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn json(output: &Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout.clone()).unwrap()
}

#[test]
fn adr0002_i1_a1_only_selected_language_is_enabled() {
    let fixture = Fixture::new();
    fixture.models();
    fixture.write("ja.txt", "かい答する。");
    fixture.write("en.md", "---\nlang: en\n---\nRead teh note.\n");
    fixture.write(
        "mixed.gm",
        "@lang ja\nかい答する。\n@lang en\nRead teh note.\n",
    );
    let none = json(&fixture.run(&["lint", "--json", "ja.txt", "en.md"]));
    assert!(!none.contains("P07001"));
    let one = json(&fixture.run(&[
        "lint",
        "--json",
        "--typo-model",
        "ja.model",
        "ja.txt",
        "en.md",
    ]));
    assert!(one.contains("回答"));
    assert!(!one.contains("訂正候補「the」"));
    let both = json(&fixture.run(&[
        "lint",
        "--json",
        "--typo-model",
        "ja.model",
        "--typo-model",
        "en.model",
        "ja.txt",
        "en.md",
    ]));
    assert!(both.contains("回答") && both.contains("訂正候補「the」"));
    let english = json(&fixture.run(&["lint", "--json", "--typo-model", "en.model", "en.md"]));
    assert!(english.contains("訂正候補「the」") && !english.contains("回答"));
    let mixed = json(&fixture.run(&[
        "lint",
        "--json",
        "--typo-model",
        "ja.model",
        "--typo-model",
        "en.model",
        "mixed.gm",
    ]));
    assert_eq!(mixed.matches("P07001").count(), 2);
    let disabled = json(&fixture.run(&[
        "lint",
        "--json",
        "--typo-model",
        "en.model",
        "--disable",
        "P07001",
        "en.md",
    ]));
    assert!(!disabled.contains("P07001"));
}

#[test]
fn adr0002_i2_workers_preserve_output_and_empty_input_is_quiet() {
    let fixture = Fixture::new();
    fixture.models();
    fixture.write("one.txt", "teh page");
    fixture.write("two.txt", "");
    fixture.write("three.txt", "Read teh note.");
    let run = |jobs| {
        fixture.run(&[
            "lint",
            "--lang",
            "en",
            "--jobs",
            jobs,
            "--json",
            "--typo-model",
            "en.model",
            "one.txt",
            "two.txt",
            "three.txt",
        ])
    };
    let one = json(&run("1"));
    assert_eq!(one, json(&run("3")));
    assert_eq!(one.matches("P07001").count(), 2);
    assert!(!one.contains("two.txt"));
}

#[test]
fn adr0002_i3_i5_original_range_excludes_code_and_fix_does_not_edit() {
    let fixture = Fixture::new();
    fixture.write(
        "en.model",
        "PANINI-TYPO\t1\ten\tpanini-nfc1\tja-graphemes-en-words1\t8\t2\nmix\tcafé\tcoffee\t12\n",
    );
    let source = "cafe\u{0301} `cafe\u{0301}` https://test.invalid/café\n";
    fixture.write("draft.md", source);
    let normal = fixture.run(&[
        "lint",
        "--lang",
        "en",
        "--json",
        "--typo-model",
        "en.model",
        "draft.md",
    ]);
    let output = json(&normal);
    assert_eq!(output.matches("P07001").count(), 1);
    assert!(output.contains("\"range\":[0,6]"));
    assert!(!output.contains("\"suggestion\":"));
    let fixed = fixture.run(&[
        "lint",
        "--lang",
        "en",
        "--json",
        "--fix",
        "--in-place",
        "--typo-model",
        "en.model",
        "draft.md",
    ]);
    assert!(fixed.status.success());
    assert!(String::from_utf8_lossy(&fixed.stderr).contains("P07001"));
    assert_eq!(
        fs::read_to_string(fixture.0.join("draft.md")).unwrap(),
        source
    );
}

#[test]
fn adr0002_i4_requires_positive_margin_against_original_and_next_candidate() {
    let fixture = Fixture::new();
    fixture.write("draft.txt", "teh");
    let run = |rows| {
        fixture.write(
            "en.model",
            &format!("PANINI-TYPO\t1\ten\tpanini-nfc1\tja-graphemes-en-words1\t8\t2\n{rows}"),
        );
        json(&fixture.run(&[
            "lint",
            "--lang",
            "en",
            "--json",
            "--typo-model",
            "en.model",
            "draft.txt",
        ]))
    };
    assert!(run("mix\tteh\tthe\t2\n").contains("P07001"));
    assert!(!run("mix\tteh\tthe\t1\n").contains("P07001"));
    assert!(!run("mix\tteh\tthe\t4\nmix\tteh\tten\t4\n").contains("P07001"));
}

#[test]
fn adr0002_a4_spacing_does_not_depend_on_models() {
    let fixture = Fixture::new();
    fixture.models();
    fixture.write("draft.txt", "和文Rustを  Go で使う。\n");
    for (mode, count) in [("require", 3), ("forbid", 2), ("ignore", 0)] {
        let mut args = vec!["lint", "--json", "--ja-alnum-space", mode, "draft.txt"];
        assert_eq!(json(&fixture.run(&args)).matches("P02007").count(), count);
        args.extend(["--typo-model", "ja.model"]);
        assert_eq!(json(&fixture.run(&args)).matches("P02007").count(), count);
    }
}

#[test]
fn adr0002_a1_invalid_model_configuration_fails_before_opening_documents() {
    let fixture = Fixture::new();
    for args in [["--help"].as_slice(), &["lint", "--help"]] {
        let help = fixture.run(args);
        assert!(help.status.success());
        let usage = String::from_utf8_lossy(&help.stderr);
        assert!(usage.contains("--typo-model") && usage.contains("--ja-alnum-space"));
    }
    fixture.models();
    fixture.write(
        "wrong.model",
        "PANINI-TYPO\t2\ten\tpanini-nfc1\tja-graphemes-en-words1\t8\t2\n",
    );
    for args in [
        vec!["--typo-model", "en.model", "--typo-model", "en.model"],
        vec!["--typo-model", "wrong.model"],
        vec!["--typo-model", "missing.model"],
    ] {
        let mut command = vec!["lint"];
        command.extend(args);
        command.push("never-opened.md");
        let outcome = fixture.run(&command);
        assert_eq!(outcome.status.code(), Some(2));
        assert!(!String::from_utf8_lossy(&outcome.stderr).contains("never-opened.md"));
    }
}

#[test]
fn adr0002_i6_a2_a3_build_filters_spacing_and_evaluates_all_three_modes() {
    let fixture = Fixture::new();
    fixture.write(
        "current.jsonl",
        r#"{"page":1,"revision":10,"text":"回答する。"}"#,
    );
    fixture.write("history.jsonl", concat!(
        r#"{"page":2,"revision":11,"text":"ソフトRustを使う。"}"#, "\n",
        r#"{"page":2,"revision":12,"parent":11,"text":"ソフト Rust を使う。","classification":"typo"}"#, "\n",
        r#"{"page":3,"revision":13,"text":"かい答できる。"}"#, "\n",
        r#"{"page":3,"revision":14,"parent":13,"text":"回答できる。","classification":"typo"}"#,
    ));
    fixture.write("gold.jsonl", r#"{"page":4,"text":"もうかい答できた。","corrections":[{"start":9,"end":18,"replacement":"回答"}]}"#);
    let build = [
        "typo-build",
        "--lang",
        "ja",
        "--date",
        "2026-12-01",
        "--current",
        "current.jsonl",
        "--history",
        "history.jsonl",
        "--gold",
        "gold.jsonl",
        "--output",
        "ja.model",
    ];
    json(&fixture.run(&build));
    let model = fs::read_to_string(fixture.0.join("ja.model")).unwrap();
    assert!(model.contains("mix\tかい\t回") || model.contains("mix\tかい答\t回答"));
    assert!(!model.contains("Rust"));
    let score: i32 = model
        .lines()
        .find(|line| line.starts_with("mix\t"))
        .unwrap()
        .rsplit_once('\t')
        .unwrap()
        .1
        .parse()
        .unwrap();
    assert!(score < 0);
    let manifest = fs::read_to_string(fixture.0.join("ja.model.manifest.json")).unwrap();
    assert!(manifest.contains("2026-12-01") && manifest.contains("sha256"));
    let eval = json(&fixture.run(&["typo-evaluate", "ja.model", "gold.jsonl"]));
    for mode in ["distance", "context", "history"] {
        assert!(eval.contains(mode), "{eval}");
    }
    for leakage in [
        r#"{"page":1,"text":"別原稿。","corrections":[]}"#,
        r#"{"page":4,"text":"回答する。","corrections":[]}"#,
    ] {
        fixture.write("gold.jsonl", leakage);
        let outcome = fixture.run(&build);
        assert!(!outcome.status.success());
        assert!(String::from_utf8_lossy(&outcome.stderr).contains("overlap"));
        assert_eq!(
            fs::read_to_string(fixture.0.join("ja.model")).unwrap(),
            model
        );
    }
}

#[test]
fn adr0002_a2_publication_serializes_writers_and_preserves_existing_data() {
    let fixture = Fixture::new();
    fixture.write(
        "current.jsonl",
        r#"{"page":1,"revision":10,"text":"Clean text."}"#,
    );
    fixture.write("history.jsonl", "");
    fixture.write(
        "gold.jsonl",
        r#"{"page":4,"text":"A separate sentence.","corrections":[]}"#,
    );
    let run = |output| {
        fixture.run(&[
            "typo-build",
            "--lang",
            "en",
            "--date",
            "2026-12-01",
            "--current",
            "current.jsonl",
            "--history",
            "history.jsonl",
            "--gold",
            "gold.jsonl",
            "--output",
            output,
        ])
    };
    assert!(!run("current.jsonl").status.success());
    assert!(
        fs::read_to_string(fixture.0.join("current.jsonl"))
            .unwrap()
            .contains("Clean text.")
    );
    json(&run("en.model"));
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(fixture.0.join("en.model.lock"))
        .unwrap();
    lock.try_lock().unwrap();
    let rejected = run("en.model");
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("cannot lock"));
    drop(lock);
    json(&run("en.model"));
    let model = fs::read(fixture.0.join("en.model")).unwrap();
    let manifest = fs::read(fixture.0.join("en.model.manifest.json")).unwrap();
    json(&run("en.model"));
    assert_eq!(fs::read(fixture.0.join("en.model")).unwrap(), model);
    assert_eq!(
        fs::read(fixture.0.join("en.model.manifest.json")).unwrap(),
        manifest
    );
}

#[test]
fn adr0002_a3_ranking_uses_the_scan_window_around_an_insertion() {
    let fixture = Fixture::new();
    fixture.write(
        "current.jsonl",
        r#"{"page":1,"revision":10,"text":"The battle ended."}"#,
    );
    fixture.write("history.jsonl", concat!(
        r#"{"page":2,"revision":11,"text":"Sea bttle began."}"#, "\n",
        r#"{"page":2,"revision":12,"parent":11,"text":"Sea battle began.","classification":"typo"}"#,
    ));
    fixture.write("gold.jsonl", r#"{"page":4,"text":"Another bttle.","corrections":[{"start":9,"end":9,"replacement":"a"}]}"#);
    let build = [
        "typo-build",
        "--lang",
        "en",
        "--date",
        "2026-12-01",
        "--current",
        "current.jsonl",
        "--history",
        "history.jsonl",
        "--gold",
        "gold.jsonl",
        "--output",
        "en.model",
    ];
    json(&fixture.run(&build));
    let eval = json(&fixture.run(&["typo-evaluate", "en.model", "gold.jsonl"]));
    assert_eq!(eval.lines().count(), 3);
    for line in eval.lines() {
        let row: serde_json::Value = serde_json::from_str(line).unwrap();
        assert_eq!(row["candidate_covered"], 1, "{line}");
        assert_eq!(row["top1"], 1, "{line}");
        assert_eq!(row["seen"], 1, "{line}");
    }
}

#[test]
fn adr0002_a3_observing_one_edit_without_context_does_not_trigger_a_warning() {
    let fixture = Fixture::new();
    fixture.write(
        "current.jsonl",
        r#"{"page":1,"revision":10,"text":"全くの別件。"}"#,
    );
    fixture.write(
        "history.jsonl",
        concat!(
            r#"{"page":2,"revision":11,"text":"める。"}"#,
            "\n",
            r#"{"page":2,"revision":12,"parent":11,"text":"めた。","classification":"typo"}"#,
        ),
    );
    fixture.write(
        "gold.jsonl",
        r#"{"page":4,"text":"それをめる。","corrections":[]}"#,
    );
    fixture.write("draft.txt", "それをめる。");
    json(&fixture.run(&[
        "typo-build",
        "--lang",
        "ja",
        "--date",
        "2026-12-01",
        "--current",
        "current.jsonl",
        "--history",
        "history.jsonl",
        "--gold",
        "gold.jsonl",
        "--output",
        "ja.model",
    ]));
    let model = fs::read_to_string(fixture.0.join("ja.model")).unwrap();
    assert!(model.contains("mix\tる\tた\t-32"));
    let output = json(&fixture.run(&["lint", "--json", "--typo-model", "ja.model", "draft.txt"]));
    assert!(!output.contains("P07001"), "{output}");
}
