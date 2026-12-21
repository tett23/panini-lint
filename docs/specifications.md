# 仕様

CI の `adr` ジョブでは adr-guard v0.18.0 を使う（[ADR 0012](adr/0012-update-adr-guard-to-v0.18.0.md)）。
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

## 時間予算

CI の実行時間は300秒、基準の日本語原稿1件に対する lint の中央値は16ミリ秒を上限とする。
スキップされたテスト（`ignored` と `filtered out` の合計）の上限は0件とする。
対象となる入力と計測手順は [ADR 0005](adr/0005-set-ci-and-lint-budgets.md)、[ADR 0011](adr/0011-zero-skipped-tests-budget.md)、および[時間予算](budgets.md)で定める。

## 誤字候補のオフラインモデル

PoC の lint は、日本語と英語の本文に対して対応する誤字モデルを明示した場合に候補を提示する。
この振る舞いは [ADR 0002](adr/0002-wikipedia-typo-models.md) で定める。

```text
panini lint [<FILE...|->] [--typo-model <FILE>]... [--ja-alnum-space require|forbid|ignore]
```

`--typo-model` はローカルファイルを読み込む。
別の言語のモデルを読み込むときはオプションを繰り返す。
同じ言語を二重に指定した場合やモデルの形式が無効な場合はエラーになる。
診断 `P07001` には原稿上の範囲と候補を表示する。
統計モデルによる候補は確認用であり、`--fix` では原稿を編集せず、診断を標準エラー出力に送る。

`--ja-alnum-space` は日本語本文の和文と ASCII 英数字が接する境界を検査する。
`require` は ASCII スペースを一つ要求し、`forbid` はそのスペースを除くように求める。
既定の `ignore` はその境界の検査を省く。
スペースの診断は `P02007` で、この設定は誤字モデルの指定から独立している。
組版上の和欧文間のアキは出力側で設定する。

### モデルの生成と評価

`panini typo-build` は現行記事のテキストと人手で選別した親子リビジョンのテキストを使い、言語別のモデルをオフラインで作る。
モデルの生成にはネイティブ版を使う。生成したモデルは WASI 版の lint でも読める。
評価データも生成時に渡し、学習データと記事 ID や文が重複する入力を検査する。
`--readings` で与える日本語の読みは、表記と読みをタブで区切った TSV である。
入力のハッシュと出典の日付は、モデルと同時に出力する `<MODEL>.manifest.json` で確認できる。
`--limit` は検査位置ごとの訂正候補の上限で、1〜1024 を指定でき、既定値は 8 である。
`--margin` は警告に必要なスコア差を表す正の整数で、既定値は 64 である。

```sh
panini typo-build --lang en --date 2026-12-01 --current current.ndjson \
  --history history.ndjson --gold gold.ndjson --output en.model
panini typo-evaluate en.model gold.ndjson
panini lint --lang en --typo-model en.model manuscript.md
```

各入力は、JSON オブジェクトを一行に一つずつ書いた NDJSON である。

| 入力 | フィールド |
| --- | --- |
| 現行記事 | 数値の `page` と `revision`、本文の `text`。 |
| 編集履歴 | 親子それぞれの `page`、`revision`、`text`。子は `parent` に親のリビジョン ID を持ち、確認済みの誤字の修正は `classification` を `typo` とする。編集要約は `summary`、タグは `tags` に入れる。 |
| 評価データ | `page`、`text`、訂正箇所を並べた `corrections`。各訂正は入力の UTF-8 バイト位置 `start` と `end`、および `replacement` を持つ。正しい原稿の `corrections` は空配列にする。 |

`panini typo-evaluate` は、編集距離、文脈統計、文脈統計と混同表を使う三方式を評価する。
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

## 会話文の括弧

