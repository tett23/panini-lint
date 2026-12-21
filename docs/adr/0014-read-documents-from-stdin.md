# ADR 0014: 文書を標準入力から読む契約と `--stdin-filename`

Status: accepted-pending

## 文脈

利用者は、`cat a.md | panini lint --lang ja` のように、パイプで渡した文書を `panini` に検査させたい。
エディタやほかのコマンドの出力をそのまま検査できれば、一時ファイルを書かずに済む。

今の `panini` は、`lint`、`viz`、`deps`、`mirror` の入力に `-` を書いたときだけ標準入力を読む。
しかし、この振る舞いはどの ADR にも仕様書にも書かれておらず、契約になっていない。
さらに、入力の引数を省いたパイプは使い方の誤りとして終了コード `2` で拒まれ、標準入力の文書は形式と設定の探索の起点を指定できない。

そこで、この ADR は、標準入力から文書を読む条件、標準入力の文書の名前と形式と設定の探索の起点、使い方の誤りの扱いを決める。

## 調査した事項

この節には、`main` (`bb521be`) のソースと、`poc/` で `CARGO_TARGET_DIR=$TMPDIR/panini-target cargo build -p poc-cli` を実行して作った `panini` を動かして確かめたことだけを書く。

### 入力の受け取り方

`lint`、`viz`、`mirror`、`deps` の 4 つのサブコマンドは、同じ関数 `cmd_analyze` で引数を読む (`poc/crates/poc-cli/src/main.rs:61`、`"lint" | "viz" | "mirror" | "deps" => cmd_analyze(sub, &args[2..])`)。
`cmd_analyze` は、`-` を `InputSource::Stdin` に、`-` で始まらない引数を `InputSource::File` に、`--text` の値を `InputSource::Inline` にする (`main.rs:825-831`、`main.rs:784-786`)。
入力が一つも無いときは、使い方を出して終了コード `2` で終える (`main.rs:873-876`、`if inputs.is_empty() { print_usage(); process::exit(2); }`)。
標準入力が入力に含まれるときは、並列数を `1` にする (`main.rs:926-928`)。

標準入力は `read_to_string` で一度に読み、名前を `<stdin>`、形式を Markdown に固定する (`main.rs:1205-1213`、`("<stdin>", buf, InputFormat::Markdown)`)。
ファイルの形式は拡張子で決まり、`.gm` は GolemGm、`.md` と `.markdown` は Markdown、それ以外は PlainText になる (`poc/crates/poc-markup/src/lib.rs:29-37`)。

`panini.toml` の探索 ([ADR 0003](0003-configure-japanese-usage-checks.md)) は、文書のパスの親ディレクトリを起点にし、親が空なら `.` を起点にして、上のディレクトリへ `panini.toml` と `.panini.toml` を探す (`poc/crates/poc-cli/src/pipeline.rs:189-207`)。
名前 `<stdin>` の親は空なので、標準入力の文書はカレントディレクトリから探す。

ヘルプ ([ADR 0013](0013-cli-help-human-and-ai-json.md)) は、`lint`、`viz`、`deps` の引数を `<FILE...|->`、説明を ``Input files or `-` for stdin`` と書く (`poc/crates/poc-cli/src/help.rs:192-199`、`help.rs:413`、`help.rs:520`)。
しかし、`mirror` の使い方は `panini mirror <FILE...> [OPTIONS]`、引数の説明は `Input files to compare` と書き、`-` を書いていない (`help.rs:619-620`)。
4 つとも引数 `files` は `required` が `true` で、人間向けのヘルプは `<FILE...>` と出す (`help.rs:994-995`)。
`deps` は `--format` (`-f`) を出力の形式 (`text`、`mermaid`、`json`) に使っている (`main.rs:736-739`、`help.rs:530-534`)。

### 動かした結果

作業用ディレクトリ `$S` に `a.md` (`# 見出し`、空行、`これはテストです。食べれる。`) と `e.txt` (`This is a apple. the the cat.`) を置き、`a.md` を `$S/sub/a.md` にも写した。
`$S/sub/panini.toml` には、`[plugins.ja-usage]` の `enabled = true` と `[plugins.ja-usage.ra-nuki]` の `severity = "warning"` を書いた ([ADR 0003](0003-configure-japanese-usage-checks.md) の形)。
`P` は作った `panini` である。

