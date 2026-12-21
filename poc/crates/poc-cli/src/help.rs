use std::process;

#[derive(Debug, PartialEq, Eq)]
pub enum HelpOutputMode {
    Human,
    Ai,
}

#[derive(Debug, PartialEq, Eq)]
pub struct HelpArgs {
    pub subcommands: Vec<String>,
    pub mode: HelpOutputMode,
}

#[derive(Debug, serde::Serialize, PartialEq, Eq)]
pub struct HelpAiDocument {
    pub schema_version: &'static str,
    pub command: String,
    pub path: Vec<String>,
    pub about: Option<String>,
    pub usage: String,
    pub args: Vec<HelpAiArg>,
    pub options: Vec<HelpAiOption>,
    pub subcommands: Vec<HelpAiSubcommand>,
    pub examples: Vec<String>,
}

#[derive(Debug, serde::Serialize, PartialEq, Eq)]
pub struct HelpAiArg {
    pub name: String,
    pub value_name: Option<String>,
    pub required: bool,
    pub multiple: bool,
    pub help: Option<String>,
    pub possible_values: Vec<String>,
}

#[derive(Debug, serde::Serialize, PartialEq, Eq)]
pub struct HelpAiOption {
    pub long: Option<String>,
    pub short: Option<String>,
    pub value_name: Option<String>,
    pub required: bool,
    pub takes_value: bool,
    pub help: Option<String>,
    pub possible_values: Vec<String>,
    pub env: Option<String>,
}

#[derive(Debug, serde::Serialize, PartialEq, Eq)]
pub struct HelpAiSubcommand {
    pub name: String,
    pub about: Option<String>,
}

struct ArgSpec {
    name: &'static str,
    value_name: Option<&'static str>,
    required: bool,
    multiple: bool,
    help: &'static str,
    possible_values: &'static [&'static str],
}

struct OptSpec {
    long: Option<&'static str>,
    short: Option<&'static str>,
    value_name: Option<&'static str>,
    required: bool,
    takes_value: bool,
    help: &'static str,
    possible_values: &'static [&'static str],
    env: Option<&'static str>,
}

struct CommandSpec {
    name: &'static str,
    about: &'static str,
    usage: &'static str,
    args: &'static [ArgSpec],
    options: &'static [OptSpec],
    examples: &'static [&'static str],
}

impl CommandSpec {
    fn to_ai_document(&self, path: &[&str], subcommands: Vec<HelpAiSubcommand>) -> HelpAiDocument {
        HelpAiDocument {
            schema_version: "1",
            command: self.name.to_string(),
            path: path.iter().map(|s| (*s).to_string()).collect(),
            about: Some(self.about.to_string()),
            usage: self.usage.to_string(),
            args: self
                .args
                .iter()
                .map(|a| HelpAiArg {
                    name: a.name.to_string(),
                    value_name: a.value_name.map(str::to_string),
                    required: a.required,
                    multiple: a.multiple,
                    help: Some(a.help.to_string()),
                    possible_values: a.possible_values.iter().map(|s| (*s).to_string()).collect(),
                })
                .collect(),
            options: self
                .options
                .iter()
                .map(|o| HelpAiOption {
                    long: o.long.map(str::to_string),
                    short: o.short.map(str::to_string),
                    value_name: o.value_name.map(str::to_string),
                    required: o.required,
                    takes_value: o.takes_value,
                    help: Some(o.help.to_string()),
                    possible_values: o.possible_values.iter().map(|s| (*s).to_string()).collect(),
                    env: o.env.map(str::to_string),
                })
                .collect(),
            subcommands,
            examples: self.examples.iter().map(|s| (*s).to_string()).collect(),
        }
    }
}

const fn arg(
    name: &'static str,
    value_name: &'static str,
    required: bool,
    multiple: bool,
    help: &'static str,
) -> ArgSpec {
    ArgSpec {
        name,
        value_name: Some(value_name),
        required,
        multiple,
        help,
        possible_values: &[],
    }
}

const fn opt(
    long: Option<&'static str>,
    short: Option<&'static str>,
    value_name: Option<&'static str>,
    help: &'static str,
    possible_values: &'static [&'static str],
) -> OptSpec {
    OptSpec {
        long,
        short,
        value_name,
        required: false,
        takes_value: value_name.is_some(),
        help,
        possible_values,
        env: None,
    }
}

