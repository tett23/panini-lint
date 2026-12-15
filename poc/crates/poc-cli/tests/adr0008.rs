//! ADR 0008: the `window` setting (I3) and the style-mix trace (I5).
//! ADR 0010: a fixed mode accepts `window = 2` and rejects `window = 1` (I3).

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

const ENABLED: &str = "[plugins.ja-usage]\nenabled = true\n";
static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "panini-adr0008-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn style_mix(&self, keys: &str) {
        fs::write(
            self.0.join("panini.toml"),
            format!("{ENABLED}[plugins.ja-usage.style-mix]\n{keys}"),
        )
        .unwrap();
    }

    /// Runs without any system dictionary, with `args` after `lint draft.md`.
    fn lint(&self, input: &str, args: &[&str]) -> String {
        fs::write(self.0.join("draft.md"), input).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_panini"))
            .current_dir(&self.0)
            .env_remove("HOME")
            .env_remove("PANINI_DICT")
            .args(["lint", "draft.md"])
            .args(args)
            .output()
            .unwrap();
        String::from_utf8(output.stdout).unwrap()
    }

    fn trace(&self, input: &str) -> Vec<Value> {
        let _ = fs::remove_file(self.0.join("trace.jsonl"));
        self.lint(input, &["--trace=trace.jsonl"]);
        fs::read_to_string(self.0.join("trace.jsonl"))
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn hits(output: &str, code: &str) -> usize {
    output
        .lines()
        .filter(|l| l.contains(&format!("\"code\":\"{code}\"")))
        .count()
}

/// Plain, polite, plain.
const SHORT: &str = "続きだ。説明です。続きだ。";

#[test]
fn adr0008_i3_reads_window_and_rejects_other_values() {
    let project = Project::new();
    project.style_mix("");
    assert_eq!(
        hits(&project.lint(SHORT, &["--json"]), "ja-usage/style-mix"),
        0
    );
    project.style_mix("window = 2\n");
    let output = project.lint(SHORT, &["--json"]);
    assert_eq!(hits(&output, "P06009"), 0, "{output}");
    assert!(
        output
            .lines()
            .any(|l| l.contains("ja-usage/style-mix") && l.contains("\"range\":[18,24]")),
        "{output}"
    );
    for value in ["1", "0", "-1", "\"3\"", "2.5", "true"] {
        project.style_mix(&format!("window = {value}\n"));
        let output = project.lint(SHORT, &["--json"]);
        assert_eq!(hits(&output, "P06009"), 1, "{value}: {output}");
        assert!(output.contains("window"), "{value}: {output}");
    }
    // A fixed mode does not use `window`, but still rejects an invalid one.
    // Also ADR 0010 I3: `mode = "plain"` rejects `window = 1`.
    project.style_mix("mode = \"plain\"\nwindow = 1\n");
    let output = project.lint(SHORT, &["--json"]);
    assert_eq!(hits(&output, "P06009"), 1, "{output}");
    // A fixed mode ignores a valid `window`.
    project.style_mix("mode = \"plain\"\nwindow = 5\n");
    let output = project.lint(SHORT, &["--json"]);
    assert_eq!(hits(&output, "P06009"), 0, "{output}");
    assert_eq!(hits(&output, "ja-usage/style-mix"), 1, "{output}");
}

#[test]
fn adr0010_i3_plain_mode_accepts_window_two() {
    let project = Project::new();
    project.style_mix("mode = \"plain\"\nwindow = 2\n");
    let output = project.lint(SHORT, &["--json"]);
    assert_eq!(hits(&output, "P06009"), 0, "{output}");
    assert_eq!(hits(&output, "ja-usage/style-mix"), 1, "{output}");
}

fn style_mix(records: &[Value]) -> Vec<&Value> {
    records
        .iter()
        .filter(|r| r["kind"] == "decision" && r["rule"] == "ja-usage/style-mix")
        .collect()
}

#[test]
fn adr0008_i5_traces_neighbors_and_the_window() {
    let project = Project::new();
    project.style_mix("");
    let records = project.trace("続きだ。続きだ。続きだ。説明です。あの猫。続きだ。\n");
    let all = style_mix(&records);
    let endings: Vec<_> = all
        .iter()
        .filter(|d| d["evidence"].get("predicate_range").is_some())
        .map(|d| {
            (
                d["outcome"].as_str().unwrap(),
                d["evidence"].get("neighbors").map(|v| v.as_u64().unwrap()),
                d["evidence"].get("opposite").map(|v| v.as_u64().unwrap()),
            )
        })
        .collect();
    assert_eq!(
        endings,
        [
            ("plain", Some(3), Some(1)),
            ("plain", Some(4), Some(1)),
            ("plain", Some(4), Some(1)),
            ("polite", Some(4), Some(4)),
            ("unclassified", None, None),
            ("plain", Some(3), Some(1)),
        ],
        "{all:?}"
    );
    let groups: Vec<_> = all
        .iter()
        .filter(|d| d["evidence"].get("plain").is_some())
        .collect();
    assert_eq!(groups.len(), 1, "{all:?}");
    assert_eq!(groups[0]["outcome"], "neighbors");
    assert_eq!(groups[0]["evidence"]["window"], 3);
    assert_eq!(groups[0]["evidence"]["mode"], "consistent");
    assert_eq!(groups[0]["evidence"]["plain"], 4);
    assert_eq!(groups[0]["evidence"]["polite"], 1);

    // The fixed modes keep the records from before ADR 0008.
    project.style_mix("mode = \"polite\"\n");
    let records = project.trace("続きだ。説明です。\n");
    let all = style_mix(&records);
    assert!(
        all.iter().all(|d| d["evidence"].get("neighbors").is_none()
            && d["evidence"].get("opposite").is_none()
            && d["evidence"].get("window").is_none()),
        "{all:?}"
    );
    let group = all
        .iter()
        .find(|d| d["evidence"].get("plain").is_some())
        .unwrap();
    assert_eq!(group["outcome"], "polite");
    project.style_mix("mode = \"plain\"\n");
    let records = project.trace("続きだ。説明です。\n");
    let group = style_mix(&records)
        .into_iter()
        .find(|d| d["evidence"].get("plain").is_some())
        .unwrap();
    assert_eq!(group["outcome"], "plain");
    assert_eq!(group["evidence"]["mode"], "plain");
    assert!(group["evidence"].get("window").is_none(), "{group}");
}
