use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

const ENABLED: &str = "[plugins.ja-usage]\nenabled = true\n";
static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Project(PathBuf);
impl Project {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "panini-ja 原稿-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn config(&self, config: &str) {
        fs::write(self.0.join("panini.toml"), config).unwrap();
    }
    fn lint(&self, input: &str, args: &[&str]) -> String {
        fs::write(self.0.join("draft.md"), input).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_panini"))
            .current_dir(&self.0)
            .env_remove("HOME")
            .env_remove("PANINI_DICT")
            .args(["lint", "draft.md", "--json"])
            .args(args)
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

#[test]
fn adr0003_i1_i3_uses_morphology_and_keeps_disabled_legacy() {
    let project = Project::new();
    assert_eq!(hits(&project.lint("食べれる。", &[]), "P02002"), 1);
    project.config(ENABLED);
    let output = project.lint(
        "読まさせる。食べれる。読ませる。食べさせる。食べられる。入れる。",
        &[],
    );
    assert_eq!(hits(&output, "P02002"), 0, "{output}");
    assert_eq!(hits(&output, "ja-usage/sa-ire"), 1, "{output}");
    assert_eq!(hits(&output, "ja-usage/ra-nuki"), 1, "{output}");
}

#[test]
fn adr0003_i2_a1_changes_the_four_rules_independently() {
    let project = Project::new();
    let input = "読まさせる。食べれる。確認です。続きだ。忙がしい。\n「食べれる。」";
    project.config(ENABLED);
    let baseline = project.lint(input, &[]);
    let rules = ["sa-ire", "ra-nuki", "style-mix", "okurigana"];
    assert!(
        rules
            .iter()
            .all(|rule| hits(&baseline, &format!("ja-usage/{rule}")) > 0),
        "{baseline}"
    );
    for rule in rules {
        project.config(&format!(
            "{ENABLED}[plugins.ja-usage.{rule}]\nseverity = \"off\"\n"
        ));
        let output = project.lint(input, &[]);
        for other in rules {
            let code = format!("ja-usage/{other}");
            assert_eq!(
                hits(&output, &code),
                if other == rule {
                    0
                } else {
                    hits(&baseline, &code)
                },
                "{output}"
            );
        }
    }
    project.config(&format!(
        "{ENABLED}[plugins.ja-usage.ra-nuki]\nallow = [\"食べれ\"]\n"
    ));
    assert_eq!(hits(&project.lint(input, &[]), "ja-usage/ra-nuki"), 1);
    assert_eq!(
        hits(
            &project.lint(input, &["--disable", "P02002"]),
            "ja-usage/ra-nuki"
        ),
        0
    );
    project.config(&format!(
        "{ENABLED}[plugins.ja-usage.ra-nuki]\nallow = [\"食べれる\"]\n"
    ));
    assert_eq!(hits(&project.lint(input, &[]), "ja-usage/ra-nuki"), 0);
}

#[test]
fn adr0003_i3_uses_headings_official_variants_and_read_only_diagnostics() {
    let project = Project::new();
    project.config(ENABLED);
    // ADR 0008: two endings have too few neighbors to be compared.
    let output = project.lint("説明です。続きだ。", &[]);
    assert_eq!(hits(&output, "ja-usage/style-mix"), 0, "{output}");
    let output = project.lint("説明です。続きだ。続きだ。続きだ。", &[]);
    assert!(
        output
            .lines()
            .any(|l| l.contains("ja-usage/style-mix") && l.contains("\"range\":[6,12]")),
        "{output}"
    );
    let output = project.lint("# 先\n説明です。\n\n# 後\n続きだ。続きだ。続きだ。", &[]);
    assert_eq!(hits(&output, "ja-usage/style-mix"), 0, "{output}");
    let input = "忙がしい。忙しい。終る。";
    let output = project.lint(input, &[]);
    assert_eq!(hits(&output, "ja-usage/okurigana"), 1, "{output}");
    project.lint(input, &["--fix", "--in-place"]);
    assert_eq!(
        fs::read_to_string(project.0.join("draft.md")).unwrap(),
        input
    );
    project.config(&format!("{ENABLED}[plugins.ja-usage.okurigana]\naccept-official-variants = false\nallow = [\"終る\"]\n"));
    let output = project.lint("終る。行なう。", &[]);
    assert_eq!(hits(&output, "ja-usage/okurigana"), 1, "{output}");
    assert!(output.contains("行う"), "{output}");
    assert_eq!(hits(&project.lint("", &[]), "ja-usage/style-mix"), 0);
}

#[test]
fn adr0003_i5_invalid_plugin_configuration_keeps_builtin_checks() {
    let project = Project::new();
    project.config(&format!(
        "{ENABLED}[plugins.ja-usage.ra-nuki]\nseverity = \"warn\"\n"
    ));
    let output = project.lint("食べれる。", &[]);
    assert_eq!(hits(&output, "P06009"), 1, "{output}");
    assert!(
        output.contains("panini.toml") && output.contains("severity"),
        "{output}"
    );
    assert_eq!(hits(&output, "P02002"), 1, "{output}");
}

#[test]
fn adr0003_i4_a2_cli_jsonl_and_lsp_locate_the_same_ranges() {
    use std::io::Write;
    use std::process::Stdio;

    let project = Project::new();
    project.config(&format!(
        "{ENABLED}[plugins.ja-usage.sa-ire]\nseverity = \"warning\"\n[plugins.ja-usage.style-mix]\nmode = \"plain\"\n"
    ));
    let input = "𠮷が食べれる。読まさせる。忙がしい。確認です。";
    let cli = project.lint(input, &[]);
    let uri = format!("file://{}", project.0.join("draft.md").display())
        .replace(' ', "%20")
        .replace("原稿", "%E5%8E%9F%E7%A8%BF");
    let open = format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{{"textDocument":{{"uri":"{uri}","text":"{input}"}}}}}}"#
    );
    let mut lsp = Command::new(env!("CARGO_BIN_EXE_panini"))
        .current_dir(&project.0)
        .env_remove("HOME")
        .env_remove("PANINI_DICT")
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = lsp.stdin.take().unwrap();
    write!(stdin, "Content-Length: {}\r\n\r\n{open}", open.len()).unwrap();
    drop(stdin);
    let response = String::from_utf8(lsp.wait_with_output().unwrap().stdout).unwrap();
    for (rule, surface, cli_severity, lsp_severity) in [
        ("ra-nuki", "食べれる", "info", 4),
        ("sa-ire", "読まさせる", "warning", 2),
        ("okurigana", "忙がしい", "info", 4),
        ("style-mix", "です", "info", 4),
    ] {
        let start = input.find(surface).unwrap();
        let end = start + surface.len();
        let cli_range = format!("\"range\":[{start},{end}]");
        let cli_severity = format!("\"severity\":\"{cli_severity}\"");
        let code = format!("\"code\":\"ja-usage/{rule}\"");
        assert!(
            cli.lines()
                .any(|l| l.contains(&code) && l.contains(&cli_range) && l.contains(&cli_severity)),
            "{cli}"
        );
        let start16 = input[..start].encode_utf16().count();
        let end16 = input[..end].encode_utf16().count();
        let lsp_item = format!(
            "\"range\":{{\"start\":{{\"line\":0,\"character\":{start16}}},\"end\":{{\"line\":0,\"character\":{end16}}}}},\"severity\":{lsp_severity},{code}"
        );
        assert!(response.contains(&lsp_item), "{response}");
    }
}