const fn req_opt(
    long: &'static str,
    value_name: &'static str,
    help: &'static str,
    possible_values: &'static [&'static str],
) -> OptSpec {
    OptSpec {
        long: Some(long),
        short: None,
        value_name: Some(value_name),
        required: true,
        takes_value: true,
        help,
        possible_values,
        env: None,
    }
}

/// The inputs of `lint`, `viz`, `deps`, and `mirror`.
const INPUT_FILES: ArgSpec = arg(
    "files",
    "FILE",
    false,
    true,
    "Input files, or `-` for stdin. Reads stdin when no input is given and stdin is not a terminal",
);

const STDIN_FILENAME: OptSpec = opt(
    Some("--stdin-filename"),
    None,
    Some("PATH"),
    "Treat stdin as the file at PATH: name, format, and panini.toml lookup",
    &[],
);

const ROOT_SPEC: CommandSpec = CommandSpec {
    name: "panini",
    about: "Multilingual prose and markup linter (PoC)",
    usage: "panini <SUBCOMMAND> [OPTIONS]",
    args: &[],
    options: &[],
    examples: &["panini lint document.md", "panini help lint --ai"],
};

const SUBCOMMANDS: &[CommandSpec] = &[
    CommandSpec {
        name: "lint",
        about: "Lint documents and optionally apply fixes",
        usage: "panini lint [<FILE...|->] [OPTIONS]",
        args: &[INPUT_FILES],
        options: &[
            STDIN_FILENAME,
            opt(
                Some("--lang"),
                None,
                Some("LANG"),
                "Default document language (default: ja)",
                &["ja", "en", "zh", "ko", "jbo"],
            ),
            opt(
                Some("--dict"),
                None,
                Some("DICT_BIN"),
                "Path to compiled Sudachi system dictionary",
                &[],
            ),
            opt(
                Some("--verify-dict"),
                None,
                None,
                "Verify dictionary integrity before use",
                &[],
            ),
            opt(
                Some("--rules"),
                None,
                Some("PRH_YML"),
                "Path to prh YAML rules file",
                &[],
            ),
            opt(
                Some("--variant"),
                None,
                Some("TAG"),
                "Enable a prh variant tag",
                &[],
            ),
            opt(
                Some("--grammar"),
                None,
                Some("PEG_FILE"),
                "Custom PEG grammar file",
                &[],
            ),
            opt(
                Some("--jbo-grammar"),
                None,
                Some("PROFILE"),
                "Lojban grammar profile",
                &["zantufa", "cll"],
            ),
            opt(
                Some("--fix"),
                None,
                None,
                "Apply automatic fixes to output",
                &[],
            ),
            opt(
                Some("--in-place"),
                Some("-i"),
                None,
                "Modify input files in place",
                &[],
            ),
            opt(
                Some("--jobs"),
                Some("-j"),
                Some("N"),
                "Number of parallel worker threads",
                &[],
            ),
            opt(
                Some("--emit-ir"),
                None,
                None,
                "Emit intermediate representation",
                &[],
            ),
            opt(
                Some("--json"),
                None,
                None,
                "Output diagnostics as JSON",
                &[],
            ),
            opt(
                Some("--profile"),
                None,
                Some("PROFILE"),
                "Style profile name",
                &["self", "neutral", "fiction", "horror"],
            ),
            opt(
                Some("--style-profile"),
                None,
                Some("TOML"),
                "Path to style profile TOML",
                &[],
            ),
            opt(
                Some("--config"),
                None,
                Some("TOML"),
                "Alias for --style-profile",
                &[],
            ),
            opt(
                Some("--emet"),
                None,
                Some("EMET_FILE"),
                "Path to EMET lexicon/rule file",
                &[],
            ),
            opt(
                Some("--disable"),
                None,
                Some("CODES"),
                "Comma-separated diagnostic codes to disable",
                &[],
            ),
            opt(
                Some("--cache-dir"),
                None,
                Some("DIR"),
                "Cache directory path",
                &[],
            ),
            opt(
                Some("--wasi-plugin"),
                None,
                Some("NAME=WASM"),
                "Register a WASI plugin",
                &[],
            ),
            opt(
                Some("--pipe-plugin"),
                None,
                Some("NAME=CMD"),
                "Register a pipe plugin",
                &[],
            ),
            opt(
                Some("--plugin-data"),
                None,
                Some("NAME=TSV"),
                "Provide TSV data for a plugin",
                &[],
            ),
            opt(
                Some("--plugin-sha256"),
                None,
                Some("NAME=HEX"),
                "Expected SHA-256 digest for a WASI plugin",
                &[],
            ),
            opt(
                Some("--no-notices"),
                None,
                None,
                "Suppress notice-level diagnostics",
                &[],
            ),
            opt(
                Some("--silence-info"),
                None,
                None,
                "Suppress info-level diagnostics",
                &[],
            ),
            opt(
                Some("--typo-model"),
                None,
                Some("FILE"),
                "Load an offline typo model (repeatable per language)",
                &[],
            ),
            opt(
                Some("--ja-alnum-space"),
                None,
                Some("MODE"),
                "Spacing policy at Japanese-alphanumeric boundaries",
                &["require", "forbid", "ignore"],
            ),
            opt(
                Some("--trace"),
                None,
                None,
                "Write diagnostic decision trace as JSONL to stdout",
                &[],
            ),
            opt(
                Some("--trace="),
                None,
                Some("FILE"),
                "Write diagnostic decision trace as JSONL to FILE",
                &[],
            ),
            opt(
                Some("--text"),
                Some("-t"),
                Some("STR"),
                "Inline input text",
                &[],
            ),
        ],
        examples: &[
            "panini lint README.md",
            "panini lint --json --lang ja draft.md",
        ],
    },
    CommandSpec {
        name: "viz",
        about: "Visualize document structure and dependencies",
        usage: "panini viz [<FILE...|->] [OPTIONS]",
        args: &[INPUT_FILES],
        options: &[
            STDIN_FILENAME,
            opt(
                Some("--lang"),
                None,
                Some("LANG"),
                "Default document language (default: ja)",
                &["ja", "en", "zh", "ko", "jbo"],
            ),
            opt(
                Some("--dict"),
                None,
                Some("DICT_BIN"),
                "Path to compiled Sudachi system dictionary",
                &[],
            ),
            opt(
                Some("--mode"),
                None,
                Some("MODE"),
                "Visualization output mode",
                &[
                    "brackets",
                    "bridi",
                    "spans",
                    "deps",
                    "deps-mermaid",
                    "deps-json",
                    "mermaid",
                ],
            ),
            opt(
                Some("--sentence"),
                Some("-s"),
                Some("SPEC"),
                "Filter by sentence ID specification",
                &[],
            ),
            opt(
                Some("--paragraph"),
                Some("-p"),
                Some("SPEC"),
                "Filter by paragraph ID specification",
                &[],
            ),
            opt(
                Some("--span"),
                None,
                Some("SPEC"),
                "Filter by span ID specification",
                &[],
            ),
            opt(
                Some("--line"),
                Some("-l"),
                Some("SPEC"),
                "Filter by line ID specification",
                &[],
            ),
            opt(
                Some("--match"),
                Some("-m"),
                Some("TEXT"),
                "Filter by matching text",
                &[],
            ),
            opt(
                Some("--text"),
                Some("-t"),
                Some("STR"),
                "Inline input text",
                &[],
            ),
            opt(
                Some("--show-selmaho"),
                None,
                None,
                "Show Lojban selmaho labels",
                &[],
            ),
            opt(
                Some("--show-bripau"),
                None,
                None,
                "Show Lojban bripau structure",
                &[],
            ),
            opt(
                Some("--hide-elided"),
                None,
                None,
                "Hide elided Lojban terminators",
                &[],
            ),
        ],
        examples: &["panini viz --mode spans draft.md"],
    },
    CommandSpec {
        name: "deps",
        about: "Inspect dependency graphs",
        usage: "panini deps [<FILE...|->] [OPTIONS]",
        args: &[INPUT_FILES],
        options: &[
            STDIN_FILENAME,
            opt(
                Some("--format"),
                Some("-f"),
                Some("FORMAT"),
                "Output format",
                &["text", "mermaid", "json"],
            ),
            opt(
                Some("--json"),
                None,
                None,
                "Output dependency graph as JSON",
                &[],
            ),
            opt(
                Some("--sentence"),
                Some("-s"),
                Some("SPEC"),
                "Filter by sentence ID specification",
                &[],
            ),
            opt(
                Some("--paragraph"),
                Some("-p"),
                Some("SPEC"),
                "Filter by paragraph ID specification",
                &[],
            ),
            opt(
                Some("--span"),
                None,
                Some("SPEC"),
                "Filter by span ID specification",
                &[],
            ),
            opt(
                Some("--line"),
                Some("-l"),
                Some("SPEC"),
                "Filter by line ID specification",
                &[],
            ),
            opt(
                Some("--match"),
                Some("-m"),
                Some("TEXT"),
                "Filter by matching text",
                &[],
            ),
            opt(
                Some("--text"),
                Some("-t"),
                Some("STR"),
                "Inline input text",
                &[],
            ),
            opt(
                Some("--lang"),
                None,
                Some("LANG"),
                "Default document language (default: ja)",
                &["ja", "en", "zh", "ko", "jbo"],
            ),
            opt(
                Some("--dict"),
                None,
                Some("DICT_BIN"),
                "Path to compiled Sudachi system dictionary",
                &[],
            ),
            opt(
                Some("--verify-dict"),
                None,
                None,
                "Verify dictionary integrity before use",
                &[],
            ),
            opt(
                Some("--jobs"),
                Some("-j"),
                Some("N"),
                "Number of parallel worker threads",
                &[],
            ),
        ],
        examples: &["panini deps --format mermaid draft.md"],
    },
    CommandSpec {
        name: "mirror",
        about: "Check mirror consistency",
        usage: "panini mirror [<FILE...|->] [OPTIONS]",
        args: &[INPUT_FILES],
        options: &[
            STDIN_FILENAME,
            opt(
                Some("--dict"),
                None,
                Some("DICT_BIN"),
                "Path to compiled Sudachi system dictionary",
                &[],
            ),
            opt(
                Some("--jobs"),
                Some("-j"),
                Some("N"),
                "Number of parallel worker threads",
                &[],
            ),
            opt(
                Some("--wasi-plugin"),
                None,
                Some("NAME=WASM"),
                "Register a WASI plugin",
                &[],
            ),
            opt(
                Some("--pipe-plugin"),
                None,
                Some("NAME=CMD"),
                "Register a pipe plugin",
                &[],
            ),
            opt(
                Some("--plugin-data"),
                None,
                Some("NAME=TSV"),
                "Provide TSV data for a plugin",
                &[],
            ),
        ],
        examples: &["panini mirror docs/en.md docs/ja.md"],
    },
    CommandSpec {
        name: "train",
        about: "Train or cache style profiles",
        usage: "panini train <FILE...> [OPTIONS]",
        args: &[arg(
            "files",
            "FILE",
            true,
            true,
            "Corpus files for training",
        )],
        options: &[
            opt(
                Some("--dict"),
                None,
                Some("DICT_BIN"),
                "Path to compiled Sudachi system dictionary",
                &[],
            ),
            opt(
                Some("--profile"),
                None,
                Some("PROFILE"),
                "Profile identifier to train",
                &[],
            ),
            opt(
                Some("--cache-dir"),
                None,
                Some("DIR"),
                "Cache directory path",
                &[],
            ),
            opt(
                Some("--seed"),
                None,
                Some("N"),
                "Random seed for training",
                &[],
            ),
        ],
        examples: &["panini train --profile self corpus.md"],
    },
    CommandSpec {
        name: "dict-build",
        about: "Compile SudachiDict CSV into binary dictionary",
        usage: "panini dict-build <SUDACHI_CSV...> <OUTPUT_DICT> [--matrix MATRIX_DEF]",
        args: &[
            arg(
                "sudachi_csv",
                "SUDACHI_CSV",
                true,
                true,
                "Input SudachiDict CSV files",
            ),
            arg(
                "output_dict",
                "OUTPUT_DICT",
                true,
                false,
                "Output binary dictionary path",
            ),
        ],
        options: &[opt(
            Some("--matrix"),
            Some("-m"),
            Some("MATRIX_DEF"),
            "Path to matrix.def file",
            &[],
        )],
        examples: &["panini dict-build small_lex.csv dict.bin"],
    },
    CommandSpec {
        name: "typo-build",
        about: "Build an offline typo model",
        usage: "panini typo-build --lang <LANG> --date <YYYY-MM-DD> --current <FILE> --history <FILE> --gold <FILE> --output <MODEL> [OPTIONS]",
        args: &[],
        options: &[
            req_opt("--lang", "LANG", "Target language", &["ja", "en"]),
            req_opt(
                "--date",
                "YYYY-MM-DD",
                "Build date in YYYY-MM-DD format",
                &[],
            ),
            req_opt("--current", "FILE", "Current revision NDJSON file", &[]),
            req_opt("--history", "FILE", "History revision NDJSON file", &[]),
            req_opt("--gold", "FILE", "Gold evaluation NDJSON file", &[]),
            req_opt("--output", "MODEL", "Output typo model path", &[]),
            opt(
                Some("--readings"),
                None,
                Some("FILE"),
                "Optional readings file",
                &[],
            ),
            opt(Some("--limit"), None, Some("N"), "Candidate limit", &[]),
            opt(Some("--margin"), None, Some("N"), "Scoring margin", &[]),
        ],
        examples: &[
            "panini typo-build --lang ja --date 2026-01-01 --current cur.ndjson --history hist.ndjson --gold gold.ndjson --output ja.model",
        ],
    },
    CommandSpec {
        name: "typo-evaluate",
        about: "Evaluate a typo model against gold data",
        usage: "panini typo-evaluate <MODEL> <GOLD>",
        args: &[
            arg("model", "MODEL", true, false, "Path to typo model file"),
            arg("gold", "GOLD", true, false, "Path to gold NDJSON file"),
        ],
        options: &[],
        examples: &["panini typo-evaluate ja.model gold.ndjson"],
    },
    CommandSpec {
        name: "explain",
        about: "Explain a diagnostic code",
        usage: "panini explain <CODE>",
        args: &[arg(
            "code",
            "CODE",
            true,
            false,
            "Diagnostic code to explain",
        )],
        options: &[],
        examples: &["panini explain P02001"],
    },
    CommandSpec {
        name: "lsp",
        about: "Start the Language Server Protocol server",
        usage: "panini lsp [OPTIONS]",
        args: &[],
        options: &[
            opt(
                Some("--dict"),
                None,
                Some("DICT_BIN"),
                "Path to compiled Sudachi system dictionary",
                &[],
            ),
            opt(
                Some("--verify-dict"),
                None,
                None,
                "Verify dictionary integrity before use",
                &[],
            ),
            opt(
                Some("--rules"),
                None,
                Some("PRH_YML"),
                "Path to prh YAML rules file",
                &[],
            ),
            opt(
                Some("--variant"),
                None,
                Some("TAG"),
                "Enable a prh variant tag",
                &[],
            ),
        ],
        examples: &["panini lsp --rules prh.yml"],
    },
    CommandSpec {
        name: "help",
        about: "Show human-readable or AI-structured help",
        usage: "panini help [<SUBCOMMAND>...] [--human | --ai]",
        args: &[arg(
            "subcommand",
            "SUBCOMMAND",
            false,
            true,
            "Target subcommand path (e.g. `lint` or `dict-build`)",
        )],
        options: &[
            opt(
                Some("--human"),
                None,
                None,
                "Output human-readable help text (default)",
                &[],
            ),
            opt(
                Some("--ai"),
                None,
                None,
                "Output machine-readable JSON for AI agents",
                &[],
            ),
            opt(Some("--help"), Some("-h"), None, "Print help", &[]),
        ],
        examples: &["panini help", "panini help --ai", "panini help lint --ai"],
    },
];

