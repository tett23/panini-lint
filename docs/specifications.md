# 仕様

CI の `adr` ジョブでは adr-guard v0.14.0 を使う（[ADR 0001](adr/0001-update-adr-guard-to-v0.14.0.md)）。
構想は [idea.md](idea.md) を参照。

## 設計要件

以下の設計要件は、ADR の策定および実装に先立つ `panini-lint` 全体の前提要件である。

### 最重要原則: 決定性

`panini-lint` における最重要原則は決定性である。
同一の入力テキスト、同一の保存済みモデル、同一の辞書、および同一の設定を与えた場合、実行する OS、CPU アーキテクチャ、または並列数にかかわらず、常に同一のトークン列、構文木、および診断結果を返す。
決定性を確保するための設計選択肢の整理は [determinism-in-statistical-tokenizer.md](research/determinism-in-statistical-tokenizer.md) を参照。

### 実装言語と `no_std` 方針

実装言語は Rust とする。
コアおよび解析処理を担うライブラリクレートは `no_std` と `alloc` のみで動作するように実装し、OS 固有の API や標準ライブラリ (`std`) に依存しない。
ファイル探索、標準入出力、プロセス制御を担う CLI クレートのみ `std` を使用する。

### 第一級ターゲット

次のターゲットトリプルを第一級ターゲットとしてサポートする。

| プラットフォーム | ターゲットトリプル | 備考 |
| --- | --- | --- |
| Linux (x86_64) | `x86_64-unknown-linux-gnu`、`x86_64-unknown-linux-musl` | - |
| Linux (ARM64) | `aarch64-unknown-linux-gnu` | - |
| macOS (Apple Silicon) | `aarch64-apple-darwin` | - |
| WebAssembly (ブラウザおよび単体組み込み) | `wasm32-unknown-unknown` | `no_std` と `alloc` のみで動作 |
| WebAssembly (WASI) | `wasm32-wasip1`、`wasm32-wasip2` | 旧 `wasm32-unknown-wasi` 相当 |

## 誤字候補のオフラインモデル

PoC の lint は、日本語と英語の本文に対して対応する誤字モデルを明示した場合に候補を提示する。
モデル指定時の共通の振る舞いは [ADR 0002](adr/0002-wikipedia-typo-models.md) で定める。
日本語の文脈頻度モデルは [ADR 0004](adr/0004-context-frequency-typo-model.md) で定める。

```text
panini lint <FILE...> [--typo-model <FILE>]... [--ja-alnum-space require|forbid|ignore]
```

`--typo-model` はローカルファイルを読み込む。
別の言語のモデルを読み込むときはオプションを繰り返す。
同じ言語を二重に指定した場合やモデルの形式が無効な場合はエラーになる。
診断 `P07001` には原稿上の範囲と候補を表示する。
統計モデルによる候補は確認用であり、`--fix` では原稿を編集せず、診断を標準エラー出力に送る。

日本語には形式 v1 と v2 のいずれかを指定できる。
形式 v2 は、異なる2記事以上で観測した文脈つきの訂正を使う。
元表記と置換文字列はそれぞれ3書記素までで、挿入と削除も扱う。
同じ原稿範囲を置き換える候補の最高点が、原文維持の0点と次点をしきい値以上上回ると警告する。
候補が一つの場合は、原文維持との差だけで判定する。
挿入の警告範囲は元原稿の書記素境界に置く空範囲である。
英語には形式 v1 を指定できる。

`--ja-alnum-space` は日本語本文の和文と ASCII 英数字が接する境界を検査する。
`require` は ASCII スペースを一つ要求し、`forbid` はそのスペースを除くように求める。
既定の `ignore` はその境界の検査を省く。
スペースの診断は `P02007` で、この設定は誤字モデルの指定から独立している。
組版上の和欧文間のアキは出力側で設定する。

### モデルの生成と評価

`panini typo-build` は現行記事のテキストと人手で選別した親子リビジョンのテキストを使い、言語別の形式 v1 のモデルをオフラインで作る。
モデルの生成にはネイティブ版を使う。生成したモデルは WASI 版の lint でも読める。
評価データも生成時に渡し、学習データと記事 ID や文が重複する入力を検査する。
`--readings` で与える日本語の読みは、表記と読みをタブで区切った TSV である。
入力のハッシュと出典の日付は、モデルと同時に出力する `<MODEL>.manifest.json` で確認できる。
`--limit` は検査位置ごとの訂正候補の上限で、1〜1024 を指定でき、既定値は 8 である。
`--margin` は警告に必要なスコア差を表す正の整数で、v1 の既定値は 64 である。

```sh
panini typo-build --lang en --date 2026-12-01 --current current.ndjson \
  --history history.ndjson --gold gold.ndjson --output en.model
panini typo-evaluate en.model gold.ndjson
panini lint --lang en --typo-model en.model manuscript.md
```

`--mode context-frequency` は、日本語の親子リビジョンから形式 v2 のモデルを作る。
規則の元表記、置換文字列、左右の文脈には、Unicode の Han、Hiragana、Katakana の文字と `ー。、！？「」・` を使う。
`--margin` は必須で、スコア差を 1/1024 単位の整数で指定する。
`--current` または `--readings` をこの方式に渡すと入力エラーになる。
`--history-metadata` を使う場合は、学習データの出典 `source`、ライセンス `license`、データの版 `version` をそれぞれ文字列とする JSON オブジェクトを渡す。
この情報は学習データのハッシュとともに生成時のマニフェストに記録する。

