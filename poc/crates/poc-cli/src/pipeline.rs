use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

use poc_core::diag::{apply_fixes, sort_diagnostics, Diagnostic, DiagnosticCode, FixReport, Severity};
use poc_core::hash::{hex_digest, Sha256};
use poc_core::ir::{DocumentIr, LangCode, SpanKind};
use poc_core::plugin::{
    build_plugin_input_stream, parse_plugin_bundle, validate_plugin_bundle, verify_sha256_lock,
    PluginDescribeEntry, PluginMirrorMetric, PANINI_ABI_VERSION,
};
use poc_core::prh::{PrhEngine, PrhEvalOptions, PrhLoadError};
use poc_core::profile::{
    filter_diagnostics_with_disable_priority, parse_emet_annotations, parse_panini_toml_with_disable_aliases,
    EmetAnnotationRule, LintProfile,
};
use poc_core::span::{ByteRange, LineIndex};
use poc_core::typo::{self, JaAlnumSpace, TypoModel};
use poc_core::vm::UnifiedMatchVm;
use poc_ja::ja_usage::{self, Settings as JaUsageSettings};
use poc_ja::{
    analyze_japanese, build_default_japanese_vm, JaDictionaryStack, JaMirrorStats, JaModelWeights,
};
use poc_jbo::peg_vm::{PegGrammar, RuleId};
use poc_jbo::{analyze_lojban, BridiFrame, LojbanGrammarProfile};
use poc_markup::{extract_gm_imports, parse_document, parse_document_with_emet, InputFormat};
use poc_multilingual::analyze_multilingual;

#[derive(Debug, Clone)]
pub struct AnalysisConfig {
    pub default_lang: LangCode,
    pub jbo_profile: LojbanGrammarProfile,
    pub custom_peg_grammar: Option<PathBuf>,
    pub suppress_dialogue_normative: bool,
    pub silence_notices: bool,
    pub silence_info: bool,
    pub profile_name: String,
    pub style_profile_path: Option<PathBuf>,
    pub emet_paths: Vec<PathBuf>,
    pub disabled_rules: Vec<String>,
    pub wasi_plugins: Vec<(String, PathBuf)>,
    pub pipe_plugins: Vec<(String, String)>,
    pub plugin_data: BTreeMap<String, String>,
    pub plugin_sha256: BTreeMap<String, String>,
    pub prh_engine: Option<PrhEngine>,
    pub prh_variants: Vec<String>,
    pub typo_models: Vec<Arc<TypoModel>>,
    pub ja_alnum_space: JaAlnumSpace,
}

impl Default for AnalysisConfig {
    fn default() -> Self {
        Self {
            default_lang: LangCode::Ja,
            jbo_profile: LojbanGrammarProfile::ZantufaCompat,
            custom_peg_grammar: None,
            suppress_dialogue_normative: true,
            silence_notices: false,
            silence_info: false,
            profile_name: "neutral".to_string(),
            style_profile_path: None,
            emet_paths: Vec::new(),
            disabled_rules: Vec::new(),
            wasi_plugins: Vec::new(),
            pipe_plugins: Vec::new(),
            plugin_data: BTreeMap::new(),
            plugin_sha256: BTreeMap::new(),
            prh_engine: None,
            prh_variants: Vec::new(),
            typo_models: Vec::new(),
            ja_alnum_space: JaAlnumSpace::Ignore,
        }
    }
}

fn normalize_fs_path(path: &str) -> Option<PathBuf> {
    if path.starts_with('<') {
        return None;
    }
    let Some(uri_path) = path.strip_prefix("file://") else {
        return (!path.contains("://")).then(|| PathBuf::from(path));
    };
    let uri_path = uri_path.strip_prefix("localhost").filter(|p| p.starts_with('/'))
        .unwrap_or(uri_path);
    if !uri_path.starts_with('/') {
        return None;
    }
    let mut decoded = Vec::with_capacity(uri_path.len());
    let mut bytes = uri_path.bytes();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let high = (bytes.next()? as char).to_digit(16)?;
            let low = (bytes.next()? as char).to_digit(16)?;
            decoded.push(((high << 4) | low) as u8);
        } else {
            decoded.push(byte);
        }
    }
    let path = String::from_utf8(decoded).ok()?;
    // A local Windows file URI puts a slash in front of the drive letter.
    #[cfg(windows)]
    let path = if path.as_bytes().get(2) == Some(&b':') { &path[1..] } else { &path };
    Some(PathBuf::from(path))
}