pub fn cmd_help(rest: &[String]) {
    if rest.iter().any(|arg| arg == "--help" || arg == "-h") {
        print_help_self();
        return;
    }

    let parsed = match parse_help_args(rest) {
        Ok(args) => args,
        Err(msg) => {
            eprintln!("{msg}");
            process::exit(2);
        }
    };

    let target = match resolve_command(&parsed.subcommands) {
        Ok(spec) => spec,
        Err(msg) => {
            eprintln!("{msg}");
            process::exit(2);
        }
    };

    match parsed.mode {
        HelpOutputMode::Human => match target {
            None => print_root_human_help(),
            Some(spec) if spec.name == "help" => print_help_self(),
            Some(spec) => print_subcommand_human_help(spec),
        },
        HelpOutputMode::Ai => {
            let doc = match target {
                None => ROOT_SPEC.to_ai_document(
                    &["panini"],
                    SUBCOMMANDS
                        .iter()
                        .map(|s| HelpAiSubcommand {
                            name: s.name.to_string(),
                            about: Some(s.about.to_string()),
                        })
                        .collect(),
                ),
                Some(spec) => spec.to_ai_document(&["panini", spec.name], Vec::new()),
            };
            let json = serde_json::to_string_pretty(&doc).expect("serialize help json");
            println!("{json}");
        }
    }
}

