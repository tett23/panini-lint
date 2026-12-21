mod help;
mod ja_usage_config;
mod lsp;
mod pipeline;
mod typo_data;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread;

use poc_core::diag::{diag_to_json, explain_builtin};
use poc_core::hash::{hex_digest, sha256};
use poc_core::ir::{DocumentIr, LangCode, PosCategory, SpanKind};
use poc_core::trace::DocumentTrace;
use poc_core::typo::{JaAlnumSpace, TYPO_CODE, TypoModel};
use poc_ja::sys_dict::{CompiledSystemDict, compile_sudachi_csv_with_matrix};
use poc_ja::{JaDictionaryStack, JaModelWeights};
use poc_jbo::LojbanGrammarProfile;
use poc_markup::InputFormat;
use poc_viz::{
    DepFilter, VizLojbanOptions, format_bridi_table, format_deps_json_filtered,
    format_deps_mermaid_filtered, format_deps_tree_filtered, format_gau_melbi, format_mermaid,
    format_mirror_report, format_spans_tree,
};
use std::io::{BufRead, IsTerminal, Read};

use crate::lsp::{LspState, run_stdio_lsp};
use crate::pipeline::{
    AnalysisConfig, FullAnalysis, analyze_document_traced, analyze_document_with_lazy_dict,
    apply_analysis_fixes, load_prh_engines, train_or_load_cached,
};

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        help::print_root_human_help();
        return;
    }

    let sub = args[1].as_str();
    match sub {
        "--help" | "-h" => print_usage(),
        "lint"
            if args
                .get(2)
                .is_some_and(|arg| arg == "--help" || arg == "-h") =>
        {
            print_usage()
        }
        "help" => help::cmd_help(&args[2..]),
        "explain" => cmd_explain(&args[2..]),
        "dict-build" => cmd_dict_build(&args[2..]),
        "lsp" => cmd_lsp(&args[2..]),
        "train" => cmd_train(&args[2..]),
        "typo-build" => typo_command(typo_data::build_command(&args[2..])),
        "typo-evaluate" => typo_command(typo_data::evaluate_command(&args[2..])),
        "lint" | "viz" | "mirror" | "deps" => cmd_analyze(sub, &args[2..]),
        _ => {
            eprintln!("Unknown command: {}", sub);
            print_usage();
            process::exit(2);
        }
    }
}

fn typo_command(result: Result<(), String>) {
    if let Err(message) = result {
        eprintln!("{message}");
        process::exit(2);
    }
}

fn print_usage() {
    eprintln!(
        "panini (PoC for panini-lint) usage:\n  \
        panini lint [<FILE...|->] [--stdin-filename PATH] [--lang ja|en|zh|ko|jbo] [--dict DICT_BIN] [--verify-dict] [--rules PRH_YML] [--variant TAG] [--grammar PEG_FILE] [--fix] [--in-place|-i] [--jobs N|-j N] [--emit-ir] [--json] [--profile self|neutral|fiction|horror|<id>] [--style-profile TOML|--config TOML] [--emet EMET_FILE] [--disable CODES] [--cache-dir DIR] [--wasi-plugin NAME=WASM] [--pipe-plugin NAME=CMD] [--plugin-data NAME=TSV] [--plugin-sha256 NAME=HEX] [--no-notices] [--silence-info] [--typo-model FILE]... [--ja-alnum-space require|forbid|ignore]\n  \
        panini viz [<FILE...|->] [--stdin-filename PATH] [--lang ...] [--dict DICT_BIN] [--mode brackets|bridi|spans|deps|deps-mermaid|deps-json|mermaid] [--sentence SPEC|-s SPEC] [--paragraph SPEC|-p SPEC] [--span SPEC] [--line SPEC|-l SPEC] [--match TEXT|-m TEXT] [--text STR|-t STR] [--show-selmaho] [--show-bripau] [--hide-elided]\n  \
        panini deps [<FILE...|->] [--stdin-filename PATH] [--format text|mermaid|json] [--json] [--sentence SPEC|-s SPEC] [--paragraph SPEC|-p SPEC] [--span SPEC] [--line SPEC|-l SPEC] [--match TEXT|-m TEXT] [--text STR|-t STR] [--lang ...] [--dict DICT_BIN] [--verify-dict] [--jobs N|-j N]\n  \
        panini mirror [<FILE...|->] [--stdin-filename PATH] [--dict DICT_BIN] [--jobs N|-j N] [--wasi-plugin NAME=WASM] [--pipe-plugin NAME=CMD] [--plugin-data NAME=TSV]\n  \
        panini train <FILE...> [--dict DICT_BIN] [--profile self|<id>] [--cache-dir DIR] [--seed N]\n  \
        panini dict-build <SUDACHI_CSV...> <OUTPUT_DICT> [--matrix MATRIX_DEF]\n  \
        panini typo-build --lang ja|en --date YYYY-MM-DD --current FILE --history FILE --gold FILE --output MODEL [--readings FILE] [--limit N] [--margin N]\n  \
        panini typo-evaluate <MODEL> <GOLD>\n  \
        --typo-model <FILE>  Load an offline typo model for its language. Repeat for additional languages.\n  \
        --ja-alnum-space <MODE>  Require, forbid, or ignore spaces at Japanese-alphanumeric boundaries (default: ignore).\n  \
        --trace         Write how each diagnostic was decided, as JSONL, to stdout instead of the usual diagnostics.\n  \
        --trace=<FILE>  Write the same JSONL to FILE. Output on stdout is unchanged.\n  \
        panini explain <CODE>\n  \
        panini lsp [--dict DICT_BIN] [--verify-dict] [--rules PRH_YML] [--variant TAG]"
    );
}

fn cmd_dict_build(rest: &[String]) {
    let mut positional: Vec<String> = Vec::new();
    let mut matrix_path: Option<PathBuf> = None;
    let mut i = 0usize;
    while i < rest.len() {
        match rest[i].as_str() {
            "--matrix" | "-m" if i + 1 < rest.len() => {
                matrix_path = Some(PathBuf::from(&rest[i + 1]));
                i += 2;
            }
            other if !other.starts_with('-') || other == "-" => {
                positional.push(other.to_string());
                i += 1;
            }
            other => {
                eprintln!("Unknown option for dict-build: {}", other);
                process::exit(2);
            }
        }
    }
    if positional.len() < 2 {
        eprintln!(
            "error [P03101]: 起きたこと: dict-build の引数が不足しています / 原因: 入力 SudachiDict CSV と出力ファイルパスが指定されていません / 対処方法: `panini dict-build <SUDACHI_CSV...> <OUTPUT_DICT> [--matrix MATRIX_DEF]` の形式で実行してください"
        );
        process::exit(2);
    }
    let out_path_str = positional.pop().unwrap();
    let out_path = Path::new(&out_path_str);
    let mut csv_all = String::new();
    for csv_path in &positional {
        let part = match fs::read_to_string(csv_path) {
            Ok(s) => s,
            Err(e) => {
                eprintln!(
                    "error [P03101]: 起きたこと: CSV ファイル `{}` を読み込めませんでした / 原因: {} / 対処方法: 入力ファイルのパスと読み取り権限・文字コード (UTF-8) を確認してください",
                    csv_path, e
                );
                process::exit(1);
            }
        };
        if !csv_all.is_empty() && !csv_all.ends_with('\n') {
            csv_all.push('\n');
        }
        csv_all.push_str(&part);
    }
    let matrix_text = matrix_path.as_ref().map(|mp| {
        fs::read_to_string(mp).unwrap_or_else(|e| {
            eprintln!(
                "error [P03101]: 起きたこと: 連接コスト表 `{}` を読み込めませんでした / 原因: {} / 対処方法: matrix.def ファイルのパスと読み取り権限を確認してください",
                mp.display(),
                e
            );
            process::exit(1);
        })
    });
    let bin = match compile_sudachi_csv_with_matrix(&csv_all, matrix_text.as_deref()) {
        Ok(b) => b,
        Err(e) => {
            eprintln!(
                "error [P03101]: 起きたこと: 辞書 `{}` のコンパイルに失敗しました / 原因: {} / 対処方法: SudachiDict 互換 CSV 形式であるか確認してください",
                positional[0], e
            );
            process::exit(1);
        }
    };
    let parsed = CompiledSystemDict::from_bytes(bin.clone()).expect("compiled valid PANDAT04");
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = fs::create_dir_all(parent);
        }
    }
    if let Err(e) = fs::write(out_path, &bin) {
        eprintln!(
            "error [P03101]: 起きたこと: バイナリ辞書 `{}` を書き込めませんでした / 原因: {} / 対処方法: 出力先ディレクトリの権限や空き容量を確認してください",
            out_path.display(),
            e
        );
        process::exit(1);
    }
    println!(
        "built {} entries={} bytes={} sha256={}",
        out_path.display(),
        parsed.entry_count(),
        bin.len(),
        parsed.dict_hash()
    );
}