#[test]
fn adr0003_i2_i3_uses_innermost_scope_and_preserves_register_disables() {
    let project = Project::new();
    let input = "食べれる。\n「食べれる。『食べれる。』食べれる。」\n> 食べれる。";
    let config = format!(
        "{ENABLED}[plugins.ja-usage.ra-nuki]\nscopes = [\"paragraph\",\n  \"dialogue\", # nested quotes remain excluded\n]\n"
    );
    project.config(&config);
    let output = project.lint(input, &[]);
    assert_eq!(hits(&output, "ja-usage/ra-nuki"), 3, "{output}");
    project.config(&format!("{config}[profiles.neutral.registers.colloquial]\ndisable = [\"P02002\"]\ninfo = [\"ja-usage/ra-nuki\"]\n"));
    let output = project.lint(input, &[]);
    assert_eq!(hits(&output, "ja-usage/ra-nuki"), 1, "{output}");
}

#[test]
fn adr0003_i3_ignores_dependent_endings_and_unclassifiable_fragments() {
    let project = Project::new();
    project.config(&format!(
        "{ENABLED}[plugins.ja-usage.style-mix]\nmode = \"polite\"\n"
    ));
    let output = project.lint(
        "説明だが読みます。食べるけど。あの猫。コードは `見れる`。",
        &[],
    );
    assert_eq!(hits(&output, "ja-usage/style-mix"), 0, "{output}");
    assert_eq!(hits(&output, "ja-usage/ra-nuki"), 0, "{output}");
}

