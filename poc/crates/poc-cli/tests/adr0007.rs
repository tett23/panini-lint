//! ADR 0007: the default prh rules (I5).

use std::{fs, process::Command};

#[test]
fn adr0007_i5_default_rules_leave_the_sample_word_alone() {
    let dir = std::env::temp_dir().join(format!("panini-adr0007-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    // The word that the removed sample rule rewrote to `ウィンドウ`.
    let word = "\u{7a93}";
    fs::write(
        dir.join("draft.md"),
        format!("私は{word}を見る。\n確認することができる。\n"),
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_panini"))
        .current_dir(&dir)
        .env_remove("HOME")
        .env_remove("PANINI_DICT")
        .args(["lint", "draft.md", "--json"])
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&dir);
    let stdout = String::from_utf8(output.stdout).unwrap();
    let prh: Vec<_> = stdout
        .lines()
        .filter(|l| l.contains("\"code\":\"P02004\""))
        .collect();
    assert!(!stdout.contains("ウィンドウ"), "{stdout}");
    assert_eq!(prh.len(), 1, "{stdout}");
    assert!(prh[0].contains("することができる"), "{stdout}");
}
