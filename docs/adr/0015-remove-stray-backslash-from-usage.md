# ADR 0015: `panini --help` の使い方から行の継続の誤りによる `\` だけの行をなくす

Status: proposed

## 文脈

`panini --help` の使い方の 5 行目は、`\` 一字だけの行になっている。
この行は使い方の一部ではなく、ソースの文字列リテラルで行の継続を書き誤った跡である。
同じ誤りのせいで、6 行目の `panini mirror` は、ほかのサブコマンドの行の 2 字ではなく 8 字の空白で字下げされている。
使い方を読む人には、`\` が何かの記法に見え、`mirror` の行がほかの行と並んで見えない。

`panini --help`、`panini -h`、`panini lint --help` は、どれも `print_usage()` が出す同じ文面を標準エラー出力へ出す。
[tett23/panini-lint ADR 0013](https://github.com/tett23/panini-lint/blob/main/docs/adr/0013-cli-help-human-and-ai-json.md) は `panini help` を足したとき、「既存の `panini --help` / `panini -h` および `panini lint --help` の出力先（標準エラー出力）や文面を変更すること」を実装しないことに挙げた。
そのため、この文面を直すには、新しい ADR が要る。
この ADR は、`\` の行をなくすことだけを決め、出力先とほかの文面は [ADR 0013](0013-cli-help-human-and-ai-json.md) のとおりに保つ。

## 調査した事項

panini-lint bb521be (origin/main) から作った `~/.local/bin/panini` で、次を確かめた（2026-12-22）。

| コマンド | 結果 |
| --- | --- |
| `panini --help 2>&1 \| sed -n 5,6p \| od -c \| head -2` | 5 行目は `' ' ' ' '\' '\n'`、6 行目は空白 8 字の後に `panini mirror` |
| `panini --help 2>&1 \| awk '{print NR": "substr($0,1,40)}' \| sed -n 4,7p` | `4:   panini deps ...`、`5:   \`、`6:         panini mirror ...`、`7:   panini train ...` |
| `panini lint --help 2>&1 \| sed -n 5p` | `  \` |
| `panini -h 2>&1 \| sed -n 5p` | `  \` |
| `panini --help >/dev/null 2>&1; echo $?` | `0` |
| `panini --help 2>&1 \| wc -l` | `16` |
| `panini --help 2>&1 \| grep -nx ' *\\'` | `5:  \`（終了コード 0） |

文面は [poc/crates/poc-cli/src/main.rs](https://github.com/tett23/panini-lint/blob/bb521be/poc/crates/poc-cli/src/main.rs#L77-L95) の `print_usage()` が `eprintln!` で出す。
各行は `\n  \` で終わり、Rust の文字列リテラルの行末の `\` が改行と次の行の頭の空白を読み飛ばす。
しかし、82 行目の `panini deps` の行だけは `...[--jobs N|-j N]\n  \\` で終わる。
`\\` は `\` 一字を表すので、行の継続にならず、`\`、改行、83 行目の頭の空白 8 字がそのまま文面に入る。
`git log -S` で調べると、この `\\` は PoC を入れたコミット 926c81e からある。

ヘルプの文面を確かめる今のテストは、[poc/crates/poc-cli/tests/adr0002.rs](https://github.com/tett23/panini-lint/blob/bb521be/poc/crates/poc-cli/tests/adr0002.rs#L221-L228) と [poc/crates/poc-cli/tests/adr0006.rs](https://github.com/tett23/panini-lint/blob/bb521be/poc/crates/poc-cli/tests/adr0006.rs#L570-L580) である。
前者は `--typo-model` と `--ja-alnum-space` を含むことを、後者は `--trace` の 2 行を含むことを確かめ、どちらも `\` の行には触れない。

## 実装すること

- `print_usage()` の 82 行目の末尾の `\n  \\` を、ほかの行と同じ `\n  \` に直す。
- `panini --help`、`panini -h`、`panini lint --help` の標準エラー出力について、下の不変条件を確かめるテストを足す。

## 実装しないこと

- 出力先を標準出力へ移すこと。[ADR 0013](0013-cli-help-human-and-ai-json.md) のとおり、標準エラー出力に保つ。
- 使い方の中で `panini typo-evaluate` と `panini explain` の間に並ぶ `--typo-model`、`--ja-alnum-space`、`--trace` の説明の行を、別の節へ移すこと。[adr0006.rs](https://github.com/tett23/panini-lint/blob/bb521be/poc/crates/poc-cli/tests/adr0006.rs#L570-L580) は `--trace` の 2 行を、前後の改行と 2 字の字下げまで含めて確かめているので、移すなら別の ADR で決める。
- `print_usage()` を `panini help` の静的なコマンドの定義から作り直すこと。

## CLI の呼び出しとヘルプ

呼び出しは変えない。
直した後の `panini --help` の標準エラー出力の頭の 7 行は次のとおりである（長い行は途中を `...` で略した）。

```text
panini (PoC for panini-lint) usage:
  panini lint <FILE...> [--lang ja|en|zh|ko|jbo] ... [--ja-alnum-space require|forbid|ignore]
  panini viz <FILE...> [--lang ...] ... [--hide-elided]
  panini deps <FILE...|-> [--format text|mermaid|json] ... [--jobs N|-j N]
  panini mirror <FILE...> [--dict DICT_BIN] [--jobs N|-j N] [--wasi-plugin NAME=WASM] [--pipe-plugin NAME=CMD] [--plugin-data NAME=TSV]
  panini train <FILE...> [--dict DICT_BIN] [--profile self|<id>] [--cache-dir DIR] [--seed N]
  panini dict-build <SUDACHI_CSV...> <OUTPUT_DICT> [--matrix MATRIX_DEF]