pub fn parse_help_args(rest: &[String]) -> Result<HelpArgs, String> {
    let mut subcommands = Vec::new();
    let mut seen_human = false;
    let mut seen_ai = false;

    for arg in rest {
        match arg.as_str() {
            "--human" => seen_human = true,
            "--ai" => seen_ai = true,
            other if other.starts_with('-') => {
                return Err(format!("Unknown option for help: {other}"));
            }
            other => subcommands.push(other.to_string()),
        }
    }

    if seen_human && seen_ai {
        return Err("Cannot specify both --human and --ai".to_string());
    }

    let mode = if seen_ai {
        HelpOutputMode::Ai
    } else {
        HelpOutputMode::Human
    };

    Ok(HelpArgs { subcommands, mode })
}

fn resolve_command(subcommands: &[String]) -> Result<Option<&'static CommandSpec>, String> {
    match subcommands {
        [] => Ok(None),
        [first] => SUBCOMMANDS
            .iter()
            .find(|spec| spec.name == first)
            .map(Some)
            .ok_or_else(|| format!("Unknown subcommand: {first}")),
        [first, second, ..] => {
            if SUBCOMMANDS.iter().any(|spec| spec.name == first) {
                Err(format!("Unknown subcommand: {first} {second}"))
            } else {
                Err(format!("Unknown subcommand: {first}"))
            }
        }
    }
}