fn load_system_dictionary(
    explicit: Option<&Path>,
    verify: bool,
) -> Result<JaDictionaryStack, String> {
    let mut stack = JaDictionaryStack::standard_minimal();
    let candidate = if let Some(p) = explicit {
        Some((p.to_path_buf(), true))
    } else if let Some(env_p) = env::var_os("PANINI_DICT").filter(|v| !v.is_empty()) {
        Some((PathBuf::from(env_p), true))
    } else {
        let mut defaults = Vec::new();
        if let Ok(exe) = env::current_exe() {
            if let Some(bin_dir) = exe.parent() {
                defaults.push(bin_dir.join("../share/panini/sudachi_small.panini.dict"));
            }
        }
        if let Some(home) = env::var_os("HOME") {
            defaults
                .push(PathBuf::from(home).join(".local/share/panini/sudachi_small.panini.dict"));
        }
        defaults
            .into_iter()
            .find(|p| p.exists())
            .map(|p| (p, false))
    };

    if let Some((path, strict)) = candidate {
        match fs::read(&path)
            .map_err(|e| format!("辞書ファイルの読み込みに失敗 ({}): {}", path.display(), e))
            .and_then(|bytes| {
                let compiled = CompiledSystemDict::from_bytes(bytes)
                    .map_err(|e| format!("辞書形式が不正です ({}): {}", path.display(), e))?;
                if verify && !compiled.verify_checksum() {
                    return Err(format!(
                        "辞書の SHA-256 チェックサムが一致しません ({})",
                        path.display()
                    ));
                }
                Ok(compiled)
            }) {
            Ok(compiled) => {
                stack = stack.with_compiled_system(Arc::new(compiled));
            }
            Err(reason) => {
                if strict {
                    return Err(format!(
                        "error [P03101]: 起きたこと: システム辞書 `{}` を読み込めませんでした / 原因: {} / 対処方法: `panini dict-build` で生成した正しい `.panini.dict` ファイルのパスを指定してください",
                        path.display(),
                        reason
                    ));
                }
            }
        }
    }
    Ok(stack)
}

struct LazySystemDict {
    explicit_path: Option<PathBuf>,
    verify: bool,
    vocab_lock: Vec<String>,
    cell: OnceLock<Result<JaDictionaryStack, String>>,
}

impl LazySystemDict {
    fn new(explicit_path: Option<PathBuf>, verify: bool, vocab_lock: Vec<String>) -> Self {
        Self {
            explicit_path,
            verify,
            vocab_lock,
            cell: OnceLock::new(),
        }
    }

    fn get(&self) -> Result<&JaDictionaryStack, String> {
        self.cell
            .get_or_init(|| {
                let mut dict = load_system_dictionary(self.explicit_path.as_deref(), self.verify)?;
                for w in &self.vocab_lock {
                    dict.add_vocab_lock(w);
                    dict.add_user_word(w, PosCategory::NounProper, w);
                }
                Ok(dict)
            })
            .as_ref()
            .map_err(|e| e.clone())
    }
}

fn cmd_explain(rest: &[String]) {
    let Some(code) = rest.first() else {
        eprintln!("Usage: poc-cli explain <CODE>");
        process::exit(2);
    };
    if let Some((cat, desc)) = explain_builtin(code) {
        println!("{} [{}]\n{}", code, cat, desc);
    } else if code.contains('/') {
        println!(
            "{} [Plugin Diagnostic]\nこのコードは外部プラグインが生成した診断です (プラグイン実行時に panini_describe の説明が返る場合はそれを表示します)。",
            code
        );
    } else {
        eprintln!("Unknown diagnostic code: {}", code);
        process::exit(1);
    }
}

fn cmd_lsp(rest: &[String]) {
    let mut prh_paths = Vec::new();
    let mut variants = Vec::new();
    let mut dict_path: Option<PathBuf> = None;
    let mut verify_dict = false;
    let mut i = 0usize;
    while i < rest.len() {
        match rest[i].as_str() {
            "--dict" if i + 1 < rest.len() => {
                dict_path = Some(PathBuf::from(&rest[i + 1]));
                i += 2;
            }
            "--verify-dict" => {
                verify_dict = true;
                i += 1;
            }
            "--rules" if i + 1 < rest.len() => {
                prh_paths.push(PathBuf::from(&rest[i + 1]));
                i += 2;
            }
            "--variant" if i + 1 < rest.len() => {
                variants.push(rest[i + 1].clone());
                i += 2;
            }
            other => {
                eprintln!("Unknown lsp option: {}", other);
                process::exit(2);
            }
        }
    }
    let mut cfg = AnalysisConfig::default();
    cfg.prh_variants = variants;
    match load_prh_engines(&prh_paths) {
        Ok(engine) => cfg.prh_engine = engine,
        Err(err) => {
            eprintln!("error [{}]: {}", err.code, err.message);
            process::exit(1);
        }
    }
    let dict = match load_system_dictionary(dict_path.as_deref(), verify_dict) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{}", e);
            process::exit(1);
        }
    };
    let model = JaModelWeights::neutral_base();
    let mut state = LspState::new(cfg, dict, model);
    if let Err(e) = run_stdio_lsp(&mut state) {
        eprintln!("LSP error: {}", e);
        process::exit(1);
    }
}

fn cmd_train(rest: &[String]) {
    let mut files = Vec::new();
    let mut profile = "self".to_string();
    let mut cache_dir = PathBuf::from(".panini/cache");
    let mut seed = 42u64;
    let mut dict_path: Option<PathBuf> = None;
    let mut i = 0usize;
    while i < rest.len() {
        match rest[i].as_str() {
            "--dict" if i + 1 < rest.len() => {
                dict_path = Some(PathBuf::from(&rest[i + 1]));
                i += 2;
            }
            "--profile" if i + 1 < rest.len() => {
                profile = rest[i + 1].clone();
                i += 2;
            }
            "--cache-dir" if i + 1 < rest.len() => {
                cache_dir = PathBuf::from(&rest[i + 1]);
                i += 2;
            }
            "--seed" if i + 1 < rest.len() => {
                seed = rest[i + 1].parse().unwrap_or(42);
                i += 2;
            }
            other => {
                files.push(other.to_string());
                i += 1;
            }
        }
    }

    if files.is_empty() {
        eprintln!("No corpus files supplied.");
        process::exit(2);
    }

    let mut corpus = Vec::new();
    for path in files {
        let body = fs::read_to_string(&path).expect("read corpus file");
        let fmt = InputFormat::from_path(&path);
        corpus.push((path, body, fmt));
    }

    let dict = match load_system_dictionary(dict_path.as_deref(), false) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{}", e);
            process::exit(1);
        }
    };
    let (model, cache_hit) =
        train_or_load_cached(&cache_dir, &profile, seed, &corpus, &dict).expect("train cache");
    println!(
        "profile={} cache_hit={} tokens={} model_hash={}",
        model.profile_id,
        cache_hit,
        model.training_token_count,
        model.model_hash()
    );
}

