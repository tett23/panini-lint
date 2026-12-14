use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::diag::{Diagnostic, DiagnosticCode, FixSuggestion, Severity};
use crate::ir::{
    Authorship, DocumentHeader, DocumentIr, LangCode, PosCategory, SpanKind, StructuralSpan, Token,
    WritingMode,
};
use crate::mini_regex::{MiniRegex, RegexFlags, RegexMatch};
use crate::mini_yaml::{YamlValue, parse_yaml};
use crate::placeholder::{ProjectionSegment, TextProjection};
use crate::span::ByteRange;
use crate::unicode_nfc::{map_nfc_range_to_orig, normalize_nfc, normalize_nfc_with_map};

/// Error returned when loading or validating a `prh.yml` rule configuration.
/// Always states: (1) 起きたこと, (2) 原因, (3) 対処方法.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrhLoadError {
    pub code: &'static str,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchMode {
    Surface,
    Token,
    Lemma,
    Selmaho,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaseMode {
    Exact,
    Ignore,
    Preserve,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnicodeNormMode {
    None,
    Nfc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostAdjust {
    None,
    EnArticle,
    KoJosa,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PrhEvalOptions {
    pub variants: Vec<String>,
}

#[derive(Debug, Clone)]
struct CompiledPattern {
    raw: String,
    is_regex_literal: bool,
    regex: MiniRegex,
    anchored_regex: Option<MiniRegex>,
    nfc_regex: Option<MiniRegex>,
}

#[derive(Debug, Clone)]
struct PrhSpec {
    from: String,
    to: String,
    lang: Option<LangCode>,
    variants: Option<Vec<String>>,
}

#[derive(Debug, Clone)]
struct PrhTarget {
    file: MiniRegex,
    includes: Vec<MiniRegex>,
    excludes: Vec<MiniRegex>,
}

#[derive(Debug, Clone)]
struct ConfigDefaults {
    langs: Vec<LangCode>,
    variants: Vec<String>,
    scopes: Option<Vec<SpanKind>>,
    authorships: Option<Vec<Authorship>>,
    match_mode: MatchMode,
    alpha_num_expand: Option<bool>,
    case_mode: Option<CaseMode>,
    unicode_norm: UnicodeNormMode,
    post_adjust: PostAdjust,
}

impl Default for ConfigDefaults {
    fn default() -> Self {
        Self {
            langs: Vec::new(),
            variants: Vec::new(),
            scopes: None,
            authorships: None,
            match_mode: MatchMode::Surface,
            alpha_num_expand: None,
            case_mode: None,
            unicode_norm: UnicodeNormMode::None,
            post_adjust: PostAdjust::None,
        }
    }
}

#[derive(Debug, Clone)]
struct CompiledRule {
    expected: String,
    patterns: Vec<CompiledPattern>,
    regexp_must_empty_group: Option<usize>,
    comment: Option<String>,
    source_file: String,
    target_group_idx: usize,
    langs: Vec<LangCode>,
    variants: Vec<String>,
    scopes: Option<Vec<SpanKind>>,
    authorships: Option<Vec<Authorship>>,
    match_mode: MatchMode,
    case_mode: CaseMode,
    unicode_norm: UnicodeNormMode,
    post_adjust: PostAdjust,
}

#[derive(Debug, Clone, Default)]
pub struct PrhEngine {
    rules: Vec<CompiledRule>,
    target_groups: Vec<Vec<PrhTarget>>,
}

struct ImportSpec {
    path: String,
    disable_imports: bool,
    ignore_rules: Vec<String>,
}

#[derive(Debug, Clone, Copy)]
struct EvalRegion {
    proj_start: usize,
    proj_end: usize,
    lang: LangCode,
    kind: SpanKind,
    authorship: Authorship,
}

impl CompiledRule {
    fn allows_lang(&self, lang: LangCode) -> bool {
        self.langs.is_empty() || self.langs.contains(&lang)
    }

    fn allows_span(&self, lang: LangCode, kind: SpanKind, authorship: Authorship) -> bool {
        self.allows_lang(lang)
            && self.scopes.as_ref().is_none_or(|s| s.contains(&kind))
            && self
                .authorships
                .as_ref()
                .is_none_or(|a| a.contains(&authorship))
    }

    fn allows_variants(&self, active_variants: &[String]) -> bool {
        self.variants.is_empty()
            || self
                .variants
                .iter()
                .any(|v| active_variants.iter().any(|a| a == v))
    }
}

impl PrhEngine {
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    pub fn rule_count(&self) -> usize {
        self.rules.len()
    }

    /// Load a `prh.yml` configuration using built-in lightweight tokenization for `specs`.
    pub fn load_from_yaml(
        root_path: &str,
        root_yaml: &str,
        read_file: &mut dyn FnMut(&str) -> Result<String, String>,
    ) -> Result<Self, PrhLoadError> {
        let mut fallback = default_spec_ir;
        Self::load_from_yaml_with_ir(root_path, root_yaml, read_file, &mut fallback)
    }

    /// Load a `prh.yml` configuration using a caller-provided IR builder for `specs` verification.
    pub fn load_from_yaml_with_ir(
        root_path: &str,
        root_yaml: &str,
        read_file: &mut dyn FnMut(&str) -> Result<String, String>,
        spec_ir_fn: &mut dyn FnMut(&str, LangCode, &[String]) -> DocumentIr,
    ) -> Result<Self, PrhLoadError> {
        let mut engine = Self::default();
        let mut stack = Vec::new();
        engine.load_recursive(
            root_path,
            Some(root_yaml),
            &mut stack,
            read_file,
            spec_ir_fn,
        )?;
        Ok(engine)
    }

    /// Merge another loaded engine into `self`.
    /// Existing rules in `self` take precedence over `other` with the same `expected` string
    /// (matching `prh` `Engine.prototype.merge`).
    pub fn merge_from(&mut self, other: PrhEngine) {
        let base_group = self.target_groups.len();
        self.target_groups.extend(other.target_groups);
        for mut rule in other.rules {
            if !self.rules.iter().any(|r| r.expected == rule.expected) {
                rule.target_group_idx += base_group;
                self.rules.push(rule);
            }
        }
    }

    fn load_recursive(
        &mut self,
        path: &str,
        preloaded_yaml: Option<&str>,
        stack: &mut Vec<String>,
        read_file: &mut dyn FnMut(&str) -> Result<String, String>,
        spec_ir_fn: &mut dyn FnMut(&str, LangCode, &[String]) -> DocumentIr,
    ) -> Result<(), PrhLoadError> {
        let norm_path = normalize_path(path);
        if stack.iter().any(|p| p == &norm_path) {
            let mut chain = stack.join(" -> ");
            chain.push_str(" -> ");
            chain.push_str(&norm_path);
            return Err(load_err(
                "P03101",
                &format!(
                    "prh ルールファイル `{}` の読み込みに失敗しました",
                    norm_path
                ),
                &format!("imports に循環参照があります ({})", chain),
                "該当の prh.yml を見直し、循環している imports の指定を削除するか disableImports: true を指定してください",
            ));
        }

        let owned_yaml;
        let yaml_src = match preloaded_yaml {
            Some(s) => s,
            None => {
                owned_yaml = read_file(&norm_path).map_err(|e| {
                    load_err(
                        "P03101",
                        &format!("prh ルールファイル `{}` を読み込めませんでした", norm_path),
                        &format!("ファイルの読み込み時にエラーが発生しました: {}", e),
                        "ファイルパスが存在すること・読み取り権限があること・文字コードが UTF-8 であることを確認してください",
                    )
                })?;
                &owned_yaml
            }
        };

        let root = parse_yaml(yaml_src).map_err(|e| {
            load_err(
                "P03101",
                &format!(
                    "prh ルールファイル `{}` の YAML 構文解析に失敗しました",
                    norm_path
                ),
                &e,
                "インデント・コロン (`:`) の後ろの空白・クォートの閉じ忘れを修正してください",
            )
        })?;

        if matches!(root, YamlValue::Null) {
            return Ok(());
        }

        if as_map(&root).is_none() {
            return Err(load_err(
                "P03101",
                &format!("prh ルールファイル `{}` の形式が不正です", norm_path),
                "ルート要素が YAML マッピング (キーと値の組) ではありません",
                "ファイル先頭を `version: 1` や `rules:` のようなマッピング形式に修正してください",
            ));
        }

        if let Some(ver) = root.get("version") {
            let valid = ver.as_i64() == Some(1) || ver.as_str() == Some("1");
            if !valid {
                return Err(load_err(
                    "P03101",
                    &format!("prh ルールファイル `{}` を解釈できません", norm_path),
                    &format!("version が 1 以外の値 ({:?}) に設定されています", ver),
                    "`version: 1` を指定するか、サポートされている prh v1 形式に変換してください",
                ));
            }
        }

        let defaults = parse_rule_defaults(&root, &norm_path)?;
        let targets = parse_targets(root.get("targets"), &norm_path)?;
        let target_group_idx = self.target_groups.len();
        self.target_groups.push(targets);

        let local_rules = parse_rules(
            root.get("rules"),
            &norm_path,
            target_group_idx,
            &defaults,
            spec_ir_fn,
        )?;
        self.rules.extend(local_rules);

        if let Some(imports_val) = root.get("imports") {
            let imports = parse_imports(imports_val, &norm_path)?;
            stack.push(norm_path.clone());
            for imp in imports {
                let imp_path = resolve_relative_path(&norm_path, &imp.path);
                let mut child = Self::default();
                let load_res = if imp.disable_imports {
                    child.load_single_no_imports(&imp_path, read_file, spec_ir_fn)
                } else {
                    child.load_recursive(&imp_path, None, stack, read_file, spec_ir_fn)
                };
                if let Err(err) = load_res {
                    stack.pop();
                    return Err(err);
                }

                if !imp.ignore_rules.is_empty() {
                    child
                        .rules
                        .retain(|rule| !matches_ignore_rule(rule, &imp.ignore_rules));
                }
                self.merge_from(child);
            }
            stack.pop();
        }

        Ok(())
    }

    fn load_single_no_imports(
        &mut self,
        path: &str,
        read_file: &mut dyn FnMut(&str) -> Result<String, String>,
        spec_ir_fn: &mut dyn FnMut(&str, LangCode, &[String]) -> DocumentIr,
    ) -> Result<(), PrhLoadError> {
        let norm_path = normalize_path(path);
        let yaml_src = read_file(&norm_path).map_err(|e| {
            load_err(
                "P03101",
                &format!(
                    "prh インポートファイル `{}` を読み込めませんでした",
                    norm_path
                ),
                &format!("ファイルの読み込み時にエラーが発生しました: {}", e),
                "imports の相対パスが正しいか、対象ファイルが存在するか確認してください",
            )
        })?;
        let root = parse_yaml(&yaml_src).map_err(|e| {
            load_err(
                "P03101",
                &format!(
                    "prh ルールファイル `{}` の YAML 構文解析に失敗しました",
                    norm_path
                ),
                &e,
                "インデント・コロン (`:`) の後ろの空白・クォートの閉じ忘れを修正してください",
            )
        })?;
        if matches!(root, YamlValue::Null) {
            return Ok(());
        }
        if as_map(&root).is_none() {
            return Err(load_err(
                "P03101",
                &format!("prh ルールファイル `{}` の形式が不正です", norm_path),
                "ルート要素が YAML マッピングではありません",
                "ファイル先頭を `version: 1` や `rules:` のようなマッピング形式に修正してください",
            ));
        }
        let defaults = parse_rule_defaults(&root, &norm_path)?;
        let targets = parse_targets(root.get("targets"), &norm_path)?;
        let target_group_idx = self.target_groups.len();
        self.target_groups.push(targets);
        let local_rules = parse_rules(
            root.get("rules"),
            &norm_path,
            target_group_idx,
            &defaults,
            spec_ir_fn,
        )?;
        self.rules.extend(local_rules);
        Ok(())
    }

    /// Evaluate all compiled `prh` rules against `ir` without explicit runtime variant filter.
    pub fn evaluate(&self, ir: &DocumentIr) -> Vec<Diagnostic> {
        self.evaluate_with_options(ir, &PrhEvalOptions::default())
    }

    /// Evaluate all compiled `prh` rules (including multilingual extensions) against `ir`.
    pub fn evaluate_with_options(&self, ir: &DocumentIr, opts: &PrhEvalOptions) -> Vec<Diagnostic> {
        if self.rules.is_empty() {
            return Vec::new();
        }

        let mut active_variants = opts.variants.clone();
        for hv in &ir.header.variants {
            if !active_variants.iter().any(|v| v == hv) {
                active_variants.push(hv.clone());
            }
        }

        let projected = &ir.projection.projected;
        let path = &ir.header.path;
        let p05101 = DiagnosticCode::builtin("P05101").expect("valid P05101");

        let excluded_proj: Vec<ByteRange> = ir
            .spans
            .iter()
            .filter(|s| is_non_prose_span(s.kind))
            .map(|s| s.projected_range)
            .filter(|r| !r.is_empty())
            .collect();
        let excluded_src: Vec<ByteRange> = ir
            .spans
            .iter()
            .filter(|s| is_non_prose_span(s.kind))
            .map(|s| s.source_range)
            .filter(|r| !r.is_empty())
            .collect();

        let regions = collect_eval_regions(ir);
        let group_masks: Vec<Option<Vec<(usize, usize)>>> = self
            .target_groups
            .iter()
            .map(|targets| compute_target_allowed_ranges(path, projected, targets))
            .collect();

        let mut out = Vec::new();
        for rule in &self.rules {
            if !rule.allows_variants(&active_variants) {
                continue;
            }
            let allowed = group_masks
                .get(rule.target_group_idx)
                .and_then(|opt| opt.as_ref());

            for reg in &regions {
                if !rule.allows_span(reg.lang, reg.kind, reg.authorship) {
                    continue;
                }
                let matches = find_rule_matches_in_region(rule, ir, *reg);
                for (m_start, m_end, replacement) in matches {
                    let proj_range = ByteRange::new(m_start as u32, m_end as u32);
                    if m_start >= m_end || m_end > projected.len() {
                        continue;
                    }
                    let matched_slice = &projected[m_start..m_end];
                    if matched_slice == replacement {
                        continue;
                    }
                    if let Some(allowed_ranges) = allowed {
                        if !allowed_ranges
                            .iter()
                            .any(|&(as_, ae)| as_ <= m_start && m_end <= ae)
                        {
                            continue;
                        }
                    }
                    if excluded_proj.iter().any(|ex| proj_range.overlaps(*ex)) {
                        continue;
                    }
                    if ir.projection.placeholders.iter().any(|p| {
                        !p.projected_range.is_empty() && proj_range.overlaps(p.projected_range)
                    }) {
                        continue;
                    }
                    let src_range = ir.projection.to_source_range(proj_range);
                    if src_range.is_empty() || excluded_src.iter().any(|ex| src_range.overlaps(*ex))
                    {
                        continue;
                    }

                    let cause = match &rule.comment {
                        Some(c) if !c.trim().is_empty() => format!(
                            "prh ルール ({}) のパターンに一致し、備考「{}」の対象となっています",
                            rule.source_file,
                            c.trim()
                        ),
                        _ => format!(
                            "prh ルール ({}) で「{}」への表記統一が定められています",
                            rule.source_file, replacement
                        ),
                    };
                    let message = format!(
                        "起きたこと: 「{}」が prh 表記ルールに一致しました（期待: 「{}」） / 原因: {} / 対処方法: 「{}」を「{}」に置換してください",
                        matched_slice, replacement, cause, matched_slice, replacement
                    );

                    out.push(Diagnostic {
                        path: path.clone(),
                        range: src_range,
                        severity: Severity::Warning,
                        code: p05101.clone(),
                        message,
                        suggestion: Some(FixSuggestion {
                            range: src_range,
                            replacement: replacement.clone(),
                            title: format!("prh により「{}」へ置換", replacement),
                            priority: 80,
                        }),
                    });
                }
            }
        }
        out
    }
}

fn is_non_prose_span(kind: SpanKind) -> bool {
    matches!(
        kind,
        SpanKind::CodeBlock | SpanKind::Frontmatter | SpanKind::RubyReading
    )
}

fn collect_eval_regions(ir: &DocumentIr) -> Vec<EvalRegion> {
    let proj_len = ir.projection.projected.len();
    let mut regions = Vec::new();
    for s in &ir.spans {
        if is_non_prose_span(s.kind) || s.projected_range.is_empty() {
            continue;
        }
        let start = (s.projected_range.start as usize).min(proj_len);
        let end = (s.projected_range.end as usize).min(proj_len);
        if start < end {
            regions.push(EvalRegion {
                proj_start: start,
                proj_end: end,
                lang: s.lang,
                kind: s.kind,
                authorship: s.authorship,
            });
        }
    }
    if regions.is_empty() && proj_len > 0 {
        regions.push(EvalRegion {
            proj_start: 0,
            proj_end: proj_len,
            lang: ir.header.default_lang,
            kind: SpanKind::Paragraph,
            authorship: Authorship::SelfAuthor,
        });
    }
    regions
}

fn load_err(code: &'static str, happened: &str, cause: &str, fix: &str) -> PrhLoadError {
    PrhLoadError {
        code,
        message: format!(
            "起きたこと: {} / 原因: {} / 対処方法: {}",
            happened, cause, fix
        ),
    }
}

fn as_map(val: &YamlValue) -> Option<&[(String, YamlValue)]> {
    match val {
        YamlValue::Map(m) => Some(m),
        _ => None,
    }
}

fn parse_string_or_list(
    val: &YamlValue,
    current_path: &str,
    field: &str,
) -> Result<Vec<String>, PrhLoadError> {
    match val {
        YamlValue::Null => Ok(Vec::new()),
        YamlValue::Str(s) => {
            if s.is_empty() {
                Err(load_err(
                    "P03101",
                    &format!("`{}` の `{}` が無効です", current_path, field),
                    "空文字列が指定されています",
                    &format!("`{}` に有効な識別子を指定してください", field),
                ))
            } else {
                Ok(vec![s.clone()])
            }
        }
        YamlValue::Seq(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let Some(s) = item.as_str() else {
                    return Err(load_err(
                        "P03101",
                        &format!("`{}` の `{}` が無効です", current_path, field),
                        "リスト要素が文字列ではありません",
                        &format!("`{}` は文字列または文字列リストで指定してください", field),
                    ));
                };
                if s.is_empty() {
                    return Err(load_err(
                        "P03101",
                        &format!("`{}` の `{}` が無効です", current_path, field),
                        "空文字列要素が含まれています",
                        &format!("`{}` から空文字を削除してください", field),
                    ));
                }
                out.push(s.to_string());
            }
            Ok(out)
        }
        _ => Err(load_err(
            "P03101",
            &format!("`{}` の `{}` を解釈できませんでした", current_path, field),
            "文字列でも文字列リストでもありません",
            &format!("`{}` を文字列または配列で記述してください", field),
        )),
    }
}

fn parse_lang_list(
    val: Option<&YamlValue>,
    current_path: &str,
    ctx: &str,
) -> Result<Option<Vec<LangCode>>, PrhLoadError> {
    let Some(val) = val else {
        return Ok(None);
    };
    if matches!(val, YamlValue::Null) {
        return Ok(None);
    }
    let items = parse_string_or_list(val, current_path, ctx)?;
    let mut langs = Vec::new();
    for s in items {
        match s.as_str() {
            "all" | "*" => return Ok(Some(Vec::new())),
            "ja" | "jpn" => langs.push(LangCode::Ja),
            "en" | "eng" => langs.push(LangCode::En),
            "zh" | "zho" => langs.push(LangCode::Zh),
            "ko" | "kor" => langs.push(LangCode::Ko),
            "jbo" => langs.push(LangCode::Jbo),
            other => {
                return Err(load_err(
                    "P03101",
                    &format!(
                        "`{}` の `{}` に未対応の言語指定 `{}` があります",
                        current_path, ctx, other
                    ),
                    "サポート対象の言語コードではありません",
                    "`ja`・`en`・`zh`・`ko`・`jbo`・`all` のいずれかを指定してください",
                ));
            }
        }
    }
    Ok(Some(langs))
}

fn parse_scope_list(
    val: Option<&YamlValue>,
    current_path: &str,
    ctx: &str,
) -> Result<Option<Vec<SpanKind>>, PrhLoadError> {
    let Some(val) = val else {
        return Ok(None);
    };
    if matches!(val, YamlValue::Null) {
        return Ok(None);
    }
    let items = parse_string_or_list(val, current_path, ctx)?;
    let mut scopes = Vec::with_capacity(items.len());
    for s in items {
        match s.as_str() {
            "heading" => scopes.push(SpanKind::Heading),
            "paragraph" | "prose" => scopes.push(SpanKind::Paragraph),
            "dialogue" => scopes.push(SpanKind::Dialogue),
            "quote" => scopes.push(SpanKind::Quote),
            "note" => scopes.push(SpanKind::Note),
            other => {
                return Err(load_err(
                    "P03101",
                    &format!(
                        "`{}` の `{}` に不正なスコープ `{}` があります",
                        current_path, ctx, other
                    ),
                    "既知の散文スパン種別ではありません",
                    "`heading`・`paragraph`・`dialogue`・`quote`・`note` のいずれかを指定してください",
                ));
            }
        }
    }
    Ok(Some(scopes))
}

fn parse_authorship_list(
    val: Option<&YamlValue>,
    current_path: &str,
    ctx: &str,
) -> Result<Option<Vec<Authorship>>, PrhLoadError> {
    let Some(val) = val else {
        return Ok(None);
    };
    if matches!(val, YamlValue::Null) {
        return Ok(None);
    }
    let items = parse_string_or_list(val, current_path, ctx)?;
    let mut out = Vec::with_capacity(items.len());
    for s in items {
        match s.as_str() {
            "self" => out.push(Authorship::SelfAuthor),
            "other" => out.push(Authorship::Other),
            "unspecified" => out.push(Authorship::Unspecified),
            other => {
                return Err(load_err(
                    "P03101",
                    &format!(
                        "`{}` の `{}` に不正な話者属性 `{}` があります",
                        current_path, ctx, other
                    ),
                    "サポートされていない authorship 指定です",
                    "`self`・`other`・`unspecified` のいずれかを指定してください",
                ));
            }
        }
    }
    Ok(Some(out))
}

fn parse_match_mode(
    val: Option<&YamlValue>,
    current_path: &str,
    ctx: &str,
) -> Result<Option<MatchMode>, PrhLoadError> {
    let Some(val) = val else {
        return Ok(None);
    };
    if matches!(val, YamlValue::Null) {
        return Ok(None);
    }
    match val.as_str() {
        Some("surface") => Ok(Some(MatchMode::Surface)),
        Some("token") => Ok(Some(MatchMode::Token)),
        Some("lemma") => Ok(Some(MatchMode::Lemma)),
        Some("selmaho") => Ok(Some(MatchMode::Selmaho)),
        _ => Err(load_err(
            "P03101",
            &format!("`{}` の `{}` が不正です", current_path, ctx),
            "`matchMode` に未知の値が指定されています",
            "`surface`・`token`・`lemma`・`selmaho` のいずれかを指定してください",
        )),
    }
}

fn parse_case_mode(
    val: Option<&YamlValue>,
    current_path: &str,
    ctx: &str,
) -> Result<Option<CaseMode>, PrhLoadError> {
    let Some(val) = val else {
        return Ok(None);
    };
    if matches!(val, YamlValue::Null) {
        return Ok(None);
    }
    match val.as_str() {
        Some("exact") => Ok(Some(CaseMode::Exact)),
        Some("ignore") => Ok(Some(CaseMode::Ignore)),
        Some("preserve") => Ok(Some(CaseMode::Preserve)),
        _ => Err(load_err(
            "P03101",
            &format!("`{}` の `{}` が不正です", current_path, ctx),
            "`options.caseMode` に未知の値が指定されています",
            "`exact`・`ignore`・`preserve` のいずれかを指定してください",
        )),
    }
}

fn parse_unicode_norm(
    val: Option<&YamlValue>,
    current_path: &str,
    ctx: &str,
) -> Result<Option<UnicodeNormMode>, PrhLoadError> {
    let Some(val) = val else {
        return Ok(None);
    };
    if matches!(val, YamlValue::Null) {
        return Ok(None);
    }
    match val.as_str() {
        Some("none") => Ok(Some(UnicodeNormMode::None)),
        Some("nfc") => Ok(Some(UnicodeNormMode::Nfc)),
        _ => Err(load_err(
            "P03101",
            &format!("`{}` の `{}` が不正です", current_path, ctx),
            "`options.unicodeNorm` に未知の値が指定されています",
            "`none` または `nfc` を指定してください",
        )),
    }
}

fn parse_post_adjust(
    val: Option<&YamlValue>,
    current_path: &str,
    ctx: &str,
) -> Result<Option<PostAdjust>, PrhLoadError> {
    let Some(val) = val else {
        return Ok(None);
    };
    if matches!(val, YamlValue::Null) {
        return Ok(None);
    }
    match val.as_str() {
        Some("none") => Ok(Some(PostAdjust::None)),
        Some("en-article") => Ok(Some(PostAdjust::EnArticle)),
        Some("ko-josa") => Ok(Some(PostAdjust::KoJosa)),
        _ => Err(load_err(
            "P03101",
            &format!("`{}` の `{}` が不正です", current_path, ctx),
            "`postAdjust` に未知の値が指定されています",
            "`none`・`en-article`・`ko-josa` のいずれかを指定してください",
        )),
    }
}

fn parse_rule_defaults(
    root: &YamlValue,
    current_path: &str,
) -> Result<ConfigDefaults, PrhLoadError> {
    let langs = parse_lang_list(root.get("lang"), current_path, "lang")?.unwrap_or_default();
    let variants = match root.get("variant") {
        Some(v) => parse_string_or_list(v, current_path, "variant")?,
        None => Vec::new(),
    };
    let scopes = parse_scope_list(root.get("scope"), current_path, "scope")?;
    let authorships = parse_authorship_list(root.get("authorship"), current_path, "authorship")?;
    let match_mode = parse_match_mode(root.get("matchMode"), current_path, "matchMode")?
        .unwrap_or(MatchMode::Surface);
    let opts = root.get("options");
    let alpha_num_expand = opts
        .and_then(|o| o.get("alphaNumExpand"))
        .and_then(|v| v.as_bool());
    let case_mode = parse_case_mode(
        opts.and_then(|o| o.get("caseMode")),
        current_path,
        "options.caseMode",
    )?;
    let unicode_norm = parse_unicode_norm(
        opts.and_then(|o| o.get("unicodeNorm")),
        current_path,
        "options.unicodeNorm",
    )?
    .unwrap_or(UnicodeNormMode::None);
    let post_adjust = parse_post_adjust(root.get("postAdjust"), current_path, "postAdjust")?
        .unwrap_or(PostAdjust::None);

    Ok(ConfigDefaults {
        langs,
        variants,
        scopes,
        authorships,
        match_mode,
        alpha_num_expand,
        case_mode,
        unicode_norm,
        post_adjust,
    })
}

fn parse_imports(val: &YamlValue, current_path: &str) -> Result<Vec<ImportSpec>, PrhLoadError> {
    let Some(items) = val.as_seq() else {
        return Err(load_err(
            "P03101",
            &format!("`{}` の imports を解釈できませんでした", current_path),
            "imports が YAML リスト (`- ...`) ではありません",
            "`imports:` の配下を `- ./other.yml` のようなリスト形式に修正してください",
        ));
    };
    let mut specs = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        match item {
            YamlValue::Str(s) => {
                if s.is_empty() {
                    return Err(load_err(
                        "P03101",
                        &format!("`{}` の imports[{}] が無効です", current_path, idx),
                        "インポート先のパスが空文字です",
                        "有効なルールファイルへの相対パスを指定してください",
                    ));
                }
                specs.push(ImportSpec {
                    path: s.clone(),
                    disable_imports: false,
                    ignore_rules: Vec::new(),
                });
            }
            YamlValue::Map(_) => {
                let Some(path) = item.get("path").and_then(|v| v.as_str()) else {
                    return Err(load_err(
                        "P03101",
                        &format!(
                            "`{}` の imports[{}] を解釈できませんでした",
                            current_path, idx
                        ),
                        "imports のオブジェクト形式に必須フィールド `path` がありません",
                        "`path: ./other.yml` を追加してください",
                    ));
                };
                if path.is_empty() {
                    return Err(load_err(
                        "P03101",
                        &format!("`{}` の imports[{}] が無効です", current_path, idx),
                        "`path` が空文字です",
                        "有効なルールファイルへの相対パスを指定してください",
                    ));
                }
                let disable_imports = item
                    .get("disableImports")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let mut ignore_rules = Vec::new();
                if let Some(ign) = item.get("ignoreRules") {
                    let Some(seq) = ign.as_seq() else {
                        return Err(load_err(
                            "P03101",
                            &format!(
                                "`{}` の imports[{}].ignoreRules が不正です",
                                current_path, idx
                            ),
                            "ignoreRules が文字列リストではありません",
                            "`ignoreRules: [\"対象パターン\"]` のように配列で指定してください",
                        ));
                    };
                    for elem in seq {
                        if let Some(s) = elem.as_str() {
                            ignore_rules.push(s.to_string());
                        } else {
                            return Err(load_err(
                                "P03101",
                                &format!(
                                    "`{}` の imports[{}].ignoreRules 要素が不正です",
                                    current_path, idx
                                ),
                                "文字列以外の要素が含まれています",
                                "ignoreRules には除外したい pattern または expected を文字列で指定してください",
                            ));
                        }
                    }
                }
                specs.push(ImportSpec {
                    path: path.to_string(),
                    disable_imports,
                    ignore_rules,
                });
            }
            _ => {
                return Err(load_err(
                    "P03101",
                    &format!(
                        "`{}` の imports[{}] を解釈できませんでした",
                        current_path, idx
                    ),
                    "要素が文字列でもマッピングでもありません",
                    "ファイルパス文字列、または `{ path: ..., disableImports: ..., ignoreRules: ... }` を指定してください",
                ));
            }
        }
    }
    Ok(specs)
}

fn parse_targets(
    val: Option<&YamlValue>,
    current_path: &str,
) -> Result<Vec<PrhTarget>, PrhLoadError> {
    let Some(val) = val else {
        return Ok(Vec::new());
    };
    if matches!(val, YamlValue::Null) {
        return Ok(Vec::new());
    }
    let Some(items) = val.as_seq() else {
        return Err(load_err(
            "P03101",
            &format!("`{}` の targets を解釈できませんでした", current_path),
            "targets がリスト形式ではありません",
            "`targets:` を `- file: \"\\\\.md$\"` のようなリスト形式で記述してください",
        ));
    };
    let mut out = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let Some(file_str) = item.get("file").and_then(|v| v.as_str()) else {
            return Err(load_err(
                "P03101",
                &format!("`{}` の targets[{}] が不正です", current_path, idx),
                "必須フィールド `file` (文字列または `/regex/`) が指定されていません",
                "`file: \"\\\\.md$\"` のように対象ファイルを指定してください",
            ));
        };
        let file = compile_target_regex(file_str, current_path, "targets[].file")?;
        let includes = parse_target_regex_list(
            item.get("includes"),
            current_path,
            &format!("targets[{}].includes", idx),
        )?;
        let excludes = parse_target_regex_list(
            item.get("excludes"),
            current_path,
            &format!("targets[{}].excludes", idx),
        )?;
        out.push(PrhTarget {
            file,
            includes,
            excludes,
        });
    }
    Ok(out)
}