```sh
panini typo-build --mode context-frequency --lang ja --date 2026-12-13 \
  --history history.ndjson --gold gold.ndjson --margin 712 --output ja-context.model
panini typo-evaluate ja-context.model gold.ndjson
panini lint --lang ja --typo-model ja-context.model manuscript.md
```

現行記事、編集履歴、評価データは、JSON オブジェクトを一行に一つずつ書いた NDJSON である。

| 入力 | フィールド |
| --- | --- |
| 現行記事 | 数値の `page` と `revision`、本文の `text`。 |
| 編集履歴 | 親子それぞれの `page`、`revision`、`text`。子は `parent` に親のリビジョン ID を持ち、確認済みの誤字の修正は `classification` を `typo` とする。編集要約は `summary`、タグは `tags` に入れる。 |
| 評価データ | `page`、`text`、訂正箇所を並べた `corrections`。各訂正は入力の UTF-8 バイト位置 `start` と `end`、および `replacement` を持つ。正しい原稿の `corrections` は空配列にする。 |

`panini typo-evaluate` は、v1 の編集距離、文脈統計、文脈統計と混同表を使う三方式、または v2 の文脈頻度を評価する。
評価にはモデルと、そのマニフェストにハッシュを記録した評価データを渡す。
候補を同じ位置で比較する評価に加え、誤り位置を伏せて原稿全体を検査し、訂正の成否と誤警告を数える。
比較のため、現行本文と評価本文の言語・出典の版、対象の原稿の種類、学習済みの取り違えかどうかを記録する。

### Wikipedia の応答から入力を用意する

少量のデータでは、Wikimedia Action API の応答をファイルに保存し、`bin/panini-wikipedia-input` と `jq` で変換できる。
現行記事には `formatversion=2`、`prop=extracts|revisions`、`exintro=1`、`explaintext=1`、`rvprop=ids` を使う。
履歴の取得には `formatversion=2`、`prop=revisions`、`rvprop=ids|content`、`rvslots=main` と親子の `revids` を使う。
同じ言語版で `list=recentchanges`、`rcnamespace=0`、`rctype=edit`、`rcprop=title|ids|comment|flags|timestamp|tags` を指定した応答も保存しておく。

```sh
bin/panini-wikipedia-input current extracts-01.json extracts-02.json > current.ndjson
bin/panini-wikipedia-input history changes.json reviewed.ndjson revisions.json > history.ndjson
```

`reviewed.ndjson` の一行は、数値の `parent` と `revision`、および人手で確認した誤字の前後のテキスト `before` と `after` を持つ。
同じリビジョン ID は選別済みの入力全体で一度だけ使う。
変換は親子関係と記事 ID を検証し、前後の抜粋が実際のリビジョン本文に含まれることを確かめる。
抽出したテキストを配布する場合は元リビジョンのリンクを保持し、各データのライセンス表示を確認する。
取得例、データの選別の限界、過去の試行結果は[小規模検証](research/wikipedia-typo-detection-pilot.md)を参照。

## 日本語の語法と文体の検査

[ADR 0003](adr/0003-configure-japanese-usage-checks.md) の同梱プラグイン `ja-usage` は、CLI と LSP で同じ日本語の解析結果を検査する。
設定を有効にした文書では、ら抜きとさ入れの診断を同梱プラグインに統一する。
以前の `P02002` と `P02003` の無効化指定は、それぞれ `ja-usage/ra-nuki` と `ja-usage/sa-ire` に適用する。

| 診断コード | 検査する候補 |
| --- | --- |
| `ja-usage/sa-ire` | 「読まさせる」など、五段動詞の使役に「さ」が加わった形 |
| `ja-usage/ra-nuki` | 「食べれる」など、一段動詞や「来る」の可能で「ら」を省いた形 |
| `ja-usage/style-mix` | 常体と敬体が混在する文末、または指定された文体と異なる文末 |
| `ja-usage/okurigana` | 同梱の表にある送り仮名の確認候補 |

`panini.toml` の `[plugins.ja-usage]` で `enabled = true` と書くと検査を有効にする。
個別の規則は `[plugins.ja-usage.<規則名>]` のテーブルで設定する。
`severity` の既定は `info` で、`warning` と `off` も選べる。
`scopes` の既定は `["paragraph"]` で、`heading`、`note`、`dialogue`、`quote` も指定できる。
入れ子では最も内側の構造範囲を使う。
語の診断では、候補の表記全体を `allow` に書くと、その形を許容する。

文体の `mode` は `consistent` が既定で、`plain` と `polite` も選べる。
`consistent` では、同じ見出しに属する地の文の文末を比べ、多い文体にそろえる候補を示す。
同数なら最初に分類できた文末に合わせる。
会話や引用などを検査範囲に含めると、その構造範囲ごとに判定する。
送り仮名の `accept-official-variants` は既定で `true` とし、告示の許容形も候補に含める場合は `false` にする。

設定は文書のディレクトリから親へ探し、CLI の `--config` による指定を優先する。
無効なプラグイン設定は `P06009` で報告し、ほかの検査を続ける。
設定は次に文書を検査するときに読み直す。
`--disable` とプロファイルの `disable` は、個別の規則設定を適用した後で処理する。
4規則の診断は、`--fix` を使っても原稿を編集しない。