段落の行の開き括弧 `「` と `『` は、対になる閉じ括弧までを会話文の構造範囲 (`「` は `Dialogue`、`『` は `Quote`) にする。
会話文のレジスタは、Golem の指示で決めたレジスタがあればそれ、無ければ `colloquial` である。
行の中で閉じない開き括弧は、[ADR 0007](adr/0007-suppress-false-alarms-found-in-public-corpora.md) により、続く行を先読みして次の三つに分ける。
行の中で閉じない開き括弧が一行にいくつあっても、そのそれぞれを分ける。
先読みは段落の行と空行が続く間だけ行い、見出し、コードブロック、表、引用 (`>`)、Golem の指示行と注釈の行、Golem のフェンスを閉じる `:::` の行に来たらやめる。
フェンスの外の `:::` の行は段落の行なので、先読みを止めない。

- 続き: 次の空でない行が、行頭の空白を除いて同じ開き括弧で始まる。長い台詞を段落に分けた形である。
- 後で閉じる: 行頭の空白を除いて同じ開き括弧で始まる行が来る前に、その行の中で対になっていない閉じ括弧を含む行が、開き括弧の行の後の 10 行以内 (空行は数えない) に来る。
- 閉じ忘れ: どちらにも当たらない。

続きと後で閉じるの開き括弧には診断を出さない。
会話文の範囲は、行の中で最初に閉じない開き括弧で決める。
続きでは開き括弧から行の終わりまでを、後で閉じるではそれに加えて間の行全体と、閉じ括弧の行の始まりから閉じ括弧までを、行ごとに会話文の範囲にする。
二つ目からの開き括弧と、間の行や閉じ括弧の行の中の閉じない開き括弧は、範囲を変えず、閉じ忘れのときだけ診断する。
話者は開き括弧の行の範囲にだけ付ける。
閉じ忘れの開き括弧には、その位置に `P01002` を出す。
行の中で最初に閉じない開き括弧が閉じ忘れのときは、行の残りを地の文として扱う。
表のセルの中の開き括弧は先読みせず、行の中で閉じなければ閉じ忘れとする。

会話文の範囲の中の『』は、入れ子の引用の構造範囲にしない ([ADR 0010](adr/0010-record-decisions-made-implementing-adr-0007-and-0008.md))。
一行で閉じる台詞「彼は『行く』と言った」では、『』を含めて行全体が一つの会話文の範囲になる。
段落を分けた台詞でも、続きの行と間の行と閉じ括弧の行の中の『』は、その行の会話文の範囲に含まれる。
そのため、会話文の範囲の中では、『』の前で文が切れない。
`ja-usage` の `scopes` は、これとは別に、構造範囲の中の対になった括弧も入れ子の範囲として数え、最も内側の範囲を使う。

## 既定の表記の規則

`--rules` で prh の辞書を渡さないときは、冗長表現「することができる」を「できる」に直すよう求める `P02004` (`notice`) の規則だけが有効である。
[ADR 0007](adr/0007-suppress-false-alarms-found-in-public-corpora.md) で、ある漢字一語を「ウィンドウ」に直す見本の規則を外した。
`--rules` を渡すと、渡した辞書の規則がこの規則に代わる。

## 英語の冠詞と重複語

`P03001` は、冠詞 `a` と `an` が次の語の発音に合わないときに出る。
次の語が母音で始まるかは、[ADR 0007](adr/0007-suppress-false-alarms-found-in-public-corpora.md) の次の表で決める。
大文字一字の語かどうかは元の表層で決め、ほかの条件は Unicode の小文字にした語で比べる。
条件は表の上から順に当て、最初に当たった行を使う。

| 行 | 条件 | 判定 |
| --- | --- | --- |
| L1 | 大文字一字の語で、`A`、`E`、`F`、`H`、`I`、`L`、`M`、`N`、`O`、`R`、`S`、`X` のどれか | 母音 |
| L2 | 大文字一字のほかの語 | 子音 |
| L3 | `hour`、`honest`、`honour`、`honor`、`heir` で始まる | 母音 |
| L4 | `oner` で始まる | 母音 |
| L5 | `one`、`once` で始まる | 子音 (/w/) |
| L6 | `unanim` で始まる | 子音 (/juː/) |
| L7 | `un` で始まり三文字目が `i` でない、または `unin`、`unim` で始まる | 母音 |
| L8 | `uni`、`use`、`usu`、`usa`、`uti`、`ura`、`uri`、`ure`、`eu`、`ewe`、`ubiq` で始まる | 子音 (/juː/) |
| L9 | `æ`、`œ` で始まる | 母音 |
| L10 | ほかの語で、先頭が `a`、`e`、`i`、`o`、`u` | 母音 |
| L11 | ほかの語 | 子音 |

