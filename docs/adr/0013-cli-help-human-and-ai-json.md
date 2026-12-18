# ADR 0013: `panini help` コマンドによる人間向けおよび AI 向け構造化 JSON ヘルプ出力と引数なし起動時のヘルプ案内

Status: accepted-pending

## 文脈

現状、`panini` CLI（[poc/crates/poc-cli/src/main.rs](../../poc/crates/poc-cli/src/main.rs)）は `help` サブコマンドを持たず、`--help` や `-h` で単一の固定テキストを標準エラー出力へ出すにとどまっている。
また、引数なしで `panini` を起動するとヘルプを出したうえで終了コード `2` で失敗する。
そのため、AI エージェントや自動化スクリプトがサブコマンドごとの引数やオプションを非構造化テキストのパースなしで取得する手段がなく、初回起動時の案内も不十分である。

そこで本 ADR では、独立した `panini help [<SUBCOMMAND>...] [--human | --ai]` サブコマンドを追加し、人間向けヘルプテキストと AI 向け構造化 JSON を標準出力へ切り替えて出力する仕様を定める。
あわせて、引数なし起動時の挙動を標準出力への人間向けヘルプ表示（終了コード `0`）へ改め、末尾に `--ai` ヘルプの案内を添える。

## 調査した事項

`.worktrees/proposal-adrs` のコードベースを調査し、以下の事実を確認した。

