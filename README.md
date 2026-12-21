# panini-lint

日本語や英語の文章と、ロジバンやその改造版などの人工言語を対象にした校正ツール。
textlint の再実装ではなく、文法による構文解析と、統計による形態素解析・言語モデルを組み合わせて、textlint では書けない検査を行うことを目指す。

名前は、サンスクリットの文法を形式的な規則の体系として記述した古代インドの文法家パーニニから取った。

## 状態

校正とプラグインの試作を `poc/` に置いている。
これまでの検討は [docs/idea.md](docs/idea.md) にまとめてある。
設計判断は `docs/adr/` にADRとして記録し、仕様は [docs/specifications.md](docs/specifications.md) に、まだ無いものは [docs/roadmap.md](docs/roadmap.md) に書く。

## 誤字候補と和欧間のスペース

日本語と英語の誤字候補は、対象言語のモデルを指定したときに表示する。
モデルの作成と評価の手順は[仕様](docs/specifications.md#誤字候補のオフラインモデル)を参照。

```sh
cargo run --manifest-path poc/Cargo.toml -p poc-cli -- lint --lang en --typo-model en.model article.md
```

和文と英数字の境界にスペースを入れるかは `--ja-alnum-space require|forbid|ignore` で選べる。
組版側でアキを付ける原稿には `forbid` を使える。

## 日本語の語法と文体を検査する

PoC の CLI で、さ入れ、ら抜き、常体と敬体の混在、一般的でない送り仮名を検査できる。
原稿と同じディレクトリか親ディレクトリの `panini.toml` に、検査したい規則の設定を書く。

```toml
[plugins.ja-usage]
enabled = true

[plugins.ja-usage.sa-ire]
severity = "warning"

[plugins.ja-usage.ra-nuki]
allow = ["見れる"]

[plugins.ja-usage.style-mix]
mode = "polite"

[plugins.ja-usage.okurigana]
accept-official-variants = false
allow = ["終る"]
```

この例では地の文を検査し、「見れる」と「終る」を許容する。
会話や引用も検査するときは、対象の規則で `scopes = ["paragraph", "dialogue", "quote"]` を指定する。
規則ごとの設定と診断コードは [仕様](docs/specifications.md#日本語の語法と文体の検査) を参照。

SudachiDict から `panini dict-build` で作った `PANDAT04` の辞書では、ら抜きの一語の形を辞書に付けた印で見つける。
ら抜きの見つけ方は、「来る」「寝る」の形と、動詞と助動詞「れる」の並びの扱いを含めて、[仕様](docs/specifications.md#日本語の語法と文体の検査)に書いてある。
印の付け方は [ADR 0007](docs/adr/0007-suppress-false-alarms-found-in-public-corpora.md) で変わったので、それより前に作った辞書は作り直す。

リポジトリのルートで、原稿のパスを指定して実行する。

```sh
cargo run --manifest-path poc/Cargo.toml -p poc-cli -- lint manuscript.md
```

### 独自の WASI プラグインを書く

[最小のプラグイン例](poc/examples/first-todo-wasi.rs) は、標準入力から解析済みの文書の JSONL を読み、最初の `TODO` トークンに診断を1件返す。
プラグインは診断コードの末尾 `todo` と原稿上の UTF-8 バイト範囲を返す。
panini は範囲を検証し、指定されたプラグイン名を診断コードの先頭に付ける。

`wasm32-wasip1` の Rust ターゲットと、`PATH` 上の `wasmtime` を用意する。
リポジトリのルートで次を実行すると、`editorial/todo` が1件出る。

```sh
example_dir=$(mktemp -d)
rustc --edition=2024 --target wasm32-wasip1 poc/examples/first-todo-wasi.rs -o "$example_dir/first-todo.wasm"
printf 'TODO\n' > "$example_dir/manuscript.txt"
cargo run --manifest-path poc/Cargo.toml -p poc-cli --bin panini -- \
  lint "$example_dir/manuscript.txt" --lang en --json \
  --wasi-plugin "editorial=$example_dir/first-todo.wasm"
```

## 標準入力の文書を検査する

入力のファイルを指定せずにパイプで文書を渡すと、標準入力の文書を検査する。

```sh
cat a.md | cargo run --manifest-path poc/Cargo.toml -p poc-cli --bin panini -- lint --lang ja
```

`--stdin-filename` を付けると、標準入力の文書をそのパスにあるファイルとして扱い、診断の名前、文書の形式、`panini.toml` の探索の起点をパスから決める。

```sh
git show HEAD:docs/a.md | cargo run --manifest-path poc/Cargo.toml -p poc-cli --bin panini -- lint --lang ja --stdin-filename docs/a.md
```

`-` による指定、空の入力、使い方の誤りの扱いは[仕様の「標準入力からの入力」](docs/specifications.md#標準入力からの入力)を参照。

## 判定の過程を記録する

`--trace` を付けると、診断の候補、規則ごとの判定、どの候補を出してどれを除いたかを JSONL で標準出力に書く。
ファイルに書くときは `--trace=<FILE>` を使う。
記録の形は[仕様の「判定の過程の記録」](docs/specifications.md#判定の過程の記録)を、青空文庫と Project Gutenberg の作品で計測するスクリプトは[仕様の「公開コーパスでの計測」](docs/specifications.md#公開コーパスでの計測)を参照。

```sh
cargo run --manifest-path poc/Cargo.toml -p poc-cli -- lint --lang en --trace article.md | jq -c 'select(.kind == "candidate")'
```

## ヘルプと AI 向け仕様出力

引数なしで `panini` を起動するか `panini help` を実行すると、サブコマンド一覧と `AI Help:` 案内を標準出力へ出す。
AI エージェントやスクリプトからサブコマンドの引数・オプション仕様を取得するには `--ai` を付けて JSON で出力する。詳細は[仕様の「CLI のヘルプ出力」](docs/specifications.md#cli-のヘルプ出力)を参照。

```sh
cargo run --manifest-path poc/Cargo.toml -p poc-cli -- help
cargo run --manifest-path poc/Cargo.toml -p poc-cli -- help lint --ai
```

## 開発

クローン後、gitのhookを有効化する。

```sh
git config core.hooksPath .githooks
```

pre-commit hook は [adr-guard](https://github.com/tett23/adr-guard) で、コミット済みのADRが書きかえられていないかを検査する。
adr-guard の入れ方は、adr-guard の README を参照。
CI でも adr-guard v0.18.0 で同じ検査を行う。

CI の実行時間と lint の計測方法は[時間予算](docs/budgets.md)を参照。

## License

[MIT](LICENSE)