冠詞が `an` で、次の語が L5、L6、L8 の行に当たるか、L11 の行に当たって `h` で始まるときは、19 世紀までの英語の用法 (「an hotel」「an union」) として診断を出さず、`decision` の `outcome` を `archaic` にする。
冠詞が `a` で次の語が母音と判定されたときと、冠詞が `an` で次の語がこの条件に当たらない子音と判定されたときは、`P03001` を出し、`outcome` を `match` にする。

`P03002` は、どちらも ASCII の英字だけからなる隣り合う二語の表層が、大文字と小文字を区別せずに同じときに出る。
表層が `had` か `that` のときは、英語の文法として正しい形 (「had had」「that that」) なので出さない。
英語の単語は、ASCII の英数字と U+00C0 から U+024F の字母で始まり、それらと `'` と `-` が続く範囲を一語とする。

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

ら抜きは、可能の「れる」が一段動詞か「来る」に融合した一つの形態素 (以下、融合形) か、動詞と助動詞「れる」の二つの形態素の並びとして見つける。
[ADR 0007](adr/0007-suppress-false-alarms-found-in-public-corpora.md) により、`PANDAT04` の辞書では、融合形を辞書の `ら抜き候補` の印 ([システム辞書の形式](#システム辞書の形式)) と、「来る」と「寝る」の形からだけ決める。
`PANDAT03` の辞書と組み込みの最小辞書では、融合形を、表層の語尾と、辞書で元の動詞の終止形と未然形が引けるかで推測する。
どの辞書でも、表層が「れ」で終わり、「る」を付けると融合形の基本形になる形態素に、同じ文の中で隣り合う「ば」か「ども」で始まる形態素が続くときは、元の動詞の仮定形 (「見れば」) とみなし、ら抜きとしない。

文体の検査は、文末を常体、敬体、分類できない文末のどれかに分け、組ごとに比べる。
組は、地の文では同じ見出しに属する範囲とし、会話や引用などを検査範囲に含めたときは、その構造範囲ごとに分ける。
[ADR 0008](adr/0008-judge-style-mix-by-neighboring-endings.md) により、助動詞「ぬ」「ず」の文末に表層「ませ」の形態素が隣り合うとき (「知りませぬ」) は、「ませ」の解析が助動詞「ます」か動詞「ませる」かによらず、「ませ」から文末までを敬体とする。
辞書が「います」を一語の動詞 (文語の「坐す」) に解析した文末も敬体とする (「違っています」がこの形に解析されることがある)。

文体の `mode` は `consistent` が既定で、`plain` と `polite` も選べる。
`consistent` では、`[plugins.ja-usage.style-mix]` の `window` (2 以上の整数、既定は 3) を使い、文末ごとに、同じ組の分類できた文末のうち、前へ最大 `window` 個と後ろへ最大 `window` 個 (以下、近くの文末) と比べる ([ADR 0008](adr/0008-judge-style-mix-by-neighboring-endings.md))。
分類できない文末と別の組の文末は、近くの文末に数えない。
近くの文末が合わせて `window` 個以上あり、そのすべてがその文末と別の文体のときだけ、その文末を示す。
そのため、分類できた文末が `window` 個以下の組では何も示さない。
手紙のように別の文体の文末が続く箇所も、近くに同じ文体の文末があるので示さない。
診断の文言は「文末を確認してください。前後の文末は常体です」(近くの文末が敬体のときは「敬体」) である。
`plain` と `polite` では、指定と違う文末をすべて示し、文言は「文末を確認してください。この範囲では常体を使います」(`polite` では「敬体」) である。
`plain` と `polite` では `window` を使わないが、2 以上の整数を書いても誤りにしない。
`window` のほかの値は、どの `mode` でも `P06009` になる。

`[plugins.ja-usage.style-mix]` の `dash-speech` (真偽値、既定は `false`) を `true` にすると、「――」の発話の範囲の文末を組に入れない ([ADR 0009](adr/0009-exclude-dash-speech-from-style-mix.md))。
「――」の発話の範囲は、行の頭から始まる地の文の構造範囲のうち、記法を除いた本文 (構造範囲の `projected` の文字列) の頭の全角と半角の空白を除いた二文字が「――」(U+2015 U+2015) のものである。
閉じ括弧の後ろなど、行の途中から始まる地の文の範囲は、頭が「――」でも当たらない。
「―」一つ、ダッシュ (U+2014)、罫線 (U+2500) で始まる行も当たらない。
組に入れない文末は、`mode` によらず、判定の数にも近くの文末にも入らず、診断も出さない。
構造範囲の種類は変えないので、`ja-usage` のほかの規則と `ja-usage` の外の診断は、この設定で変わらない。
`dash-speech` に真偽値でない値を書くと `P06009` になる。

送り仮名の `accept-official-variants` は既定で `true` とし、告示の許容形も候補に含める場合は `false` にする。

設定は文書のディレクトリから親へ探し、CLI の `--config` による指定を優先する。
無効なプラグイン設定は `P06009` で報告し、ほかの検査を続ける。
設定は次に文書を検査するときに読み直す。
`--disable` とプロファイルの `disable` は、個別の規則設定を適用した後で処理する。
4規則の診断は、`--fix` を使っても原稿を編集しない。

## 判定の過程の記録

[ADR 0006](adr/0006-trace-lint-decisions-and-measure-public-corpora.md) の `--trace` は、lint が診断をどう決めたかを JSONL で書く。
記録は機械で読むためのもので、`jq` などで集計する。

```text
panini lint [<FILE...|->] [既存のオプション] [--trace | --trace=<FILE>]
```

`--trace` は記録を標準出力に書き、ふだんの診断の表示は書かない。
`--trace=<FILE>` は記録を `<FILE>` に上書きし、標準出力はふだんのとおりとする。
記録を書けたときの標準エラー出力と終了コードは、`--trace` の有無で変わらない。
`--trace a.md` の `a.md` は原稿として検査し、出力先のファイルは `=` でつないだ形でだけ指定できる。
次の指定は、検査の前に終了コード 2 で止まる。

- `--trace=` の後が空か、`<FILE>` を開けない。
- `--trace` と `--trace=<FILE>` を両方指定した。
- `--trace` と、`--json`、`--emit-ir`、`--fix` のどれかを同時に指定した。

`--trace=<FILE>` は、`--json`、`--emit-ir`、`--fix` と同時に指定できる。
`--trace` は `lint` だけのオプションで、ほかのサブコマンドに渡すと終了コード 2 で止まる。

記録は文書ごとに、次の四つの群の行をこの順に持つ。

| 群 | `kind` | 中身 |
| --- | --- | --- |
| 文書の始まり | `trace` | `version`、`path`、`input_hash`、`model_hash`、診断に効く設定の `options` |
| 解析結果 | `header`、`span`、`sentence`、`token`、`syntax` | `--emit-ir` と同じ行。`token` だけは末尾に `conj_form`、`norm` (正規化表記)、`reading` (読み) を足す |
| 判定 | `decision` | `rule`、`range`、`sentence_id`、`outcome`、`evidence` |
| 候補 | `candidate` | `id`、`source`、`code`、`range`、`severity`、`message`、`fate` |

`options.dict` は、その文書でシステム辞書を読んだときのハッシュで、読まなかった文書では `null` になる。
`options.dict_format` は辞書の形式 (`PANDAT03` か `PANDAT04`) で、辞書を読まなかった文書では `dict` と同じく `null` になる。

`candidate` は、絞り込みの前の診断の候補を一件ずつ示す。
`fate` は、診断として出た `emitted`、`ja-usage` か prh の規則に置き換えた `superseded` (置き換えた側を `by` に持つ)、`off` にした `disabled`、`--no-notices` と `--silence-info` で黙らせた `silenced` のどれかである。
`severity` は候補を作った解析が付けた重大度で、`emitted` の候補は出した重大度を `emitted_severity` に持つ。

`decision` を出す規則と判定は次のとおりである。
`range` は、その規則が診断を出すときの範囲と同じである。
例外は `ja-usage/style-mix` の組の行で、組の最初の文末から最後の文末までを `range` に持ち、`sentence_id` は `null` である。

| 規則 | 判定 (`outcome`) |
| --- | --- |
| `ja-usage/ra-nuki`、`ja-usage/sa-ire` | `match` |
| `ja-usage/okurigana` | `match`、`allowed-variant` (告示の許容形か `allow` に当たった形) |
| `ja-usage/style-mix` | 文末ごとに `plain`、`polite`、`unclassified`、`dash-speech`。組ごとに、`mode` が `consistent` なら `neighbors`、`plain` と `polite` なら指定した文体 |
| `typo` | `warn`、`below-keep-margin`、`below-runner-up-margin` |
| `P02006` | `match`、`known` |
| `P03001` | `match`、`agree`、`archaic` |
| `P03002` | `match` |

`ja-usage/style-mix` の文末ごとの行は、`evidence` に `predicate_range` と組の番号 `group` を持つ。
`mode` が `consistent` のとき、分類できた文末の行は、近くの文末の数 `neighbors` と、そのうち別の文体の数 `opposite` も持つ ([ADR 0008](adr/0008-judge-style-mix-by-neighboring-endings.md))。
分類できた文末が無い組の文末では、`group` は `null` である。
`dash-speech = true` で組に入れなかった文末の行は、分類できたかによらず `outcome` が `dash-speech` で、`group` は同じ見出しの区間に分類できた文末の組があればその番号、無ければ `null` である ([ADR 0009](adr/0009-exclude-dash-speech-from-style-mix.md))。
組に入れなかった文末は、組の番号を増やさない。
組ごとの行は、`evidence` に `group`、常体と敬体の文末の数 `plain` と `polite`、`mode` を持ち、`mode` が `consistent` のときは `window` も持つ。

`typo` は、第 1 位の候補が原文の維持 (`keep`) を上回った位置をすべて記録する。
`keep` との差が `margin` に届かなければ `below-keep-margin`、届いて第 2 位との差が届かなければ `below-runner-up-margin` になる。

### システム辞書の形式

`panini dict-build` は、SudachiDict の CSV の正規化表記と読みを項目ごとに保存する `PANDAT04` を書く。
CSV の辞書形の列が行番号 (0 から数える) のときは、その行の表層を基本形にする。
複数の行をまとめた項目は、コストの最も低い行の基本形、正規化表記、読みを持つ。
解析は `PANDAT03` と `PANDAT04` の両方を読む。

`PANDAT03` の辞書と組み込みの最小辞書で解析した形態素と、日本語でない形態素では、記録の `norm` と `reading` が `null` になる。

[ADR 0007](adr/0007-suppress-false-alarms-found-in-public-corpora.md) により、`PANDAT04` を書くときは、ら抜きの融合形の動詞の項目の品詞の細目に `ら抜き候補` の印を付ける。
印を付けるのは、行の基本形 `L` が「れる」で終わり、`L` から「れる」を除いて「る」を付けた動詞 `B` の終止形の行のうち、活用型が `上一段` か `下一段` で始まり、次の二つを満たす行がある場合である。

- `B` の行の読みの末尾の「ル」を「レル」に替えたものが、`L` の行の読みと一致する。
- `B` の行の正規化表記 (CSV の 13 列目) が、`L` の行の正規化表記と一致する。

行の基本形 `L` と `L` の行は、行の辞書形の列 (CSV の 14 列目) で決める。

- 辞書形の列が行番号 (0 から数える) のときは、その番号の行を `L` の行とし、その行の表層を `L` とする。
- 辞書形の列が `*` か空のときは、その行自身を `L` の行とし、その行の表層を `L` とする。
- 辞書形の列が文字列のときは、その文字列 (最初の `,` の前) を `L` とし、`L` を表層に持つ動詞の終止形の行のどれかが条件を満たせばよい。

この条件で、「食べれる」は読み `タベレル` が「食べる」(`タベル`) から作れるので印を持つ。
一方、「忘れる」(`ワスレル`) は、送りがなを省いた見出し語「忘る」(`ワスレル`) から `ワスレレル` しか作れないので、印を持たない。
活用型か読みが `*` の CSV から作った辞書はこの条件の印を持たず、`PANDAT04` では推測もしないので、融合形を拾えない。
正規化表記が `*` の行は、表層を正規化表記とみなす。
ほかに、表層が「見れる」か「食べれる」の行と、`非自立可能` の動詞で活用型が `下一段`、正規化表記の列に `上一段` を含む行にも印を付ける。
この以前からの条件の印は、`PANDAT03` を書くときにも付ける。
印は解析の結果に効くので、印の条件が変わったときは辞書を `dict-build` で作り直す。
`mirror` のら抜きの観測数は、印の付いた形態素をすべて数え、ら抜きから除く仮定形の条件を当てない (「見れば」の「見れ」も数える)。

## 公開コーパスでの計測

[ADR 0006](adr/0006-trace-lint-decisions-and-measure-public-corpora.md) の四つのスクリプトは、青空文庫と Project Gutenberg の作品で lint の誤警告と著者の表記の癖を測る。
取得した本文と計測の結果はコミットせず、リポジトリの外か、`.gitignore` にある `.corpus/` に置く。
スクリプトは `/bin/sh` で動き、macOS の BSD 版と GNU 版のどちらのコマンドでも動く。
ほかに `curl`、`unzip`、`iconv`、`jq` と、`shasum` か `sha256sum` を使う。

```text
bin/panini-corpus-select aozora|gutenberg <CATALOG.csv> > <LIST.tsv>
bin/panini-corpus-fetch aozora|gutenberg <LIST.tsv> <OUT_DIR>
bin/panini-corpus-measure aozora|gutenberg <LIST.tsv> <TEXT_DIR> <RESULT_DIR> [-- <panini lint のオプション>...]
bin/panini-corpus-profile [--by author|edition] <LIST.tsv> <RESULT_DIR>
```

`panini-corpus-select` は、人が取得した作品一覧の CSV から、10 作品以上を持つ著者を 10 人まで選び、1 人 10 作品ずつ、最大 100 件を TSV に書く。
選んだ一覧は [aozora.tsv](research/corpus/aozora.tsv) と [gutenberg.tsv](research/corpus/gutenberg.tsv) で、作品の ID、題、著者の ID、著者、本文の URL、底本、入力者の 7 列を持つ。
選ぶ条件と並べ方は [ADR 0006](adr/0006-trace-lint-decisions-and-measure-public-corpora.md) の「公開コーパスの取得と計測」に従う。

`panini-corpus-fetch` は、一覧の本文を取得して UTF-8 の平文 `<OUT_DIR>/<ID>.txt` にし、取得した原本を `raw/` に、作品ごとの取得の記録を `manifest.tsv` に置く。
同じホストへの要求の間は 2 秒空け、平文がすでにある作品は取り直さない。
Gutenberg はミラー `https://gutenberg.pglaf.org/` から取り、環境変数 `PANINI_GUTENBERG_MIRROR` で変えられる。
取得や変換に失敗した作品は `failures.tsv` に書き、一件でも失敗があれば終了コード 1 で終わる。

`panini-corpus-measure` は、作品ごとに `panini lint --json --trace=<RESULT_DIR>/<ID>.trace.jsonl` を動かし、診断を `<RESULT_DIR>/<ID>.json` に、集計を `works.tsv`、`counts.tsv`、`sample.tsv` に書く。
計測に失敗した作品は `failures.tsv` に書いて続け、一件でもあれば終了コード 1 で終わる。
`panini` の実行ファイルは環境変数 `PANINI` で指定できる。
スクリプトは `--` の後のオプションをそのまま `panini lint` に渡す。
日本語の計測では、使う人が `--` の後に [panini.toml](research/corpus/panini.toml) を `--config` で、`PANDAT04` の辞書を `--dict` で並べる。

```text
bin/panini-corpus-measure aozora docs/research/corpus/aozora.tsv <TEXT_DIR> <RESULT_DIR> -- --lang ja --config docs/research/corpus/panini.toml --dict <PANDAT04 の辞書>
```

システム辞書を読まずに日本語を計測した作品があれば、終了コード 1 で終わる。

`panini-corpus-profile` は、日本語の一覧だけを受け、記録の `token` の行を著者ごと (`--by edition` では著者と底本の組ごと) に集め、最も多い表層形を方針として、方針から外れた表記を `okurigana`、`kanji`、`hiraku`、`other` に分けて数える。
結果は `<RESULT_DIR>/profile/` の `profile.tsv`、`variants.tsv`、`examples.tsv`、`okurigana-diagnostics.tsv` である。
比べる形態素が一つも無いとき (`PANDAT03` の辞書で計測したときなど) は、終了コード 1 で終わる。

スクリプトのテストは `bin/tests/run` で動かし、ネットワークを使わない。

## 文書の言語

`lint`、`viz`、`deps`、`mirror` は、`--lang` で文書の既定の言語を受ける ([ADR 0016](adr/0016-declare-ja-as-default-lang.md))。
`--lang` を省いたときの既定の言語は `ja` である。
Golem の `.gm` の文書では、`@lang` の指示がその範囲で既定の言語に優先する。

`--lang` が受ける値は `ja`、`en`、`zh`、`ko`、`jbo` の 5 つで、大文字と小文字を区別する。
ほかの値 (空の値を含む) のときは、文書を読む前に、標準エラー出力へ次の 1 行を出し、標準出力には何も出さずに終了コード `2` で終える。

```text
Unknown language for --lang: fr (expected ja, en, zh, ko, or jbo)
```

`--lang` を省いた `lint` は、日本語として解析した範囲にひらがな (U+3040–U+309F)、カタカナ (U+30A0–U+30FF)、CJK 統合漢字 (U+4E00–U+9FFF) の字が一つも無く、ASCII の英字が一つ以上あるとき、その文書ごとに標準エラー出力へ注意を 1 行出す。
`<PATH>` は診断と同じ文書の名前で、標準入力の文書では `<stdin>` か `--stdin-filename` の値である。

```text
note: <PATH>: --lang を省いたので日本語 (ja) として検査しました。日本語の文書でなければ --lang を指定してください (例: --lang en)
```

注意は診断ではない。
注意は診断のコードを持たず、`--json` と `--trace` の出力に入らず、診断の数と終了コードを変えない。
`--no-notices`、`--silence-info`、`--disable` は注意を消さず、注意を消すには `--lang ja` を明示する。

## 標準入力からの入力

`lint`、`viz`、`deps`、`mirror` は、検査する文書を標準入力からも読む ([ADR 0014](adr/0014-read-documents-from-stdin.md))。
標準入力は、次のどちらかのときに読む。

- 入力の引数に `-` があるとき (明示の標準入力)。
- 入力の引数 (ファイル、`-`、`--text`) が一つも無く、標準入力が端末でないとき (暗黙の標準入力)。

```sh
cat a.md | panini lint --lang ja -
cat a.md | panini lint --lang ja
git show HEAD:docs/a.md | panini lint --stdin-filename docs/a.md
pbpaste | panini deps --format json
```

暗黙の標準入力が空 (0 バイト) のときは、文書が渡されなかったとみなし、使い方を標準エラー出力へ出して終了コード `2` で終える。
入力の引数が無く、標準入力が端末であるときも同じである。
一方、明示の `-` で空の入力を受けたときは、空の文書として検査し、診断なしで終了コード `0` で終える。
暗黙の標準入力が端末でなく、開いたまま何も書かれないときは、入力を待ち続ける。

`--stdin-filename <PATH>` は、標準入力の文書を `PATH` にあるものとして扱い、次の三つを決める。
`PATH` はカレントディレクトリからの相対か絶対のパスで、そのファイルが無くてもよく、`panini` は `PATH` のファイルを読まず、書かない。

| 決めるもの | `--stdin-filename <PATH>` があるとき | 無いとき |
| --- | --- | --- |
| 診断の名前 (テキストの先頭と JSON の `path`) | `PATH` | `<stdin>` |
| 文書の形式 | ファイルと同じく `PATH` の拡張子で決める (`.gm` は Golem、`.md` と `.markdown` は Markdown、ほかはプレーンテキスト) | Markdown |
| `panini.toml` の探索の起点 | `PATH` の親ディレクトリ | カレントディレクトリ |

次の指定は使い方の誤りとし、標準入力を読む前に標準エラー出力へ一行の理由を出し、標準出力には何も出さずに終了コード `2` で終える。

| 指定 | 標準エラー出力の文面 |
| --- | --- |
| `-` を二つ以上書く | `` `-` (stdin) can be given only once `` |
| 標準入力を読むときに `--in-place` (`-i`) を指定する | `--in-place cannot be used with stdin; omit -i to print the fixed text` |
| 標準入力を読まないときに `--stdin-filename` を指定する | `` --stdin-filename needs a stdin input (`-` or a pipe) `` |
| `--stdin-filename` の値が空 | `--stdin-filename needs a path: --stdin-filename <PATH>` |

標準入力は UTF-8 として読み、UTF-8 でないときは `P01001` を標準エラー出力へ出して終了コード `1` で終える。
ほかの終了コードの意味はファイルの入力と同じで、`error` の診断か読み込みの失敗があれば `1`、使い方の誤りは `2`、それ以外は `0` である。
サブコマンドの無い `panini` は、標準入力が端末でなくても読まず、[ルートヘルプ](#cli-のヘルプ出力)を出す。

## CLI のヘルプ出力

`panini` CLI は、`panini help [<SUBCOMMAND>...] [--human | --ai]` により人間向けヘルプテキストと AI 向けの構造化 JSON ヘルプを標準出力へ切り替えて出力する ([ADR 0013](adr/0013-cli-help-human-and-ai-json.md))。
`--human` と `--ai` はどの位置に置かれても解釈し、両方同時に指定された場合は標準エラー出力へエラーを出して終了コード `2` で終了する。
どちらも指定しない場合は `--human` を既定とする。

引数なしで `panini` を起動した場合も、人間向けのルートヘルプと末尾の `AI Help:` 案内を標準出力へ出して終了コード `0` で終了する。
`panini help --help` および `panini help -h` は、`help` サブコマンド自身の人間向けヘルプを標準出力へ出して終了コード `0` で終了する。
既存の `panini --help`、`panini -h`、および `panini lint --help` は後方互換のため標準エラー出力への出力を維持する。
この使い方の文面は、`panini` で始まる各行を 2 字の空白で字下げし、`\` だけの行を含まない ([ADR 0015](adr/0015-remove-stray-backslash-from-usage.md))。

`--ai` 指定時は、`schema_version` (`"1"`)、`command`、`path`、`about`、`usage`、`args`、`options`、`subcommands`、`examples` を含む単一の JSON オブジェクトを標準出力へ出力して終了コード `0` で終了する。
指定されたサブコマンドパスに存在しないコマンド名が含まれる場合は、`--human` と `--ai` のいずれであっても標準出力を空のままにし、標準エラー出力へエラーを出して終了コード `2` で終了する。

```text
panini
panini help
panini help --ai
panini help lint --ai
```