#[derive(Clone)]
enum InputSource {
    File(String),
    Inline(String),
    /// `name` is the `--stdin-filename` value, or `None` for `<stdin>`.
    Stdin {
        name: Option<String>,
    },
}

impl InputSource {
    fn label(&self) -> &str {
        match self {
            Self::File(p) => p.as_str(),
            Self::Inline(_) => "<text>",
            Self::Stdin { name } => name.as_deref().unwrap_or("<stdin>"),
        }
    }
}

#[derive(Default)]
struct DepSelectionArgs {
    sentence_ids: Vec<u32>,
    span_ids: Vec<u32>,
    paragraph_ids: Vec<u32>,
    line_ids: Vec<u32>,
    match_queries: Vec<String>,
}

fn parse_range_u32(a: &str, b: &str, flag: &str, item: &str) -> Result<(u32, u32), String> {
    let parse_side = |s: &str, role: &str| {
        s.trim().parse::<u32>().map_err(|_| {
            format!(
                "error [P01002]: 起きたこと: `{}` の範囲指定 `{}` が不正です / 原因: {}が非負整数ではありません / 対処方法: `0-2` や `0..=2` の形式で非負整数を指定してください",
                flag, item, role
            )
        })
    };
    Ok((parse_side(a, "開始位置")?, parse_side(b, "終了位置")?))
}

fn parse_id_spec(spec: &str, flag: &str) -> Result<Vec<u32>, String> {
    let mut out = Vec::new();
    for part in spec.split(',') {
        let item = part.trim();
        if item.is_empty() {
            return Err(format!(
                "error [P01002]: 起きたこと: `{}` の指定 `{}` を解釈できませんでした / 原因: 空の項目が含まれています / 対処方法: `0`、`0,2`、`1-3`、`1..=3` の形式で整数または範囲を指定してください",
                flag, spec
            ));
        }
        if let Some((a, b)) = item.split_once("..=").or_else(|| item.split_once('-')) {
            let (start, end) = parse_range_u32(a, b, flag, item)?;
            if start > end {
                return Err(format!(
                    "error [P01002]: 起きたこと: `{}` の範囲指定 `{}` が逆転しています / 原因: 開始値 ({}) が終了値 ({}) より大きいです / 対処方法: 開始値 <= 終了値 の順で指定してください",
                    flag, item, start, end
                ));
            }
            out.extend(start..=end);
        } else if let Some((a, b)) = item.split_once("..") {
            let (start, end) = parse_range_u32(a, b, flag, item)?;
            if start >= end {
                return Err(format!(
                    "error [P01002]: 起きたこと: `{}` の範囲指定 `{}` が空または逆転しています / 原因: 半開区間 `{}..{}` に対象が含まれません / 対処方法: 開始値 < 終了値、または包含範囲 `a-b` / `a..=b` を指定してください",
                    flag, item, start, end
                ));
            }
            out.extend(start..end);
        } else {
            let id = item.parse::<u32>().map_err(|_| {
                format!(
                    "error [P01002]: 起きたこと: `{}` の値 `{}` を解釈できませんでした / 原因: 非負整数または範囲ではありません / 対処方法: `0`、`0,2`、`1-3` などを指定してください",
                    flag, item
                )
            })?;
            out.push(id);
        }
    }
    Ok(out)
}

fn has_blank_line(gap: &str) -> bool {
    let mut lines = gap.split('\n');
    let _first = lines.next();
    let rest: Vec<&str> = lines.collect();
    rest.len() >= 2 && rest[..rest.len() - 1].iter().any(|l| l.trim().is_empty())
}

fn paragraph_byte_ranges(ir: &DocumentIr, text: &str) -> Vec<(u32, u32)> {
    let mut ranges: Vec<(u32, u32)> = Vec::new();
    let mut prev_end: Option<usize> = None;
    for span in &ir.spans {
        let is_body = matches!(
            span.kind,
            SpanKind::Paragraph | SpanKind::Dialogue | SpanKind::Quote | SpanKind::Note
        );
        if !is_body {
            if matches!(
                span.kind,
                SpanKind::Heading | SpanKind::CodeBlock | SpanKind::Frontmatter
            ) {
                prev_end = None;
            }
            continue;
        }
        let s = (span.source_range.start as usize).min(text.len());
        let e = (span.source_range.end as usize).min(text.len());
        if s >= e {
            continue;
        }
        let merge_with_prev = prev_end.is_some_and(|pe| s >= pe && !has_blank_line(&text[pe..s]));
        if merge_with_prev {
            if let Some(last) = ranges.last_mut() {
                last.1 = last.1.max(e as u32);
            }
        } else {
            ranges.push((s as u32, e as u32));
        }
        prev_end = Some(e);
    }
    ranges
}

fn line_byte_ranges(text: &str, line_ids: &[u32]) -> Vec<(u32, u32)> {
    let mut ranges = Vec::new();
    let mut offset = 0usize;
    for (idx, chunk) in text.split_inclusive('\n').enumerate() {
        let line_no = (idx + 1) as u32;
        let len = chunk.len();
        if line_ids.contains(&line_no) {
            ranges.push((offset as u32, (offset + len) as u32));
        }
        offset += len;
    }
    ranges
}

fn build_dep_filter(sel: &DepSelectionArgs, ir: &DocumentIr, text: &str) -> DepFilter {
    let mut range_groups = Vec::new();
    if !sel.paragraph_ids.is_empty() {
        let paras = paragraph_byte_ranges(ir, text);
        let selected: Vec<(u32, u32)> = sel
            .paragraph_ids
            .iter()
            .filter_map(|&idx| paras.get(idx as usize).copied())
            .collect();
        range_groups.push(selected);
    }
    if !sel.line_ids.is_empty() {
        range_groups.push(line_byte_ranges(text, &sel.line_ids));
    }
    DepFilter {
        sentence_ids: sel.sentence_ids.clone(),
        span_ids: sel.span_ids.clone(),
        range_groups,
        text_queries: sel.match_queries.clone(),
    }
}

/// The reason to reject how stdin was requested, decided without reading stdin.
fn stdin_usage_error(
    inputs: &[InputSource],
    in_place: bool,
    stdin_filename: Option<&str>,
) -> Option<&'static str> {
    let stdin_count = inputs
        .iter()
        .filter(|input| matches!(input, InputSource::Stdin { .. }))
        .count();
    if stdin_count > 1 {
        Some("`-` (stdin) can be given only once")
    } else if stdin_count == 1 && in_place {
        Some("--in-place cannot be used with stdin; omit -i to print the fixed text")
    } else if stdin_count == 0 && stdin_filename.is_some() {
        Some("--stdin-filename needs a stdin input (`-` or a pipe)")
    } else if stdin_filename == Some("") {
        Some("--stdin-filename needs a path: --stdin-filename <PATH>")
    } else {
        None
    }
}

/// Whether stdin ends without a single byte. Peeks, so the bytes stay readable;
/// a read error is left for the actual read to report.
fn stdin_is_empty() -> bool {
    std::io::stdin()
        .lock()
        .fill_buf()
        .is_ok_and(|bytes| bytes.is_empty())
}