fn collect_emet_rules(
    doc_path: &str,
    input: &str,
    format: InputFormat,
    extra_emet_paths: &[PathBuf],
) -> (Vec<EmetAnnotationRule>, Vec<Diagnostic>) {
    let mut rules = Vec::new();
    let mut diags = Vec::new();

    for p in extra_emet_paths {
        match fs::read_to_string(p) {
            Ok(src) => rules.extend(parse_emet_annotations(&src, None, None)),
            Err(e) => diags.push(Diagnostic {
                path: doc_path.to_string(),
                range: ByteRange::new(0, 0),
                severity: Severity::Error,
                code: DiagnosticCode::builtin("P06009").unwrap(),
                message: format!(
                    "起きたこと: .emet ファイル `{}` を読み込めませんでした / 原因: {} / 対処方法: `--emet` のパスが存在し UTF-8 として読めるか確認してください",
                    p.display(),
                    e
                ),
                suggestion: None,
            }),
        }
    }

    if format == InputFormat::GolemGm {
        let base_dir = normalize_fs_path(doc_path)
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));
        for imp in extract_gm_imports(input) {
            if !imp.path.ends_with(".emet") {
                continue;
            }
            let cand = base_dir.join(&imp.path);
            let target = if cand.exists() {
                cand
            } else {
                PathBuf::from(&imp.path)
            };
            if let Ok(src) = fs::read_to_string(&target) {
                let names_ref = if imp.imported_names.is_empty() {
                    None
                } else {
                    Some(imp.imported_names.as_slice())
                };
                rules.extend(parse_emet_annotations(
                    &src,
                    imp.namespace.as_deref(),
                    names_ref,
                ));
            }
        }
    }

    (rules, diags)
}

fn find_panini_toml(doc_path: &str, explicit: Option<&PathBuf>) -> Option<PathBuf> {
    if let Some(p) = explicit {
        return Some(p.clone());
    }
    let start_dir = normalize_fs_path(doc_path)
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("."));
    let abs_dir = fs::canonicalize(&start_dir).unwrap_or(start_dir);
    let mut cur: Option<&Path> = Some(abs_dir.as_path());
    while let Some(dir) = cur {
        for candidate_name in ["panini.toml", ".panini.toml"] {
            let cand = dir.join(candidate_name);
            if cand.is_file() {
                return Some(cand);
            }
        }
        cur = dir.parent();
    }
    None
}

const JA_USAGE_DISABLE_ALIASES: &[(&str, &str)] = &[
    ("P02002", "ja-usage/ra-nuki"),
    ("P02003", "ja-usage/sa-ire"),
];

fn resolve_lint_profile(
    doc_path: &str,
    cfg: &AnalysisConfig,
    emet_rules: &[EmetAnnotationRule],
) -> (LintProfile, Option<JaUsageSettings>, Vec<Diagnostic>) {
    let mut diags = Vec::new();
    let mut ja_usage = None;
    let mut profile = if let Some(toml_path) = find_panini_toml(doc_path, cfg.style_profile_path.as_ref())
    {
        match fs::read_to_string(&toml_path) {
            Ok(toml_src) => {
                match crate::ja_usage_config::read_settings(&toml_src, &toml_path, doc_path) {
                    Ok(settings) => ja_usage = settings,
                    Err(diagnostic) => diags.push(diagnostic),
                }
                match parse_panini_toml_with_disable_aliases(
                    &toml_src,
                    &cfg.profile_name,
                    JA_USAGE_DISABLE_ALIASES,
                ) {
                    Ok(p) => p,
                    Err(e) => {
                        diags.push(Diagnostic {
                            path: doc_path.to_string(),
                            range: ByteRange::new(0, 0),
                            severity: Severity::Error,
                            code: DiagnosticCode::builtin("P06009").unwrap(),
                            message: format!(
                                "起きたこと: 設定ファイル `{}` の解析に失敗しました / 原因: {} / 対処方法: panini.toml の書式とプロファイル名 `{}` を確認してください",
                                toml_path.display(),
                                e,
                                cfg.profile_name
                            ),
                            suggestion: None,
                        });
                        LintProfile::builtin(&cfg.profile_name)
                    }
                }
            },
            Err(e) => {
                diags.push(Diagnostic {
                    path: doc_path.to_string(),
                    range: ByteRange::new(0, 0),
                    severity: Severity::Error,
                    code: DiagnosticCode::builtin("P06009").unwrap(),
                    message: format!(
                        "起きたこと: 設定ファイル `{}` を読み込めませんでした / 原因: {} / 対処方法: `--style-profile` のパスを確認してください",
                        toml_path.display(),
                        e
                    ),
                    suggestion: None,
                });
                LintProfile::builtin(&cfg.profile_name)
            }
        }
    } else {
        LintProfile::builtin(&cfg.profile_name)
    };

    for code in &cfg.disabled_rules {
        if !code.is_empty() && !profile.base.disable.iter().any(|c| c == code) {
            profile.base.disable.push(code.clone());
        }
    }
    for (legacy, alias) in JA_USAGE_DISABLE_ALIASES {
        if profile.base.disable.iter().any(|code| code == legacy)
            && !profile.base.disable.iter().any(|code| code == alias)
        {
            profile.base.disable.push((*alias).to_string());
        }
    }
    profile.merge_emet_rules(emet_rules);
    (profile, ja_usage, diags)
}

