//! ADR 0015: the usage of `panini --help` has no line made only of `\`.

use std::process::{Command, Stdio};

/// The usage before ADR 0015 without its fifth line (`  \`), and with the
/// `panini mirror` line indented by two spaces instead of eight.
const EXPECTED: &str = r#"
panini (PoC for panini-lint) usage:
  panini lint [<FILE...|->] [--stdin-filename PATH] [--lang ja|en|zh|ko|jbo] [--dict DICT_BIN] [--verify-dict] [--rules PRH_YML] [--variant TAG] [--grammar PEG_FILE] [--fix] [--in-place|-i] [--jobs N|-j N] [--emit-ir] [--json] [--profile self|neutral|fiction|horror|<id>] [--style-profile TOML|--config TOML] [--emet EMET_FILE] [--disable CODES] [--cache-dir DIR] [--wasi-plugin NAME=WASM] [--pipe-plugin NAME=CMD] [--plugin-data NAME=TSV] [--plugin-sha256 NAME=HEX] [--no-notices] [--silence-info] [--typo-model FILE]... [--ja-alnum-space require|forbid|ignore]
  panini viz [<FILE...|->] [--stdin-filename PATH] [--lang ...] [--dict DICT_BIN] [--mode brackets|bridi|spans|deps|deps-mermaid|deps-json|mermaid] [--sentence SPEC|-s SPEC] [--paragraph SPEC|-p SPEC] [--span SPEC] [--line SPEC|-l SPEC] [--match TEXT|-m TEXT] [--text STR|-t STR] [--show-selmaho] [--show-bripau] [--hide-elided]
  panini deps [<FILE...|->] [--stdin-filename PATH] [--format text|mermaid|json] [--json] [--sentence SPEC|-s SPEC] [--paragraph SPEC|-p SPEC] [--span SPEC] [--line SPEC|-l SPEC] [--match TEXT|-m TEXT] [--text STR|-t STR] [--lang ...] [--dict DICT_BIN] [--verify-dict] [--jobs N|-j N]
  panini mirror [<FILE...|->] [--stdin-filename PATH] [--dict DICT_BIN] [--jobs N|-j N] [--wasi-plugin NAME=WASM] [--pipe-plugin NAME=CMD] [--plugin-data NAME=TSV]
  panini train <FILE...> [--dict DICT_BIN] [--profile self|<id>] [--cache-dir DIR] [--seed N]
  panini dict-build <SUDACHI_CSV...> <OUTPUT_DICT> [--matrix MATRIX_DEF]
  panini typo-build --lang ja|en --date YYYY-MM-DD --current FILE --history FILE --gold FILE --output MODEL [--readings FILE] [--limit N] [--margin N]
  panini typo-evaluate <MODEL> <GOLD>
  --typo-model <FILE>  Load an offline typo model for its language. Repeat for additional languages.
  --ja-alnum-space <MODE>  Require, forbid, or ignore spaces at Japanese-alphanumeric boundaries (default: ignore).
  --trace         Write how each diagnostic was decided, as JSONL, to stdout instead of the usual diagnostics.
  --trace=<FILE>  Write the same JSONL to FILE. Output on stdout is unchanged.
  panini explain <CODE>
  panini lsp [--dict DICT_BIN] [--verify-dict] [--rules PRH_YML] [--variant TAG]
"#;

fn usage(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_panini"))
        .args(args)
        .env_remove("HOME")
        .env_remove("PANINI_DICT")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0), "{args:?}");
    assert!(output.stdout.is_empty(), "{args:?}");
    String::from_utf8(output.stderr).unwrap()
}

#[test]
fn adr0015_i1_i2_usage_has_no_lone_backslash_line() {
    for args in [["--help"].as_slice(), &["-h"], &["lint", "--help"]] {
        let usage = usage(args);
        for line in usage.lines() {
            assert_ne!(line.trim(), "\\", "{args:?}: {usage}");
        }
        for line in usage.lines().skip(1) {
            if line.trim_start().starts_with("panini ") {
                assert!(
                    line.starts_with("  panini ") && !line.starts_with("   "),
                    "{args:?}: {line:?}"
                );
            }
        }
        assert!(
            usage
                .lines()
                .any(|line| line.starts_with("  panini mirror")),
            "{args:?}: {usage}"
        );
    }
}

#[test]
fn adr0015_i3_usage_differs_only_by_the_removed_line() {
    let expected = EXPECTED.strip_prefix('\n').unwrap();
    for args in [["--help"].as_slice(), &["-h"], &["lint", "--help"]] {
        assert_eq!(usage(args), expected, "{args:?}");
    }
    assert_eq!(expected.lines().count(), 15);
    let commands = expected
        .lines()
        .skip(1)
        .filter_map(|line| line.trim_start().strip_prefix("panini "))
        .map(|rest| rest.split_whitespace().next().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        commands,
        [
            "lint",
            "viz",
            "deps",
            "mirror",
            "train",
            "dict-build",
            "typo-build",
            "typo-evaluate",
            "explain",
            "lsp"
        ]
    );
}