#[test]
fn adr0003_i5_leaves_existing_profile_comments_and_errors_alone() {
    let project = Project::new();
    project
        .config("# plugins are optional\n[profiles.neutral]\nplugins.legacy = not-a-toml-value\n");
    let output = project.lint("食べれる。", &[]);
    assert_eq!(hits(&output, "P06009"), 0, "{output}");
    assert_eq!(hits(&output, "P02002"), 1, "{output}");
}

#[test]
fn adr0003_i3_recovers_fused_potentials_with_compiled_dictionary() {
    let project = Project::new();
    project.config(ENABLED);
    let mut entries = String::new();
    // ADR 0007: a `PANDAT04` dictionary needs the conjugation type, the reading and the
    // normalized form to mark fused potentials such as 起きれる.
    for (surface, lemma, conj_type, form, reading, norm, cost) in [
        ("寝", "寝る", "下一段-ナ行", "未然形", "ネ", "寝る", 6500),
        (
            "寝る",
            "寝る",
            "下一段-ナ行",
            "終止形",
            "ネル",
            "寝る",
            6000,
        ),
        ("寝ら", "寝る", "五段-ラ行", "未然形", "ネラ", "寝る", 13500),
        ("寝り", "寝る", "五段-ラ行", "連用形", "ネリ", "寝る", 10800),
        (
            "寝れ",
            "寝れる",
            "下一段-ラ行",
            "連用形",
            "ネレ",
            "寝る",
            8200,
        ),
        (
            "起き",
            "起きる",
            "上一段-カ行",
            "未然形",
            "オキ",
            "起きる",
            7000,
        ),
        (
            "起きる",
            "起きる",
            "上一段-カ行",
            "終止形",
            "オキル",
            "起きる",
            8000,
        ),
        (
            "起きれる",
            "起きれる",
            "下一段-ラ行",
            "終止形",
            "オキレル",
            "起きる",
            11000,
        ),
        (
            "起きれ",
            "起きれる",
            "下一段-ラ行",
            "連用形",
            "オキレ",
            "起きる",
            11000,
        ),
        (
            "来れ",
            "来れる",
            "下一段-ラ行",
            "連用形",
            "コレ",
            "来る",
            8100,
        ),
        (
            "走る",
            "走る",
            "五段-ラ行",
            "終止形",
            "ハシル",
            "走る",
            7000,
        ),
        (
            "走ら",
            "走る",
            "五段-ラ行",
            "未然形",
            "ハシラ",
            "走る",
            7000,
        ),
        (
            "走り",
            "走る",
            "五段-ラ行",
            "連用形",
            "ハシリ",
            "走る",
            7000,
        ),
        (
            "走れる",
            "走る",
            "下一段-ラ行",
            "終止形",
            "ハシレル",
            "走る",
            9000,
        ),
        (
            "忘",
            "忘る",
            "文語下二段-ラ行",
            "未然形",
            "ワスレ",
            "忘る",
            7400,
        ),
        (
            "忘る",
            "忘れる",
            "下一段-ラ行",
            "終止形",
            "ワスレル",
            "忘れる",
            7400,
        ),
        (
            "忘れる",
            "忘れる",
            "下一段-ラ行",
            "終止形",
            "ワスレル",
            "忘れる",
            6800,
        ),
    ] {
        entries.push_str(&format!(
            "{surface},1,1,{cost},,動詞,一般,*,*,{conj_type},{form},{reading},{norm},{lemma}\n"
        ));
    }
    for (surface, lemma, form) in [
        ("ませ", "ます", "未然形"),
        ("ん", "ぬ", "終止形"),
        ("なかっ", "ない", "連用形"),
        ("た", "た", "終止形"),
        ("ない", "ない", "終止形"),
    ] {
        entries.push_str(&format!(
            "{surface},1,1,6000,,助動詞,*,*,*,*,{form},*,*,{lemma}\n"
        ));
    }
    fs::write(project.0.join("lexicon.csv"), entries).unwrap();
    let built = Command::new(env!("CARGO_BIN_EXE_panini"))
        .current_dir(&project.0)
        .args(["dict-build", "lexicon.csv", "lexicon.dict"])
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let output = project.lint(
        "寝れません。起きれなかった。来れない。走れる。忘れる。",
        &["--dict", "lexicon.dict"],
    );
    assert_eq!(hits(&output, "ja-usage/ra-nuki"), 3, "{output}");
    for word in ["寝れません", "起きれなかった", "来れない"] {
        assert!(
            output
                .lines()
                .any(|l| l.contains("ja-usage/ra-nuki") && l.contains(word)),
            "{output}"
        );
    }
}
