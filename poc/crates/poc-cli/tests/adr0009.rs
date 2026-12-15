//! ADR 0009: reading the `dash-speech` setting (I5).

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "panini-adr0009-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    /// Lints `input` as JSON without any system dictionary, with `keys` in the style-mix table.
    fn lint(&self, keys: &str, input: &str) -> String {
        fs::write(
            self.0.join("panini.toml"),
            format!("[plugins.ja-usage]\nenabled = true\n[plugins.ja-usage.style-mix]\n{keys}"),
        )
        .unwrap();
        fs::write(self.0.join("draft.md"), input).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_panini"))
            .current_dir(&self.0)
            .env_remove("HOME")
            .env_remove("PANINI_DICT")
            .args(["lint", "draft.md", "--json"])
            .output()
            .unwrap();
        String::from_utf8(output.stdout).unwrap()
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

const LINES: &str = "続きだ。\n続きだ。\n続きだ。\n――説明です。\n続きだ。\n続きだ。\n続きだ。\n";

#[test]
fn adr0009_i5_reads_dash_speech_and_rejects_other_values() {
    let project = Project::new();
    for (keys, expected) in [
        ("", 1),
        ("dash-speech = false\n", 1),
        ("dash-speech = true\n", 0),
    ] {
        let output = project.lint(keys, LINES);
        assert_eq!(hits(&output, "P06009"), 0, "{keys}: {output}");
        assert_eq!(
            hits(&output, "ja-usage/style-mix"),
            expected,
            "{keys}: {output}"
        );
    }
    for value in ["\"yes\"", "1", "\"true\""] {
        let output = project.lint(&format!("dash-speech = {value}\n"), LINES);
        assert_eq!(hits(&output, "P06009"), 1, "{value}: {output}");
        assert!(output.contains("dash-speech"), "{value}: {output}");
    }
}