fn parse_target_regex_list(
    val: Option<&YamlValue>,
    current_path: &str,
    field: &str,
) -> Result<Vec<MiniRegex>, PrhLoadError> {
    let Some(val) = val else {
        return Ok(Vec::new());
    };
    if matches!(val, YamlValue::Null) {
        return Ok(Vec::new());
    }
    let Some(seq) = val.as_seq() else {
        return Err(load_err(
            "P03101",
            &format!("`{}` の `{}` を解釈できませんでした", current_path, field),
            "文字列リストではありません",
            &format!(
                "`{}` を文字列または `/regex/` の配列として記述してください",
                field
            ),
        ));
    };
    let mut list = Vec::with_capacity(seq.len());
    for item in seq {
        let Some(s) = item.as_str() else {
            return Err(load_err(
                "P03101",
                &format!("`{}` の `{}` 要素が不正です", current_path, field),
                "文字列以外の値が含まれています",
                "正規表現またはリテラル文字列を指定してください",
            ));
        };
        list.push(compile_target_regex(s, current_path, field)?);
    }
    Ok(list)
}

fn compile_target_regex(
    raw: &str,
    current_path: &str,
    field: &str,
) -> Result<MiniRegex, PrhLoadError> {
    if let Some((body, flags)) = split_regex_literal(raw) {
        MiniRegex::compile(body, flags).map_err(|e| {
            load_err(
                "P03101",
                &format!(
                    "`{}` の `{}` 内の正規表現 `{}` をコンパイルできませんでした",
                    current_path, field, raw
                ),
                &e,
                "括弧やエスケープなどの正規表現構文を修正してください",
            )
        })
    } else {
        MiniRegex::compile(raw, RegexFlags::default()).map_err(|e| {
            load_err(
                "P03101",
                &format!(
                    "`{}` の `{}` の正規表現 `{}` をコンパイルできませんでした",
                    current_path, field, raw
                ),
                &e,
                "正規表現構文を修正するか、リテラル文字は `\\` でエスケープしてください",
            )
        })
    }
}