| コマンド | 出力 | 終了コード |
| --- | --- | --- |
| `cat e.txt \| $P lint --lang en -` | `<stdin>:1:9: warning [P03001] ...` と `<stdin>:1:22: warning [P03002] ...` | `0` |
| `$P lint --lang en e.txt` | 同じ 2 件で、名前が `e.txt` | `0` |
| `cat e.txt \| $P lint --lang en --json -` | `{"path":"<stdin>","line":1,"col":9,...}` ほか 1 行 | `0` |
| `cat a.md \| $P lint --lang ja` (入力の引数なし) | 使い方を標準エラー出力へ出す | `2` |
| `$P lint < /dev/null` | 使い方を標準エラー出力へ出す | `2` |
| `printf '' \| $P lint --lang ja -` | 出力なし | `0` |
| `printf '\xff\xfe' \| $P lint --lang ja -` | `error [P01001]: 起きたこと: 標準入力を読み込めませんでした / 原因: stream did not contain valid UTF-8 / ...` | `1` |
| `cat e.txt \| $P lint --lang en - -` | `<stdin>` の 2 件だけ (二つ目の `-` は空を読む) | `0` |
| `cat e.txt \| $P lint --lang en - e.txt` | `<stdin>` の 2 件の後に `e.txt` の 2 件 | `0` |
| `cat a.md \| $P lint --lang ja --fix -i -` | 標準エラー出力に `<stdin>: applied=0 skipped_conflicts=0 skipped_transparent=0`、標準出力は空 | `0` |
| `printf 'x' \| $P lint -i -` | 出力なし | `0` |
| `cd sub && cat a.md \| $P lint --lang ja -` | `<stdin>:3:10: warning [ja-usage/ra-nuki] ら抜きの候補「食べれる」` | `0` |
| `cat sub/a.md \| $P lint --lang ja -` (`$S` で実行) | 出力なし | `0` |
| `$P lint --lang ja sub/a.md` (`$S` で実行) | `sub/a.md:3:10: warning [ja-usage/ra-nuki] ...` | `0` |
| `echo 'これはペンです。' \| $P deps -` | `Sentence #0 ...` の係り受けの木 | `0` |
| `echo 'x' \| $P mirror -` | `=== 言語分布の鏡 (Japanese Mirror) ===` | `0` |
| `printf '\xef\xbb\xbfThis is a apple.\n' \| $P lint --lang en -` | `<stdin>:1:10: ...` (BOM の 1 字だけ列がずれる) | `0` |

この表から、次のことが分かる。
`-` による標準入力はすでに 4 つのサブコマンドで動き、診断の名前は `<stdin>` になる。
一方で、`- -` は二つ目に空の文書を検査し、`-i -` は何も書かずに成功し、標準入力の文書は形式も設定の起点も変えられない。

### 標準入力を使うほかの仕組み

`--pipe-plugin NAME=CMD` は、`sh -c CMD` で起動したプラグインの標準入力へ解析済みの文書の JSONL を書く (`pipeline.rs:1048-1060`、`stdin.write_all(input_stream.as_bytes())`)。
`docs/research/plugin-interface-design.md:15` は、この仕組みを「stdin から共通 IR JSONL を読み stdout へ診断 JSONL を返す実行ファイル」と書く。
`panini lsp` は、標準入力で LSP のメッセージを受ける (`poc/crates/poc-cli/src/lsp.rs:107-109`)。
どちらも `panini` が子や相手と話すための標準入力であり、この ADR が扱う「検査する文書を `panini` の標準入力から読む」こととは別のものである。

## 決定

### 標準入力を読む条件

標準入力は、次の二つのどちらかのときに読む。

- 入力の引数に `-` があるとき (明示の標準入力)。
- 入力の引数 (ファイル、`-`、`--text`) が一つも無く、標準入力が端末でないとき (暗黙の標準入力)。端末かどうかは `std::io::IsTerminal` で判定する。