fn build_spec_ir(text: &str, lang: LangCode, variants: &[String]) -> DocumentIr {
    let mut parsed = parse_document("spec.txt", text, InputFormat::PlainText, lang, "spec");
    parsed.ir.header.variants = variants.to_vec();
    match lang {
        LangCode::Ja => {
            let dict = JaDictionaryStack::standard_minimal();
            let model = JaModelWeights::neutral_base();
            let _ = analyze_japanese(&mut parsed.ir, &dict, &model);
        }
        LangCode::En | LangCode::Zh | LangCode::Ko => {
            let _ = analyze_multilingual(&mut parsed.ir);
        }
        LangCode::Jbo => {
            let profile = if variants.iter().any(|v| v == "jbo-cll") {
                LojbanGrammarProfile::CllStrict
            } else {
                LojbanGrammarProfile::ZantufaCompat
            };
            let _ = analyze_lojban(&mut parsed.ir, profile);
        }
    }
    parsed.ir
}

/// Load and merge one or more `prh.yml` rule files (`imports` and multilingual `specs` validated).
pub fn load_prh_engines(paths: &[PathBuf]) -> Result<Option<PrhEngine>, PrhLoadError> {
    if paths.is_empty() {
        return Ok(None);
    }
    let mut merged: Option<PrhEngine> = None;
    for path in paths {
        let path_str = path.to_string_lossy();
        let yaml_src = fs::read_to_string(path).map_err(|e| PrhLoadError {
            code: "P03101",
            message: format!(
                "起きたこと: prh ルールファイル `{}` を読み込めませんでした / 原因: ファイル I/O エラー: {} / 対処方法: `--rules` に指定したファイルパスが存在し読み取り可能か確認してください",
                path_str, e
            ),
        })?;
        let engine = PrhEngine::load_from_yaml_with_ir(
            &path_str,
            &yaml_src,
            &mut |imp_path| fs::read_to_string(imp_path).map_err(|e| e.to_string()),
            &mut build_spec_ir,
        )?;
        match &mut merged {
            Some(existing) => existing.merge_from(engine),
            None => merged = Some(engine),
        }
    }
    Ok(merged)
}

pub struct FullAnalysis {
    pub ir: DocumentIr,
    pub line_index: LineIndex,
    pub ja_stats: JaMirrorStats,
    pub bridi_frames: Vec<BridiFrame>,
    pub diagnostics: Vec<Diagnostic>,
    pub plugin_descriptions: Vec<PluginDescribeEntry>,
    pub plugin_mirror_metrics: Vec<PluginMirrorMetric>,
}

/// Analyze a single document read-only (never mutating any trained model cache).
pub fn analyze_document(
    path: &str,
    input: &str,
    format: InputFormat,
    dict: &JaDictionaryStack,
    model: &JaModelWeights,
    cfg: &AnalysisConfig,
) -> FullAnalysis {
    let model_hash = model.model_hash();
    analyze_document_with_lazy_dict(
        path,
        input,
        format,
        &|| Ok(dict),
        model,
        &model_hash,
        cfg,
    )
    .expect("infallible eager dict")
}