fn parse_rules(
    val: Option<&YamlValue>,
    current_path: &str,
    target_group_idx: usize,
    defaults: &ConfigDefaults,
    spec_ir_fn: &mut dyn FnMut(&str, LangCode, &[String]) -> DocumentIr,
) -> Result<Vec<CompiledRule>, PrhLoadError> {
    let Some(val) = val else {
        return Ok(Vec::new());
    };
    if matches!(val, YamlValue::Null) {
        return Ok(Vec::new());
    }
    let Some(items) = val.as_seq() else {
        return Err(load_err(
            "P03101",
            &format!("`{}` の rules を解釈できませんでした", current_path),
            "rules が YAML リスト (`- ...`) ではありません",
            "`rules:` の直下に `- expected: ...` の形式でルールを並べてください",
        ));
    };

    let mut rules = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let compiled = compile_single_rule(
            item,
            idx,
            current_path,
            target_group_idx,
            defaults,
            spec_ir_fn,
        )?;
        rules.push(compiled);
    }
    Ok(rules)
}

fn default_alpha_expand(langs: &[LangCode], explicit: Option<bool>) -> bool {
    explicit.unwrap_or_else(|| langs.is_empty() || langs.contains(&LangCode::Ja))
}

fn compile_single_rule(
    item: &YamlValue,
    idx: usize,
    current_path: &str,
    target_group_idx: usize,
    defaults: &ConfigDefaults,
    spec_ir_fn: &mut dyn FnMut(&str, LangCode, &[String]) -> DocumentIr,
) -> Result<CompiledRule, PrhLoadError> {
    if let Some(expected_only) = item.as_str() {
        if expected_only.is_empty() {
            return Err(load_err(
                "P03101",
                &format!("`{}` の rules[{}] が無効です", current_path, idx),
                "空文字列のルール定義は許可されていません",
                "正書表記の文字列 (例: `- JavaScript`) を指定してください",
            ));
        }
        let expand = default_alpha_expand(&defaults.langs, defaults.alpha_num_expand);
        let case_mode = defaults.case_mode.unwrap_or(CaseMode::Exact);
        let pat_str = if expand {
            spread_alpha_num(expected_only)
        } else {
            escape_regex(expected_only)
        };
        let compiled = build_compiled_pattern(
            expected_only,
            &pat_str,
            false,
            false,
            RegexFlags {
                ignore_case: !matches!(case_mode, CaseMode::Exact),
                dot_all: false,
            },
            defaults.match_mode,
            defaults.unicode_norm,
            current_path,
            idx,
            expected_only,
        )?;
        return Ok(CompiledRule {
            expected: expected_only.to_string(),
            patterns: vec![compiled],
            regexp_must_empty_group: None,
            comment: None,
            source_file: current_path.to_string(),
            target_group_idx,
            langs: defaults.langs.clone(),
            variants: defaults.variants.clone(),
            scopes: defaults.scopes.clone(),
            authorships: defaults.authorships.clone(),
            match_mode: defaults.match_mode,
            case_mode,
            unicode_norm: defaults.unicode_norm,
            post_adjust: defaults.post_adjust,
        });
    }

    if as_map(item).is_none() {
        return Err(load_err(
            "P03101",
            &format!(
                "`{}` の rules[{}] を解釈できませんでした",
                current_path, idx
            ),
            "ルール要素が文字列でもマッピングでもありません",
            "`- expected: ...` 形式のマッピングか、文字列単独の省略記法で記述してください",
        ));
    }

    let expected = match item.get("expected") {
        Some(v) => match scalar_to_string(v) {
            Some(s) if !s.is_empty() => s,
            _ => {
                return Err(load_err(
                    "P03101",
                    &format!("`{}` の rules[{}] が無効です", current_path, idx),
                    "`expected` が空文字列、またはスカラー値ではありません",
                    "`expected` に置換後の非空文字列を指定してください",
                ));
            }
        },
        None => {
            return Err(load_err(
                "P03101",
                &format!(
                    "`{}` の rules[{}] に必須項目がありません",
                    current_path, idx
                ),
                "`expected` フィールドが未指定です",
                "すべてのルールオブジェクトに `expected: \"置換後の表記\"` を記述してください",
            ));
        }
    };

    let langs = parse_lang_list(
        item.get("lang"),
        current_path,
        &format!("rules[{}].lang", idx),
    )?
    .unwrap_or_else(|| defaults.langs.clone());
    let variants = match item.get("variant") {
        Some(v) => parse_string_or_list(v, current_path, &format!("rules[{}].variant", idx))?,
        None => defaults.variants.clone(),
    };
    let scopes = parse_scope_list(
        item.get("scope"),
        current_path,
        &format!("rules[{}].scope", idx),
    )?
    .or_else(|| defaults.scopes.clone());
    let authorships = parse_authorship_list(
        item.get("authorship"),
        current_path,
        &format!("rules[{}].authorship", idx),
    )?
    .or_else(|| defaults.authorships.clone());
    let match_mode = parse_match_mode(
        item.get("matchMode"),
        current_path,
        &format!("rules[{}].matchMode", idx),
    )?
    .unwrap_or(defaults.match_mode);
    let post_adjust = parse_post_adjust(
        item.get("postAdjust"),
        current_path,
        &format!("rules[{}].postAdjust", idx),
    )?
    .unwrap_or(defaults.post_adjust);

    let opts = item.get("options");
    let word_boundary = opts
        .and_then(|o| o.get("wordBoundary"))
        .and_then(|b| b.as_bool())
        .unwrap_or(false);
    let explicit_alpha = opts
        .and_then(|o| o.get("alphaNumExpand"))
        .and_then(|b| b.as_bool())
        .or(defaults.alpha_num_expand);
    let alpha_expand = default_alpha_expand(&langs, explicit_alpha);
    let case_mode = parse_case_mode(
        opts.and_then(|o| o.get("caseMode")),
        current_path,
        &format!("rules[{}].options.caseMode", idx),
    )?
    .or(defaults.case_mode)
    .unwrap_or(CaseMode::Exact);
    let unicode_norm = parse_unicode_norm(
        opts.and_then(|o| o.get("unicodeNorm")),
        current_path,
        &format!("rules[{}].options.unicodeNorm", idx),
    )?
    .unwrap_or(defaults.unicode_norm);

    let regexp_must_empty_group = match item.get("regexpMustEmpty") {
        None | Some(YamlValue::Null) => None,
        Some(v) => {
            let Some(s) = v.as_str() else {
                return Err(load_err(
                    "P03101",
                    &format!(
                        "`{}` の rules[{}] (expected: `{}`) が不正です",
                        current_path, idx, expected
                    ),
                    "`regexpMustEmpty` が文字列ではありません",
                    "`regexpMustEmpty: \"$1\"` のようにキャプチャ番号を指定してください",
                ));
            };
            let group_num = parse_capture_ref(s).ok_or_else(|| {
                load_err(
                    "P03101",
                    &format!("`{}` の rules[{}] (expected: `{}`) が不正です", current_path, idx, expected),
                    &format!("`regexpMustEmpty: \"{}\"` をキャプチャ参照 `$1..$99` として解釈できません", s),
                    "`regexpMustEmpty: \"$1\"` の形式で 1 以上のキャプチャグループ番号を指定してください",
                )
            })?;
            Some(group_num)
        }
    };

    let raw_patterns_val = item.get("pattern").or_else(|| item.get("patterns"));
    let mut compiled_patterns = Vec::new();
    match raw_patterns_val {
        None | Some(YamlValue::Null) => {
            let body = if alpha_expand {
                spread_alpha_num(&expected)
            } else {
                escape_regex(&expected)
            };
            compiled_patterns.push(build_compiled_pattern(
                &expected,
                &body,
                false,
                word_boundary,
                RegexFlags {
                    ignore_case: !matches!(case_mode, CaseMode::Exact),
                    dot_all: false,
                },
                match_mode,
                unicode_norm,
                current_path,
                idx,
                &expected,
            )?);
        }
        Some(YamlValue::Seq(seq)) => {
            if seq.is_empty() {
                return Err(load_err(
                    "P03101",
                    &format!(
                        "`{}` の rules[{}] (expected: `{}`) が無効です",
                        current_path, idx, expected
                    ),
                    "`pattern` / `patterns` の配列が空です",
                    "1 つ以上のパターンを指定するか、`pattern` / `patterns` を省略して自動展開させてください",
                ));
            }
            for pat_val in seq {
                let raw = scalar_to_string(pat_val).ok_or_else(|| {
                    load_err(
                        "P03101",
                        &format!(
                            "`{}` の rules[{}] (expected: `{}`) のパターンが不正です",
                            current_path, idx, expected
                        ),
                        "パターン配列にスカラー以外の値が含まれています",
                        "各パターンを文字列または `/regex/` として記述してください",
                    )
                })?;
                compiled_patterns.push(compile_pattern_entry(
                    &raw,
                    word_boundary,
                    match_mode,
                    case_mode,
                    unicode_norm,
                    current_path,
                    idx,
                    &expected,
                )?);
            }
        }
        Some(single_val) => {
            let raw = scalar_to_string(single_val).ok_or_else(|| {
                load_err(
                    "P03101",
                    &format!(
                        "`{}` の rules[{}] (expected: `{}`) のパターンが不正です",
                        current_path, idx, expected
                    ),
                    "`pattern` が文字列または配列ではありません",
                    "文字列、`/regex/`、またはそれらの配列を指定してください",
                )
            })?;
            compiled_patterns.push(compile_pattern_entry(
                &raw,
                word_boundary,
                match_mode,
                case_mode,
                unicode_norm,
                current_path,
                idx,
                &expected,
            )?);
        }
    }

    let comment = item.get("prh").and_then(scalar_to_string);
    let specs = parse_specs(item.get("specs"), current_path, idx, &expected)?;

    let rule = CompiledRule {
        expected,
        patterns: compiled_patterns,
        regexp_must_empty_group,
        comment,
        source_file: current_path.to_string(),
        target_group_idx,
        langs,
        variants,
        scopes,
        authorships,
        match_mode,
        case_mode,
        unicode_norm,
        post_adjust,
    };

    verify_rule_specs(&rule, &specs, idx, spec_ir_fn)?;
    Ok(rule)
}