明示の `-` だけにする案と、暗黙の読み込みも加える案を比べた。
明示だけの案は、入力を忘れたスクリプトが待ち続けることがない。
しかし、`cat a.md | panini lint` という最も自然なパイプが使い方の誤りになり、利用者の要望に応えない。
そこで、暗黙の読み込みを加え、その危険を次の規則で抑える。
暗黙の標準入力が空 (0 バイト) のときは、文書が渡されなかったとみなし、今と同じく使い方を出して終了コード `2` で終える。
この規則により、`panini lint $(ls *.md)` のコマンド置換が何も返さず、標準入力が `/dev/null` のときも、黙って成功しない。

暗黙の読み込みは、`lint`、`viz`、`deps`、`mirror` だけに当てはめる。
サブコマンドの無い `panini` は、標準入力が端末でなくても、[ADR 0013](0013-cli-help-human-and-ai-json.md) I1 のとおりルートヘルプを出して終了コード `0` で終える。

### 標準入力の文書の名前、形式、設定の起点

`--stdin-filename <PATH>` を加え、標準入力の文書をそのパスにあるものとして扱う。
`PATH` は、カレントディレクトリからの相対か絶対のパスとし、そのファイルが無くてもよい。
`panini` は `PATH` のファイルを読まず、書かない。

`--stdin-filename` を指定したとき、標準入力の文書について次の三つを `PATH` で決める。

- 診断の `path` (テキストの先頭の名前と JSON の `"path"`) を `PATH` にする。
- 形式を、ファイルと同じ `InputFormat::from_path(PATH)` で決める。
- `panini.toml` の探索の起点を、`PATH` の親ディレクトリにする ([ADR 0003](0003-configure-japanese-usage-checks.md) の文書のディレクトリと同じ扱い)。

`--stdin-filename` を指定しないときは、今の振る舞いを保つ。
すなわち、名前は `<stdin>`、形式は Markdown、`panini.toml` の探索の起点はカレントディレクトリである。

形式を決めるのに `--format` を使わない理由は、`deps` が `--format` をすでに出力の形式に使っているからである。
入力の形式だけを決める別のオプション (`--input-format` など) も加えない。
`--stdin-filename` は形式、名前、設定の起点を一つの値で決め、ファイルを渡したときと同じ結果になるからである。

### 使い方の誤り

次の指定は、標準入力を読む前に標準エラー出力へ一行の理由を出し、終了コード `2` で終える。
標準出力には何も出さない。

| 指定 | 標準エラー出力の文面 |
| --- | --- |
| `-` を二つ以上書く | `` `-` (stdin) can be given only once `` |
| 標準入力を読むときに `--in-place` (`-i`) を指定する | `` --in-place cannot be used with stdin; omit -i to print the fixed text `` |
| 標準入力を読まないときに `--stdin-filename` を指定する | `` --stdin-filename needs a stdin input (`-` or a pipe) `` |
| `--stdin-filename` の値が空 | `` --stdin-filename needs a path: --stdin-filename <PATH> `` |

### 文字コード、空の入力、終了コード

標準入力は UTF-8 として読む。
UTF-8 でないときは、今の `P01001` のエラーを標準エラー出力へ出し、終了コード `1` で終える。
BOM の扱いはファイルと同じとし、この ADR では変えない。

明示の `-` で空の入力を受けたときは、空の文書として検査し、診断なしで終了コード `0` で終える (今の振る舞い)。
暗黙の標準入力が空のときは、上に書いたとおり終了コード `2` で終える。

終了コードの意味は、ファイルの入力と同じにする。
`error` の診断があれば `1`、読み込みの失敗も `1`、使い方の誤りは `2`、それ以外は `0` である。

## 実装すること