fn cmd_analyze(sub: &str, rest: &[String]) {
    let mut inputs: Vec<InputSource> = Vec::new();
    let mut cfg = AnalysisConfig::default();
    let mut do_fix = false;
    let mut in_place = false;
    let mut emit_ir = false;
    let mut json_out = false;
    let mut deps_format = "text".to_string();
    let mut dep_sel = DepSelectionArgs::default();
    let mut viz_mode = "spans".to_string();
    let mut jbo_viz = VizLojbanOptions::default();
    let mut profile = "neutral".to_string();
    let mut corpus_for_profile: Vec<String> = Vec::new();
    let mut cache_dir = PathBuf::from(".panini/cache");
    let mut vocab_lock: Vec<String> = Vec::new();
    let mut prh_paths: Vec<PathBuf> = Vec::new();
    let mut dict_path: Option<PathBuf> = None;
    let mut verify_dict = false;
    let mut requested_jobs: Option<usize> = None;
    let mut trace_stdout = false;
    let mut trace_path: Option<String> = None;
    let mut stdin_filename: Option<String> = None;
    let mut lang_given = false;

    let mut i = 0usize;
    while i < rest.len() {
        match rest[i].as_str() {
            "--dict" if i + 1 < rest.len() => {
                dict_path = Some(PathBuf::from(&rest[i + 1]));
                i += 2;
            }
            "--verify-dict" => {
                verify_dict = true;
                i += 1;
            }
            "--trace" if sub == "lint" => {
                trace_stdout = true;
                i += 1;
            }
            other if sub == "lint" && other.starts_with("--trace=") => {
                trace_path = Some(other["--trace=".len()..].to_string());
                i += 1;
            }
            "--typo-model" if sub == "lint" && i + 1 < rest.len() => {
                let path = &rest[i + 1];
                let (model, sha) = fs::read_to_string(path)
                    .map_err(|error| error.to_string())
                    .and_then(|source| {
                        let sha = hex_digest(&sha256(source.as_bytes()));
                        TypoModel::parse(&source).map(|model| (model, sha))
                    })
                    .unwrap_or_else(|reason| {
                        eprintln!("Invalid typo model {path}: {reason}");
                        process::exit(2);
                    });
                if cfg
                    .typo_models
                    .iter()
                    .any(|existing| existing.language() == model.language())
                {
                    eprintln!(
                        "Duplicate typo model language: {}",
                        model.language().as_str()
                    );
                    process::exit(2);
                }
                cfg.typo_models.push(Arc::new(model));
                cfg.typo_model_sha256.push(sha);
                i += 2;
            }
            "--ja-alnum-space" if sub == "lint" && i + 1 < rest.len() => {
                cfg.ja_alnum_space = JaAlnumSpace::parse(&rest[i + 1]).unwrap_or_else(|| {
                    eprintln!("--ja-alnum-space expects require, forbid, or ignore");
                    process::exit(2);
                });
                i += 2;
            }
            "--jobs" | "-j" if i + 1 < rest.len() => {
                requested_jobs = rest[i + 1].parse::<usize>().ok().filter(|&n| n > 0);
                i += 2;
            }
            "--in-place" | "-i" => {
                in_place = true;
                i += 1;
            }
            "--rules" if i + 1 < rest.len() => {
                prh_paths.push(PathBuf::from(&rest[i + 1]));
                i += 2;
            }
            "--variant" if i + 1 < rest.len() => {
                cfg.prh_variants.push(rest[i + 1].clone());
                i += 2;
            }
            "--lang" if i + 1 < rest.len() => {
                cfg.default_lang = match rest[i + 1].as_str() {
                    "ja" => LangCode::Ja,
                    "en" => LangCode::En,
                    "zh" => LangCode::Zh,
                    "ko" => LangCode::Ko,
                    "jbo" => LangCode::Jbo,
                    other => {
                        eprintln!(
                            "Unknown language for --lang: {other} (expected ja, en, zh, ko, or jbo)"
                        );
                        process::exit(2);
                    }
                };
                lang_given = true;
                i += 2;
            }
            "--jbo-grammar" if i + 1 < rest.len() => {
                cfg.jbo_profile = if rest[i + 1] == "cll" {
                    LojbanGrammarProfile::CllStrict
                } else {
                    LojbanGrammarProfile::ZantufaCompat
                };
                i += 2;
            }
            "--grammar" if i + 1 < rest.len() => {
                cfg.custom_peg_grammar = Some(PathBuf::from(&rest[i + 1]));
                i += 2;
            }
            "--profile" if i + 1 < rest.len() => {
                profile = rest[i + 1].clone();
                cfg.profile_name = profile.clone();
                i += 2;
            }
            "--style-profile" | "--config" if i + 1 < rest.len() => {
                cfg.style_profile_path = Some(PathBuf::from(&rest[i + 1]));
                i += 2;
            }
            "--emet" if i + 1 < rest.len() => {
                cfg.emet_paths.push(PathBuf::from(&rest[i + 1]));
                i += 2;
            }
            "--disable" if i + 1 < rest.len() => {
                for code in rest[i + 1].split(',') {
                    let trimmed = code.trim();
                    if !trimmed.is_empty() && !cfg.disabled_rules.iter().any(|c| c == trimmed) {
                        cfg.disabled_rules.push(trimmed.to_string());
                    }
                }
                i += 2;
            }
            "--corpus" if i + 1 < rest.len() => {
                corpus_for_profile.push(rest[i + 1].clone());
                i += 2;
            }
            "--cache-dir" if i + 1 < rest.len() => {
                cache_dir = PathBuf::from(&rest[i + 1]);
                i += 2;
            }
            "--vocab-lock" if i + 1 < rest.len() => {
                vocab_lock.push(rest[i + 1].clone());
                i += 2;
            }
            "--fix" => {
                do_fix = true;
                i += 1;
            }
            "--emit-ir" => {
                emit_ir = true;
                i += 1;
            }
            "--json" => {
                json_out = true;
                i += 1;
            }
            "--no-notices" => {
                cfg.silence_notices = true;
                i += 1;
            }
            "--silence-info" => {
                cfg.silence_info = true;
                i += 1;
            }
            "--mode" if i + 1 < rest.len() => {
                viz_mode = rest[i + 1].clone();
                i += 2;
            }
            "--format" | "-f" if i + 1 < rest.len() => {
                deps_format = rest[i + 1].clone();
                i += 2;
            }
            "--sentence" | "-s" if i + 1 < rest.len() => {
                match parse_id_spec(&rest[i + 1], "--sentence") {
                    Ok(ids) => dep_sel.sentence_ids.extend(ids),
                    Err(e) => {
                        eprintln!("{}", e);
                        process::exit(2);
                    }
                }
                i += 2;
            }
            "--paragraph" | "--para" | "-p" if i + 1 < rest.len() => {
                match parse_id_spec(&rest[i + 1], "--paragraph") {
                    Ok(ids) => dep_sel.paragraph_ids.extend(ids),
                    Err(e) => {
                        eprintln!("{}", e);
                        process::exit(2);
                    }
                }
                i += 2;
            }
            "--span" if i + 1 < rest.len() => {
                match parse_id_spec(&rest[i + 1], "--span") {
                    Ok(ids) => dep_sel.span_ids.extend(ids),
                    Err(e) => {
                        eprintln!("{}", e);
                        process::exit(2);
                    }
                }
                i += 2;
            }
            "--line" | "-l" if i + 1 < rest.len() => {
                match parse_id_spec(&rest[i + 1], "--line") {
                    Ok(ids) => dep_sel.line_ids.extend(ids),
                    Err(e) => {
                        eprintln!("{}", e);
                        process::exit(2);
                    }
                }
                i += 2;
            }
            "--match" | "--grep" | "-m" if i + 1 < rest.len() => {
                dep_sel.match_queries.push(rest[i + 1].clone());
                i += 2;
            }
            "--text" | "-t" if i + 1 < rest.len() => {
                inputs.push(InputSource::Inline(rest[i + 1].clone()));
                i += 2;
            }
            "--show-selmaho" => {
                jbo_viz.show_selmaho = true;
                i += 1;
            }
            "--show-bripau" => {
                jbo_viz.show_bripau = true;
                i += 1;
            }
            "--hide-elided" => {
                jbo_viz.show_elided = false;
                i += 1;
            }
            "--wasi-plugin" if i + 1 < rest.len() => {
                if let Some((n, p)) = rest[i + 1].split_once('=') {
                    cfg.wasi_plugins.push((n.to_string(), PathBuf::from(p)));
                }
                i += 2;
            }
            "--pipe-plugin" if i + 1 < rest.len() => {
                if let Some((n, c)) = rest[i + 1].split_once('=') {
                    cfg.pipe_plugins.push((n.to_string(), c.to_string()));
                }
                i += 2;
            }
            "--plugin-data" if i + 1 < rest.len() => {
                if let Some((n, p)) = rest[i + 1].split_once('=') {
                    let tsv = fs::read_to_string(p).expect("read plugin data tsv");
                    cfg.plugin_data.insert(n.to_string(), tsv);
                }
                i += 2;
            }
            "--plugin-sha256" if i + 1 < rest.len() => {
                if let Some((n, hex)) = rest[i + 1].split_once('=') {
                    cfg.plugin_sha256.insert(n.to_string(), hex.to_string());
                }
                i += 2;
            }
            "--stdin-filename" if i + 1 < rest.len() => {
                stdin_filename = Some(rest[i + 1].clone());
                i += 2;
            }
            "-" => {
                inputs.push(InputSource::Stdin { name: None });
                i += 1;
            }
            other if !other.starts_with('-') => {
                inputs.push(InputSource::File(other.to_string()));
                i += 1;
            }
            other => {
                eprintln!("Unknown option: {}", other);
                process::exit(2);
            }
        }
    }

    let implicit_stdin = inputs.is_empty() && !std::io::stdin().is_terminal();
    if implicit_stdin {
        inputs.push(InputSource::Stdin { name: None });
    }
    if let Some(reason) = stdin_usage_error(&inputs, in_place, stdin_filename.as_deref()) {
        eprintln!("{reason}");
        process::exit(2);
    }
    for input in &mut inputs {
        if let InputSource::Stdin { name } = input {
            *name = stdin_filename.take();
        }
    }

    let trace_conflict = match (&trace_path, trace_stdout) {
        (Some(path), _) if path.is_empty() => {
            Some("--trace= needs a file name: --trace=<FILE>".to_string())
        }
        (Some(_), true) => Some("--trace and --trace=<FILE> cannot be used together".to_string()),
        (None, true) if json_out || emit_ir || do_fix => Some(format!(
            "--trace cannot be used with {}; use --trace=<FILE> instead",
            [
                (json_out, "--json"),
                (emit_ir, "--emit-ir"),
                (do_fix, "--fix")
            ]
            .iter()
            .filter(|(on, _)| *on)
            .map(|(_, flag)| *flag)
            .collect::<Vec<_>>()
            .join(", ")
        )),
        _ => None,
    };
    if let Some(reason) = trace_conflict {
        eprintln!("{reason}");
        process::exit(2);
    }
    let mut trace_file = trace_path.as_ref().map(|path| {
        fs::File::create(path).unwrap_or_else(|e| {
            eprintln!("cannot open the trace file {path}: {e}");
            process::exit(2);
        })
    });
    let tracing = trace_stdout || trace_file.is_some();
    cfg.prh_paths = prh_paths.clone();

    if inputs.is_empty() {
        print_usage();
        process::exit(2);
    }
    if sub == "deps" {
        if json_out {
            deps_format = "json".to_string();
        }
        if !matches!(deps_format.as_str(), "text" | "mermaid" | "json") {
            eprintln!(
                "error [P01002]: 起きたこと: `panini deps` の出力形式 `{}` は未対応です / 原因: `--format` には `text`・`mermaid`・`json` のいずれかを指定する必要があります / 対処方法: `--format text`、`--format mermaid`、または `--format json` を指定してください",
                deps_format
            );
            process::exit(2);
        }
    }
    if implicit_stdin && stdin_is_empty() {
        print_usage();
        process::exit(2);
    }
    match load_prh_engines(&prh_paths) {
        Ok(engine) => cfg.prh_engine = engine,
        Err(err) => {
            eprintln!("error [{}]: {}", err.code, err.message);
            process::exit(1);
        }
    }

    let lazy_dict = LazySystemDict::new(dict_path.clone(), verify_dict, vocab_lock);
    if dict_path.is_some() || verify_dict {
        if let Err(e) = lazy_dict.get() {
            eprintln!("{}", e);
            process::exit(1);
        }
    }

    let model = if profile == "neutral" || corpus_for_profile.is_empty() {
        load_cached_by_prefix(&cache_dir, &profile).unwrap_or_else(JaModelWeights::neutral_base)
    } else {
        let dict = match lazy_dict.get() {
            Ok(d) => d,
            Err(e) => {
                eprintln!("{}", e);
                process::exit(1);
            }
        };
        let mut c_items = Vec::new();
        for cp in corpus_for_profile {
            let body = fs::read_to_string(&cp).expect("read corpus");
            c_items.push((cp.clone(), body, InputFormat::from_path(&cp)));
        }
        train_or_load_cached(&cache_dir, &profile, 42, &c_items, dict)
            .expect("load profile cache")
            .0
    };
    let model_hash = model.model_hash();

    let has_stdin = inputs
        .iter()
        .any(|inp| matches!(inp, InputSource::Stdin { .. }));
    let jobs = if has_stdin {
        1
    } else {
        requested_jobs
            .unwrap_or_else(|| {
                thread::available_parallelism()
                    .map(|n| n.get())
                    .unwrap_or(1)
            })
            .min(inputs.len())
            .max(1)
    };

    let mut slot_results: Vec<Option<Result<(String, FullAnalysis), String>>> =
        (0..inputs.len()).map(|_| None).collect();

    if jobs <= 1 || inputs.len() == 1 {
        for (idx, src) in inputs.iter().enumerate() {
            slot_results[idx] = Some(run_one_input(
                src,
                &lazy_dict,
                &model,
                &model_hash,
                &cfg,
                tracing,
            ));
        }
    } else {
        let next_idx = AtomicUsize::new(0);
        let result_mutexes: Vec<std::sync::Mutex<Option<Result<(String, FullAnalysis), String>>>> =
            (0..inputs.len())
                .map(|_| std::sync::Mutex::new(None))
                .collect();

        thread::scope(|s| {
            for _ in 0..jobs {
                s.spawn(|| {
                    loop {
                        let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                        if idx >= inputs.len() {
                            break;
                        }
                        let res = run_one_input(
                            &inputs[idx],
                            &lazy_dict,
                            &model,
                            &model_hash,
                            &cfg,
                            tracing,
                        );
                        *result_mutexes[idx].lock().unwrap() = Some(res);
                    }
                });
            }
        });

        for (idx, m) in result_mutexes.into_iter().enumerate() {
            slot_results[idx] = m.into_inner().unwrap();
        }
    }

    let mut has_error = false;
    let multi = inputs.len() > 1;
    let mut deps_json_docs: Vec<String> = Vec::new();

    for (idx, item) in slot_results.into_iter().enumerate() {
        let (text, analysis) = match item.expect("slot populated") {
            Ok(v) => v,
            Err(err_msg) => {
                eprintln!("{}", err_msg);
                has_error = true;
                continue;
            }
        };

        if sub == "lint" && !lang_given && lacks_japanese_script(&analysis.ir) {
            eprintln!(
                "note: {}: --lang を省いたので日本語 (ja) として検査しました。日本語の文書でなければ --lang を指定してください (例: --lang en)",
                analysis.ir.header.path
            );
        }

        let doc_trace = analysis.trace.as_ref().map(|trace| {
            DocumentTrace {
                ir: &analysis.ir,
                options: &trace.options,
                decisions: &trace.decisions,
                candidates: &trace.candidates,
            }
            .to_jsonl()
        });
        if let (Some(file), Some(records)) = (trace_file.as_mut(), &doc_trace) {
            use std::io::Write as _;
            if let Err(e) = file.write_all(records.as_bytes()) {
                eprintln!("cannot write the trace file: {e}");
                process::exit(1);
            }
        }

        if emit_ir {
            print!("{}", analysis.ir.to_jsonl());
            continue;
        }

        if sub == "deps" {
            let filter = build_dep_filter(&dep_sel, &analysis.ir, &text);
            match deps_format.as_str() {
                "json" => {
                    let doc_json = format_deps_json_filtered(&analysis.ir, &filter);
                    if multi {
                        deps_json_docs.push(doc_json);
                    } else {
                        print!("{}", doc_json);
                    }
                }
                "mermaid" => {
                    if multi {
                        println!("%% file: {}", inputs[idx].label());
                    }
                    print!("{}", format_deps_mermaid_filtered(&analysis.ir, &filter));
                }
                _ => {
                    if multi {
                        println!("=== {} ===", inputs[idx].label());
                    }
                    print!("{}", format_deps_tree_filtered(&analysis.ir, &filter));
                }
            }
            continue;
        }

        if sub == "viz" {
            let filter = build_dep_filter(&dep_sel, &analysis.ir, &text);
            match viz_mode.as_str() {
                "brackets" => println!("{}", format_gau_melbi(&analysis.ir, jbo_viz)),
                "bridi" => print!("{}", format_bridi_table(&analysis.bridi_frames)),
                "spans" => print!("{}", format_spans_tree(&analysis.ir)),
                "deps" => print!("{}", format_deps_tree_filtered(&analysis.ir, &filter)),
                "deps-mermaid" => print!("{}", format_deps_mermaid_filtered(&analysis.ir, &filter)),
                "deps-json" => print!("{}", format_deps_json_filtered(&analysis.ir, &filter)),
                "mermaid" => print!("{}", format_mermaid(&analysis.ir)),
                other => eprintln!("Unknown viz mode: {}", other),
            }
            continue;
        }

        if sub == "mirror" {
            if multi {
                println!("=== {} ===", inputs[idx].label());
            }
            println!("{}", format_mirror_report(&analysis.ja_stats));
            if !analysis.plugin_mirror_metrics.is_empty() {
                println!("--- プラグイン鏡指標 ---");
                for m in &analysis.plugin_mirror_metrics {
                    println!("{}.{}: {}", m.plugin, m.key, m.value);
                }
            }
            continue;
        }

        if do_fix {
            let report = apply_analysis_fixes(&text, &analysis);
            for diagnostic in analysis
                .diagnostics
                .iter()
                .filter(|d| d.code.as_str() == TYPO_CODE)
            {
                let location = analysis.line_index.line_col(&text, diagnostic.range.start);
                if json_out {
                    eprintln!(
                        "{}",
                        diag_to_json(diagnostic, location.line, location.col_utf8_chars)
                    );
                } else {
                    eprintln!(
                        "{}:{}:{}: {} [{}] {}",
                        diagnostic.path,
                        location.line,
                        location.col_utf8_chars,
                        diagnostic.severity.as_str(),
                        diagnostic.code.as_str(),
                        diagnostic.message,
                    );
                }
            }
            if in_place {
                if let InputSource::File(path) = &inputs[idx] {
                    if report.applied_count > 0 {
                        if let Err(e) = fs::write(path, &report.updated) {
                            eprintln!(
                                "error [P01001]: 起きたこと: `{}` へ書き込めませんでした / 原因: {} / 対処方法: ファイルの書き込み権限を確認してください",
                                path, e
                            );
                            has_error = true;
                        }
                    }
                }
                eprintln!(
                    "{}: applied={} skipped_conflicts={} skipped_transparent={}",
                    inputs[idx].label(),
                    report.applied_count,
                    report.skipped_conflicts,
                    report.skipped_transparent_boundary
                );
            } else {
                println!("{}", report.updated);
                eprintln!(
                    "applied={} skipped_conflicts={} skipped_transparent={}",
                    report.applied_count,
                    report.skipped_conflicts,
                    report.skipped_transparent_boundary
                );
            }
            continue;
        }

        if trace_stdout {
            print!("{}", doc_trace.as_deref().unwrap_or_default());
        }
        for d in &analysis.diagnostics {
            if d.severity.is_error() {
                has_error = true;
            }
            if trace_stdout {
                continue;
            }
            let lc = analysis.line_index.line_col(&text, d.range.start);
            if json_out {
                println!("{}", diag_to_json(d, lc.line, lc.col_utf8_chars));
            } else {
                println!(
                    "{}:{}:{}: {} [{}] {}",
                    d.path,
                    lc.line,
                    lc.col_utf8_chars,
                    d.severity.as_str(),
                    d.code.as_str(),
                    d.message
                );
            }
        }

        if !analysis.plugin_descriptions.is_empty() {
            eprintln!("--- プラグイン説明 (panini_describe) ---");
            for desc in &analysis.plugin_descriptions {
                eprintln!("  {}/{}: {}", desc.plugin, desc.suffix, desc.summary);
            }
        }
    }

    if sub == "deps" && deps_format == "json" && multi {
        print!("[\n");
        for (idx, doc_json) in deps_json_docs.iter().enumerate() {
            if idx > 0 {
                print!(",\n");
            }
            print!("{}", doc_json.trim_end());
        }
        println!("\n]");
    }

    if has_error {
        process::exit(1);
    }
}