pub fn print_root_human_help() {
    println!("panini - {}", ROOT_SPEC.about);
    println!();
    println!("Usage:");
    println!("  {}", ROOT_SPEC.usage);
    println!();
    println!("Subcommands:");
    for spec in SUBCOMMANDS {
        println!("  {:<14} {}", spec.name, spec.about);
    }
    println!();
    println!("AI Help:");
    println!(
        "  panini help [<SUBCOMMAND>...] --ai    Output machine-readable JSON help for AI agents"
    );
}

fn print_help_self() {
    println!("Show human-readable or AI-structured help for panini commands");
    println!();
    println!("Usage:");
    println!("  panini help [<SUBCOMMAND>...] [--human | --ai]");
    println!();
    println!("Arguments:");
    println!("  [SUBCOMMAND]...  Target subcommand path (e.g. `lint` or `dict-build`)");
    println!();
    println!("Options:");
    println!("      --human      Output human-readable help text (default)");
    println!("      --ai         Output machine-readable JSON for AI agents");
    println!("  -h, --help       Print help");
}

fn print_subcommand_human_help(spec: &CommandSpec) {
    println!("panini {} - {}", spec.name, spec.about);
    println!();
    println!("Usage:");
    println!("  {}", spec.usage);

    if !spec.args.is_empty() {
        println!();
        println!("Arguments:");
        for a in spec.args {
            let label = match (a.value_name, a.required, a.multiple) {
                (Some(v), true, true) => format!("<{v}...>"),
                (Some(v), true, false) => format!("<{v}>"),
                (Some(v), false, true) => format!("[{v}]..."),
                (Some(v), false, false) => format!("[{v}]"),
                (None, _, _) => a.name.to_string(),
            };
            println!("  {:<16} {}", label, a.help);
        }
    }

    if !spec.options.is_empty() {
        println!();
        println!("Options:");
        for o in spec.options {
            let flag = match (o.short, o.long, o.value_name) {
                (Some(s), Some(l), Some(v)) => format!("{s}, {l} <{v}>"),
                (Some(s), Some(l), None) => format!("{s}, {l}"),
                (None, Some(l), Some(v)) if l.ends_with('=') => format!("{l}<{v}>"),
                (None, Some(l), Some(v)) => format!("{l} <{v}>"),
                (None, Some(l), None) => l.to_string(),
                (Some(s), None, Some(v)) => format!("{s} <{v}>"),
                (Some(s), None, None) => s.to_string(),
                (None, None, _) => String::new(),
            };
            println!("  {:<24} {}", flag, o.help);
        }
    }

    if !spec.examples.is_empty() {
        println!();
        println!("Examples:");
        for ex in spec.examples {
            println!("  {ex}");
        }
    }
}