- [poc/crates/poc-cli/src/main.rs](../../poc/crates/poc-cli/src/main.rs#L36-L41) の `main` 関数は、`args.len() < 2` のときに `print_usage()` を呼び出して `process::exit(2)` で終了する。
- [poc/crates/poc-cli/src/main.rs](../../poc/crates/poc-cli/src/main.rs#L44-L65) では第 1 引数を直接 `match` で分岐しており、`--help` / `-h` および `lint --help` / `lint -h` の場合のみ `print_usage()` を呼ぶ。サブコマンドは `explain`、`dict-build`、`lsp`、`train`、`typo-build`、`typo-evaluate`、`lint`、`viz`、`mirror`、`deps` の 10 個であり、`help` サブコマンドは定義されていない。
- [poc/crates/poc-cli/src/main.rs](../../poc/crates/poc-cli/src/main.rs#L75-L93) の `print_usage()` は `eprintln!` で全コマンドの要約を標準エラー出力へ出力しており、標準出力には何も書かない。
- [poc/crates/poc-cli/tests/adr0002.rs](../../poc/crates/poc-cli/tests/adr0002.rs#L223-L227) および [poc/crates/poc-cli/tests/adr0006.rs](../../poc/crates/poc-cli/tests/adr0006.rs#L570-L580) では、`panini --help` および `panini lint --help` の標準エラー出力に `--typo-model` や `--trace` が含まれることをアサートしている。
- [poc/crates/poc-cli/Cargo.toml](../../poc/crates/poc-cli/Cargo.toml#L19-L20) には `serde`（`derive` 機能付き）および `serde_json` がすでに `[dependencies]` に含まれている。

## 実装すること

### 1. 独立した明示的 `help` サブコマンドの追加

[poc/crates/poc-cli/src/main.rs](../../poc/crates/poc-cli/src/main.rs) の `main` 分岐に `"help"` を追加し、`panini help [<SUBCOMMAND>...] [--human | --ai]` を処理するハンドラを新設する。
`--human` と `--ai` はどの位置に置かれても解釈し、両方同時に指定された場合は排他エラーを標準エラー出力へ出して終了コード `2` で終了する。

どちらも指定しない場合は `--human` が指定されたものとして扱う。
また、`panini help --help` または `panini help -h` が指定された場合は、`help` サブコマンド自身の人間向けヘルプを標準出力へ出して終了コード `0` で終了する。
`panini help` の実行では辞書ファイルや設定ファイルの読み込みを行わない。

### 2. 引数なし起動時の標準出力ヘルプと `AI Help:` 案内

引数なしで `panini` を起動した場合（`args.len() < 2`）は、`print_usage()` による終了コード `2` の失敗を廃止し、ルート用の人間向けヘルプを標準出力へ出して終了コード `0` で終了する。
このルートヘルプの末尾には `AI Help:` 節を設け、`panini help --ai` および `panini help <SUBCOMMAND> --ai` で構造化 JSON を取得できることを案内する。

### 3. 静的コマンドメタデータと `--human` / `--ai` 出力

`panini` は `clap` を用いず手動で引数を解釈しているため、ルートコマンドおよび全 10 サブコマンド（`lint`、`viz`、`deps`、`mirror`、`train`、`dict-build`、`typo-build`、`typo-evaluate`、`explain`、`lsp`）と `help` 自身の仕様を静的コマンド定義テーブルとして構築する。
`--human` 時は対象コマンドの人間向けヘルプテキストを標準出力へ出し、`--ai` 時は `HelpAiDocument` を構築して単一の JSON オブジェクトとして標準出力へ出す。

指定されたサブコマンドパスに存在しないコマンド名が含まれる場合は、`--human` と `--ai` のいずれであっても標準出力を空のままにし、不明なサブコマンド名を含むエラーメッセージを標準エラー出力へ出して終了コード `2` で終了する。

## 実装しないこと

- 既存の `panini --help` / `panini -h` および `panini lint --help` の出力先（標準エラー出力）や文面を変更すること（既存テスト [poc/crates/poc-cli/tests/adr0002.rs](../../poc/crates/poc-cli/tests/adr0002.rs#L223-L227) および [poc/crates/poc-cli/tests/adr0006.rs](../../poc/crates/poc-cli/tests/adr0006.rs#L570-L580) との後方互換を維持する）。
- `help` 以外の通常コマンド（`lint`、`viz` など）へ `--ai` ヘルプオプションを横展開すること。
- 外部配布用の独立した JSON Schema ファイルの自動生成。

## 型とデータ構造

[poc/crates/poc-cli/src/main.rs](../../poc/crates/poc-cli/src/main.rs)（または新設する `help` モジュール）に追加する引数型および JSON 出力型を以下に示す。
JSON スキーマは `voxid ADR 0055` に準拠する。

```rust
#[derive(Debug, PartialEq, Eq)]
enum HelpOutputMode {
    Human,
    Ai,
}

#[derive(Debug, PartialEq, Eq)]
struct HelpArgs {
    subcommands: Vec<String>,
    mode: HelpOutputMode,
}

#[derive(Debug, serde::Serialize, PartialEq, Eq)]
struct HelpAiDocument {
    schema_version: &'static str,
    command: String,
    path: Vec<String>,
    about: Option<String>,
    usage: String,
    args: Vec<HelpAiArg>,
    options: Vec<HelpAiOption>,
    subcommands: Vec<HelpAiSubcommand>,
    examples: Vec<String>,
}

#[derive(Debug, serde::Serialize, PartialEq, Eq)]
struct HelpAiArg {
    name: String,
    value_name: Option<String>,
    required: bool,
    multiple: bool,
    help: Option<String>,
    possible_values: Vec<String>,
}

#[derive(Debug, serde::Serialize, PartialEq, Eq)]
struct HelpAiOption {
    long: Option<String>,
    short: Option<String>,
    value_name: Option<String>,
    required: bool,
    takes_value: bool,
    help: Option<String>,
    possible_values: Vec<String>,
    env: Option<String>,
}

#[derive(Debug, serde::Serialize, PartialEq, Eq)]
struct HelpAiSubcommand {
    name: String,
    about: Option<String>,
}
```

## CLI の呼び出しとヘルプ

呼び出し構文は `panini help [<SUBCOMMAND>...] [--human | --ai]` とする。
主な実行例は以下のとおりである。

- `panini`（引数なし起動: ルートの人間向けヘルプと `AI Help:` 案内を標準出力へ出し、終了コード `0`）
- `panini help`（同上）
- `panini help --human`（同上）
- `panini help --ai`（ルート `panini` の構造化 JSON ヘルプ）
- `panini help lint --ai`（`lint` サブコマンドの構造化 JSON ヘルプ）

引数なし起動時および `panini help` 実行時の標準出力イメージを以下に示す。

```text
panini - Multilingual prose and markup linter (PoC)

Usage:
  panini <SUBCOMMAND> [OPTIONS]

Subcommands:
  lint           Lint documents and optionally apply fixes
  viz            Visualize document structure and dependencies
  deps           Inspect dependency graphs
  mirror         Check mirror consistency
  train          Train or cache style profiles
  dict-build     Compile SudachiDict CSV into binary dictionary
  typo-build     Build an offline typo model
  typo-evaluate  Evaluate a typo model against gold data
  explain        Explain a diagnostic code
  lsp            Start the Language Server Protocol server
  help           Show human-readable or AI-structured help

AI Help:
  panini help [<SUBCOMMAND>...] --ai    Output machine-readable JSON help for AI agents
```

`panini help --help` の標準出力イメージを以下に示す。

```text
Show human-readable or AI-structured help for panini commands

Usage:
  panini help [<SUBCOMMAND>...] [--human | --ai]

Arguments:
  [SUBCOMMAND]...  Target subcommand path (e.g. `lint` or `dict-build`)

Options:
      --human      Output human-readable help text (default)
      --ai         Output machine-readable JSON for AI agents
  -h, --help       Print help
```

`panini help explain --ai` の標準出力 JSON イメージを以下に示す。

```json
{
  "schema_version": "1",
  "command": "explain",
  "path": ["panini", "explain"],
  "about": "Explain a diagnostic code",
  "usage": "panini explain <CODE>",
  "args": [
    {
      "name": "code",
      "value_name": "CODE",
      "required": true,
      "multiple": false,
      "help": "Diagnostic code to explain",
      "possible_values": []
    }
  ],
  "options": [],
  "subcommands": [],
  "examples": [
    "panini explain P02001"
  ]
}
```

## 不変条件

- `I1`: 引数なしで起動した `panini` は、`AI Help:` 節を含む人間向けルートヘルプを標準出力へ出力して終了コード `0` で終了する。
- `I2`: `panini help` は `--human` と `--ai` の同時指定を排他エラーとして拒否し、どちらも指定しない場合は `--human` 指定時と同一の人間向けヘルプを標準出力へ出力して終了コード `0` で終了する。
- `I3`: `panini help [<SUBCOMMAND>...] --ai` は、存在する任意のサブコマンドパスに対して、`schema_version`（`"1"`）、`command`、`path`、`about`、`usage`、`args`、`options`、`subcommands`、`examples` を含む単一の有効な JSON オブジェクトのみを標準出力へ出力して終了コード `0` で終了する。
- `I4`: `panini help <SUBCOMMAND>...` に存在しないサブコマンド名が含まれる場合、`--human` と `--ai` のいずれを指定しても標準出力は空であり、標準エラー出力へエラーを出力して非ゼロ終了コードで終了する。

| 入力 | 期待 | 不変条件 |
| --- | --- | --- |
| `panini`（引数なし） | `AI Help:` 節を含むルートヘルプを標準出力へ出し、終了コード `0` | `I1` |
| `panini help`（フラグなし） | `panini help --human` と同一のヘルプを標準出力へ出し、終了コード `0` | `I2` |
| `panini help --human --ai` | 排他エラーを標準エラー出力へ出し、非ゼロ終了コード | `I2` |
| `panini help --ai` | `path: ["panini"]` かつ `subcommands` に全サブコマンドを含む有効な JSON を出力し、終了コード `0` | `I3` |
| `panini help lint --ai` | `path: ["panini", "lint"]` かつ `options` および `examples` を含む有効な JSON を出力し、終了コード `0` | `I3` |
| `panini help unknown-cmd --ai` | 標準出力は空、標準エラー出力へエラーを出し、非ゼロ終了コード | `I4` |
| `panini help lint extra --ai` | 2 段目が存在しないため標準出力は空、標準エラー出力へエラーを出し、非ゼロ終了コード | `I4` |

## 受けいれ条件

- `A1`: `cargo test -p poc-cli` で、引数なし起動時の標準出力ヘルプおよび `AI Help:` 案内、`panini help` の `--human` 既定動作、`--human --ai` 排他、`--ai` 構造化 JSON 出力、および不明サブコマンド時の非ゼロ終了を検証するテストがすべてパスする。
- `A2`: 既存の `panini --help` / `panini lint --help` の後方互換テスト（[poc/crates/poc-cli/tests/adr0002.rs](../../poc/crates/poc-cli/tests/adr0002.rs) および [poc/crates/poc-cli/tests/adr0006.rs](../../poc/crates/poc-cli/tests/adr0006.rs)）が引き続きすべてパスする。

## テスト設計

- `adr0013_i1_no_args_outputs_human_help_with_ai_hint`: 引数なしの `panini` 実行が終了コード `0` で標準出力にルートヘルプおよび `AI Help:` 案内を返すことを検証する。
- `adr0013_i2_help_defaults_to_human_and_rejects_conflicting_flags`: `panini help` と `panini help --human` の出力が一致すること、および `panini help --human --ai` が非ゼロ終了コードになることを検証する。
- `adr0013_i3_help_ai_outputs_valid_json_for_root_and_subcommands`: `panini help --ai`、`panini help lint --ai`、`panini help explain --ai` の標準出力を JSON パースし、`schema_version == "1"`、`path`、`args`、`options`、`subcommands`、および `examples` が含まれることを検証する。
- `adr0013_i4_help_unknown_subcommand_fails_with_nonzero_exit`: `panini help unknown-cmd` および `panini help lint extra --ai` で標準出力が空、標準エラー出力が非空、終了コードが非ゼロになることを検証する。

## トレードオフ

既存の `panini --help` / `panini lint --help` は [poc/crates/poc-cli/tests/adr0002.rs](../../poc/crates/poc-cli/tests/adr0002.rs#L226) などの既存テストが標準エラー出力への出力を前提としているため、本 ADR では `--help` / `-h` の出力先を変えずに維持し、新設する `panini help` と引数なし起動のみを標準出力へ統一する。
将来 `--help` も標準出力へ統一する場合は別 ADR で既存テストと合わせて移行する。

また、`panini` は `clap` を導入せず手動パースを継続するため、新しいサブコマンドやオプションを追加した際に静的コマンド定義テーブルの更新が必要になる。
ただし外部クレート増加を避けられ、既存テストと同様にテーブルの網羅性をテストで検証できる。

## 参考文献

なし