#[allow(clippy::too_many_arguments)]
fn compile_pattern_entry(
    raw: &str,
    word_boundary: bool,
    match_mode: MatchMode,
    case_mode: CaseMode,
    unicode_norm: UnicodeNormMode,
    current_path: &str,
    idx: usize,
    expected: &str,
) -> Result<CompiledPattern, PrhLoadError> {
    if raw.is_empty() {
        return Err(load_err(
            "P03101",
            &format!(
                "`{}` の rules[{}] (expected: `{}`) が無効です",
                current_path, idx, expected
            ),
            "空文字列のパターン (`\"\"`) が指定されています",
            "空でないパターン文字列または正規表現リテラル `/.../` を指定してください",
        ));
    }

    let (body, mut flags, is_regex_lit) =
        if let Some((re_body, re_flags)) = split_regex_literal(raw) {
            if re_body.is_empty() {
                return Err(load_err(
                    "P03101",
                    &format!(
                        "`{}` の rules[{}] (expected: `{}`) のパターン `{}` が無効です",
                        current_path, idx, expected, raw
                    ),
                    "空の正規表現リテラル `//` が指定されています",
                    "マッチさせたい表現を `/` と `/` の間に記述してください",
                ));
            }
            (re_body.to_string(), re_flags, true)
        } else {
            (escape_regex(raw), RegexFlags::default(), false)
        };

    if !matches!(case_mode, CaseMode::Exact) {
        flags.ignore_case = true;
    }

    build_compiled_pattern(
        raw,
        &body,
        is_regex_lit,
        word_boundary,
        flags,
        match_mode,
        unicode_norm,
        current_path,
        idx,
        expected,
    )
}

