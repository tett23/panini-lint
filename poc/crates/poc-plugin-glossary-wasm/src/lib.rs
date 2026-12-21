#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub const ABI_VERSION: u32 = 1;

pub fn describe_jsonl() -> String {
    String::from(
        "{\"kind\":\"describe\",\"code\":\"term-mismatch\",\"summary\":\"添付用語集 TSV に基づき、表記ゆれや非推奨用語を単発置換候補つきで報告する。\"}\n",
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlossaryRule {
    pub wrong: String,
    pub preferred: String,
    pub reason: String,
}

pub fn parse_glossary_tsv(tsv: &str) -> (Vec<GlossaryRule>, Vec<String>) {
    let mut rules = Vec::new();
    let mut errors = Vec::new();
    for (idx, raw) in tsv.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 2 || cols[0].trim().is_empty() || cols[1].trim().is_empty() {
            errors.push(format!(
                "用語集 TSV {} 行目の形式が不正です (`非推奨\\t推奨\\t説明` が必要です)",
                idx + 1
            ));
            continue;
        }
        rules.push(GlossaryRule {
            wrong: cols[0].trim().to_string(),
            preferred: cols[1].trim().to_string(),
            reason: cols
                .get(2)
                .map(|s| s.trim())
                .unwrap_or("用語集による統一")
                .to_string(),
        });
    }
    (rules, errors)
}

pub fn run_glossary_stream(input_jsonl: &str) -> String {
    let mut data_lines = String::new();
    let mut has_data_lines = false;
    for line in input_jsonl.lines() {
        if line.contains("\"kind\":\"plugin_data\"") {
            if let Some(val) = extract_str(line, "line") {
                has_data_lines = true;
                data_lines.push_str(&val);
                data_lines.push('\n');
            }
        }
    }
    run_glossary_with_optional_data(
        input_jsonl,
        if has_data_lines {
            Some(data_lines.as_str())
        } else {
            None
        },
    )
}

pub fn run_glossary_with_optional_data(ir_jsonl: &str, data_tsv: Option<&str>) -> String {
    let mut out = describe_jsonl();

    let (rules, data_errors) = match data_tsv {
        Some(tsv) => parse_glossary_tsv(tsv),
        None => parse_glossary_tsv(
            "形態素解析器\tトークナイザ\t用語集既定: 「トークナイザ」へ統一\nコンテキスト\t文脈\t用語集既定: 「文脈」へ統一\n",
        ),
    };

    for err in data_errors {
        out.push_str(&format!(
            "{{\"kind\":\"data_error\",\"message\":\"{}\"}}\n",
            escape_json(&err)
        ));
    }

    let mut match_count = 0u32;
    for line in ir_jsonl.lines() {
        if !line.contains("\"kind\":\"token\"") {
            continue;
        }
        let Some(surface) = extract_str(line, "surface") else {
            continue;
        };
        let Some((start, end)) = extract_range(line) else {
            continue;
        };
        for rule in &rules {
            if surface == rule.wrong {
                match_count += 1;
                out.push_str(&format!(
                    "{{\"kind\":\"diag\",\"code\":\"term-mismatch\",\"severity\":\"warning\",\"start\":{},\"end\":{},\"message\":\"用語「{}」は「{}」へ統一してください ({})\",\"replacement\":\"{}\"}}\n",
                    start,
                    end,
                    escape_json(&rule.wrong),
                    escape_json(&rule.preferred),
                    escape_json(&rule.reason),
                    escape_json(&rule.preferred),
                ));
            }
        }
    }

    out.push_str(&format!(
        "{{\"kind\":\"mirror\",\"key\":\"glossary_hits\",\"value\":\"{}\"}}\n",
        match_count
    ));
    out
}

fn extract_str(line: &str, key: &str) -> Option<String> {
    let needle = format!("\"{}\":\"", key);
    let idx = line.find(&needle)? + needle.len();
    let rest = &line[idx..];
    let mut out = String::new();
    let mut esc = false;
    for ch in rest.chars() {
        if esc {
            match ch {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                other => out.push(other),
            }
            esc = false;
        } else if ch == '\\' {
            esc = true;
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

fn extract_range(line: &str) -> Option<(u32, u32)> {
    let key = "\"range\":[";
    let idx = line.find(key)? + key.len();
    let rest = &line[idx..];
    let close = rest.find(']')?;
    let (a, b) = rest[..close].split_once(',')?;
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
}

fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glossary_checks_tsv_data_and_emits_fix_and_mirror() {
        let ir = "{\"kind\":\"plugin_data\",\"line\":\"bad_row\"}\n\
                  {\"kind\":\"plugin_data\",\"line\":\"コンテキスト\\t文脈\\t日本語統一\"}\n\
                  {\"kind\":\"token\",\"sentence_id\":0,\"range\":[0,18],\"surface\":\"コンテキスト\",\"pos\":\"名詞\",\"lemma\":\"コンテキスト\",\"score_milli\":500}\n";
        let out = run_glossary_stream(ir);
        assert!(out.contains("\"kind\":\"data_error\""));
        assert!(out.contains("\"code\":\"term-mismatch\""));
        assert!(out.contains("\"replacement\":\"文脈\""));
        assert!(out.contains("\"kind\":\"mirror\",\"key\":\"glossary_hits\",\"value\":\"1\""));
    }
}