/// Whether the text analysed as `ja` has an ASCII letter and no hiragana,
/// katakana, or CJK unified ideograph (ADR 0016).
fn lacks_japanese_script(ir: &DocumentIr) -> bool {
    let projected = &ir.projection.projected;
    let mut chars = ir
        .spans
        .iter()
        .filter(|span| span.lang == LangCode::Ja)
        .filter_map(|span| {
            projected.get(span.projected_range.start as usize..span.projected_range.end as usize)
        })
        .flat_map(str::chars);
    let mut has_latin = false;
    for c in &mut chars {
        if matches!(c, '\u{3040}'..='\u{309F}' | '\u{30A0}'..='\u{30FF}' | '\u{4E00}'..='\u{9FFF}')
        {
            return false;
        }
        has_latin |= c.is_ascii_alphabetic();
    }
    has_latin
}

fn run_one_input(
    src: &InputSource,
    lazy_dict: &LazySystemDict,
    model: &JaModelWeights,
    model_hash: &str,
    cfg: &AnalysisConfig,
    trace: bool,
) -> Result<(String, FullAnalysis), String> {
    let (label, text, fmt) = match src {
        InputSource::File(path) => {
            let text = fs::read_to_string(path).map_err(|e| {
                format!(
                    "error [P01001]: 起きたこと: 検査対象ファイル `{}` を読み込めませんでした / 原因: {} / 対処方法: ファイルパスと読み取り権限、UTF-8 形式を確認してください",
                    path, e
                )
            })?;
            (path.as_str(), text, InputFormat::from_path(path))
        }
        InputSource::Inline(body) => ("<text>", body.clone(), InputFormat::Markdown),
        InputSource::Stdin { name } => {
            let mut buf = String::new();
            std::io::stdin().read_to_string(&mut buf).map_err(|e| {
                format!(
                    "error [P01001]: 起きたこと: 標準入力を読み込めませんでした / 原因: {} / 対処方法: UTF-8 テキストを標準入力へ渡してください",
                    e
                )
            })?;
            let format = name
                .as_deref()
                .map_or(InputFormat::Markdown, InputFormat::from_path);
            (src.label(), buf, format)
        }
    };
    let analyze = if trace {
        analyze_document_traced
    } else {
        analyze_document_with_lazy_dict
    };
    let analysis = analyze(
        label,
        &text,
        fmt,
        &|| lazy_dict.get(),
        model,
        model_hash,
        cfg,
    )?;
    Ok((text, analysis))
}

