# ADR 0016: `--lang` の既定を `ja` と定め、知らない値を拒み、日本語の字の無い文書に注意を出す

Status: accepted

## 文脈

`panini lint` は、`--lang` を省くと英語の文書にも英語の診断を出さない。
`--lang` を省いた `panini` は文書を日本語として解析し、英語の冠詞や重複語の検査 (`P03001`、`P03002`) は英語として解析した範囲にしか当たらないからである。
しかし、[仕様](https://github.com/tett23/panini-lint/blob/main/docs/specifications.md)にも、どの ADR にも、`--lang` の既定の値は書かれていない。
`panini help lint` も `--lang` を「Default document language」と説明するだけで、既定の値を示さない。
そのため、利用者は、英語の文書に診断が出ないことを「誤りが無い」と読み違える。

あわせて、`--lang` は、知らない値を黙って `ja` として扱う。
`--lang fr` や `--lang EN` を渡しても、エラーにも注意にもならず、日本語として解析する。
これも、利用者が指定したつもりの言語と、`panini` が使った言語を食い違わせる。

この ADR は、既定の値を `ja` と決めて仕様とヘルプに書き、知らない値を拒み、既定に頼って日本語の字の無い文書を検査したときに標準エラー出力へ注意を出すことを決める。
文書から言語を推し量ることは、決めない（「実装しないこと」と「トレードオフ」を参照）。

## 調査した事項

panini-lint bb521be (origin/main) から作った `~/.local/bin/panini` で、次の文書 `en.txt` を検査した（2026-12-22）。

```text
This is a sentense with teh typo. it starts lowercase.  Double  space here.
I has went to the the store.
```

| コマンド | 標準出力 | 終了コード |
| --- | --- | --- |
| `panini lint en.txt` | なし | `0` |
| `panini lint en.txt --json` | なし | `0` |
| `panini lint en.txt --lang en` | `en.txt:2:19: warning [P03002] 連続した重複語 `the` を検出しました` | `0` |
| `panini lint en.md`（同じ中身の Markdown） | なし | `0` |
| `panini lint en.md --lang en` | `en.md:2:19: warning [P03002] 連続した重複語 `the` を検出しました` | `0` |
| `panini lint en.txt --lang fr` | なし | `0` |
| `panini lint en.txt --lang`（値なし） | 標準エラー出力に `Unknown option: --lang` | `2` |
| `panini lint en.txt --bogus` | 標準エラー出力に `Unknown option: --bogus` | `2` |

`--emit-ir` で解析の言語を見ると、`panini lint en.txt --emit-ir` の頭の行は `"lang":"ja"` を、`--lang en` を付けると `"lang":"en"` を持つ。
段落の行も、それぞれ `"lang":"ja"` と `"lang":"en"` である。
`--lang fr` と `--lang EN` の頭の行は、どちらも `"lang":"ja"` である。
`panini lint en.txt --trace` の `trace` の行も、`"options":{"lang":"ja",...}` を持つ。

コードでは、既定の値は [poc/crates/poc-cli/src/pipeline.rs](https://github.com/tett23/panini-lint/blob/bb521be/poc/crates/poc-cli/src/pipeline.rs#L67-L71) の `AnalysisConfig::default()` の `default_lang: LangCode::Ja` である。
`--lang` の値は [poc/crates/poc-cli/src/main.rs](https://github.com/tett23/panini-lint/blob/bb521be/poc/crates/poc-cli/src/main.rs#L656-L665) で読み、`en`、`zh`、`ko`、`jbo` のほかはすべて `_ => LangCode::Ja` になる。
この解析は `cmd_analyze` の中にあり、`lint`、`viz`、`mirror`、`deps` が共有する。
知らない選択肢は同じ関数の [834 行目](https://github.com/tett23/panini-lint/blob/bb521be/poc/crates/poc-cli/src/main.rs#L833-L836) で `Unknown option: ...` を出し、終了コード `2` で終わる。
ファイルの種類は [poc/crates/poc-markup/src/lib.rs](https://github.com/tett23/panini-lint/blob/bb521be/poc/crates/poc-markup/src/lib.rs#L29-L37) の `InputFormat::from_path` が拡張子 (`.gm`、`.md`、`.markdown`、それ以外は平文) で決めるが、言語は決めない。

Golem の `.gm` の文書は、`@lang` の指示で範囲ごとに言語を変えられる（[poc/crates/poc-markup/src/lib.rs](https://github.com/tett23/panini-lint/blob/bb521be/poc/crates/poc-markup/src/lib.rs#L565-L575)）。
`@lang en` と `I went to the the store.` の 2 行の `d.gm` では、`panini lint d.gm` が `--lang` なしで `d.gm:2:15: warning [P03002] 連続した重複語 `the` を検出しました` を出した。
同じ 2 行の `d.txt` では、`@lang` は指示として読まれず、診断は出なかった。

仕様と ADR の中の `--lang` は、どれも値を明示した例である。
仕様の 72 行目の `panini typo-build --lang en`、75 行目の `panini lint --lang en --typo-model en.model manuscript.md`、350 行目の計測の `-- --lang ja`、[tett23/panini-lint ADR 0005](https://github.com/tett23/panini-lint/blob/main/docs/adr/0005-set-ci-and-lint-budgets.md) の予算の計測の `panini lint --lang ja`、[tett23/panini-lint ADR 0006](https://github.com/tett23/panini-lint/blob/main/docs/adr/0006-trace-lint-decisions-and-measure-public-corpora.md) の `--lang en` と `--lang ja` の例がそれに当たる。
`git grep -n -- '--lang\|既定の言語\|default_lang\|@lang' origin/main -- docs/adr docs/idea.md docs/specifications.md` が返す行は、これらの例だけで、既定の値を述べた行は無い。

## 実装すること

### 既定の値を `ja` と定める

`--lang` を省いたときの文書の言語は `ja` とする。
今の振る舞いを変えず、決まりとして仕様に書く。
`.gm` の `@lang` の指示は、今のとおり、その範囲で既定の値に優先する。

### 知らない値を拒む

`lint`、`viz`、`mirror`、`deps` の `--lang` は、`ja`、`en`、`zh`、`ko`、`jbo` の 5 つだけを受ける。
値は大文字と小文字を区別する。
ほかの値のときは、文書を読む前に、標準エラー出力に次の 1 行を出して終了コード `2` で終わる。
標準出力には何も出さない。

```text
Unknown language for --lang: fr (expected ja, en, zh, ko, or jbo)
```

### 日本語の字の無い文書に注意を出す

`--lang` を省いた `lint` で、ある文書の日本語として解析した範囲が次の二つを満たすとき、その文書ごとに標準エラー出力に注意を 1 行出す。

- 範囲の中に、ひらがな (U+3040–U+309F)、カタカナ (U+30A0–U+30FF)、CJK 統合漢字 (U+4E00–U+9FFF) の字が一つも無い。
- 範囲の中に、ASCII の英字 (`A`–`Z`、`a`–`z`) が一つ以上ある。

注意の文面は次のとおりとする。
`<PATH>` は診断と同じ文書の名前である。

```text
note: <PATH>: --lang を省いたので日本語 (ja) として検査しました。日本語の文書でなければ --lang を指定してください (例: --lang en)
```

注意は診断ではない。
診断のコードを持たず、`--json` の出力にも `--trace` の出力にも入らず、診断の数と終了コードを変えない。
`--no-notices`、`--silence-info`、`--disable` は注意を消さない。
注意を消したいときは、`--lang ja` を明示する。

### ヘルプと仕様

- `panini help lint`、`panini help viz`、`panini help deps` の `--lang` の説明を `Default document language (default: ja)` にする（[poc/crates/poc-cli/src/help.rs](https://github.com/tett23/panini-lint/blob/bb521be/poc/crates/poc-cli/src/help.rs#L201-L207) の `lint`、同じファイルの 426 行目の `viz`、589 行目の `deps`）。
- `docs/specifications.md` に「文書の言語」の節を足し、既定の値、受ける値、知らない値のエラー、注意の条件と文面、`.gm` の `@lang` の優先を書き、この ADR へリンクする。

## 実装しないこと

- 文書の字や拡張子から言語を推し量って、既定の値を変えること。理由は「トレードオフ」に書く。
- `--lang` を必須にすること。今の利用者の日本語の原稿の検査と、`--lang` を省いた今のテストを壊す。
- `--lang` に `jpn`、`eng` のような別名を足すこと。`.gm` の `@lang` は別名を受ける（`parse_lang_code`）が、CLI に足すかは別の ADR で決める。
- `panini --help` の使い方の文面を変えること。使い方は `[--lang ja|en|zh|ko|jbo]` と受ける値をすでに示している。
- `typo-build` の `--lang` を変えること。これは別の解析で、`ja` と `en` のほかをすでに拒む。
- 標準入力から読む文書の扱いを、この ADR で実装すること。標準入力からの読み込みは、[PR 29](https://github.com/tett23/panini-lint/pull/29) で提案中の [ADR 0014](0014-read-documents-from-stdin.md) が決める。[ADR 0014](0014-read-documents-from-stdin.md) を実装するときは、標準入力の文書に `<stdin>` を `<PATH>` として同じ決まりを当てる。

## CLI の呼び出しとヘルプ

呼び出しの構文は変えない。

```text
panini lint <FILE...> [--lang ja|en|zh|ko|jbo] ...
```

実行の例を次に示す。

```text
$ panini lint en.txt
note: en.txt: --lang を省いたので日本語 (ja) として検査しました。日本語の文書でなければ --lang を指定してください (例: --lang en)
$ echo $?
0
$ panini lint en.txt --lang en
en.txt:2:19: warning [P03002] 連続した重複語 `the` を検出しました
$ panini lint en.txt --lang fr
Unknown language for --lang: fr (expected ja, en, zh, ko, or jbo)
$ echo $?
2
```

`panini help lint` の `Options:` の頭は次のとおりになる。

```text
Options:
  --lang <LANG>            Default document language (default: ja)
  --dict <DICT_BIN>        Path to compiled Sudachi system dictionary
```

## 不変条件

- I1: `--lang` を省いた `lint`、`viz`、`mirror`、`deps` の解析の言語は、`.gm` の `@lang` の範囲のほかでは `ja` である（`--emit-ir` の頭の行の `lang` が `ja`）。
- I2: `--lang` の値が `ja`、`en`、`zh`、`ko`、`jbo` のどれでもないとき、`panini` は標準出力に何も出さず、標準エラー出力にその値を含むエラーを出し、終了コード `2` で終わる。
- I3: `lint` の注意は、`--lang` を省き、かつ文書の日本語として解析した範囲がひらがな、カタカナ、CJK 統合漢字の字を持たず ASCII の英字を一つ以上持つときに限り、その文書ごとにちょうど 1 行、標準エラー出力に出る。
- I4: `--lang` を省いた呼び出しの標準出力と終了コードは、ほかの選択肢を変えずに `--lang ja` を足した呼び出しのものと等しい。

| 入力 | 期待 | 不変条件 |
| --- | --- | --- |
| 空の文書、`--lang` なし | 注意なし、診断なし、終了コード `0` | I3 |
| `a` 一字の文書、`--lang` なし | 注意 1 行 | I3 |
| `あ` 一字の文書、`--lang` なし | 注意なし | I3 |
| `abc 漢` の文書、`--lang` なし | 注意なし | I3 |
| `123` の文書、`--lang` なし | 注意なし（英字が無い） | I3 |
| `en.txt`、`--lang` なし | 注意 1 行、標準出力は空、終了コード `0` | I1, I3, I4 |
| `en.txt`、`--lang ja` | 注意なし、標準出力は空 | I3, I4 |
| `en.txt`、`--lang en` | 注意なし、`P03002` が 1 件 | I3 |
| `en.txt` と `en.md`、`--lang` なし | 注意が文書ごとに 1 行、計 2 行 | I3 |
| `d.gm`（`@lang en` の範囲だけ英語）、`--lang` なし | 注意なし、`P03002` が 1 件 | I1, I3 |
| `--lang fr` | エラー、標準出力は空、終了コード `2` | I2 |
| `--lang EN` | エラー、終了コード `2` | I2 |
| `--lang ''` | エラー、終了コード `2` | I2 |

## 受けいれ条件

- A1: `cargo test --workspace --locked --manifest-path poc/Cargo.toml` で、この ADR のテストと今のテストが通る。
- A2: `docs/specifications.md` に「文書の言語」の節があり、既定の値 `ja` とこの ADR へのリンクを持つ。
- A3: `panini help lint --ai` の `options` の `--lang` の `help` が `Default document language (default: ja)` である。

## テスト設計

`poc/crates/poc-cli/tests/adr0016.rs` を足し、`panini` を子のプロセスとして動かす。

- `adr0016_i1_default_lang_is_ja`: `--lang` なしの `--emit-ir` の頭の行の `lang` が `ja` であること、`.gm` の `@lang en` の範囲の段落が `en` であることを確かめる。
- `adr0016_i2_unknown_lang_value_is_rejected`: `fr`、`EN`、空の値で、標準出力が空、標準エラー出力が値を含み、終了コードが `2` であることを確かめる。`lint`、`viz`、`deps` の 3 つで確かめる。
- `adr0016_i3_note_only_for_ja_text_without_japanese_script`: 不変条件の表の注意の行をすべて確かめる。
- `adr0016_i4_note_does_not_change_stdout_or_exit_code`: `en.txt` について、`--lang` なしと `--lang ja` の標準出力と終了コードが等しいこと、`--json` と `--trace` の標準出力に `note:` が入らないことを確かめる。
- `adr0016_a3_help_states_default_lang`: `panini help lint --ai` を JSON として読み、A3 を確かめる。
- A2: 手で確かめる。仕様の節とリンクを読む。

## トレードオフ

文書の字から言語を推し量れば、`--lang` を知らない利用者にも英語の診断を出せる。
しかし、漢字だけの文は日本語とも中国語とも読め、ASCII の英字だけの文は英語ともロジバンとも読める。
推し量りの規則は、字の数のしきい値や段落の分け方で結果が変わり、仕様の最重要原則である決定性は保てても、利用者が結果を予想しにくい。
拡張子は `.md` も `.txt` も言語を持たないので、手掛かりにならない。
そのため、この ADR は既定を `ja` に固定し、外れたらしい文書には注意で知らせることを選ぶ。

注意の条件は、段落ごとではなく文書ごとに見る。
日本語の原稿は、コードや URL の段落に ASCII の英字があっても、ほかの段落に日本語の字があるので注意を出さない。
そのため、日本語の原稿を `--lang` なしで検査する今の利用者には、注意が出ない。
一方、条件が文書ごとなので、英語と日本語を混ぜた `.md` で英語の段落を見落とすことは、この ADR では防げない。
範囲ごとの言語は `.gm` の `@lang` で指定する。

## 参考文献

- [Unicode Character Database, Blocks.txt](https://www.unicode.org/Public/UCD/latest/ucd/Blocks.txt)：`3040..309F; Hiragana`、`30A0..30FF; Katakana`、`4E00..9FFF; CJK Unified Ideographs`（2026-12-22 に取得）。