```

## 不変条件

- I1: `panini --help`、`panini -h`、`panini lint --help` の標準エラー出力に、空白を除くと `\` だけになる行は無い。
- I2: 同じ出力の 2 行目より後で、頭の空白を除くと `panini ` で始まる行は、どれもちょうど 2 字の空白で字下げされている。
- I3: 同じ出力は、直す前の出力から 5 行目の `  \` を除き、6 行目の頭の空白 8 字を 2 字にした 15 行の文面と等しい。

| 入力 | 期待 | 不変条件 |
| --- | --- | --- |
| `panini --help` | `\` だけの行が無く、`  panini mirror` で始まる行がある | I1, I2 |
| `panini -h` | `panini --help` と同じ文面 | I1, I2 |
| `panini lint --help` | `panini --help` と同じ文面 | I1, I2 |
| `panini --help` の全文 | 直す前の 16 行から 5 行目を除き、`mirror` の行の字下げを 2 字にした 15 行 | I3 |

## 受けいれ条件

- A1: `cargo test --workspace --locked --manifest-path poc/Cargo.toml` で、この ADR のテストと、[ADR 0002](0002-wikipedia-typo-models.md) と [ADR 0006](0006-trace-lint-decisions-and-measure-public-corpora.md) のヘルプのテストが通る。
- A2: `panini --help 2>&1 | grep -nx ' *\\'` が何も出さずに終了コード 1 で終わる。

## テスト設計

`poc/crates/poc-cli/tests/adr0015.rs` を足し、`panini` を子のプロセスとして動かして標準エラー出力を読む。

- `adr0015_i1_i2_usage_has_no_lone_backslash_line`: `--help`、`-h`、`lint --help` の 3 つで、I1 と I2 を確かめる。
- `adr0015_i3_usage_differs_only_by_the_removed_line`: I3 の 15 行の文面をテストの中に期待値として書き、`--help` の標準エラー出力と全文で比べる。あわせて、頭の空白を除くと `panini ` で始まる行が `lint`、`viz`、`deps`、`mirror`、`train`、`dict-build`、`typo-build`、`typo-evaluate`、`explain`、`lsp` の順に並ぶことを確かめる。
- A2: 手で確かめる。リリースビルドの `panini` で A2 のコマンドを一度動かし、出力が無く終了コードが 1 であることを見る。

## トレードオフ

`print_usage()` を `panini help` の静的なコマンドの定義から作れば、二つの文面が食い違うことも防げる。
しかし、それは [ADR 0013](0013-cli-help-human-and-ai-json.md) が保つと決めた文面を大きく変え、今のテストも直すことになる。
この ADR は、目に見える誤りを一字の変更で直すことを選び、作り直しは別の ADR に残す。

## 参考文献

- [The Rust Reference: String literals](https://doc.rust-lang.org/reference/tokens.html#string-literals)：行末の `\` が改行と次の行の頭の空白を読み飛ばすこと。