/// Analyze a document while loading the Japanese system dictionary only if Japanese spans appear.
pub fn analyze_document_with_lazy_dict<'a, F>(
    path: &str,
    input: &str,
    format: InputFormat,
    get_dict: &F,
    model: &JaModelWeights,
    model_hash: &str,
    cfg: &AnalysisConfig,
) -> Result<FullAnalysis, String>
where
    F: Fn() -> Result<&'a JaDictionaryStack, String>,
{
    let (emet_rules, emet_diags) = collect_emet_rules(path, input, format, &cfg.emet_paths);
    let (lint_profile, ja_usage, profile_diags) = resolve_lint_profile(path, cfg, &emet_rules);

    let mut parsed = parse_document_with_emet(
        path,
        input,
        format,
        cfg.default_lang,
        model_hash,
        &emet_rules,
    );
    let mut diags = parsed.structural_diagnostics;
    diags.extend(emet_diags);
    diags.extend(profile_diags);

    let has_ja = parsed.ir.spans.iter().any(|s| {
        s.lang == LangCode::Ja && !matches!(s.kind, SpanKind::CodeBlock | SpanKind::Frontmatter)
    });

    let dictionary = if has_ja { Some(get_dict()?) } else { None };
    let ja_stats = if let Some(dict) = dictionary {
        let (stats, ja_extra) = analyze_japanese(&mut parsed.ir, dict, model);
        diags.extend(ja_extra);
        stats
    } else {
        JaMirrorStats {
            sentence_count: 0,
            token_count: 0,
            da_dearu_count: 0,
            desu_masu_count: 0,
            kanji_chars: 0,
            prose_chars: 0,
            ra_nuki_count: 0,
            sa_ire_count: 0,
            low_prob_transitions: 0,
            unknown_words: Vec::new(),
        }
    };

    diags.extend(analyze_multilingual(&mut parsed.ir));
    if !cfg.typo_models.is_empty() || cfg.ja_alnum_space != JaAlnumSpace::Ignore {
        let models: Vec<_> = cfg.typo_models.iter().map(Arc::as_ref).collect();
        diags.extend(typo::diagnostics(input, &parsed.ir, &models, cfg.ja_alnum_space));
    }

    let (bridi_frames, jbo_diags) = analyze_lojban(&mut parsed.ir, cfg.jbo_profile);
    diags.extend(jbo_diags);

    let vm: UnifiedMatchVm = build_default_japanese_vm(cfg.suppress_dialogue_normative);
    let mut vm_diags = vm.evaluate(&parsed.ir);
    if let Some(settings) = ja_usage {
        vm_diags.retain(|d| !matches!(d.code.as_str(), "P02002" | "P02003"));
        if let Some(dictionary) = dictionary {
            diags.extend(ja_usage::check(&parsed.ir, &settings, dictionary));
        }
    }
    if let Some(prh) = &cfg.prh_engine {
        // Explicit `prh.yml` (`--rules`) supersedes built-in placeholder `P02004` demo rules.
        vm_diags.retain(|d| d.code.as_str() != "P02004");
        diags.extend(vm_diags);
        let mut variants = cfg.prh_variants.clone();
        let jbo_var = match cfg.jbo_profile {
            LojbanGrammarProfile::ZantufaCompat => "jbo-zantufa",
            LojbanGrammarProfile::CllStrict => "jbo-cll",
        };
        if !variants.iter().any(|v| v == jbo_var) {
            variants.push(jbo_var.to_string());
        }
        diags.extend(prh.evaluate_with_options(&parsed.ir, &PrhEvalOptions { variants }));
    } else {
        diags.extend(vm_diags);
    }

    // Optional external `.peg` grammar validation (Extension Point #2).
    if let Some(grammar_path) = &cfg.custom_peg_grammar {
        match fs::read_to_string(grammar_path)
            .map_err(|e| format!("文法読込エラー: {}", e))
            .and_then(|src| PegGrammar::compile_peg(&src))
        {
            Ok(peg) => {
                if let Err(err_pos) = peg.parse(RuleId(0), input.trim()) {
                    let pos = (err_pos as usize).min(input.len()) as u32;
                    diags.push(Diagnostic {
                        path: path.to_string(),
                        range: ByteRange::new(pos, pos),
                        severity: Severity::Error,
                        code: DiagnosticCode::builtin("P04001").unwrap(),
                        message: format!(
                            "外部 PEG 文法 (`{}`) での解析がバイト位置 {} で失敗しました",
                            grammar_path.display(),
                            err_pos
                        ),
                        suggestion: None,
                    });
                }
            }
            Err(err) => {
                diags.push(Diagnostic {
                    path: path.to_string(),
                    range: ByteRange::new(0, 0),
                    severity: Severity::Error,
                    code: DiagnosticCode::builtin("P04001").unwrap(),
                    message: err,
                    suggestion: None,
                });
            }
        }
    }

    let mut plugin_descriptions = Vec::new();
    let mut plugin_mirror_metrics = Vec::new();

    // Execute optional sandboxed WASI and JSONL external plugins (Extension Points #3, #4, #5).
    let doc_len = input.len() as u32;
    if !cfg.wasi_plugins.is_empty() || !cfg.pipe_plugins.is_empty() {
        let ir_jsonl = parsed.ir.to_jsonl();

        for (name, wasm_path) in &cfg.wasi_plugins {
            // Verify lock SHA-256 before executing `.wasm` if pinned (Aleph ADR 0120).
            if let Some(expected_hex) = cfg.plugin_sha256.get(name) {
                match fs::read(wasm_path) {
                    Ok(bytes) => {
                        if let Some(mismatch) = verify_sha256_lock(name, path, &bytes, expected_hex)
                        {
                            diags.push(mismatch);
                            continue;
                        }
                    }
                    Err(e) => {
                        diags.push(Diagnostic {
                            path: path.to_string(),
                            range: ByteRange::new(0, 0),
                            severity: Severity::Error,
                            code: DiagnosticCode::builtin("P06009").unwrap(),
                            message: format!("プラグイン `{}` の読込に失敗: {}", name, e),
                            suggestion: None,
                        });
                        continue;
                    }
                }
            }

            let stream = build_plugin_input_stream(
                &ir_jsonl,
                cfg.plugin_data.get(name).map(|s| s.as_str()),
            );
            match run_wasi_plugin(wasm_path, &stream) {
                Ok(raw) => {
                    let bundle = parse_plugin_bundle(name, &raw);
                    diags.extend(validate_plugin_bundle(
                        name,
                        PANINI_ABI_VERSION,
                        doc_len,
                        &parsed.ir,
                        &bundle,
                    ));
                    plugin_descriptions.extend(bundle.descriptions);
                    plugin_mirror_metrics.extend(bundle.mirror_metrics);
                }
                Err(err) => {
                    diags.push(Diagnostic {
                        path: path.to_string(),
                        range: ByteRange::new(0, 0),
                        severity: Severity::Error,
                        code: DiagnosticCode::builtin("P06009").unwrap(),
                        message: format!("WASI プラグイン `{}` 実行失敗: {}", name, err),
                        suggestion: None,
                    });
                }
            }
        }

        for (name, cmd) in &cfg.pipe_plugins {
            let stream = build_plugin_input_stream(
                &ir_jsonl,
                cfg.plugin_data.get(name).map(|s| s.as_str()),
            );
            match run_pipe_plugin(cmd, &stream) {
                Ok(raw) => {
                    let bundle = parse_plugin_bundle(name, &raw);
                    diags.extend(validate_plugin_bundle(
                        name,
                        PANINI_ABI_VERSION,
                        doc_len,
                        &parsed.ir,
                        &bundle,
                    ));
                    plugin_descriptions.extend(bundle.descriptions);
                    plugin_mirror_metrics.extend(bundle.mirror_metrics);
                }
                Err(err) => {
                    diags.push(Diagnostic {
                        path: path.to_string(),
                        range: ByteRange::new(0, 0),
                        severity: Severity::Error,
                        code: DiagnosticCode::builtin("P06009").unwrap(),
                        message: format!("パイププラグイン `{}` 実行失敗: {}", name, err),
                        suggestion: None,
                    });
                }
            }
        }
    }

    diags = filter_diagnostics_with_disable_priority(
        &parsed.ir, diags, &lint_profile, &emet_rules, |code| code.starts_with("ja-usage/"),
    );
    diags.retain(|d| d.severity.is_publishable(cfg.silence_notices, cfg.silence_info));
    sort_diagnostics(&mut diags);

    let line_index = LineIndex::new(input);
    Ok(FullAnalysis {
        ir: parsed.ir,
        line_index,
        ja_stats,
        bridi_frames,
        diagnostics: diags,
        plugin_descriptions,
        plugin_mirror_metrics,
    })
}

