//! ADR 0014: documents read from stdin, implicitly or with `-`, and `--stdin-filename`.

use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;

const EN: &str = "This is a apple. the the cat.\n";
const JA: &str = "# 見出し\n\nこれはテストです。食べれる。\n";
const RA_NUKI: &str =
    "[plugins.ja-usage]\nenabled = true\n\n[plugins.ja-usage.ra-nuki]\nseverity = \"warning\"\n";
static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "panini-adr0014-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(dir.join("sub")).unwrap();
        Self(dir)
    }

    fn write(&self, path: &str, body: &str) {
        fs::write(self.0.join(path), body).unwrap();
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_panini"));
        command
            .current_dir(&self.0)
            .env_remove("HOME")
            .env_remove("PANINI_DICT")
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    /// Runs with stdin closed from the start (`/dev/null`).
    fn run(&self, args: &[&str]) -> Output {
        self.command(args).stdin(Stdio::null()).output().unwrap()
    }

    fn pipe(&self, args: &[&str], input: &[u8]) -> Output {
        let mut child = self.command(args).stdin(Stdio::piped()).spawn().unwrap();
        // A usage error can exit before reading, so a broken pipe here is expected.
        let _ = child.stdin.take().unwrap().write_all(input);
        child.wait_with_output().unwrap()
    }

    /// Runs with a stdin that never ends, and fails if panini waits for it.
    fn run_with_open_stdin(&self, args: &[&str]) -> Output {
        let mut child = self.command(args).stdin(Stdio::piped()).spawn().unwrap();
        let open_stdin = child.stdin.take();
        let deadline = Instant::now() + Duration::from_secs(30);
        while child.try_wait().unwrap().is_none() {
            if Instant::now() > deadline {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("{args:?} waited for stdin");
            }
            thread::sleep(Duration::from_millis(5));
        }
        let output = child.wait_with_output().unwrap();
        drop(open_stdin);
        output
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

fn assert_same(actual: &Output, expected: &Output, context: &str) {
    assert_eq!(stdout(actual), stdout(expected), "stdout of {context}");
    assert_eq!(stderr(actual), stderr(expected), "stderr of {context}");
    assert_eq!(actual.status.code(), expected.status.code(), "{context}");
}

#[test]
fn adr0014_i1_dash_stdin_matches_file_output() {
    let project = Project::new();
    project.write("e.md", EN);
    for args in [
        ["lint", "--lang", "en"].as_slice(),
        &["lint", "--lang", "en", "--json"],
        &["viz", "--lang", "en"],
        &["deps", "--lang", "en"],
        &["mirror"],
    ] {
        let file = project.run(&[args, &["e.md"]].concat());
        let dash = project.pipe(&[args, &["-"]].concat(), EN.as_bytes());
        assert!(!stdout(&file).is_empty(), "{args:?}");
        assert_eq!(
            stdout(&dash),
            stdout(&file).replace("e.md", "<stdin>"),
            "{args:?}"
        );
        assert_eq!(dash.status.code(), file.status.code(), "{args:?}");
    }
}

#[test]
fn adr0014_i1_empty_dash_stdin_exits_zero() {
    let project = Project::new();
    let output = project.pipe(&["lint", "-"], b"");
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout(&output), "");
    assert_eq!(stderr(&output), "");
}

#[test]
fn adr0014_i2_implicit_stdin_matches_dash() {
    let project = Project::new();
    project.write("panini.toml", RA_NUKI);
    for (args, input) in [
        (["lint", "--lang", "en"].as_slice(), EN),
        (&["lint", "--lang", "ja"], JA),
        (&["lint", "--lang", "en", "--fix"], EN),
        (&["lint"], "x"),
        (&["viz", "--lang", "en"], EN),
        (&["deps", "--format", "json"], JA),
        (&["mirror"], JA),
    ] {
        let implicit = project.pipe(args, input.as_bytes());
        let dash = project.pipe(&[args, &["-"]].concat(), input.as_bytes());
        assert_same(&implicit, &dash, &format!("{args:?}"));
        assert_eq!(implicit.status.code(), Some(0), "{args:?}");
    }
    let ja = stdout(&project.pipe(&["lint", "--lang", "ja"], JA.as_bytes()));
    assert!(ja.contains("<stdin>:3:"), "{ja}");
    assert!(ja.contains("[ja-usage/ra-nuki]"), "{ja}");
}

#[test]
fn adr0014_i3_implicit_empty_stdin_is_usage_error() {
    let project = Project::new();
    for sub in ["lint", "viz", "deps", "mirror"] {
        for args in [[sub].as_slice(), &[sub, "--stdin-filename", "a.md"]] {
            for output in [project.run(args), project.pipe(args, b"")] {
                assert_eq!(output.status.code(), Some(2), "{args:?}");
                assert_eq!(stdout(&output), "", "{args:?}");
                assert!(stderr(&output).contains("usage:"), "{args:?}");
            }
        }
    }
}

#[test]
fn adr0014_i4_stdin_filename_sets_name_format_and_config() {
    let project = Project::new();
    project.write("sub/panini.toml", RA_NUKI);
    // `@lang` is a directive only in `.gm`, and `# ` is a heading only in Markdown.
    let gm = "@lang en\n\nThis is a apple.\n";
    for (path, body) in [("sub/a.md", JA), ("sub/a.txt", JA), ("sub/a.gm", gm)] {
        for args in [["lint", "--lang", "ja"].as_slice(), &["viz"], &["deps"]] {
            project.write(path, body);
            let file = project.run(&[args, &[path]].concat());
            // PATH need not exist, and panini neither reads nor writes it.
            fs::remove_file(project.0.join(path)).unwrap();
            for input in [[].as_slice(), &["-"]] {
                let args = [args, &["--stdin-filename", path], input].concat();
                let piped = project.pipe(&args, body.as_bytes());
                assert_same(&piped, &file, &format!("{args:?}"));
            }
            assert!(!project.0.join(path).exists());
        }
    }

    let lint = |path| {
        let args = ["lint", "--lang", "ja", "--stdin-filename", path];
        stdout(&project.pipe(&args, JA.as_bytes()))
    };
    let named = lint("sub/a.md");
    assert!(named.starts_with("sub/a.md:3:"), "{named}");
    assert!(named.contains("[ja-usage/ra-nuki]"), "{named}");
    assert!(!lint("a.md").contains("[ja-usage/ra-nuki]"));

    // The three formats are told apart, so the comparisons above cover the format.
    let viz = |path, body: &str| {
        stdout(&project.pipe(&["viz", "--stdin-filename", path], body.as_bytes()))
    };
    assert_ne!(viz("a.md", JA), viz("a.txt", JA));
    assert_ne!(viz("a.md", gm), viz("a.gm", gm));
}

#[test]
fn adr0014_i5_rejects_invalid_stdin_combinations() {
    const TWICE: &str = "`-` (stdin) can be given only once\n";
    const IN_PLACE: &str =
        "--in-place cannot be used with stdin; omit -i to print the fixed text\n";
    const NO_STDIN: &str = "--stdin-filename needs a stdin input (`-` or a pipe)\n";
    const EMPTY: &str = "--stdin-filename needs a path: --stdin-filename <PATH>\n";
    let project = Project::new();
    project.write("a.md", EN);
    for sub in ["lint", "viz", "deps", "mirror"] {
        for (args, reason) in [
            (["-", "-"].as_slice(), TWICE),
            (&["-i", "-"], IN_PLACE),
            (&["--fix", "--in-place", "-"], IN_PLACE),
            (&["--fix", "-i"], IN_PLACE),
            (&["-i", "a.md", "-"], IN_PLACE),
            (&["--stdin-filename", "a.md", "a.md"], NO_STDIN),
            (&["--stdin-filename", "a.md", "--text", "x"], NO_STDIN),
            (&["--stdin-filename", "", "-"], EMPTY),
            (&["--stdin-filename", ""], EMPTY),
        ] {
            let args = [&[sub], args].concat();
            let output = project.run_with_open_stdin(&args);
            assert_eq!(output.status.code(), Some(2), "{args:?}");
            assert_eq!(stdout(&output), "", "{args:?}");
            assert_eq!(stderr(&output), reason, "{args:?}");
        }
    }
    assert_eq!(fs::read_to_string(project.0.join("a.md")).unwrap(), EN);
}

#[test]
fn adr0014_i6_non_utf8_stdin_is_read_error() {
    let project = Project::new();
    for args in [["lint", "-"].as_slice(), &["lint"]] {
        let output = project.pipe(args, b"\xff");
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert_eq!(stdout(&output), "", "{args:?}");
        assert!(stderr(&output).contains("P01001"), "{args:?}");
    }
}

#[test]
fn adr0014_i7_bare_panini_ignores_piped_stdin() {
    let project = Project::new();
    let output = project.pipe(&[], b"x");
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stderr(&output), "");
    assert!(stdout(&output).contains("AI Help:"));
    assert_same(&output, &project.run(&[]), "bare panini");
}