- `poc/crates/poc-cli/src/main.rs` の `cmd_analyze` で、入力の引数が無く標準入力が端末でないときに `InputSource::Stdin` を一つ加える。暗黙の標準入力が空なら、使い方を出して終了コード `2` で終える。
- `-` の重複、標準入力と `--in-place` の併用、標準入力の無い `--stdin-filename`、空の `--stdin-filename` を、上の表の文面で拒む。
- `--stdin-filename <PATH>` を `lint`、`viz`、`deps`、`mirror` に加え、`run_one_input` で標準入力の名前と形式をこの値から決める。名前が `PATH` になるので、`find_panini_toml` (`pipeline.rs:189`) は変えずに起点が `PATH` の親になる。
- `poc/crates/poc-cli/src/help.rs` の `lint`、`viz`、`deps`、`mirror` に `--stdin-filename <PATH>` を加え、4 つの使い方を `panini <SUBCOMMAND> [<FILE...|->] [OPTIONS]` の形に直す。引数 `files` の `required` を `false` にし、説明を ``Input files, or `-` for stdin. Reads stdin when no input is given and stdin is not a terminal`` にする。
- `main.rs` の `print_usage` の `lint`、`viz`、`deps`、`mirror` の行を `[<FILE...|->]` に直し、`--stdin-filename PATH` を加える。
- `docs/specifications.md` に「標準入力からの入力」の節を加え、README に `cat a.md | panini lint` の例を加える。

## 実装しないこと

- `train` (`--corpus` を含む)、`dict-build`、`typo-build`、`typo-evaluate`、`explain` で標準入力から文書を読むこと。
- `--pipe-plugin`、`--wasi-plugin`、`panini lsp` の標準入力の扱いの変更。
- UTF-8 でない文字コード (Shift_JIS など) の自動判定と変換、および BOM の除去。
- 標準入力を含むときの並列数を `1` にする今の扱いの変更。
- `--stdin-filename` の `PATH` にあるファイルへの書き込み (`--fix --in-place` の代わり)。

## 型とデータ構造

`InputSource::Stdin` に、`--stdin-filename` の値を持たせる。

```rust
#[derive(Clone)]
enum InputSource {
    File(String),
    Inline(String),
    /// `name` is the `--stdin-filename` value, or `None` for `<stdin>`.
    Stdin { name: Option<String> },
}
```

`label()` は `Stdin { name: Some(p) }` で `p` を、`Stdin { name: None }` で `<stdin>` を返す。
`run_one_input` は、`name` があれば形式を `InputFormat::from_path(name)` で、無ければ `InputFormat::Markdown` で決める。

## CLI の呼び出しとヘルプ

```text
panini lint   [<FILE...|->] [--stdin-filename <PATH>] [OPTIONS]
panini viz    [<FILE...|->] [--stdin-filename <PATH>] [OPTIONS]
panini deps   [<FILE...|->] [--stdin-filename <PATH>] [OPTIONS]
panini mirror [<FILE...|->] [--stdin-filename <PATH>] [OPTIONS]
```

実行の例は次のとおりである。

```console
$ cat a.md | panini lint --lang ja -
$ cat a.md | panini lint --lang ja
$ git show HEAD:docs/a.md | panini lint --stdin-filename docs/a.md
$ pbpaste | panini deps --format json
```

`panini help lint` は、引数と追加したオプションを次の形で出す (ほかのオプションの行は今のまま)。

```text
panini lint - Lint documents and optionally apply fixes

Usage:
  panini lint [<FILE...|->] [OPTIONS]

Arguments:
  [FILE]...        Input files, or `-` for stdin. Reads stdin when no input is given and stdin is not a terminal

Options:
  ...
  --stdin-filename <PATH>  Treat stdin as the file at PATH: name, format, and panini.toml lookup
  ...
```

`panini help lint --ai` では、`args` の `files` が `"required": false` になり、`options` に次の項目が加わる。

```json
{
  "long": "--stdin-filename",
  "short": null,
  "value_name": "PATH",
  "required": false,
  "takes_value": true,
  "help": "Treat stdin as the file at PATH: name, format, and panini.toml lookup",
  "possible_values": [],
  "env": null
}
```

## 不変条件

