use std::io::{self, Read, Write};

pub const ABI_VERSION: u32 = 1;

#[unsafe(no_mangle)]
pub extern "C" fn panini_abi_version() -> u32 {
    ABI_VERSION
}

/// Sample deterministic WASI inspector plugin:
/// Reads DocumentIr JSONL on stdin and emits diagnostic JSONL for sentences longer than 40 bytes.
fn main() {
    let mut input = String::new();
    if io::stdin().read_to_string(&mut input).is_err() {
        return;
    }

    let mut out = String::new();
    for line in input.lines() {
        if !line.contains("\"kind\":\"sentence\"") {
            continue;
        }
        if let Some((start, end)) = parse_range(line) {
            if end.saturating_sub(start) >= 40 {
                out.push_str(&format!(
                    "{{\"code\":\"long-sentence\",\"severity\":\"notice\",\"start\":{},\"end\":{},\"message\":\"文の長さが {} バイトを超えています (WASI プラグイン検査)\"}}\n",
                    start,
                    end,
                    end - start
                ));
            }
        }
    }

    let _ = io::stdout().write_all(out.as_bytes());
}

fn parse_range(line: &str) -> Option<(u32, u32)> {
    let key = "\"range\":[";
    let idx = line.find(key)? + key.len();
    let rest = &line[idx..];
    let end_bracket = rest.find(']')?;
    let (a, b) = rest[..end_bracket].split_once(',')?;
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
}