#[test]
fn adr0014_a3_help_lists_stdin_filename() {
    let project = Project::new();
    for sub in ["lint", "viz", "deps", "mirror"] {
        let help: Value =
            serde_json::from_slice(&project.run(&["help", sub, "--ai"]).stdout).unwrap();
        let files = &help["args"][0];
        assert_eq!(files["name"], "files", "{sub}");
        assert_eq!(files["required"], false, "{sub}");
        let option = help["options"]
            .as_array()
            .unwrap()
            .iter()
            .find(|option| option["long"] == "--stdin-filename");
        assert_eq!(
            option,
            Some(&serde_json::json!({
                "long": "--stdin-filename",
                "short": null,
                "value_name": "PATH",
                "required": false,
                "takes_value": true,
                "help": "Treat stdin as the file at PATH: name, format, and panini.toml lookup",
                "possible_values": [],
                "env": null
            })),
            "{sub}"
        );

        let human = stdout(&project.run(&["help", sub]));
        let usage = format!("panini {sub} [<FILE...|->] [OPTIONS]");
        assert!(human.contains(&usage), "{human}");
        assert!(human.contains("  [FILE]...        Input files, or `-` for stdin."));
        assert!(human.contains("  --stdin-filename <PATH>  Treat stdin as"));
    }
}