- `I1`: `lint`、`viz`、`deps`、`mirror` で、同じ内容を `-` の標準入力で渡したときの標準出力は、同じ内容のファイルを渡したときの標準出力の、名前の部分だけを置き換えたものに等しい (`--stdin-filename` が無いときはファイルの拡張子を `.md` とする)。
- `I2`: 入力の引数が無く、標準入力が端末でなく、標準入力が空でないとき、結果は同じ入力に `-` を付けたときと等しい。
- `I3`: 入力の引数が無く、標準入力が端末であるか、端末でなく空であるとき、標準出力は空で、終了コードは `2` である。
- `I4`: `--stdin-filename P` を付けた標準入力の結果は、診断の名前、形式、`panini.toml` の探索の起点のすべてで、内容が同じファイル `P` を渡した結果に等しい。
- `I5`: `-` の重複、標準入力と `--in-place` の併用、標準入力の無い `--stdin-filename`、空の `--stdin-filename` は、標準出力を空にし、終了コード `2` で終える。
- `I6`: UTF-8 でない標準入力は、`P01001` を標準エラー出力へ出し、終了コード `1` で終える。
- `I7`: サブコマンドの無い `panini` は、標準入力が端末でなくてもルートヘルプを出して終了コード `0` で終える ([ADR 0013](0013-cli-help-human-and-ai-json.md) I1 を保つ)。

境界の入力は次のとおりである。

| 入力 | 期待 | 不変条件 |
| --- | --- | --- |
| `printf '' \| panini lint -` | 出力なし、終了コード `0` | `I1` |
| `printf '' \| panini lint` | 使い方を標準エラー出力へ、標準出力は空、終了コード `2` | `I3` |
| `panini lint < /dev/null` | 標準出力は空、終了コード `2` | `I3` |
| `printf 'x' \| panini lint` (1 バイト) | `printf 'x' \| panini lint -` と同じ結果 | `I2` |
| `cat e.txt \| panini lint --lang en` | `e.txt` の診断の名前を `<stdin>` にしたもの | `I1, I2` |
| `cat a.md \| panini lint -` と `a.md` | 名前のほかは同じ出力 | `I1` |
| `cat x.gm \| panini lint --stdin-filename x.gm` | `panini lint x.gm` と同じ出力 | `I4` |
| `cat sub/a.md \| panini lint --stdin-filename sub/a.md` (`sub/panini.toml` あり) | `panini lint sub/a.md` と同じ出力 | `I4` |
| `panini lint - -` | 標準出力は空、終了コード `2` | `I5` |
| `panini lint -i -` | 標準出力は空、終了コード `2` | `I5` |
| `panini lint --stdin-filename a.md a.md` | 標準出力は空、終了コード `2` | `I5` |
| `panini lint --stdin-filename '' -` | 標準出力は空、終了コード `2` | `I5` |
| `printf '\xff' \| panini lint -` | `P01001`、終了コード `1` | `I6` |
| `printf 'x' \| panini` | ルートヘルプ、終了コード `0` | `I7` |

## 受けいれ条件

- `A1`: `cat a.md | panini lint --lang ja` と `cat a.md | panini lint --lang ja -` が、同じ診断を名前 `<stdin>` で出す。
- `A2`: `cat a.md | panini lint --stdin-filename sub/a.md` を `sub` の外で動かすと、`sub/panini.toml` の設定が効き、診断の名前が `sub/a.md` になる。
- `A3`: `panini help lint --ai` の `options` に `--stdin-filename` があり、`args` の `files` の `required` が `false` である。`panini help mirror` の使い方が `<FILE...|->` を含む。
- `A4`: `docs/specifications.md` と README に、標準入力からの入力と `--stdin-filename` が書かれ、仕様書がこの ADR へリンクする。
- `A5`: `cargo test -p poc-cli` が通り、この ADR の不変条件ごとに名前に `adr0014_i<番号>` を含むテストがある。

## テスト設計

テストは `poc/crates/poc-cli/tests/adr0014.rs` に置き、`env!("CARGO_BIN_EXE_panini")` を `std::process::Command` で起動する。
標準入力は `Stdio::piped()` で渡すか、`Stdio::null()` で空にする。
`Stdio::piped()` と `Stdio::null()` はどちらも端末ではないので、暗黙の標準入力を確かめられる。
一時ディレクトリに文書と `panini.toml` を置き、`current_dir` でカレントディレクトリを決める。

