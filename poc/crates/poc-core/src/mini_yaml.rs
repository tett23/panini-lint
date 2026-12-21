use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum YamlValue {
    Null,
    Bool(bool),
    Int(i64),
    Str(String),
    Seq(Vec<YamlValue>),
    Map(Vec<(String, YamlValue)>),
}

impl YamlValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(n) => Some(*n),
            _ => None,
        }
    }

    pub fn as_seq(&self) -> Option<&[YamlValue]> {
        match self {
            Self::Seq(items) => Some(items),
            _ => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&YamlValue> {
        match self {
            Self::Map(entries) => entries.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
struct Line<'a> {
    line_no: usize,
    indent: usize,
    content: &'a str,
}

/// Lightweight indentation-based YAML parser for `prh.yml` configurations (`no_std + alloc`).
pub fn parse_yaml(src: &str) -> Result<YamlValue, String> {
    let mut lines = Vec::new();
    for (idx, raw) in src.lines().enumerate() {
        let no_cr = raw.strip_suffix('\r').unwrap_or(raw);
        let indent = no_cr.bytes().take_while(|b| *b == b' ').count();
        let rest = &no_cr[indent..];
        let trimmed = strip_yaml_comment(rest).trim_end();
        if trimmed.is_empty() || trimmed == "---" || trimmed == "..." {
            continue;
        }
        lines.push(Line {
            line_no: idx + 1,
            indent,
            content: trimmed,
        });
    }
    if lines.is_empty() {
        return Ok(YamlValue::Null);
    }
    let mut cursor = 0usize;
    parse_block(&lines, &mut cursor, lines[0].indent)
}

fn strip_yaml_comment(s: &str) -> &str {
    let bytes = s.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    let mut esc = false;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if in_double {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_double = false;
            }
        } else if in_single {
            if b == b'\'' {
                if bytes.get(i + 1) == Some(&b'\'') {
                    i += 1;
                } else {
                    in_single = false;
                }
            }
        } else {
            if b == b'"' {
                in_double = true;
            } else if b == b'\'' {
                in_single = true;
            } else if b == b'#' && (i == 0 || bytes[i - 1].is_ascii_whitespace()) {
                return &s[..i];
            }
        }
        i += 1;
    }
    s
}

fn parse_block(
    lines: &[Line<'_>],
    cursor: &mut usize,
    min_indent: usize,
) -> Result<YamlValue, String> {
    let Some(first) = lines.get(*cursor) else {
        return Ok(YamlValue::Null);
    };
    if first.content.starts_with("- ") || first.content == "-" {
        parse_seq(lines, cursor, min_indent)
    } else if split_kv(first.content).is_some() {
        parse_map(lines, cursor, min_indent)
    } else {
        let line_no = first.line_no;
        let val = parse_inline_value(first.content, line_no)?;
        *cursor += 1;
        Ok(val)
    }
}

fn parse_seq(
    lines: &[Line<'_>],
    cursor: &mut usize,
    seq_indent: usize,
) -> Result<YamlValue, String> {
    let mut items = Vec::new();
    while let Some(line) = lines.get(*cursor) {
        if line.indent < seq_indent {
            break;
        }
        if line.indent > seq_indent {
            return Err(format!(
                "YAML {} 行目のリスト項目インデントが不正です",
                line.line_no
            ));
        }
        let after_dash = if line.content == "-" {
            ""
        } else if let Some(rest) = line.content.strip_prefix("- ") {
            rest.trim_start()
        } else {
            break;
        };

        if after_dash.is_empty() {
            *cursor += 1;
            if lines.get(*cursor).is_some_and(|n| n.indent > seq_indent) {
                let child_indent = lines[*cursor].indent;
                items.push(parse_block(lines, cursor, child_indent)?);
            } else {
                items.push(YamlValue::Null);
            }
            continue;
        }

        // Handle inline `- key: value` inside sequence items.
        if let Some((k, v)) = split_kv(after_dash) {
            let item_indent = line.indent + 2;
            let mut map = Vec::new();
            let k_str = unquote_key(k)?;
            *cursor += 1;
            if v.is_empty() {
                if lines.get(*cursor).is_some_and(|n| n.indent > item_indent) {
                    let ci = lines[*cursor].indent;
                    map.push((k_str, parse_block(lines, cursor, ci)?));
                } else if lines.get(*cursor).is_some_and(|n| {
                    n.indent == item_indent && (n.content == "-" || n.content.starts_with("- "))
                }) {
                    map.push((k_str, parse_seq(lines, cursor, item_indent)?));
                } else {
                    map.push((k_str, YamlValue::Null));
                }
            } else {
                map.push((k_str, parse_inline_value(v, line.line_no)?));
            }

            if lines
                .get(*cursor)
                .is_some_and(|n| n.indent >= item_indent && split_kv(n.content).is_some())
            {
                if let YamlValue::Map(rest_map) = parse_map(lines, cursor, item_indent)? {
                    map.extend(rest_map);
                }
            }
            items.push(YamlValue::Map(map));
        } else {
            items.push(parse_inline_value(after_dash, line.line_no)?);
            *cursor += 1;
        }
    }
    Ok(YamlValue::Seq(items))
}

fn parse_map(
    lines: &[Line<'_>],
    cursor: &mut usize,
    map_indent: usize,
) -> Result<YamlValue, String> {
    let mut entries = Vec::new();
    while let Some(line) = lines.get(*cursor) {
        if line.indent < map_indent {
            break;
        }
        if line.indent > map_indent {
            return Err(format!(
                "YAML {} 行目のマップインデントが不正です",
                line.line_no
            ));
        }
        if line.content.starts_with("- ") || line.content == "-" {
            break;
        }
        let Some((raw_k, raw_v)) = split_kv(line.content) else {
            return Err(format!(
                "YAML {} 行目の形式 `key: value` を解析できませんでした: `{}`",
                line.line_no, line.content
            ));
        };
        let key = unquote_key(raw_k)?;
        *cursor += 1;

        let val = if raw_v.is_empty() {
            if let Some(next) = lines.get(*cursor) {
                if next.indent > map_indent
                    || (next.indent == map_indent
                        && (next.content.starts_with("- ") || next.content == "-"))
                {
                    parse_block(lines, cursor, next.indent)?
                } else {
                    YamlValue::Null
                }
            } else {
                YamlValue::Null
            }
        } else {
            parse_inline_value(raw_v, line.line_no)?
        };
        entries.push((key, val));
    }
    Ok(YamlValue::Map(entries))
}

fn split_kv(s: &str) -> Option<(&str, &str)> {
    let bytes = s.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    let mut esc = false;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if in_double {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_double = false;
            }
        } else if in_single {
            if b == b'\'' {
                in_single = false;
            }
        } else if b == b'"' {
            in_double = true;
        } else if b == b'\'' {
            in_single = true;
        } else if b == b':' && (i + 1 == bytes.len() || bytes[i + 1].is_ascii_whitespace()) {
            let k = s[..i].trim();
            let v = s[i + 1..].trim();
            return Some((k, v));
        }
        i += 1;
    }
    None
}

fn unquote_key(k: &str) -> Result<String, String> {
    parse_inline_string(k, 0)
}

fn parse_inline_value(raw: &str, line_no: usize) -> Result<YamlValue, String> {
    let t = raw.trim();
    if t.is_empty() || t == "null" || t == "~" {
        return Ok(YamlValue::Null);
    }
    if t == "true" {
        return Ok(YamlValue::Bool(true));
    }
    if t == "false" {
        return Ok(YamlValue::Bool(false));
    }
    if t.starts_with('[') && t.ends_with(']') {
        let inner = t[1..t.len() - 1].trim();
        let mut seq = Vec::new();
        if !inner.is_empty() {
            for elem in split_flow_items(inner) {
                seq.push(parse_inline_value(elem, line_no)?);
            }
        }
        return Ok(YamlValue::Seq(seq));
    }
    if t.starts_with('{') && t.ends_with('}') {
        let inner = t[1..t.len() - 1].trim();
        let mut map = Vec::new();
        if !inner.is_empty() {
            for pair in split_flow_items(inner) {
                let Some((k, v)) = split_kv(pair) else {
                    return Err(format!(
                        "YAML {} 行目のフローマップ `{}` が不正です",
                        line_no, pair
                    ));
                };
                map.push((unquote_key(k)?, parse_inline_value(v, line_no)?));
            }
        }
        return Ok(YamlValue::Map(map));
    }
    if !(t.starts_with('"') || t.starts_with('\'')) {
        if let Ok(n) = t.parse::<i64>() {
            return Ok(YamlValue::Int(n));
        }
    }
    Ok(YamlValue::Str(parse_inline_string(t, line_no)?))
}

fn split_flow_items(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    let mut depth = 0usize;
    let mut esc = false;
    let mut start = 0usize;
    for i in 0..bytes.len() {
        let b = bytes[i];
        if in_double {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_double = false;
            }
        } else if in_single {
            if b == b'\'' {
                in_single = false;
            }
        } else {
            match b {
                b'"' => in_double = true,
                b'\'' => in_single = true,
                b'[' | b'{' => depth += 1,
                b']' | b'}' => depth = depth.saturating_sub(1),
                b',' if depth == 0 => {
                    out.push(s[start..i].trim());
                    start = i + 1;
                }
                _ => {}
            }
        }
    }
    if start < s.len() {
        out.push(s[start..].trim());
    }
    out
}

fn parse_inline_string(t: &str, line_no: usize) -> Result<String, String> {
    if t.starts_with('"') {
        if !t.ends_with('"') || t.len() < 2 {
            return Err(format!("YAML {} 行目の二重引用符が閉じていません", line_no));
        }
        let mut out = String::new();
        let mut esc = false;
        for ch in t[1..t.len() - 1].chars() {
            if esc {
                match ch {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    '\\' => out.push('\\'),
                    '"' => out.push('"'),
                    other => {
                        out.push('\\');
                        out.push(other);
                    }
                }
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else {
                out.push(ch);
            }
        }
        return Ok(out);
    }
    if t.starts_with('\'') {
        if !t.ends_with('\'') || t.len() < 2 {
            return Err(format!("YAML {} 行目の単一引用符が閉じていません", line_no));
        }
        return Ok(t[1..t.len() - 1].replace("''", "'"));
    }
    Ok(t.to_string())
}