#[allow(clippy::too_many_arguments)]
fn build_compiled_pattern(
    raw: &str,
    body: &str,
    is_regex_literal: bool,
    word_boundary: bool,
    flags: RegexFlags,
    match_mode: MatchMode,
    unicode_norm: UnicodeNormMode,
    current_path: &str,
    idx: usize,
    expected: &str,
) -> Result<CompiledPattern, PrhLoadError> {
    let final_pat = wrap_word_boundary(body, word_boundary);
    let regex = MiniRegex::compile(&final_pat, flags).map_err(|e| {
        load_err(
            "P03101",
            &format!(
                "`{}` の rules[{}] (expected: `{}`) のパターン `{}` をコンパイルできませんでした",
                current_path, idx, expected, raw
            ),
            &e,
            "正規表現の括弧・文字クラス・エスケープ (`\\`) の構文を修正してください",
        )
    })?;

    let anchored_regex = if !matches!(match_mode, MatchMode::Surface) {
        MiniRegex::compile(&format!("^(?:{})$", body), flags).ok()
    } else {
        None
    };

    let nfc_regex = if unicode_norm == UnicodeNormMode::Nfc {
        let nfc_raw = if is_regex_literal {
            normalize_nfc(body)
        } else {
            escape_regex(&normalize_nfc(raw))
        };
        let nfc_pat = wrap_word_boundary(&nfc_raw, word_boundary);
        MiniRegex::compile(&nfc_pat, flags).ok()
    } else {
        None
    };

    Ok(CompiledPattern {
        raw: raw.to_string(),
        is_regex_literal,
        regex,
        anchored_regex,
        nfc_regex,
    })
}

fn parse_specs(
    val: Option<&YamlValue>,
    current_path: &str,
    rule_idx: usize,
    expected: &str,
) -> Result<Vec<PrhSpec>, PrhLoadError> {
    let Some(val) = val else {
        return Ok(Vec::new());
    };
    if matches!(val, YamlValue::Null) {
        return Ok(Vec::new());
    }
    let Some(seq) = val.as_seq() else {
        return Err(load_err(
            "P03101",
            &format!(
                "`{}` の rules[{}] (expected: `{}`) の specs を解釈できませんでした",
                current_path, rule_idx, expected
            ),
            "`specs` がリスト形式ではありません",
            "`specs:` を `- from: ...` / `  to: ...` のリストで記述してください",
        ));
    };
    let mut specs = Vec::with_capacity(seq.len());
    for (s_idx, item) in seq.iter().enumerate() {
        let Some(from) = item.get("from").and_then(scalar_to_string) else {
            return Err(load_err(
                "P03101",
                &format!(
                    "`{}` の rules[{}].specs[{}] (expected: `{}`) が不正です",
                    current_path, rule_idx, s_idx, expected
                ),
                "`from` 文字列が指定されていません",
                "`from: \"入力文\"` を指定してください",
            ));
        };
        let Some(to) = item.get("to").and_then(scalar_to_string) else {
            return Err(load_err(
                "P03101",
                &format!(
                    "`{}` の rules[{}].specs[{}] (expected: `{}`) が不正です",
                    current_path, rule_idx, s_idx, expected
                ),
                "`to` 文字列が指定されていません",
                "`to: \"期待される置換結果\"` を指定してください",
            ));
        };
        let lang = match parse_lang_list(
            item.get("lang"),
            current_path,
            &format!("rules[{}].specs[{}].lang", rule_idx, s_idx),
        )? {
            Some(list) => list.into_iter().next(),
            None => None,
        };
        let variants = match item.get("variant") {
            Some(v) => Some(parse_string_or_list(
                v,
                current_path,
                &format!("rules[{}].specs[{}].variant", rule_idx, s_idx),
            )?),
            None => None,
        };
        specs.push(PrhSpec {
            from,
            to,
            lang,
            variants,
        });
    }
    Ok(specs)
}

fn verify_rule_specs(
    rule: &CompiledRule,
    specs: &[PrhSpec],
    rule_idx: usize,
    spec_ir_fn: &mut dyn FnMut(&str, LangCode, &[String]) -> DocumentIr,
) -> Result<(), PrhLoadError> {
    let default_spec_lang = rule.langs.first().copied().unwrap_or(LangCode::Ja);
    for (s_idx, spec) in specs.iter().enumerate() {
        let spec_lang = spec.lang.unwrap_or(default_spec_lang);
        let spec_vars = spec.variants.as_deref().unwrap_or(&rule.variants);

        let actual = if rule.match_mode == MatchMode::Surface
            && rule.post_adjust == PostAdjust::None
            && rule.unicode_norm == UnicodeNormMode::None
            && rule.case_mode == CaseMode::Exact
        {
            apply_surface_matches(rule, &spec.from)
        } else {
            let ir = spec_ir_fn(&spec.from, spec_lang, spec_vars);
            let mut single = PrhEngine {
                rules: vec![rule.clone()],
                target_groups: vec![Vec::new()],
            };
            single.rules[0].target_group_idx = 0;
            let opts = PrhEvalOptions {
                variants: spec_vars.to_vec(),
            };
            let diags = single.evaluate_with_options(&ir, &opts);
            crate::diag::apply_fixes(&spec.from, &ir.projection, &diags).updated
        };

        if actual != spec.to {
            return Err(load_err(
                "P03102",
                &format!(
                    "`{}` の rules[{}].specs[{}] (expected: `{}`) の自己検証に失敗しました",
                    rule.source_file, rule_idx, s_idx, rule.expected
                ),
                &format!(
                    "入力「{}」に対して「{}」を期待しましたが、実際の置換結果は「{}」でした",
                    spec.from, spec.to, actual
                ),
                "ルールの `pattern`・`expected`・`matchMode`・`postAdjust`・`regexpMustEmpty`、または `specs` の期待値を見直してください",
            ));
        }
    }
    Ok(())
}

fn apply_surface_matches(rule: &CompiledRule, text: &str) -> String {
    let matches = find_regex_matches_in_text(rule, text, 0, false);
    if matches.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;
    for (start, end, rep) in matches {
        if start < cursor {
            continue;
        }
        out.push_str(&text[cursor..start]);
        out.push_str(&rep);
        cursor = end;
    }
    out.push_str(&text[cursor..]);
    out
}

fn find_rule_matches_in_region(
    rule: &CompiledRule,
    ir: &DocumentIr,
    reg: EvalRegion,
) -> Vec<(usize, usize, String)> {
    let projected = &ir.projection.projected;
    let region_slice = &projected[reg.proj_start..reg.proj_end];

    let raw_matches = match rule.match_mode {
        MatchMode::Surface => {
            if rule.unicode_norm == UnicodeNormMode::Nfc {
                let (nfc_str, map) = normalize_nfc_with_map(region_slice);
                let nfc_matches = find_regex_matches_in_text(rule, &nfc_str, 0, true);
                let mut mapped = Vec::with_capacity(nfc_matches.len());
                for (ns, ne, rep) in nfc_matches {
                    if let Some((os, oe)) = map_nfc_range_to_orig(&map, ns, ne) {
                        mapped.push((reg.proj_start + os, reg.proj_start + oe, rep));
                    }
                }
                mapped
            } else {
                find_regex_matches_in_text(rule, region_slice, reg.proj_start, false)
            }
        }
        MatchMode::Token | MatchMode::Lemma | MatchMode::Selmaho => {
            find_token_mode_matches(rule, ir, reg)
        }
    };

    let mut adjusted = Vec::with_capacity(raw_matches.len());
    for (mut s, mut e, mut rep) in raw_matches {
        if s >= e || e > reg.proj_end {
            continue;
        }
        let orig = &projected[s..e];
        if rule.case_mode == CaseMode::Preserve {
            rep = preserve_casing(orig, &rep);
        }
        if orig == rep {
            continue;
        }
        match rule.post_adjust {
            PostAdjust::None => {}
            PostAdjust::EnArticle => {
                if let Some((ns, nr)) = adjust_en_article(projected, reg.proj_start, s, &rep) {
                    s = ns;
                    rep = nr;
                }
            }
            PostAdjust::KoJosa => {
                if let Some((ne, nr)) = adjust_ko_josa(projected, reg.proj_end, e, &rep) {
                    e = ne;
                    rep = nr;
                }
            }
        }
        adjusted.push((s, e, rep));
    }

    adjusted.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)));
    let mut non_overlap = Vec::with_capacity(adjusted.len());
    let mut last_end = 0usize;
    for (s, e, rep) in adjusted {
        if s < last_end || s >= e {
            continue;
        }
        non_overlap.push((s, e, rep));
        last_end = e;
    }
    non_overlap
}

