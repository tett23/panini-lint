use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
#[ignore = "requires the Rust wasm32-wasip1 target and wasmtime"]
fn adr0003_a3_readme_wasi_example_emits_one_namespaced_diagnostic() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let temp =
        std::env::temp_dir().join(format!("panini-adr0003-a3-{}-{nonce}", std::process::id()));
    fs::create_dir(&temp).unwrap();
    let result = std::panic::catch_unwind(|| check_example(&temp));
    fs::remove_dir_all(&temp).unwrap();
    if let Err(error) = result {
        std::panic::resume_unwind(error);
    }
}

fn check_example(temp: &Path) {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/first-todo-wasi.rs");
    let wasm = temp.join("first-todo.wasm");
    let compiled = Command::new("rustc")
        .args(["--edition=2024", "--target", "wasm32-wasip1"])
        .arg(source)
        .arg("-o")
        .arg(&wasm)
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );

    let document = temp.join("todo.txt");
    fs::write(&document, "TODO\n").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_panini"))
        .current_dir(temp)
        .arg("lint")
        .arg(&document)
        .args(["--lang", "en", "--json", "--wasi-plugin"])
        .arg(format!("editorial={}", wasm.display()))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let json = String::from_utf8(output.stdout).unwrap();
    let diagnostics: Vec<_> = json
        .lines()
        .filter(|line| line.contains("\"code\":\"editorial/todo\""))
        .collect();
    assert_eq!(diagnostics.len(), 1, "{json}");
    assert!(diagnostics[0].contains("\"range\":[0,4]"), "{json}");
    assert!(
        diagnostics[0].contains("\"severity\":\"warning\""),
        "{json}"
    );
}
