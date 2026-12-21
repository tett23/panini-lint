//! ADR 0013: `panini help` human-readable and AI-structured JSON help, and no-args root help.

use std::process::{Command, Output};

use serde_json::Value;

fn run_panini(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_panini"))
        .env_remove("HOME")
        .env_remove("PANINI_DICT")
        .args(args)
        .output()
        .expect("failed to run panini")
}

#[test]
fn adr0013_i1_no_args_outputs_human_help_with_ai_hint() {
    let output = run_panini(&[]);
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.is_empty(), "expected empty stderr, got: {stderr}");
    assert!(stdout.contains("Usage:"), "{stdout}");
    assert!(stdout.contains("Subcommands:"), "{stdout}");
    assert!(stdout.contains("AI Help:"), "{stdout}");
    assert!(
        stdout.contains("panini help [<SUBCOMMAND>...] --ai"),
        "{stdout}"
    );
}

#[test]
fn adr0013_i2_help_defaults_to_human_and_rejects_conflicting_flags() {
    let no_flag = run_panini(&["help"]);
    let human_flag = run_panini(&["help", "--human"]);
    assert_eq!(no_flag.status.code(), Some(0));
    assert_eq!(human_flag.status.code(), Some(0));
    assert_eq!(no_flag.stdout, human_flag.stdout);
    assert!(no_flag.stderr.is_empty());
    assert!(human_flag.stderr.is_empty());

    for args in [
        ["help", "--human", "--ai"].as_slice(),
        &["help", "--ai", "--human"],
        &["help", "lint", "--human", "--ai"],
    ] {
        let output = run_panini(args);
        assert_ne!(output.status.code(), Some(0), "args: {args:?}");
        assert!(output.stdout.is_empty(), "args: {args:?}");
        assert!(!output.stderr.is_empty(), "args: {args:?}");
    }

    for help_flag in ["--help", "-h"] {
        let output = run_panini(&["help", help_flag]);
        assert_eq!(output.status.code(), Some(0));
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(
            stdout.contains("panini help [<SUBCOMMAND>...] [--human | --ai]"),
            "{stdout}"
        );
    }
}

#[test]
fn adr0013_i3_help_ai_outputs_valid_json_for_root_and_subcommands() {
    let root_out = run_panini(&["help", "--ai"]);
    assert_eq!(root_out.status.code(), Some(0));
    assert!(root_out.stderr.is_empty());
    let root_json: Value = serde_json::from_slice(&root_out.stdout).expect("valid JSON for root");
    assert_eq!(root_json["schema_version"], "1");
    assert_eq!(root_json["command"], "panini");
    assert_eq!(root_json["path"], serde_json::json!(["panini"]));
    assert!(root_json["about"].is_string());
    assert!(root_json["usage"].is_string());
    assert!(root_json["args"].is_array());
    assert!(root_json["options"].is_array());
    assert!(root_json["examples"].is_array());
    let subcommands = root_json["subcommands"]
        .as_array()
        .expect("subcommands array");
    let sub_names: Vec<&str> = subcommands
        .iter()
        .filter_map(|item| item["name"].as_str())
        .collect();
    for expected in [
        "lint",
        "viz",
        "deps",
        "mirror",
        "train",
        "dict-build",
        "typo-build",
        "typo-evaluate",
        "explain",
        "lsp",
        "help",
    ] {
        assert!(
            sub_names.contains(&expected),
            "missing subcommand {expected}: {sub_names:?}"
        );
    }

    let lint_out = run_panini(&["help", "lint", "--ai"]);
    assert_eq!(lint_out.status.code(), Some(0));
    let lint_json: Value = serde_json::from_slice(&lint_out.stdout).expect("valid JSON for lint");
    assert_eq!(lint_json["schema_version"], "1");
    assert_eq!(lint_json["command"], "lint");
    assert_eq!(lint_json["path"], serde_json::json!(["panini", "lint"]));
    assert!(!lint_json["options"].as_array().unwrap().is_empty());
    assert!(!lint_json["examples"].as_array().unwrap().is_empty());

    // Flag before subcommand should also work
    let lint_out_prefix = run_panini(&["help", "--ai", "lint"]);
    assert_eq!(lint_out_prefix.status.code(), Some(0));
    assert_eq!(lint_out.stdout, lint_out_prefix.stdout);

    let explain_out = run_panini(&["help", "explain", "--ai"]);
    assert_eq!(explain_out.status.code(), Some(0));
    let explain_json: Value =
        serde_json::from_slice(&explain_out.stdout).expect("valid JSON for explain");
    assert_eq!(explain_json["schema_version"], "1");
    assert_eq!(explain_json["command"], "explain");
    assert_eq!(
        explain_json["path"],
        serde_json::json!(["panini", "explain"])
    );
    assert_eq!(explain_json["args"][0]["name"], "code");
    assert_eq!(explain_json["args"][0]["required"], true);
    assert!(!explain_json["examples"].as_array().unwrap().is_empty());
}

#[test]
fn adr0013_i4_help_unknown_subcommand_fails_with_nonzero_exit() {
    for args in [
        ["help", "unknown-cmd"].as_slice(),
        &["help", "unknown-cmd", "--ai"],
        &["help", "lint", "extra", "--ai"],
    ] {
        let output = run_panini(args);
        assert_ne!(output.status.code(), Some(0), "args: {args:?}");
        assert!(
            output.stdout.is_empty(),
            "expected empty stdout for {args:?}"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!stderr.is_empty(), "expected non-empty stderr for {args:?}");
    }
}
