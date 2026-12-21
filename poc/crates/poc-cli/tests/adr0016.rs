//! ADR 0016: `--lang` defaults to `ja`, rejects unknown values, and notes
//! documents checked as `ja` that have no Japanese script.

use std::{
    fs,
    path::PathBuf,
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

use serde_json::Value;

const EN: &str = "This is a sentense with teh typo. it starts lowercase.  Double  space here.\nI has went to the the store.\n";
const NOTE_TAIL: &str = ": --lang を省いたので日本語 (ja) として検査しました。日本語の文書でなければ --lang を指定してください (例: --lang en)";
static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "panini-adr0016-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn write(&self, path: &str, body: &str) {
        fs::write(self.0.join(path), body).unwrap();
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_panini"))
            .current_dir(&self.0)
            .env_remove("HOME")
            .env_remove("PANINI_DICT")
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

fn notes(output: &Output) -> Vec<String> {
    stderr(output)
        .lines()
        .filter(|line| line.starts_with("note: "))
        .map(str::to_owned)
        .collect()
}

fn note(path: &str) -> String {
    format!("note: {path}{NOTE_TAIL}")
}

fn rows(output: &Output) -> Vec<Value> {
    stdout(output)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn adr0016_i1_default_lang_is_ja() {
    let project = Project::new();
    project.write("en.txt", EN);
    project.write("d.gm", "@lang en\nI went to the the store.\n");
    let output = project.run(&["lint", "en.txt", "--emit-ir"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let txt = rows(&output);
    assert_eq!(txt[0]["kind"], "header");
    assert_eq!(txt[0]["lang"], "ja");

    let output = project.run(&["lint", "d.gm", "--emit-ir"]);
    let gm = rows(&output);
    assert_eq!(gm[0]["lang"], "ja");
    let paragraphs = gm
        .iter()
        .filter(|row| row["kind"] == "span" && row["span_type"] == "paragraph")
        .collect::<Vec<_>>();
    assert!(!paragraphs.is_empty(), "{}", stdout(&output));
    assert!(
        paragraphs.iter().all(|row| row["lang"] == "en"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn adr0016_i2_unknown_lang_value_is_rejected() {
    let project = Project::new();
    project.write("en.txt", EN);
    for sub in ["lint", "viz", "deps"] {
        for value in ["fr", "EN", ""] {
            let output = project.run(&[sub, "en.txt", "--lang", value]);
            assert_eq!(output.status.code(), Some(2), "{sub} {value:?}");
            assert_eq!(stdout(&output), "", "{sub} {value:?}");
            assert_eq!(
                stderr(&output),
                format!("Unknown language for --lang: {value} (expected ja, en, zh, ko, or jbo)\n"),
                "{sub} {value:?}"
            );
        }
    }
}

#[test]
fn adr0016_i3_note_only_for_ja_text_without_japanese_script() {
    let project = Project::new();
    for (name, body, expected) in [
        ("empty.txt", "", false),
        ("a.txt", "a", true),
        ("kana.txt", "あ", false),
        ("mixed.txt", "abc 漢", false),
        ("digits.txt", "123", false),
        ("en.txt", EN, true),
    ] {
        project.write(name, body);
        let output = project.run(&["lint", name]);
        assert_eq!(output.status.code(), Some(0), "{name}: {}", stderr(&output));
        let expected = if expected { vec![note(name)] } else { vec![] };
        assert_eq!(notes(&output), expected, "{name}");
    }

    let output = project.run(&["lint", "en.txt"]);
    assert_eq!(stdout(&output), "");

    let output = project.run(&["lint", "en.txt", "--lang", "ja"]);
    assert_eq!(notes(&output), Vec::<String>::new());
    assert_eq!(stdout(&output), "");

    let output = project.run(&["lint", "en.txt", "--lang", "en"]);
    assert_eq!(notes(&output), Vec::<String>::new());
    assert_eq!(
        stdout(&output).matches("[P03002]").count(),
        1,
        "{}",
        stdout(&output)
    );

    project.write("en.md", EN);
    let output = project.run(&["lint", "en.txt", "en.md"]);
    let mut found = notes(&output);
    found.sort();
    assert_eq!(found, vec![note("en.md"), note("en.txt")]);

    project.write("d.gm", "@lang en\nI went to the the store.\n");
    let output = project.run(&["lint", "d.gm"]);
    assert_eq!(notes(&output), Vec::<String>::new());
    assert_eq!(
        stdout(&output).matches("[P03002]").count(),
        1,
        "{}",
        stdout(&output)
    );
}

#[test]
fn adr0016_i4_note_does_not_change_stdout_or_exit_code() {
    let project = Project::new();
    project.write("en.txt", EN);
    for extra in [[].as_slice(), &["--json"], &["--trace"]] {
        let omitted = project.run(&[&["lint", "en.txt"], extra].concat());
        let explicit = project.run(&[&["lint", "en.txt", "--lang", "ja"], extra].concat());
        assert_eq!(notes(&omitted), vec![note("en.txt")], "{extra:?}");
        assert_eq!(stdout(&omitted), stdout(&explicit), "{extra:?}");
        assert_eq!(omitted.status.code(), explicit.status.code(), "{extra:?}");
        assert!(!stdout(&omitted).contains("note:"), "{extra:?}");
    }
}

#[test]
fn adr0016_a3_help_states_default_lang() {
    let project = Project::new();
    for sub in ["lint", "viz", "deps"] {
        let output = project.run(&["help", sub, "--ai"]);
        assert_eq!(output.status.code(), Some(0), "{sub}");
        let help: Value = serde_json::from_str(&stdout(&output)).unwrap();
        let lang = help["options"]
            .as_array()
            .unwrap()
            .iter()
            .find(|option| option["long"] == "--lang")
            .unwrap_or_else(|| panic!("{sub}: {help}"));
        assert_eq!(
            lang["help"], "Default document language (default: ja)",
            "{sub}"
        );
    }
}