fn find_regex_matches_in_text(
    rule: &CompiledRule,
    text: &str,
    base_offset: usize,
    use_nfc_regex: bool,
) -> Vec<(usize, usize, String)> {
    let mut candidates: Vec<(usize, usize, usize, String)> = Vec::new();
    for (pat_idx, pat) in rule.patterns.iter().enumerate() {
        let re = if use_nfc_regex {
            pat.nfc_regex.as_ref().unwrap_or(&pat.regex)
        } else {
            &pat.regex
        };
        for m in re.find_all(text) {
            if let Some(must_empty_idx) = rule.regexp_must_empty_group {
                if let Some(Some((cs, ce))) = m.captures.get(must_empty_idx).copied() {
                    if cs < ce {
                        continue;
                    }
                }
            }
            let replacement = expand_expected_captures(&rule.expected, text, &m);
            if m.start < m.end
                && (&text[m.start..m.end] == replacement && rule.case_mode != CaseMode::Preserve)
            {
                continue;
            }
            candidates.push((
                base_offset + m.start,
                base_offset + m.end,
                pat_idx,
                replacement,
            ));
        }
    }

    candidates.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.2.cmp(&b.2))
            .then_with(|| b.1.cmp(&a.1))
    });

    let mut chosen = Vec::new();
    let mut last_end = 0usize;
    for (start, end, _pat_idx, rep) in candidates {
        if start < last_end || start >= end {
            continue;
        }
        chosen.push((start, end, rep));
        last_end = end;
    }
    chosen
}

fn find_token_mode_matches(
    rule: &CompiledRule,
    ir: &DocumentIr,
    reg: EvalRegion,
) -> Vec<(usize, usize, String)> {
    let mut toks: Vec<&Token> = ir
        .tokens
        .iter()
        .filter(|t| {
            t.pos != PosCategory::Placeholder
                && t.placeholder_id.is_none()
                && (t.projected_range.start as usize) >= reg.proj_start
                && (t.projected_range.end as usize) <= reg.proj_end
                && t.projected_range.start < t.projected_range.end
        })
        .collect();
    toks.sort_by_key(|t| (t.projected_range.start, t.projected_range.end));
    if toks.is_empty() {
        return Vec::new();
    }

    let mut results = Vec::new();
    for pat in &rule.patterns {
        if pat.is_regex_literal {
            let re = pat.anchored_regex.as_ref().unwrap_or(&pat.regex);
            for tok in &toks {
                let target = token_target_field(tok, rule.match_mode, rule.unicode_norm);
                if re.is_match(&target) {
                    let s = tok.projected_range.start as usize;
                    let e = tok.projected_range.end as usize;
                    let rep = adapt_inflection_for_token(tok, &rule.expected, rule.match_mode);
                    if tok.surface != rep {
                        results.push((s, e, rep));
                    }
                }
            }
        } else {
            let pat_words: Vec<&str> = pat.raw.split_whitespace().collect();
            if pat_words.is_empty() {
                continue;
            }
            if pat_words.len() == 1 {
                let target_word = if rule.unicode_norm == UnicodeNormMode::Nfc {
                    normalize_nfc(pat_words[0])
                } else {
                    pat_words[0].to_string()
                };
                for tok in &toks {
                    let field = token_target_field(tok, rule.match_mode, rule.unicode_norm);
                    let matched = if rule.case_mode == CaseMode::Exact {
                        field == target_word
                    } else {
                        eq_ignore_ascii(&field, &target_word)
                    };
                    if matched {
                        let s = tok.projected_range.start as usize;
                        let e = tok.projected_range.end as usize;
                        let rep = adapt_inflection_for_token(tok, &rule.expected, rule.match_mode);
                        if tok.surface != rep {
                            results.push((s, e, rep));
                        }
                    }
                }
            } else if toks.len() >= pat_words.len() {
                for win in toks.windows(pat_words.len()) {
                    let all_match = win.iter().zip(pat_words.iter()).all(|(tok, pw)| {
                        let field = token_target_field(tok, rule.match_mode, rule.unicode_norm);
                        let target_word = if rule.unicode_norm == UnicodeNormMode::Nfc {
                            normalize_nfc(pw)
                        } else {
                            (*pw).to_string()
                        };
                        if rule.case_mode == CaseMode::Exact {
                            field == target_word
                        } else {
                            eq_ignore_ascii(&field, &target_word)
                        }
                    });
                    if all_match {
                        let s = win[0].projected_range.start as usize;
                        let e = win[win.len() - 1].projected_range.end as usize;
                        results.push((s, e, rule.expected.clone()));
                    }
                }
            }
        }
    }
    results
}

fn token_target_field(tok: &Token, mode: MatchMode, norm: UnicodeNormMode) -> String {
    let raw = match mode {
        MatchMode::Token => tok.surface.as_str(),
        MatchMode::Lemma => tok.lemma.as_str(),
        MatchMode::Selmaho => tok
            .pos_detail
            .split(':')
            .next_back()
            .unwrap_or(&tok.pos_detail),
        MatchMode::Surface => tok.surface.as_str(),
    };
    if norm == UnicodeNormMode::Nfc {
        normalize_nfc(raw)
    } else {
        raw.to_string()
    }
}

fn eq_ignore_ascii(a: &str, b: &str) -> bool {
    a.to_ascii_lowercase() == b.to_ascii_lowercase()
}

/// Preserve basic regular inflection (`-s`/`-es`, `-ed`, `-ing`) when replacing via `matchMode: lemma`.
fn adapt_inflection_for_token(tok: &Token, expected: &str, mode: MatchMode) -> String {
    if mode != MatchMode::Lemma {
        return expected.to_string();
    }
    let surf_l = tok.surface.to_ascii_lowercase();
    let lem_l = tok.lemma.to_ascii_lowercase();
    if surf_l == lem_l || !expected.is_ascii() || expected.contains(' ') {
        return expected.to_string();
    }
    if surf_l.ends_with("s") && lem_l != surf_l {
        if expected.ends_with(['s', 'x', 'z'])
            || expected.ends_with("ch")
            || expected.ends_with("sh")
        {
            return format!("{}es", expected);
        }
        return format!("{}s", expected);
    }
    if surf_l.ends_with("ed") && expected.ends_with('e') {
        return format!("{}d", expected);
    }
    if surf_l.ends_with("ed") {
        return format!("{}ed", expected);
    }
    if surf_l.ends_with("ing") {
        let base = expected.strip_suffix('e').unwrap_or(expected);
        return format!("{}ing", base);
    }
    expected.to_string()
}

/// Transfer word casing (`ALL CAPS`, `Title`, `lower`) from `orig` onto `replacement`.
fn preserve_casing(orig: &str, replacement: &str) -> String {
    let alpha_chars: Vec<char> = orig.chars().filter(|c| c.is_ascii_alphabetic()).collect();
    if alpha_chars.is_empty() {
        return replacement.to_string();
    }
    if alpha_chars.len() > 1 && alpha_chars.iter().all(|c| c.is_ascii_uppercase()) {
        return replacement.to_ascii_uppercase();
    }
    if alpha_chars[0].is_ascii_uppercase() {
        let mut out = String::with_capacity(replacement.len());
        let mut first = true;
        for ch in replacement.chars() {
            if first && ch.is_ascii_alphabetic() {
                out.push(ch.to_ascii_uppercase());
                first = false;
            } else {
                out.push(ch.to_ascii_lowercase());
            }
        }
        return out;
    }
    if alpha_chars.iter().all(|c| c.is_ascii_lowercase()) {
        return replacement.to_ascii_lowercase();
    }
    replacement.to_string()
}

fn adjust_en_article(
    projected: &str,
    reg_start: usize,
    match_start: usize,
    replacement: &str,
) -> Option<(usize, String)> {
    let prefix = &projected[reg_start..match_start];
    let trimmed = prefix.trim_end_matches(|c: char| c == ' ' || c == '\t');
    let ws_len = prefix.len() - trimmed.len();
    if ws_len == 0 {
        return None;
    }
    let ws_str = &prefix[trimmed.len()..];

    let word_start_rel = trimmed
        .rfind(|c: char| !c.is_ascii_alphanumeric())
        .map(|p| p + 1)
        .unwrap_or(0);
    let art = &trimmed[word_start_rel..];
    let expect_an = en_starts_with_vowel_sound(replacement);
    let new_art = match art {
        "a" if expect_an => "an",
        "A" if expect_an => "An",
        "an" if !expect_an => "a",
        "An" if !expect_an => "A",
        "AN" if !expect_an => "A",
        _ => return None,
    };
    Some((
        reg_start + word_start_rel,
        format!("{}{}{}", new_art, ws_str, replacement),
    ))
}

fn en_starts_with_vowel_sound(word: &str) -> bool {
    let first_word = word.split_whitespace().next().unwrap_or(word);
    let lower = first_word.to_ascii_lowercase();
    if lower.starts_with("uni") || lower.starts_with("use") || lower.starts_with("eur") {
        return false;
    }
    if lower.starts_with("hour") || lower.starts_with("honest") || lower.starts_with("heir") {
        return true;
    }
    lower.starts_with(['a', 'e', 'i', 'o', 'u'])
}

fn adjust_ko_josa(
    projected: &str,
    reg_end: usize,
    match_end: usize,
    replacement: &str,
) -> Option<(usize, String)> {
    // Longest pairs first so `으로`/`로` is checked cleanly before 1-char suffixes.
    const PAIRS: &[(&str, &str, bool)] = &[
        // (with_batchim, without_batchim, is_euro)
        ("으로", "로", true),
        ("이나", "나", false),
        ("이랑", "랑", false),
        ("은", "는", false),
        ("이", "가", false),
        ("을", "를", false),
        ("과", "와", false),
        ("아", "야", false),
    ];

    let suffix_slice = &projected[match_end..reg_end];
    let mut matched_pair: Option<(&str, &str, bool, usize)> = None;
    for &(wb, wob, is_euro) in PAIRS {
        for cand in [wb, wob] {
            if suffix_slice.starts_with(cand) {
                let after = suffix_slice[cand.len()..].chars().next();
                let is_boundary = after.is_none()
                    || after.is_some_and(|c| {
                        c.is_whitespace()
                            || matches!(c, '.' | ',' | '!' | '?' | ')' | '」' | '』' | '"' | '\'')
                    });
                if is_boundary {
                    matched_pair = Some((wb, wob, is_euro, cand.len()));
                    break;
                }
            }
        }
        if matched_pair.is_some() {
            break;
        }
    }
    let (wb, wob, is_euro, orig_len) = matched_pair?;
    let existing = &suffix_slice[..orig_len];
    let (has_batchim, is_rieul) = ko_trailing_batchim(replacement)?;
    let target = if is_euro {
        if has_batchim && !is_rieul { wb } else { wob }
    } else if has_batchim {
        wb
    } else {
        wob
    };
    if existing == target {
        return None;
    }
    Some((match_end + orig_len, format!("{}{}", replacement, target)))
}

fn ko_trailing_batchim(word: &str) -> Option<(bool, bool)> {
    let ch = word.trim_end().chars().next_back()?;
    let code = ch as u32;
    if (0xAC00..=0xD7A3).contains(&code) {
        let jong = (code - 0xAC00) % 28;
        return Some((jong != 0, jong == 8));
    }
    match ch.to_ascii_lowercase() {
        '0' | '1' | '3' | '6' | '7' | '8' | 'l' | 'r' | 'm' | 'n' | 'b' | 'p' | 'k' | 't' => {
            let is_rieul = matches!(ch.to_ascii_lowercase(), '1' | '7' | '8' | 'l' | 'r');
            Some((true, is_rieul))
        }
        '2' | '4' | '5' | '9' | 'a' | 'e' | 'i' | 'o' | 'u' | 'y' => Some((false, false)),
        _ => None,
    }
}