pub fn apply_analysis_fixes(source: &str, analysis: &FullAnalysis) -> FixReport {
    apply_fixes(source, &analysis.ir.projection, &analysis.diagnostics)
}

/// Deterministic SHA-256 keyed model cache under `.panini/cache/models/`.
pub fn train_or_load_cached(
    cache_root: &Path,
    profile_id: &str,
    seed: u64,
    corpus: &[(String, String, InputFormat)],
    dict: &JaDictionaryStack,
) -> std::io::Result<(JaModelWeights, bool)> {
    let mut sorted_corpus: Vec<&(String, String, InputFormat)> = corpus.iter().collect();
    sorted_corpus.sort_by(|a, b| a.0.cmp(&b.0));

    let mut h = Sha256::new();
    h.update(b"panini-trainer-v1");
    h.update(profile_id.as_bytes());
    h.update(&seed.to_le_bytes());
    for w in &dict.vocab_lock {
        h.update(w.as_bytes());
    }
    if let Some(sys) = &dict.compiled_system {
        h.update(sys.dict_hash().as_bytes());
    }
    for (p, body, _) in &sorted_corpus {
        h.update(p.as_bytes());
        h.update(&(body.len() as u64).to_le_bytes());
        h.update(body.as_bytes());
    }
    let cache_key = hex_digest(&h.finalize());
    let model_dir = cache_root.join("models");
    let model_file = model_dir.join(format!("{}-{}.tsv", profile_id, &cache_key[..16]));

    if model_file.exists() {
        let raw = fs::read_to_string(&model_file)?;
        if let Some(loaded) = deserialize_model(&raw) {
            return Ok((loaded, true));
        }
    }

    let neutral = JaModelWeights::neutral_base();
    let mut irs = Vec::with_capacity(sorted_corpus.len());
    for (path, body, fmt) in sorted_corpus {
        let (emet_rules, _) = collect_emet_rules(path, body, *fmt, &[]);
        let mut parsed =
            parse_document_with_emet(path, body, *fmt, LangCode::Ja, "trainer", &emet_rules);
        let _ = analyze_japanese(&mut parsed.ir, dict, &neutral);
        irs.push(parsed.ir);
    }
    let trained = JaModelWeights::train_from_irs(profile_id, seed, &irs);

    fs::create_dir_all(&model_dir)?;
    fs::write(&model_file, serialize_model(&trained))?;
    Ok((trained, false))
}

