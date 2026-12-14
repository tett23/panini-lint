use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::diag::{Diagnostic, Severity};
use crate::ir::DocumentIr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeverityOverride {
    Off,
    Set(Severity),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProfileRulePolicy {
    pub disable: Vec<String>,
    pub severity_overrides: Vec<(String, SeverityOverride)>,
    pub max_dep_distance: Option<u32>,
    pub exclude_from_training: Option<bool>,
}

impl ProfileRulePolicy {
    pub fn merge_from(&mut self, child: &Self) {
        for code in &child.disable {
            if !self.disable.iter().any(|c| c == code) {
                self.disable.push(code.clone());
            }
        }
        for (code, ov) in &child.severity_overrides {
            if let Some(pos) = self.severity_overrides.iter().position(|(k, _)| k == code) {
                self.severity_overrides[pos].1 = *ov;
            } else {
                self.severity_overrides.push((code.clone(), *ov));
            }
        }
        if child.max_dep_distance.is_some() {
            self.max_dep_distance = child.max_dep_distance;
        }
        if child.exclude_from_training.is_some() {
            self.exclude_from_training = child.exclude_from_training;
        }
    }

    pub fn override_for(&self, code: &str) -> Option<SeverityOverride> {
        for (pat, ov) in self.severity_overrides.iter().rev() {
            if code_matches(pat, code) {
                return Some(*ov);
            }
        }
        if self.disables(code) {
            return Some(SeverityOverride::Off);
        }
        None
    }

    fn disables(&self, code: &str) -> bool {
        self.disable.iter().any(|pat| code_matches(pat, code))
    }
}

fn code_matches(pattern: &str, code: &str) -> bool {
    pattern == "*"
        || pattern == "all"
        || pattern == code
        || (pattern.eq_ignore_ascii_case("prh") && code == "P05101")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmetAnnotationRule {
    pub command_name: String,
    pub is_block: bool,
    pub register: Option<String>,
    pub disable: Vec<String>,
    pub exclude_from_training: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LintProfile {
    pub name: String,
    pub base: ProfileRulePolicy,
    pub registers: Vec<(String, ProfileRulePolicy)>,
}

impl Default for LintProfile {
    fn default() -> Self {
        Self::builtin("neutral")
    }
}

impl LintProfile {
    pub fn builtin(name: &str) -> Self {
        let mut reg_suppress = ProfileRulePolicy {
            disable: vec![
                "P02001".to_string(),
                "P02002".to_string(),
                "P02003".to_string(),
                "P02004".to_string(),
                "P02005".to_string(),
                "P02006".to_string(),
            ],
            severity_overrides: Vec::new(),
            max_dep_distance: None,
            exclude_from_training: Some(true),
        };
        let mut registers = Vec::new();
        for reg in [
            "quote",
            "weird",
            "igen",
            "xenoglossia",
            "kuzushi",
            "fragment",
            "broken",
            "monologue",
        ] {
            registers.push((reg.to_string(), reg_suppress.clone()));
        }
        reg_suppress.exclude_from_training = None;
        registers.push(("dialogue".to_string(), reg_suppress));

        let base = match name {
            "fiction" | "novel" | "horror" => ProfileRulePolicy {
                disable: vec!["P02004".to_string(), "P02005".to_string()],
                severity_overrides: Vec::new(),
                max_dep_distance: None,
                exclude_from_training: None,
            },
            _ => ProfileRulePolicy::default(),
        };

        Self {
            name: name.to_string(),
            base,
            registers,
        }
    }

    pub fn register_policy(&self, register: &str) -> Option<&ProfileRulePolicy> {
        self.registers
            .iter()
            .find(|(k, _)| k == register)
            .map(|(_, p)| p)
    }

    pub fn upsert_register_policy(&mut self, register: &str, policy: ProfileRulePolicy) {
        if let Some((_, existing)) = self.registers.iter_mut().find(|(k, _)| k == register) {
            existing.merge_from(&policy);
        } else {
            self.registers.push((register.to_string(), policy));
        }
    }

    pub fn merge_emet_rules(&mut self, emet_rules: &[EmetAnnotationRule]) {
        for r in emet_rules {
            let reg_name = r
                .register
                .clone()
                .unwrap_or_else(|| format!("cmd:{}", r.command_name));
            let policy = ProfileRulePolicy {
                disable: r.disable.clone(),
                severity_overrides: Vec::new(),
                max_dep_distance: None,
                exclude_from_training: if r.exclude_from_training {
                    Some(true)
                } else {
                    None
                },
            };
            self.upsert_register_policy(&reg_name, policy);
        }
    }
}

/// Filter and adjust diagnostics using active profile, `.gm` span/inline registers, and `.emet` annotation rules.
pub fn filter_diagnostics_with_profile(
    ir: &DocumentIr,
    diags: Vec<Diagnostic>,
    profile: &LintProfile,
    emet_rules: &[EmetAnnotationRule],
) -> Vec<Diagnostic> {
    filter_diagnostics_with_disable_priority(ir, diags, profile, emet_rules, |_| false)
}

/// For selected diagnostics, explicit disables take priority over severity overrides.
pub fn filter_diagnostics_with_disable_priority(
    ir: &DocumentIr,
    diags: Vec<Diagnostic>,
    profile: &LintProfile,
    emet_rules: &[EmetAnnotationRule],
    prefer_disable: impl Fn(&str) -> bool,
) -> Vec<Diagnostic> {
    let mut out = Vec::with_capacity(diags.len());
    for mut diag in diags {
        if let Some(severity) = profile_severity(ir, &diag, profile, emet_rules, &prefer_disable) {
            diag.severity = severity;
            out.push(diag);
        }
    }
    out
}

/// The severity a profile gives one diagnostic, or `None` when the profile, an Emet
/// annotation, or `--disable` turns it off.
pub fn profile_severity(
    ir: &DocumentIr,
    diag: &Diagnostic,
    profile: &LintProfile,
    emet_rules: &[EmetAnnotationRule],
    prefer_disable: &impl Fn(&str) -> bool,
) -> Option<Severity> {
    // Keep structural/system errors (`P01xxx`, `P06xxx`) active unless explicitly matched.
    let mut active_regs: Vec<&str> = Vec::new();
    for span in &ir.spans {
        if diag.range.start >= span.source_range.start && diag.range.start < span.source_range.end {
            if let Some(r) = span.register.as_deref() {
                if !active_regs.contains(&r) {
                    active_regs.push(r);
                }
            }
        }
    }
    for reg in &ir.inline_registers {
        if diag.range.start >= reg.source_range.start
            && diag.range.start < reg.source_range.end
            && !active_regs.contains(&reg.register.as_str())
        {
            active_regs.push(reg.register.as_str());
        }
    }

    let code = diag.code.as_str();
    let disable_has_priority = prefer_disable(code);
    let mut disabled = disable_has_priority && profile.base.disables(code);
    let mut decision = profile.base.override_for(code);
    for reg_name in &active_regs {
        if let Some(pol) = profile.register_policy(reg_name) {
            disabled |= disable_has_priority && pol.disables(code);
            if let Some(ov) = pol.override_for(code) {
                decision = Some(ov);
            }
        }
        for er in emet_rules {
            let matches_reg = er.register.as_deref() == Some(*reg_name)
                || *reg_name == er.command_name
                || *reg_name == format!("cmd:{}", er.command_name);
            if matches_reg && er.disable.iter().any(|p| code_matches(p, code)) {
                disabled = true;
                decision = Some(SeverityOverride::Off);
            }
        }
    }

    if disable_has_priority && disabled {
        return None;
    }
    match decision {
        Some(SeverityOverride::Off) => None,
        Some(SeverityOverride::Set(sev)) => Some(sev),
        None => Some(diag.severity),
    }
}

#[derive(Clone)]
struct ParsedAnnotation {
    name: String,
    args: Vec<(Option<String>, String)>,
}

/// Extract `@cmd(...)` and `@panini(...)` declaration annotations from a `tett23/emet` source file.
pub fn parse_emet_annotations(
    source: &str,
    ns: Option<&str>,
    imported_names: Option<&[String]>,
) -> Vec<EmetAnnotationRule> {
    let mut rules = Vec::new();
    let lines: Vec<&str> = source.lines().collect();
    let mut i = 0usize;

    while i < lines.len() {
        let trimmed = strip_emet_comment(lines[i]).trim().to_string();
        if !trimmed.starts_with('@') {
            i += 1;
            continue;
        }

        // Collect vertically stacked annotations before a top-level declaration.
        let mut stack: Vec<ParsedAnnotation> = Vec::new();
        while i < lines.len() {
            let line = strip_emet_comment(lines[i]).trim().to_string();
            if line.is_empty() {
                i += 1;
                continue;
            }
            if line.starts_with('@') {
                if let Some(ann) = parse_emet_annotation_line(&line) {
                    stack.push(ann);
                }
                i += 1;
            } else {
                break;
            }
        }

        if stack.is_empty() || i >= lines.len() {
            continue;
        }
        let decl_line = strip_emet_comment(lines[i]).trim().to_string();
        let Some((decl_name, is_pub)) = extract_emet_decl_name(&decl_line) else {
            continue;
        };
        if !is_pub {
            continue;
        }
        if let Some(filter_names) = imported_names {
            if !filter_names.iter().any(|n| n == &decl_name) {
                continue;
            }
        }

        let mut is_block = true;
        let mut cmd_name = decl_name.clone();
        let mut register: Option<String> = None;
        let mut disable: Vec<String> = Vec::new();
        let mut exclude_from_training = false;
        let mut has_panini = false;

        for ann in &stack {
            if ann.name == "cmd" {
                let mut pos_vals = ann.args.iter().filter(|(k, _)| k.is_none()).map(|(_, v)| v);
                if let Some(kind) = pos_vals.next() {
                    if kind == "inline" {
                        is_block = false;
                    } else if kind == "block" {
                        is_block = true;
                    }
                }
                if let Some(cname) = pos_vals.next() {
                    if !cname.is_empty() {
                        cmd_name = cname.clone();
                    }
                }
            } else if ann.name == "panini" {
                has_panini = true;
                for (k, v) in &ann.args {
                    match k.as_deref() {
                        Some("register") | Some("style") | None if register.is_none() => {
                            let clean = v.trim_start_matches(':').trim();
                            if !clean.is_empty() {
                                register = Some(clean.to_string());
                            }
                        }
                        Some("disable") | Some("suppress") => {
                            for item in split_emet_list_values(v) {
                                if !item.is_empty() && !disable.iter().any(|d| d == &item) {
                                    disable.push(item);
                                }
                            }
                        }
                        Some("train") => {
                            if v == "False" || v == "false" {
                                exclude_from_training = true;
                            }
                        }
                        Some("exclude_from_training") | Some("exclude-from-training") => {
                            if v == "True" || v == "true" {
                                exclude_from_training = true;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }

        if has_panini || register.is_some() || !disable.is_empty() {
            let full_cmd = match ns {
                Some(prefix) if !prefix.is_empty() => format!("{}.{}", prefix, cmd_name),
                _ => cmd_name.clone(),
            };
            rules.push(EmetAnnotationRule {
                command_name: full_cmd,
                is_block,
                register: register.or(Some(cmd_name)),
                disable,
                exclude_from_training,
            });
        }
    }

    rules
}

fn strip_emet_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut in_str = false;
    let mut esc = false;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
        } else if b == b'"' {
            in_str = true;
        } else if b == b'-' && i + 1 < bytes.len() && bytes[i + 1] == b'-' {
            return &line[..i];
        }
        i += 1;
    }
    line
}

fn parse_emet_annotation_line(line: &str) -> Option<ParsedAnnotation> {
    let rest = line.strip_prefix('@')?;
    if let Some(open_idx) = rest.find('(') {
        let name = rest[..open_idx].trim();
        let after_open = &rest[open_idx + 1..];
        let close_idx = after_open.rfind(')')?;
        let args_str = &after_open[..close_idx];
        let args = parse_emet_annotation_args(args_str);
        Some(ParsedAnnotation {
            name: name.to_string(),
            args,
        })
    } else {
        let name = rest.trim();
        if name.is_empty() {
            None
        } else {
            Some(ParsedAnnotation {
                name: name.to_string(),
                args: Vec::new(),
            })
        }
    }
}

fn parse_emet_annotation_args(s: &str) -> Vec<(Option<String>, String)> {
    let mut parts = Vec::new();
    let mut depth_sq = 0usize;
    let mut depth_par = 0usize;
    let mut in_str = false;
    let mut esc = false;
    let mut start = 0usize;
    for (idx, ch) in s.char_indices() {
        if in_str {
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            '"' => in_str = true,
            '[' => depth_sq += 1,
            ']' => depth_sq = depth_sq.saturating_sub(1),
            '(' => depth_par += 1,
            ')' => depth_par = depth_par.saturating_sub(1),
            ',' if depth_sq == 0 && depth_par == 0 => {
                if let Some(kv) = parse_emet_arg_item(&s[start..idx]) {
                    parts.push(kv);
                }
                start = idx + 1;
            }
            _ => {}
        }
    }
    if start < s.len() {
        if let Some(kv) = parse_emet_arg_item(&s[start..]) {
            parts.push(kv);
        }
    }
    parts
}

fn parse_emet_arg_item(raw: &str) -> Option<(Option<String>, String)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Split `key = val` outside quotes/brackets.
    let mut in_str = false;
    let mut depth = 0usize;
    for (idx, ch) in trimmed.char_indices() {
        if ch == '"' {
            in_str = !in_str;
        } else if !in_str {
            match ch {
                '[' | '(' => depth += 1,
                ']' | ')' => depth = depth.saturating_sub(1),
                '=' if depth == 0 => {
                    let key = trimmed[..idx].trim().trim_matches('"').to_string();
                    let val = unquote_emet_val(trimmed[idx + 1..].trim());
                    return Some((Some(key), val));
                }
                _ => {}
            }
        }
    }
    Some((None, unquote_emet_val(trimmed)))
}

fn unquote_emet_val(raw: &str) -> String {
    let t = raw.trim();
    if t.starts_with('"') && t.ends_with('"') && t.len() >= 2 {
        t[1..t.len() - 1].to_string()
    } else {
        t.to_string()
    }
}

fn split_emet_list_values(v: &str) -> Vec<String> {
    let inner = v.trim();
    let body = if inner.starts_with('[') && inner.ends_with(']') && inner.len() >= 2 {
        &inner[1..inner.len() - 1]
    } else {
        inner
    };
    body.split(',')
        .map(|item| {
            item.trim()
                .trim_matches('"')
                .trim_start_matches(':')
                .to_string()
        })
        .filter(|s| !s.is_empty())
        .collect()
}

fn extract_emet_decl_name(decl: &str) -> Option<(String, bool)> {
    let mut rest = decl.trim();
    let is_pub = if let Some(after_pub) = rest.strip_prefix("pub") {
        if after_pub.starts_with('(') {
            let close = after_pub.find(')')?;
            rest = after_pub[close + 1..].trim_start();
            true
        } else if after_pub.starts_with(char::is_whitespace) {
            rest = after_pub.trim_start();
            true
        } else {
            false
        }
    } else {
        false
    };
    let name_end = rest
        .find(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-')
        .unwrap_or(rest.len());
    let name = &rest[..name_end];
    if name.is_empty() {
        None
    } else {
        Some((name.to_string(), is_pub))
    }
}

/// Parse a `panini.toml` profile table into `LintProfile`, resolving `extends` inheritance cleanly.
pub fn parse_panini_toml(toml: &str, profile_name: &str) -> Result<LintProfile, String> {
    parse_panini_toml_with_disable_aliases(toml, profile_name, &[])
}

/// Apply aliases only to settings written by the user, leaving defaults independent.
pub fn parse_panini_toml_with_disable_aliases(
    toml: &str,
    profile_name: &str,
    aliases: &[(&str, &str)],
) -> Result<LintProfile, String> {
    let mut tables: Vec<(String, String, ProfileRulePolicy)> = Vec::new();
    let mut cur_profile: Option<String> = None;
    let mut cur_reg: Option<String> = None;
    let mut cur_extends: Option<String> = None;
    let mut cur_policy = ProfileRulePolicy::default();

    let flush = |tables: &mut Vec<(String, String, ProfileRulePolicy)>,
                 p: &mut Option<String>,
                 r: &mut Option<String>,
                 ext: &mut Option<String>,
                 pol: &mut ProfileRulePolicy| {
        if let Some(pn) = p.take() {
            let key = match r.take() {
                Some(rn) => format!("{}:reg:{}", pn, rn),
                None => pn.clone(),
            };
            let ext_str = ext.take().unwrap_or_default();
            tables.push((key, ext_str, core::mem::take(pol)));
        } else {
            *r = None;
            *ext = None;
            *pol = ProfileRulePolicy::default();
        }
    };

    for raw_line in toml.lines() {
        let no_comment = strip_toml_comment(raw_line);
        let line = no_comment.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            flush(
                &mut tables,
                &mut cur_profile,
                &mut cur_reg,
                &mut cur_extends,
                &mut cur_policy,
            );
            let header = &line[1..line.len() - 1].trim();
            if let Some(rest) = header.strip_prefix("profiles.") {
                if let Some((pname, reg_part)) = rest.split_once(".registers.") {
                    cur_profile = Some(pname.trim().trim_matches('"').to_string());
                    cur_reg = Some(reg_part.trim().trim_matches('"').to_string());
                } else {
                    cur_profile = Some(rest.trim().trim_matches('"').to_string());
                    cur_reg = None;
                }
            }
            continue;
        }
        if cur_profile.is_none() {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        match key {
            "extends" => {
                cur_extends = Some(val.trim_matches('"').to_string());
            }
            "disable" => {
                let values = split_emet_list_values(val);
                for (from, to) in aliases {
                    if values.iter().any(|value| value == from) {
                        cur_policy.disable.push(to.to_string());
                    }
                }
                cur_policy.disable.extend(values);
            }
            "info" => {
                for code in split_emet_list_values(val) {
                    cur_policy
                        .severity_overrides
                        .push((code, SeverityOverride::Set(Severity::Info)));
                }
            }
            "notice" => {
                for code in split_emet_list_values(val) {
                    cur_policy
                        .severity_overrides
                        .push((code, SeverityOverride::Set(Severity::Notice)));
                }
            }
            "max_dep_distance" => {
                if let Ok(n) = val.parse::<u32>() {
                    cur_policy.max_dep_distance = Some(n);
                }
            }
            "exclude_from_training" => {
                if val == "true" {
                    cur_policy.exclude_from_training = Some(true);
                } else if val == "false" {
                    cur_policy.exclude_from_training = Some(false);
                }
            }
            _ => {}
        }
    }
    flush(
        &mut tables,
        &mut cur_profile,
        &mut cur_reg,
        &mut cur_extends,
        &mut cur_policy,
    );

    let mut visited = Vec::new();
    build_resolved_profile(&tables, profile_name, &mut visited)
}

fn build_resolved_profile(
    tables: &[(String, String, ProfileRulePolicy)],
    profile_name: &str,
    visited: &mut Vec<String>,
) -> Result<LintProfile, String> {
    if visited.iter().any(|p| p == profile_name) {
        return Err(format!(
            "error [P03101]: 起きたこと: `panini.toml` のプロファイル継承 `{}` が循環しています / 原因: `extends` の参照先がループしています / 対処方法: `[profiles.{}]` の `extends` から循環を解消してください",
            profile_name, profile_name
        ));
    }
    visited.push(profile_name.to_string());

    let mut profile = LintProfile::builtin(profile_name);
    if let Some((_, ext, base_pol)) = tables.iter().find(|(k, _, _)| k == profile_name) {
        if !ext.is_empty() {
            let parent = build_resolved_profile(tables, ext, visited)?;
            profile.base.merge_from(&parent.base);
            for (rname, rpol) in parent.registers {
                profile.upsert_register_policy(&rname, rpol);
            }
        }
        profile.base.merge_from(base_pol);
    }

    let reg_prefix = format!("{}:reg:", profile_name);
    for (k, _, rpol) in tables {
        if let Some(reg_name) = k.strip_prefix(&reg_prefix) {
            profile.upsert_register_policy(reg_name, rpol.clone());
        }
    }

    Ok(profile)
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_str = false;
    let mut esc = false;
    for (i, ch) in line.char_indices() {
        if in_str {
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                in_str = false;
            }
        } else if ch == '"' {
            in_str = true;
        } else if ch == '#' {
            return &line[..i];
        }
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_emet_panini_annotations_and_filters_inline_registers() {
        let emet = r#"
-- Horror speech macro
@panini(register = :igen, disable = ["P02001", "P02005"], train = False)
@cmd("inline", "kuzushi")
pub kuzushi :: String -> String

@panini(register = :broken, disable = ["P02001", "P02002"])
@cmd("block", "igen")
pub igen :: String -> String
"#;
        let rules = parse_emet_annotations(emet, Some("hr"), None);
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[0].command_name, "hr.kuzushi");
        assert!(!rules[0].is_block);
        assert_eq!(rules[0].register.as_deref(), Some("igen"));
        assert!(rules[0].exclude_from_training);
        assert_eq!(rules[1].command_name, "hr.igen");
        assert!(rules[1].is_block);
    }

    #[test]
    fn parses_panini_toml_profile_inheritance_and_registers() {
        let toml = r#"
[profiles.base_lit]
disable = ["P02004"]

[profiles.horror]
extends = "base_lit"
disable = ["P02005"]

[profiles.horror.registers.igen]
disable = ["P02001", "P02002"]
exclude_from_training = true
"#;
        let prof = parse_panini_toml(toml, "horror").unwrap();
        assert!(prof.base.disable.contains(&"P02004".to_string()));
        assert!(prof.base.disable.contains(&"P02005".to_string()));
        let igen = prof.register_policy("igen").unwrap();
        assert!(igen.disable.contains(&"P02001".to_string()));
        assert_eq!(igen.exclude_from_training, Some(true));
    }
}