fn load_cached_by_prefix(cache_dir: &PathBuf, profile: &str) -> Option<JaModelWeights> {
    let models_dir = cache_dir.join("models");
    let entries = fs::read_dir(models_dir).ok()?;
    let prefix = format!("{}-", profile);
    let mut matching: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|s| s.starts_with(&prefix))
        })
        .collect();
    matching.sort();
    let latest = matching.pop()?;
    let raw = fs::read_to_string(latest).ok()?;
    pipeline::deserialize_model(&raw)
}

#[cfg(test)]
mod tests {
    use poc_core::diag::Severity;
    use poc_core::plugin::{
        PANINI_ABI_VERSION, parse_plugin_bundle, validate_plugin_bundle, verify_sha256_lock,
    };

    use crate::pipeline::analyze_document;
    use poc_ja::sys_dict::compile_sudachi_csv;

    use super::*;

    #[test]
    fn training_cache_isolates_quotes_and_hits_deterministically() {
        let tmp = env::temp_dir().join("panini_poc_cache_test");
        let _ = fs::remove_dir_all(&tmp);
        let dict = JaDictionaryStack::standard_minimal();
        let corpus = vec![(
            "self.md".to_string(),
            "---\nauthor: self\n---\n私は今日漢字を書く。\n太郎: 「猫を見る。」\n> 他人の文が見れる。\n『他人の本で食べれる。』\n".to_string(),
            InputFormat::Markdown,
        )];

        let (m1, hit1) = train_or_load_cached(&tmp, "self", 42, &corpus, &dict).unwrap();
        assert!(!hit1);
        assert!(!m1.vocab_bonus_milli.contains_key("見れる"));
        assert!(!m1.vocab_bonus_milli.contains_key("食べれる"));
        assert!(m1.vocab_bonus_milli.contains_key("漢字"));
        assert!(m1.vocab_bonus_milli.contains_key("猫"));

        let (m2, hit2) = train_or_load_cached(&tmp, "self", 42, &corpus, &dict).unwrap();
        assert!(hit2);
        assert_eq!(m1.model_hash(), m2.model_hash());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn lsp_lifecycle_produces_diagnostics_code_actions_and_inlay_hints() {
        let mut state = LspState::new(
            AnalysisConfig::default(),
            JaDictionaryStack::standard_minimal(),
            JaModelWeights::neutral_base(),
        );
        let init = state.handle_message("{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\"}");
        assert!(init[0].contains("inlayHintProvider"));

        let open_msgs = state.handle_message(
            "{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didOpen\",\"params\":{\"textDocument\":{\"uri\":\"file:///test.md\",\"text\":\"私は本を確認することができる。\"}}}",
        );
        assert!(open_msgs[0].contains("publishDiagnostics"));
        assert!(open_msgs[0].contains("\"code\":\"P02004\""));
        assert!(open_msgs[0].contains(&format!("\"severity\":{}", Severity::Notice.lsp_code())));

        let actions = state.handle_message(
            "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"textDocument/codeAction\",\"params\":{\"textDocument\":{\"uri\":\"file:///test.md\"}}}",
        );
        assert!(actions[0].contains("\"newText\":\"できる\""));

        state.cfg.default_lang = LangCode::Jbo;
        let _ = state.handle_message(
            "{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didOpen\",\"params\":{\"textDocument\":{\"uri\":\"file:///x.txt\",\"text\":\"mi viska lo mlatu\"}}}",
        );
        let hints = state.handle_message(
            "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"textDocument/inlayHint\",\"params\":{\"textDocument\":{\"uri\":\"file:///x.txt\"}}}",
        );
        assert!(hints[0].contains("[CU]"));
        assert!(hints[0].contains("[VAU]"));
    }

    #[test]
    fn lint_does_not_mutate_cached_profile_when_reading_others_text() {
        let tmp = env::temp_dir().join("panini_poc_nomutate");
        let _ = fs::remove_dir_all(&tmp);
        let dict = JaDictionaryStack::standard_minimal();
        let corpus = vec![(
            "mine.txt".to_string(),
            "私は漢字を書く。".to_string(),
            InputFormat::PlainText,
        )];
        let (m1, _) = train_or_load_cached(&tmp, "self", 42, &corpus, &dict).unwrap();
        let h_before = m1.model_hash();

        let other_doc = "窓が見れる。";
        let _ = analyze_document(
            "other.txt",
            other_doc,
            InputFormat::PlainText,
            &dict,
            &m1,
            &AnalysisConfig::default(),
        );
        assert_eq!(m1.model_hash(), h_before);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn glossary_plugin_bundle_fixes_text_and_sha256_lock_detects_tampering() {
        let text = "私はコンテキストを読む。";
        let analysis = analyze_document(
            "doc.md",
            text,
            InputFormat::Markdown,
            &JaDictionaryStack::standard_minimal(),
            &JaModelWeights::neutral_base(),
            &AnalysisConfig::default(),
        );
        let stream = poc_core::plugin::build_plugin_input_stream(
            &analysis.ir.to_jsonl(),
            Some("コンテキスト\t文脈\t方針統一"),
        );
        let raw_out = poc_plugin_glossary_wasm::run_glossary_stream(&stream);
        let bundle = parse_plugin_bundle("glossary", &raw_out);
        let diags = validate_plugin_bundle(
            "glossary",
            PANINI_ABI_VERSION,
            text.len() as u32,
            &analysis.ir,
            &bundle,
        );
        assert!(
            diags
                .iter()
                .any(|d| d.code.as_str() == "glossary/term-mismatch")
        );
        let report = poc_core::diag::apply_fixes(text, &analysis.ir.projection, &diags);
        assert_eq!(report.updated, "私は文脈を読む。");

        // SHA-256 lock check rejects mismatched binary bytes.
        let mismatch = verify_sha256_lock("glossary", "doc.md", b"tampered-wasm", "0000");
        assert_eq!(mismatch.unwrap().code.as_str(), "P06009");
    }

    #[test]
    fn cli_loads_prh_rules_evaluates_markdown_and_reports_three_part_errors() {
        let tmp = env::temp_dir().join("panini_poc_prh_cli_test");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let prh_path = tmp.join("prh.yml");
        fs::write(
            &prh_path,
            "version: 1\nrules:\n  - expected: ウィンドウ\n    pattern: /窓(?!口)/\n    specs:\n      - from: 窓口の窓\n        to: 窓口のウィンドウ\n",
        )
        .unwrap();

        let mut cfg = AnalysisConfig::default();
        cfg.prh_engine = load_prh_engines(&[prh_path.clone()]).unwrap();
        let doc = "---\ntitle: test\n---\n窓口の窓と `窓` を確認する。\n\n```\n窓\n```\n";
        let analysis = analyze_document(
            "sample.md",
            doc,
            InputFormat::Markdown,
            &JaDictionaryStack::standard_minimal(),
            &JaModelWeights::neutral_base(),
            &cfg,
        );
        let prh_diags: Vec<_> = analysis
            .diagnostics
            .iter()
            .filter(|d| d.code.as_str() == "P05101")
            .collect();
        assert_eq!(prh_diags.len(), 1);
        assert!(prh_diags[0].message.contains("起きたこと:"));
        assert!(prh_diags[0].message.contains("原因:"));
        assert!(prh_diags[0].message.contains("対処方法:"));

        let fixed = apply_analysis_fixes(doc, &analysis);
        assert!(
            fixed
                .updated
                .contains("窓口のウィンドウと `窓` を確認する。\n\n```\n窓\n```")
        );

        let bad_prh = tmp.join("bad.yml");
        fs::write(
            &bad_prh,
            "version: 1\nrules:\n  - expected: ウィンドウ\n    pattern: /窓/\n    specs:\n      - from: 窓口\n        to: 窓口\n",
        )
        .unwrap();
        let err = load_prh_engines(&[bad_prh]).unwrap_err();
        assert_eq!(err.code, "P03102");
        assert!(err.message.contains("起きたこと:"));
        assert!(err.message.contains("原因:"));
        assert!(err.message.contains("対処方法:"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn cli_multilingual_prh_pipeline_handles_en_ko_jbo_and_mixed_gm() {
        let tmp = env::temp_dir().join("panini_poc_multilingual_prh_test");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let rules_path = tmp.join("multi.yml");
        fs::write(
            &rules_path,
            r#"version: 1
rules:
  - expected: colour
    pattern: color
    lang: en
    variant: en-GB
    matchMode: lemma
    options:
      caseMode: preserve
    specs:
      - from: Color and colors
        to: Colour and colours
  - expected: hour
    pattern: second
    lang: en
    postAdjust: en-article
    specs:
      - from: a second
        to: an hour
  - expected: 프로그램
    pattern: 소프트웨어
    lang: ko
    matchMode: token
    postAdjust: ko-josa
    specs:
      - from: 소프트웨어가 필요하다.
        to: 프로그램이 필요하다.
  - expected: lo
    pattern: LA
    lang: jbo
    variant: jbo-cll
    matchMode: selmaho
    specs:
      - from: la djan
        to: lo djan
"#,
        )
        .unwrap();

        let mut cfg = AnalysisConfig::default();
        cfg.prh_engine = load_prh_engines(&[rules_path]).unwrap();
        cfg.prh_variants = vec!["en-GB".to_string()];
        cfg.jbo_profile = LojbanGrammarProfile::CllStrict;

        let gm_doc = concat!(
            "@lang en\n",
            "Color and colors arrive in a second.\n",
            "@lang ko\n",
            "소프트웨어가 필요하다.\n",
            "@lang jbo\n",
            "la djan\n",
        );
        let analysis = analyze_document(
            "mix.gm",
            gm_doc,
            InputFormat::GolemGm,
            &JaDictionaryStack::standard_minimal(),
            &JaModelWeights::neutral_base(),
            &cfg,
        );
        let fixed = apply_analysis_fixes(gm_doc, &analysis);
        assert!(
            fixed
                .updated
                .contains("Colour and colours arrive in an hour.")
        );
        assert!(fixed.updated.contains("프로그램이 필요하다."));
        assert!(fixed.updated.contains("lo djan"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn lazy_dict_is_skipped_for_non_japanese_document() {
        let missing = PathBuf::from("/nonexistent/panini_missing.dict");
        let lazy = LazySystemDict::new(Some(missing), false, Vec::new());
        let model = JaModelWeights::neutral_base();

        let mut en_cfg = AnalysisConfig::default();
        en_cfg.default_lang = LangCode::En;
        let en_res = analyze_document_with_lazy_dict(
            "en.md",
            "Hello world.\n",
            InputFormat::Markdown,
            &|| lazy.get(),
            &model,
            "h",
            &en_cfg,
        );
        assert!(en_res.is_ok());

        let ja_res = analyze_document_with_lazy_dict(
            "ja.md",
            "私は本を確認することができる。\n",
            InputFormat::Markdown,
            &|| lazy.get(),
            &model,
            "h",
            &AnalysisConfig::default(),
        );
        let ja_err = ja_res
            .err()
            .expect("missing dict should error on ja document");
        assert!(ja_err.contains("P03101"));
    }

    #[test]
    fn pandat02_verify_checksum_detects_corruption() {
        let csv = "猫,1,1,5000,名詞,普通名詞,一般,*,*,*,ネコ,猫,猫,*,猫,*,*\n";
        let mut bytes = compile_sudachi_csv(csv).unwrap();
        let dict = CompiledSystemDict::from_bytes(bytes.clone()).unwrap();
        assert!(dict.verify_checksum());

        let last = bytes.len() - 1;
        bytes[last] ^= 0xff;
        let corrupted = CompiledSystemDict::from_bytes(bytes).unwrap();
        assert!(!corrupted.verify_checksum());
    }

    #[test]
    fn dep_selection_parses_ranges_and_resolves_paragraphs_and_lines() {
        assert_eq!(
            parse_id_spec("0,2-4,6..=7", "--sentence").unwrap(),
            vec![0, 2, 3, 4, 6, 7]
        );
        assert!(parse_id_spec("4-2", "--sentence").is_err());

        let doc = "# タイトル\n\n私は鏡を見る。\n「猫もいる」と太郎が言った。\n\n別の段落で漢字を書く。\n";
        let analysis = analyze_document(
            "p.md",
            doc,
            InputFormat::Markdown,
            &JaDictionaryStack::standard_minimal(),
            &JaModelWeights::neutral_base(),
            &AnalysisConfig::default(),
        );

        let paras = paragraph_byte_ranges(&analysis.ir, doc);
        assert_eq!(paras.len(), 2);

        let mut sel = DepSelectionArgs::default();
        sel.paragraph_ids = vec![1];
        let filter = build_dep_filter(&sel, &analysis.ir, doc);
        let out = poc_viz::format_deps_tree_filtered(&analysis.ir, &filter);
        assert!(out.contains("別の段落で漢字を書く"));
        assert!(!out.contains("私は鏡を見る"));

        let mut line_sel = DepSelectionArgs::default();
        line_sel.line_ids = vec![3];
        let line_filter = build_dep_filter(&line_sel, &analysis.ir, doc);
        let out_line = poc_viz::format_deps_tree_filtered(&analysis.ir, &line_filter);
        assert!(out_line.contains("私は鏡を見る"));
        assert!(!out_line.contains("別の段落で漢字を書く"));
    }

    #[test]
    fn gm_emet_and_panini_toml_filter_diagnostics_and_isolate_pipe_table() {
        let dir = std::env::temp_dir().join(format!("panini-emet-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let emet_src = concat!(
            "-- Golem command definitions exported from Emet\n",
            "@cmd(\"block\")\n",
            "@panini(register = :igen, disable = [\"P02001\", \"P02005\"], train = False)\n",
            "pub igen : Text -> Block\n",
            "igen body = block body\n",
        );
        let toml_src = concat!(
            "[profiles.horror]\n",
            "extends = \"fiction\"\n",
            "disable = [\"P02005\"]\n",
            "[profiles.horror.registers.chant]\n",
            "disable = [\"P02001\", \"P02002\", \"P02005\"]\n",
            "exclude_from_training = true\n",
        );
        let gm_src = concat!(
            "@lang ja\n",
            "@import \"ritual.emet\"\n\n",
            "@igen :::\n",
            "私は神をを呼ぶ。\n",
            ":::\n\n",
            "通常の文で[style chant: 呪いをを唱える]場面。\n\n",
            "外側の文で鏡をを見る誤り。\n\n",
            "| G01021 | \\[ の後にはコマンド名か = が必要です | 本文の [code: \\[] を [code: \\\\[] と書きます |\n",
        );

        fs::write(dir.join("ritual.emet"), emet_src).unwrap();
        fs::write(dir.join("panini.toml"), toml_src).unwrap();
        let gm_path = dir.join("chapter.gm");
        fs::write(&gm_path, gm_src).unwrap();

        let mut cfg = AnalysisConfig::default();
        cfg.profile_name = "horror".to_string();

        let analysis = analyze_document(
            gm_path.to_str().unwrap(),
            gm_src,
            InputFormat::GolemGm,
            &JaDictionaryStack::standard_minimal(),
            &JaModelWeights::neutral_base(),
            &cfg,
        );

        let p02001_msgs: Vec<_> = analysis
            .diagnostics
            .iter()
            .filter(|d| d.code.as_str() == "P02001")
            .collect();
        assert_eq!(
            p02001_msgs.len(),
            1,
            "only normal outer prose `鏡をを見る` should fire P02001, got: {:?}",
            analysis.diagnostics
        );
        assert!(
            !analysis
                .diagnostics
                .iter()
                .any(|d| d.code.as_str() == "P02005"),
            "pipe table row and horror profile must emit 0 P02005: {:?}",
            analysis.diagnostics
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