pub fn serialize_model(m: &JaModelWeights) -> String {
    let mut out = format!("H\t{}\t{}\t{}\n", m.profile_id, m.seed, m.training_token_count);
    for (k, v) in &m.vocab_bonus_milli {
        out.push_str(&format!("V\t{}\t{}\n", k, v));
    }
    for (k, v) in &m.bigram_bonus_milli {
        out.push_str(&format!("B\t{}\t{}\n", k, v));
    }
    out
}

pub fn deserialize_model(raw: &str) -> Option<JaModelWeights> {
    let mut lines = raw.lines();
    let header = lines.next()?;
    let parts: Vec<&str> = header.split('\t').collect();
    if parts.len() != 4 || parts[0] != "H" {
        return None;
    }
    let profile_id = parts[1].to_string();
    let seed: u64 = parts[2].parse().ok()?;
    let training_token_count: u32 = parts[3].parse().ok()?;
    let mut vocab_bonus_milli = BTreeMap::new();
    let mut bigram_bonus_milli = BTreeMap::new();

    for line in lines {
        let cols: Vec<&str> = line.split('\t').collect();
        match cols.as_slice() {
            ["V", word, score] => {
                vocab_bonus_milli.insert((*word).to_string(), score.parse().ok()?);
            }
            ["B", w1, w2, score] => {
                bigram_bonus_milli.insert(format!("{}\t{}", w1, w2), score.parse().ok()?);
            }
            _ => return None,
        }
    }

    Some(JaModelWeights {
        profile_id,
        seed,
        vocab_bonus_milli,
        bigram_bonus_milli,
        training_token_count,
    })
}

pub fn run_wasi_plugin(wasm_path: &Path, input_stream: &str) -> Result<String, String> {
    let mut child = Command::new("wasmtime")
        .arg("run")
        .arg(wasm_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("wasmtime 起動失敗: {}", e))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(input_stream.as_bytes())
            .map_err(|e| format!("stdin 書き込み失敗: {}", e))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|e| format!("wasmtime 待機失敗: {}", e))?;
    if !output.status.success() {
        return Err(format!(
            "wasmtime exit={}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub fn run_pipe_plugin(cmd: &str, input_stream: &str) -> Result<String, String> {
    let mut child = Command::new("sh")
        .arg("-c")
        .arg(cmd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("パイプ起動失敗: {}", e))?;

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input_stream.as_bytes());
    }
    let output = child
        .wait_with_output()
        .map_err(|e| format!("パイプ待機失敗: {}", e))?;
    if !output.status.success() {
        return Err(format!(
            "pipe exit={}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}