/// Expand `$1..$99` capture placeholders in `expected` (`$0` or out-of-range left literal).
fn expand_expected_captures(expected: &str, text: &str, m: &RegexMatch) -> String {
    if !expected.contains('$') {
        return expected.to_string();
    }
    let bytes = expected.as_bytes();
    let mut out = String::with_capacity(expected.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'$' {
            let mut j = i + 1;
            let mut num = 0usize;
            let mut digits = 0usize;
            while j < bytes.len() && bytes[j].is_ascii_digit() && digits < 2 {
                num = num * 10 + (bytes[j] - b'0') as usize;
                j += 1;
                digits += 1;
            }
            if digits > 0 && num >= 1 && num < m.captures.len() {
                if let Some((cs, ce)) = m.captures[num] {
                    out.push_str(&text[cs..ce]);
                }
                i = j;
                continue;
            }
        }
        let ch = expected[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn parse_capture_ref(s: &str) -> Option<usize> {
    let rest = s.strip_prefix('$')?;
    if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: usize = rest.parse().ok()?;
    (1..=99).contains(&n).then_some(n)
}

fn wrap_word_boundary(pat: &str, word_boundary: bool) -> String {
    if word_boundary {
        format!(r"\b(?:{})\b", pat)
    } else {
        pat.to_string()
    }
}

/// Split `/pattern/flags` regex literal.
/// Returns `None` if not `/.../` or if flags contain unrecognized characters.
fn split_regex_literal(raw: &str) -> Option<(&str, RegexFlags)> {
    let after_first = raw.strip_prefix('/')?;
    let last_slash = after_first.rfind('/')?;
    let body = &after_first[..last_slash];
    let flag_str = &after_first[last_slash + 1..];
    let mut flags = RegexFlags::default();
    for ch in flag_str.chars() {
        match ch {
            'i' => flags.ignore_case = true,
            's' => flags.dot_all = true,
            'g' | 'm' | 'u' => {}
            _ => return None,
        }
    }
    Some((body, flags))
}

fn escape_regex(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if matches!(
            ch,
            '\\' | '*'
                | '+'
                | '.'
                | '?'
                | '{'
                | '}'
                | '('
                | ')'
                | '|'
                | '^'
                | '$'
                | '['
                | ']'
                | '/'
        ) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// `prh`'s `spreadAlphaNum`: expand ASCII alphanumeric characters to `[aAａＡ]` and `[0０]`.
fn spread_alpha_num(expected: &str) -> String {
    let mut out = String::with_capacity(expected.len() * 4);
    for ch in expected.chars() {
        if ch.is_ascii_alphabetic() {
            let lower = ch.to_ascii_lowercase();
            let upper = ch.to_ascii_uppercase();
            let fw_lower = char::from_u32(0xFF41 + (lower as u32 - b'a' as u32)).unwrap();
            let fw_upper = char::from_u32(0xFF21 + (upper as u32 - b'A' as u32)).unwrap();
            out.push('[');
            out.push(lower);
            out.push(upper);
            out.push(fw_lower);
            out.push(fw_upper);
            out.push(']');
        } else if ch.is_ascii_digit() {
            let fw_digit = char::from_u32(0xFF10 + (ch as u32 - b'0' as u32)).unwrap();
            out.push('[');
            out.push(ch);
            out.push(fw_digit);
            out.push(']');
        } else {
            if matches!(
                ch,
                '\\' | '*'
                    | '+'
                    | '.'
                    | '?'
                    | '{'
                    | '}'
                    | '('
                    | ')'
                    | '|'
                    | '^'
                    | '$'
                    | '['
                    | ']'
                    | '/'
            ) {
                out.push('\\');
            }
            out.push(ch);
        }
    }
    out
}

fn scalar_to_string(v: &YamlValue) -> Option<String> {
    match v {
        YamlValue::Str(s) => Some(s.clone()),
        YamlValue::Int(n) => Some(n.to_string()),
        YamlValue::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn matches_ignore_rule(rule: &CompiledRule, ignores: &[String]) -> bool {
    ignores
        .iter()
        .any(|ig| ig == &rule.expected || rule.patterns.iter().any(|p| &p.raw == ig))
}

fn compute_target_allowed_ranges(
    path: &str,
    projected: &str,
    targets: &[PrhTarget],
) -> Option<Vec<(usize, usize)>> {
    let matching: Vec<&PrhTarget> = targets.iter().filter(|t| t.file.is_match(path)).collect();
    if matching.is_empty() {
        return None;
    }
    let mut allowed = vec![(0usize, projected.len())];
    for target in matching {
        if !target.includes.is_empty() {
            let mut inc_ranges = Vec::new();
            for inc in &target.includes {
                for m in inc.find_all(projected) {
                    if m.start < m.end {
                        inc_ranges.push((m.start, m.end));
                    }
                }
            }
            allowed = intersect_ranges(&allowed, &merge_ranges(inc_ranges));
        }
        if !target.excludes.is_empty() {
            let mut exc_ranges = Vec::new();
            for exc in &target.excludes {
                for m in exc.find_all(projected) {
                    if m.start < m.end {
                        exc_ranges.push((m.start, m.end));
                    }
                }
            }
            allowed = subtract_ranges(&allowed, &merge_ranges(exc_ranges));
        }
    }
    Some(allowed)
}

fn merge_ranges(mut ranges: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    if ranges.is_empty() {
        return ranges;
    }
    ranges.sort();
    let mut merged = vec![ranges[0]];
    for (s, e) in ranges.into_iter().skip(1) {
        let last = merged.last_mut().unwrap();
        if s <= last.1 {
            last.1 = last.1.max(e);
        } else {
            merged.push((s, e));
        }
    }
    merged
}

fn intersect_ranges(a: &[(usize, usize)], b: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for &(as_, ae) in a {
        for &(bs, be) in b {
            let s = as_.max(bs);
            let e = ae.min(be);
            if s < e {
                out.push((s, e));
            }
        }
    }
    merge_ranges(out)
}

fn subtract_ranges(allowed: &[(usize, usize)], excludes: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for &(mut s, e) in allowed {
        for &(xs, xe) in excludes {
            if xe <= s {
                continue;
            }
            if xs >= e {
                break;
            }
            if s < xs {
                out.push((s, xs));
            }
            s = xe.min(e);
        }
        if s < e {
            out.push((s, e));
        }
    }
    out
}

fn resolve_relative_path(base_file: &str, rel: &str) -> String {
    if rel.starts_with('/') {
        return normalize_path(rel);
    }
    let dir = match base_file.rfind('/') {
        Some(pos) => &base_file[..pos],
        None => "",
    };
    let joined = if dir.is_empty() {
        rel.to_string()
    } else {
        format!("{}/{}", dir, rel)
    };
    normalize_path(&joined)
}

fn normalize_path(path: &str) -> String {
    let is_abs = path.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if matches!(parts.last(), Some(&s) if s != "..") {
                    parts.pop();
                } else if !is_abs {
                    parts.push("..");
                }
            }
            s => parts.push(s),
        }
    }
    let joined = parts.join("/");
    if is_abs {
        format!("/{}", joined)
    } else if joined.is_empty() {
        ".".to_string()
    } else {
        joined
    }
}

/// Minimal `#![no_std]` fallback tokenizer for `poc-core` standalone `specs` checks.
fn default_spec_ir(text: &str, lang: LangCode, variants: &[String]) -> DocumentIr {
    let mut tokens = Vec::new();
    let mut idx = 0usize;
    let mut tok_id = 0u32;
    while idx < text.len() {
        let ch = text[idx..].chars().next().unwrap();
        if ch.is_whitespace() {
            idx += ch.len_utf8();
            continue;
        }
        let end = if ch.is_ascii_alphanumeric() {
            let mut e = idx + ch.len_utf8();
            while e < text.len() {
                let nc = text[e..].chars().next().unwrap();
                if nc.is_ascii_alphanumeric() || nc == '\'' || nc == '-' {
                    e += nc.len_utf8();
                } else {
                    break;
                }
            }
            e
        } else if (0xAC00..=0xD7A3).contains(&(ch as u32)) {
            let mut e = idx + ch.len_utf8();
            while e < text.len() {
                let nc = text[e..].chars().next().unwrap();
                if (0xAC00..=0xD7A3).contains(&(nc as u32)) {
                    e += nc.len_utf8();
                } else {
                    break;
                }
            }
            // Peel trailing 1-char/2-char Korean particle on noun for standalone tests
            let word = &text[idx..e];
            let peel = ["으로", "로", "은", "는", "이", "가", "을", "를", "과", "와"]
                .iter()
                .find(|p| word.len() > p.len() && word.ends_with(**p))
                .copied();
            if let Some(p) = peel {
                e -= p.len();
            }
            e
        } else {
            idx + ch.len_utf8()
        };
        let surf = &text[idx..end];
        let lower = surf.to_ascii_lowercase();
        let lemma = if lang == LangCode::En && lower.len() > 3 && lower.ends_with('s') {
            lower[..lower.len() - 1].to_string()
        } else if lang == LangCode::Jbo {
            surf.trim_matches('.').to_string()
        } else {
            lower
        };
        let selmaho = if lang == LangCode::Jbo && surf == "la" {
            if variants.iter().any(|v| v == "jbo-cll") {
                "CMAVO:LA"
            } else {
                "CMAVO:LE"
            }
        } else {
            "*"
        };
        tokens.push(Token {
            id: tok_id,
            sentence_id: 0,
            source_range: ByteRange::new(idx as u32, end as u32),
            projected_range: ByteRange::new(idx as u32, end as u32),
            surface: surf.to_string(),
            lemma,
            pos: PosCategory::NounGeneral,
            pos_detail: selmaho.to_string(),
            conj_form: "*".to_string(),
            score_milli: 900,
            hard_boundary: false,
            placeholder_id: None,
            norm: None,
            reading: None,
        });
        tok_id += 1;
        idx = end;
    }

    DocumentIr {
        header: DocumentHeader {
            path: "spec".to_string(),
            input_hash: "spec".to_string(),
            model_hash: "spec".to_string(),
            writing_mode: WritingMode::Horizontal,
            default_lang: lang,
            variants: variants.to_vec(),
        },
        projection: TextProjection {
            projected: text.to_string(),
            segments: vec![ProjectionSegment {
                proj_start: 0,
                proj_end: text.len() as u32,
                src_start: 0,
                src_end: text.len() as u32,
                placeholder_id: None,
            }],
            placeholders: Vec::new(),
            transparent_source_ranges: Vec::new(),
        },
        spans: vec![StructuralSpan {
            id: 0,
            parent: None,
            kind: SpanKind::Paragraph,
            source_range: ByteRange::new(0, text.len() as u32),
            projected_range: ByteRange::new(0, text.len() as u32),
            lang,
            authorship: Authorship::SelfAuthor,
            speaker: None,
            register: None,
            exclude_from_training: false,
        }],
        sentences: Vec::new(),
        tokens,
        deps: Vec::new(),
        syntax_nodes: Vec::new(),
        inline_registers: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diag::apply_fixes;
    use crate::placeholder::PlaceholderEntry;

    fn make_ir(path: &str, text: &str) -> DocumentIr {
        let mut ir = default_spec_ir(text, LangCode::Ja, &[]);
        ir.header.path = path.to_string();
        ir
    }

    #[test]
    fn negative_lookahead_window_rule_like_dotfiles() {
        let yaml = r#"
version: 1
rules:
  - expected: ウィンドウ
    pattern: /窓(?!口)/
"#;
        let engine =
            PrhEngine::load_from_yaml("prh.yml", yaml, &mut |_| Err("no files".into())).unwrap();
        let src = "窓口の窓をウィンドウにする。";
        let ir = make_ir("sample.md", src);
        let diags = engine.evaluate(&ir);
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].code.as_str(), "P05101");
        assert!(diags[0].message.contains("起きたこと:"));
        assert!(diags[0].message.contains("原因:"));
        assert!(diags[0].message.contains("対処方法:"));
        let r = &src[diags[0].range.start as usize..diags[0].range.end as usize];
        assert_eq!(r, "窓");

        let fixed = apply_fixes(src, &ir.projection, &diags);
        assert_eq!(fixed.updated, "窓口のウィンドウをウィンドウにする。");
    }

    #[test]
    fn regexp_must_empty_and_capture_expansion() {
        let yaml = r#"
version: 1
rules:
  - expected: 記事
    pattern: /(記|大)?事/
    regexpMustEmpty: $1
    specs:
      - from: 事
        to: 記事
      - from: 大事
        to: 大事
  - expected: ($1)
    pattern: /（([^）]+)）/
    specs:
      - from: （注）
        to: (注)
"#;
        let engine =
            PrhEngine::load_from_yaml("prh.yml", yaml, &mut |_| Err("no files".into())).unwrap();
        let src = "大事な事（注）を記事に書く。";
        let ir = make_ir("a.txt", src);
        let diags = engine.evaluate(&ir);
        let fixed = apply_fixes(src, &ir.projection, &diags);
        assert_eq!(fixed.updated, "大事な記事(注)を記事に書く。");
    }

    #[test]
    fn spread_alpha_num_and_word_boundary() {
        let yaml = r#"
version: 1
rules:
  - JavaScript
  - expected: API
    pattern: /api/i
    options:
      wordBoundary: true
    specs:
      - from: api
        to: API
      - from: rapid
        to: rapid
"#;
        let engine =
            PrhEngine::load_from_yaml("prh.yml", yaml, &mut |_| Err("no files".into())).unwrap();
        let src = "ｊａｖａｓｃｒｉｐｔ と rapid と api を使う。";
        let ir = make_ir("a.md", src);
        let diags = engine.evaluate(&ir);
        let fixed = apply_fixes(src, &ir.projection, &diags);
        assert_eq!(fixed.updated, "JavaScript と rapid と API を使う。");
    }

    #[test]
    fn imports_precedence_ignore_and_cycle_detection() {
        let root_yaml = r#"
version: 1
imports:
  - path: ./sub/child.yml
    ignoreRules:
      - ブラウザ
rules:
  - expected: JavaScript
    pattern: /JS/
"#;
        let child_yaml = r#"
version: 1
rules:
  - expected: JavaScript
    pattern: /ジャバスクリプト/
  - expected: ブラウザ
    pattern: /ブラウザー/
  - expected: サーバ
    pattern: /サーバー/
"#;
        let engine = PrhEngine::load_from_yaml("dir/root.yml", root_yaml, &mut |p| {
            if p == "dir/sub/child.yml" {
                Ok(child_yaml.to_string())
            } else {
                Err(format!("missing {}", p))
            }
        })
        .unwrap();

        let src = "JS と ジャバスクリプト と ブラウザー と サーバー。";
        let ir = make_ir("a.txt", src);
        let diags = engine.evaluate(&ir);
        let fixed = apply_fixes(src, &ir.projection, &diags);
        assert_eq!(
            fixed.updated,
            "JavaScript と ジャバスクリプト と ブラウザー と サーバ。"
        );

        let cyclic = "version: 1\nimports:\n  - ./b.yml\n";
        let cyclic_b = "version: 1\nimports:\n  - ./a.yml\n";
        let err = PrhEngine::load_from_yaml("a.yml", cyclic, &mut |p| {
            if p == "b.yml" {
                Ok(cyclic_b.to_string())
            } else if p == "a.yml" {
                Ok(cyclic.to_string())
            } else {
                Err("not found".into())
            }
        })
        .unwrap_err();
        assert_eq!(err.code, "P03101");
        assert!(err.message.contains("起きたこと:"));
    }

    #[test]
    fn broken_spec_fails_with_three_part_p03102_error() {
        let yaml = r#"
version: 1
rules:
  - expected: ウィンドウ
    pattern: /窓/
    specs:
      - from: 窓口
        to: 窓口
"#;
        let err =
            PrhEngine::load_from_yaml("prh.yml", yaml, &mut |_| Err("no".into())).unwrap_err();
        assert_eq!(err.code, "P03102");
        assert!(err.message.contains("起きたこと:"));
        assert!(err.message.contains("原因:"));
        assert!(err.message.contains("対処方法:"));
    }

    #[test]
    fn skips_code_blocks_and_placeholders() {
        let yaml = "version: 1\nrules:\n  - expected: ウィンドウ\n    pattern: /窓(?!口)/\n";
        let engine = PrhEngine::load_from_yaml("prh.yml", yaml, &mut |_| Err("no".into())).unwrap();

        let text = "窓と<CODE>";
        let mut ir = make_ir("a.md", text);
        ir.spans.push(StructuralSpan {
            id: 1,
            parent: None,
            kind: SpanKind::CodeBlock,
            source_range: ByteRange::new(0, 3),
            projected_range: ByteRange::new(0, 3),
            lang: LangCode::Ja,
            authorship: Authorship::SelfAuthor,
            speaker: None,
            register: None,
            exclude_from_training: false,
        });
        ir.projection.placeholders.push(PlaceholderEntry {
            id: 0,
            kind: crate::placeholder::PlaceholderKind::InlineCode,
            source_range: ByteRange::new(6, 12),
            projected_range: ByteRange::new(6, 12),
            numeric_context: false,
            followed_by_case_particle: false,
            en_hint: crate::placeholder::EnNumberHint::SingularConsonant,
            ko_batchim: crate::placeholder::BatchimHint::Unknown,
        });
        assert!(engine.evaluate(&ir).is_empty());
    }

    #[test]
    fn english_lemma_case_preserve_variant_and_article_adjust() {
        let yaml = r#"
version: 1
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
"#;
        let engine = PrhEngine::load_from_yaml("prh.yml", yaml, &mut |_| Err("no".into())).unwrap();
        let src = "Color and colors in a second.";
        let ir = default_spec_ir(src, LangCode::En, &[]);

        // Without active en-GB variant, `color` -> `colour` is inactive; only `hour` applies.
        let diags_default = engine.evaluate(&ir);
        assert_eq!(
            apply_fixes(src, &ir.projection, &diags_default).updated,
            "Color and colors in an hour."
        );

        // With active `en-GB` variant, both apply cleanly.
        let opts = PrhEvalOptions {
            variants: vec!["en-GB".to_string()],
        };
        let diags_gb = engine.evaluate_with_options(&ir, &opts);
        assert_eq!(
            apply_fixes(src, &ir.projection, &diags_gb).updated,
            "Colour and colours in an hour."
        );
    }

    #[test]
    fn korean_token_josa_post_adjust_and_unicode_nfc() {
        let yaml = r#"
version: 1
lang: ko
rules:
  - expected: 프로그램
    pattern: 소프트웨어
    matchMode: token
    postAdjust: ko-josa
    specs:
      - from: 소프트웨어가 필요하다.
        to: 프로그램이 필요하다.
  - expected: 한국어
    pattern: 한국어_구형
    options:
      unicodeNorm: nfc
"#;
        let engine = PrhEngine::load_from_yaml("prh.yml", yaml, &mut |_| Err("no".into())).unwrap();

        let ko_text = "소프트웨어가 한국어_구형";
        let ir = default_spec_ir(ko_text, LangCode::Ko, &[]);
        let diags = engine.evaluate(&ir);
        let fixed = apply_fixes(ko_text, &ir.projection, &diags);
        assert_eq!(fixed.updated, "프로그램이 한국어");
    }

    #[test]
    fn mixed_lang_scope_and_authorship_isolate_spans() {
        let yaml = r#"
version: 1
rules:
  - expected: color
    pattern: colour
    lang: en
    scope: paragraph
    authorship: self
  - expected: ウィンドウ
    pattern: 窓
    lang: ja
"#;
        let engine = PrhEngine::load_from_yaml("prh.yml", yaml, &mut |_| Err("no".into())).unwrap();

        let text = "窓 colour colour";
        let mut ir = make_ir("mix.md", text);
        ir.spans = vec![
            StructuralSpan {
                id: 0,
                parent: None,
                kind: SpanKind::Paragraph,
                source_range: ByteRange::new(0, 4),
                projected_range: ByteRange::new(0, 4),
                lang: LangCode::Ja,
                authorship: Authorship::SelfAuthor,
                speaker: None,
                register: None,
                exclude_from_training: false,
            },
            StructuralSpan {
                id: 1,
                parent: None,
                kind: SpanKind::Paragraph,
                source_range: ByteRange::new(4, 10),
                projected_range: ByteRange::new(4, 10),
                lang: LangCode::En,
                authorship: Authorship::SelfAuthor,
                speaker: None,
                register: None,
                exclude_from_training: false,
            },
            StructuralSpan {
                id: 2,
                parent: None,
                kind: SpanKind::Quote,
                source_range: ByteRange::new(10, 16),
                projected_range: ByteRange::new(10, 16),
                lang: LangCode::En,
                authorship: Authorship::Other,
                speaker: None,
                register: None,
                exclude_from_training: true,
            },
        ];
        let diags = engine.evaluate(&ir);
        let fixed = apply_fixes(text, &ir.projection, &diags);
        // Only Japanese span + self English paragraph are rewritten; Quote/Other is untouched.
        assert_eq!(fixed.updated, "ウィンドウ color colour");
    }

    #[test]
    fn selmaho_mode_respects_lojban_variant() {
        let yaml = r#"
version: 1
lang: jbo
variant: jbo-cll
rules:
  - expected: lo
    pattern: LA
    matchMode: selmaho
    specs:
      - from: la djan
        to: lo djan
"#;
        let engine = PrhEngine::load_from_yaml("jbo.yml", yaml, &mut |_| Err("no".into())).unwrap();
        let text = "la djan";
        let ir = default_spec_ir(text, LangCode::Jbo, &["jbo-cll".to_string()]);
        let diags = engine.evaluate(&ir);
        assert_eq!(apply_fixes(text, &ir.projection, &diags).updated, "lo djan");
    }
}