| テスト | 確かめること |
| --- | --- |
| `adr0014_i1_dash_stdin_matches_file_output` | `lint --lang en`、`viz`、`deps`、`mirror` で、`-` とファイル `e.md` の出力が名前のほかは等しい |
| `adr0014_i1_empty_dash_stdin_exits_zero` | 空の `-` が出力なし、終了コード `0` |
| `adr0014_i2_implicit_stdin_matches_dash` | 引数なしのパイプと `-` の出力と終了コードが等しい |
| `adr0014_i3_implicit_empty_stdin_is_usage_error` | `Stdio::null()` と空のパイプで、標準出力が空、終了コード `2` |
| `adr0014_i4_stdin_filename_sets_name_format_and_config` | `sub` の外をカレントディレクトリにして、`.gm` と `.txt` の形式、名前、`sub/panini.toml` の探索が、ファイル `P` を渡したときと等しい |
| `adr0014_i5_rejects_invalid_stdin_combinations` | `- -`、`-i -`、標準入力の無い `--stdin-filename`、空の `--stdin-filename` が標準出力を空にし終了コード `2` |
| `adr0014_i6_non_utf8_stdin_is_read_error` | `\xff` で `P01001`、終了コード `1` |
| `adr0014_i7_bare_panini_ignores_piped_stdin` | パイプを付けた `panini` がルートヘルプを出し終了コード `0` |
| `adr0014_a3_help_lists_stdin_filename` | `help lint --ai` の `--stdin-filename` と `required: false`、`help mirror` の `<FILE...|->` |

`I3` のうち標準入力が端末である場合は、テストで端末を作らないので、`I3` のテストでは確かめない。
この場合は、入力が無いときに使い方の誤りとする今の分岐 (`main.rs:873-876`) を通る。
`A1` と `A2` は `I2` と `I4` のテストで確かめる。
`A4` は、仕様書と README を変えた差分を読んで確かめる。
`A5` は、`cargo test -p poc-cli` の結果で確かめる。

## 仕様書と README への影響

`docs/specifications.md` に「標準入力からの入力」の節を加える。
その節には、標準入力を読む二つの条件、暗黙の標準入力が空のときの終了コード `2`、`--stdin-filename` が決める三つのこと、使い方の誤りの表、文字コードと終了コードを書き、この ADR へリンクする。
README には、`cat a.md | panini lint --lang ja` と `--stdin-filename` の例を一つずつ加える。

## トレードオフ

暗黙の標準入力は、端末でなく、閉じられもしない標準入力を受け継いだときに、入力を待ち続ける。
たとえば、標準入力を開いたままのプロセスから、入力の引数を付け忘れて `panini lint` を起動したときである。
この ADR は、この危険を受けいれる。
空の標準入力を使い方の誤りにする規則は `/dev/null` と閉じたパイプを拾うが、開いたままのパイプは拾わない。

暗黙の標準入力が空のときに終了コード `2` にするため、空の文書をパイプで渡して検査するには `-` を書く必要がある。
この非対称は、入力のファイルの並びが空のときに黙って成功しないことと引き換えにする。

`--stdin-filename` は、形式と名前と設定の起点を別々には決められない。
たとえば、`a.txt` の名前で Markdown として検査することはできない。
この組み合わせが要るときは、形式だけを決めるオプションを後の ADR で加える。

## 参考文献

- [ADR 0003](0003-configure-japanese-usage-checks.md): `panini.toml` の探索。
- [ADR 0013](0013-cli-help-human-and-ai-json.md): ヘルプの形と、引数なしの `panini` の振る舞い。
- [docs/research/plugin-interface-design.md](../research/plugin-interface-design.md): プロセス外フィルタ (JSONL) の標準入力。
- Rust 標準ライブラリ `std::io::IsTerminal`: <https://doc.rust-lang.org/std/io/trait.IsTerminal.html>
