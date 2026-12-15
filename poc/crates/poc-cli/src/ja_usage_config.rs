use std::path::Path;

use poc_core::diag::{Diagnostic, DiagnosticCode, Severity};
use poc_core::ir::SpanKind;
use poc_core::span::ByteRange;
use poc_ja::ja_usage::{NAME, OKURIGANA, RA_NUKI, Rule, SA_IRE, STYLE_MIX, Settings, StyleMode};
use toml::{Table, Value};

pub fn read_settings(
    source: &str,
    config_path: &Path,
    document_path: &str,
) -> Result<Option<Settings>, Diagnostic> {
    parse_settings(source).map_err(|message| Diagnostic {
        path: document_path.to_owned(),
        range: ByteRange::new(0, 0),
        code: DiagnosticCode::builtin("P06009").expect("plugin configuration code"),
        severity: Severity::Error,
        message: format!(
            "設定ファイル `{}` のプラグイン設定が無効です。{message}",
            config_path.display()
        ),
        suggestion: None,
    })
}

fn parse_settings(source: &str) -> Result<Option<Settings>, String> {
    // Preserve the existing profile parser's treatment of profile-only files.
    if !source.contains("plugins") {
        return Ok(None);
    }
    let root = match source.parse::<Table>() {
        Ok(root) => root,
        Err(err) if declares_plugins(source) => return Err(format!("plugins: {err}")),
        Err(_) => return Ok(None),
    };
    let Some(plugins) = root.get("plugins") else {
        return Ok(None);
    };
    let mut settings = Settings::default();
    let mut enabled = false;
    for (name, value) in table(plugins, "plugins")? {
        let path = format!("plugins.{name}");
        if name != NAME {
            return Err(invalid(&path, "未知のプラグイン"));
        }
        for (key, value) in table(value, &path)? {
            let path = format!("{path}.{key}");
            match key.as_str() {
                "enabled" => enabled = boolean(value, &path)?,
                SA_IRE | RA_NUKI | STYLE_MIX | OKURIGANA => {
                    parse_rule(&mut settings, key, table(value, &path)?, &path)?;
                }
                _ => return Err(invalid(&path, "未知の規則またはキー")),
            }
        }
    }
    Ok(enabled.then_some(settings))
}

fn declares_plugins(source: &str) -> bool {
    let mut at_root = true;
    for raw in source.lines() {
        let line = raw.trim_start();
        let is_header = line.starts_with('[');
        let first_key = line.trim_start_matches('[').trim_start();
        if (at_root || is_header)
            && ["plugins", "\"plugins\"", "'plugins'"].iter().any(|key| {
                first_key
                    .strip_prefix(key)
                    .is_some_and(|rest| rest.trim_start().starts_with(['.', ']', '=']))
            })
        {
            return true;
        }
        at_root &= !is_header;
    }
    false
}

fn parse_rule(
    settings: &mut Settings,
    name: &str,
    values: &Table,
    path: &str,
) -> Result<(), String> {
    let rule: &mut Rule = match name {
        SA_IRE => &mut settings.sa_ire,
        RA_NUKI => &mut settings.ra_nuki,
        STYLE_MIX => &mut settings.style_mix,
        OKURIGANA => &mut settings.okurigana,
        _ => unreachable!("selected rule"),
    };
    for (key, value) in values {
        let path = format!("{path}.{key}");
        match key.as_str() {
            "severity" => {
                rule.severity = match value.as_str() {
                    Some("info") => Some(Severity::Info),
                    Some("warning") => Some(Severity::Warning),
                    Some("off") => None,
                    _ => return Err(invalid(&path, "info、warning、off のいずれかを指定")),
                };
            }
            "scopes" => {
                rule.scopes = 0;
                for value in strings(value, &path)? {
                    let kind = match value {
                        "paragraph" => SpanKind::Paragraph,
                        "heading" => SpanKind::Heading,
                        "note" => SpanKind::Note,
                        "dialogue" => SpanKind::Dialogue,
                        "quote" => SpanKind::Quote,
                        _ => return Err(invalid(&path, "未知の適用範囲")),
                    };
                    rule.scopes |= kind.scope_bit();
                }
            }
            "allow" if name != STYLE_MIX => {
                rule.allow = strings(value, &path)?
                    .into_iter()
                    .map(str::to_owned)
                    .collect();
            }
            "mode" if name == STYLE_MIX => {
                settings.style_mode = match value.as_str() {
                    Some("consistent") => StyleMode::Consistent,
                    Some("plain") => StyleMode::Plain,
                    Some("polite") => StyleMode::Polite,
                    _ => return Err(invalid(&path, "consistent、plain、polite のいずれかを指定")),
                };
            }
            // ADR 0008: only `consistent` uses it, but any mode accepts a valid value.
            "window" if name == STYLE_MIX => {
                settings.style_window = value
                    .as_integer()
                    .and_then(|window| usize::try_from(window).ok())
                    .filter(|window| *window >= 2)
                    .ok_or_else(|| invalid(&path, "2 以上の整数を指定"))?;
            }
            "dash-speech" if name == STYLE_MIX => {
                settings.style_dash_speech = boolean(value, &path)?;
            }
            "accept-official-variants" if name == OKURIGANA => {
                settings.accept_official_variants = boolean(value, &path)?;
            }
            _ => return Err(invalid(&path, "この規則で使えるキーではありません")),
        }
    }
    Ok(())
}

fn invalid(path: &str, detail: &str) -> String {
    format!("{path}: {detail}")
}

fn table<'a>(value: &'a Value, path: &str) -> Result<&'a Table, String> {
    value
        .as_table()
        .ok_or_else(|| invalid(path, "テーブルを指定"))
}

fn boolean(value: &Value, path: &str) -> Result<bool, String> {
    value
        .as_bool()
        .ok_or_else(|| invalid(path, "true または false を指定"))
}

fn strings<'a>(value: &'a Value, path: &str) -> Result<Vec<&'a str>, String> {
    value
        .as_array()
        .ok_or_else(|| invalid(path, "文字列の配列を指定"))?
        .iter()
        .map(|v| {
            v.as_str()
                .ok_or_else(|| invalid(path, "配列には文字列を指定"))
        })
        .collect()
}
