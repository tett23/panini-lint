use std::io::{self, Read, Write};

fn main() {
    let mut input = String::new();
    if io::stdin().read_to_string(&mut input).is_err() {
        return;
    }
    let output = poc_plugin_glossary_wasm::run_glossary_stream(&input);
    let _ = io::stdout().write_all(output.as_bytes());
}
