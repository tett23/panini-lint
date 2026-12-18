# ADR 0006: lint の判定の過程を記録し、公開コーパスで誤警告と著者の表記の癖を測る

Status: superseded-pending [{"part":"style-mix の組ごとの decision","by":["docs/adr/0008-judge-style-mix-by-neighboring-endings.md"]}]

## 文脈

panini-lint の日本語と英語の検査で、適合率と再現率を上げたい。
上げる前に、今の検査がどの文書にどれだけ診断を出し、それぞれの診断をどの根拠で出したかを測る必要がある。
今の `panini lint --json` は、最後に残った診断だけを出す。
途中で除いた候補、別の規則に置き換えた候補、しきい値に届かなかった候補は、出力に残らない。
そのため、誤警告や見逃しがどこで起きたかを、出力から調べられない。

測るための文書には、校正を経た公開の文学作品を使う。
日本語は青空文庫、英語は Project Gutenberg から、それぞれ 100 作品を取る。
取得した本文はリポジトリにコミットせず、取得の手順をシェルスクリプトとしてコミットする。

文学作品の表記は、著者ごとに方針がある。
送り仮名をどこまで送るか、どの漢字を使うか、語を仮名でひらくか漢字で閉じるかは、著者が決めている。
一つの規則を全作品に当てると、著者の方針どおりの表記も誤警告に数えてしまう。
そこで、著者ごとに表記の癖を推測し、方針から外れた表記がどれだけあるかを数える。
混ぜ書きをする著者は文脈でひらいたり閉じたりするので、数えた結果を見てから扱いを決める。

この ADR で使う語を次のように定める。
規則は、診断の候補を作る検査の単位である (`ja-usage/ra-nuki`、`typo`、`P03002` など)。
作り手は、候補を作った解析の部分の名前である (`ja`、`en`、`typo`、`vm`、`ja-usage` など)。
絞り込みは、作られた候補を最後の診断に減らす処理である。
適合率は、出した診断のうち本当に誤りだった割合、再現率は、本文にある誤りのうち診断を出せた割合である。

## 調査した事項

### lint の候補と絞り込み

調べた版は `fb5abb8` である。
`poc/crates/poc-cli/src/pipeline.rs` の `analyze_document_with_lazy_dict` は、構造、日本語、英語などの作り手の候補を一つのベクタに集め、四つの絞り込みで減らす。
`ja-usage` を有効にした文書では、組み込みの `P02002` と `P02003` を除く。
`--rules` で prh の規則を渡した文書では、組み込みの `P02004` を除く。
`filter_diagnostics_with_disable_priority` は、プロファイル、Emet の注記、`--disable` で `off` にした候補を除き、重大度を指定した候補の重大度を書き換える。
最後に、`is_publishable` が `--no-notices` と `--silence-info` で黙らせた重大度の候補を除く。

`--emit-ir` は、文書の解析結果を JSONL で出す。
行は `header`、`span`、`sentence`、`token`、`syntax` の 5 種で、`token` は表層形、品詞、基本形、`score_milli` を持つ。
`poc/crates/poc-core/src/ir.rs` の `Token` は活用形 `conj_form` も持つが、`--emit-ir` はこれを出さない。
同じ `to_jsonl` は、外部プラグインへの入力にも使う。

### 日本語の検査と辞書

`ja-usage` の判定を、次の原稿で確かめた。
`panini.toml` で `ja-usage` を有効にして検査すると、`ja-usage/ra-nuki`、`ja-usage/sa-ire`、`ja-usage/style-mix` が 1 件ずつ出た。
「終る」は、`accept-official-variants` の既定が `true` なので指摘されなかった。
組み込みの `P02002` は、システム辞書を読んだときには出ず、読まないときには出る。

```text
私は昨日ご飯を食べれる。彼は本を読まさせる。今日は晴れです。明日は雨だ。終る。
```

日本語の解析は、システム辞書の有無で形態素の分け方が変わる。
`load_system_dictionary` は、`--dict` と環境変数 `PANINI_DICT` で指定したファイルを読み、指定がなければ、実行ファイルの `../share/panini/` と `~/.local/share/panini/` の順に `sudachi_small.panini.dict` を探す。
見つからないときは、組み込みの最小辞書で解析を続け、エラーにしない。
明示したファイルを読めないときだけ、エラーで止まる。

日本語の組み込みの検査は、`P02001` から `P02007` と、`ja-usage` の 4 規則である。
このうち `P02006` は、プロファイルのモデルが語を一つ以上持つときだけ調べる。
既定のプロファイル `neutral` のモデルは語を持たないので、`P02006` を出さない。
調べるときは、前後が記号の組と引用の範囲を除き、形態素の `score_milli` が -11500 を下回り、前の形態素との組とその語のどちらもモデルに無い位置で出す。

システム辞書は、`panini dict-build` が SudachiDict の CSV から作る `PANDAT03` 形式のファイルである。
SudachiDict の CSV は、0 から数えて 11 列目に読み、12 列目に正規化表記、13 列目に辞書形を持つ。
2026-10-15 版の `small_lex.csv` の辞書形は、`*` か、辞書形の行を 0 から数えた行番号である。
たとえば「終っ」の行の辞書形は `617467` で、0 から数えて 617467 行目は「終る」の終止形の行である。
`poc/crates/poc-ja/src/sys_dict.rs` の `extract_lemma` は、13 列目が `*` でなければその値を、`*` なら正規化表記を基本形にし、読みは保存しない。
そのため、この CSV から `panini dict-build` で作った辞書では、「終っ」の基本形が `617467` という数字になる。
`~/.local/share/panini/sudachi_small.panini.dict` (2026-12-10 作成、`PANDAT03`) では「終っ」の基本形は「終る」で、この辞書をどの CSV からどう作ったかは確かめられなかった。
正規化表記は、ら抜きの判定にも使う。

同じ CSV で、正規化表記は「終る」と「終わる」を「終わる」に、五段の「解る」と「分かる」を「分かる」に、「ご飯」と「御飯」を「御飯」にそろえる。
「わかる」は「分かる」に、「ごはん」は「御飯」に、「ところ」は「所」にそろうので、仮名で書いた語も漢字の正規化表記にそろうことがある。
一方、「こと」と「事」の正規化表記はそれぞれ「こと」と「事」で、そろわない。
両者の読みは、どちらも「コト」である。
「買う」「飼う」「かう」は、品詞、活用、読み「カウ」が同じで、正規化表記はそれぞれ「買う」「飼う」「かう」である。
`~/.local/share/panini/` の辞書で検査すると、「終っ」と「終わっ」の基本形はそれぞれ「終る」と「終わる」になり、表記の違う語が別の語に分かれる。
`sys_dict.rs` は、表層、品詞、活用形、左右の接続の番号が同じ行を一つの項目にまとめ、コストの最も低い行の基本形を残す。

### 英語と誤字の検査

英語の組み込みの検査は、`poc/crates/poc-multilingual/src/lib.rs` の不定冠詞 `P03001` と連続した重複語 `P03002` である。
`P03001` は、次の語の綴りか、プレースホルダの指定から、次の語が母音の音で始まるかを決め、診断の範囲を冠詞に置く。
`P03002` は、重複した後ろの語に診断の範囲を置く。

誤字の検査は、誤字モデルを渡したときに `P07001` を出す。
`poc/crates/poc-core/src/typo.rs` の `TypoModel::find` は、検査位置ごとに原文を維持する選択肢のスコア `keep` と、候補のスコアの順位を求める。
第 1 位の候補が `keep` と第 2 位の両方にモデルのしきい値 `margin` 以上の差をつけたときだけ、`P07001` を出す。
候補が一つのときは、`keep` との差だけを見る。
しきい値に届かなかった位置は、出力に残らない。
採択済みでまだ `main` に入っていない [ADR 0004](0004-context-frequency-typo-model.md) の文脈頻度のモデルも、原文の維持を 0 点として、同じ二つの差で警告を決める。

### 公開コーパス

青空文庫は、作品の一覧を `https://www.aozora.gr.jp/index_pages/list_person_all_extended_utf8.zip` で配る。
2026-12-14 に取得した CSV は、見出しを含めて 19,503 行で、作品ID、分類番号、文字遣い種別、作品著作権フラグ、人物ID、役割フラグ、テキストファイルURL などの 55 列を持つ。
共著の作品は、人物ごとに同じ作品ID の行を持つ。
分類番号は `NDC 913` が 5,039 行で最も多く、児童書には `NDC K913` の形の番号が付く。
後で述べる条件を満たす作品は 6,379 件で、10 作品以上を持つ著者は 91 人である。
テキストファイルは Shift_JIS の zip で、ルビ、注記、底本の情報を含む。

Project Gutenberg は、目録を `https://www.gutenberg.org/cache/epub/feeds/pg_catalog.csv` で配る。
列は `Text#`、`Type`、`Issued`、`Title`、`Language`、`Authors`、`Subjects`、`LoCC`、`Bookshelves` で、値に改行を含む行がある。
`Authors` は、編者や訳者を `[Editor]` などの印で示す。
同じ日に取得した目録で後で述べる条件を満たす作品は 20,411 件で、10 作品以上を持つ著者は 429 人である。

[ロボットの利用方針](https://www.gutenberg.org/policy/robot_access.html)は、ウェブサイトを人の利用に限り、自動の取得にはミラーを使うよう求める。
同じ方針は、`wget` の例で要求の間を 2 秒空けている。
[オフラインの目録の案内](https://www.gutenberg.org/ebooks/offline_catalogs.html)は、ウェブサイトを巡回する代わりに目録のファイルを使うよう求め、CSV を週に一度更新すると書く。
本文は、ミラー `https://gutenberg.pglaf.org/cache/epub/<ID>/pg<ID>.txt` から取れた。
本文の前後には、`*** START OF` と `*** END OF` で始まる行で区切ったライセンスの文がある。

採択済みでまだ `main` に入っていない [ADR 0005](0005-set-ci-and-lint-budgets.md) は、CI を一つのジョブにまとめて 300 秒以内とし、誤字モデルなしの `panini lint --lang ja` の中央値を 16 ミリ秒以内とする。

## 実装すること

### 判定の過程の記録

`panini lint` に `--trace` と `--trace=<FILE>` を足す。
どちらも、文書ごとの解析結果、規則ごとの判定、診断の候補と、その候補が絞り込みを通ったかどうかを JSONL で書く。
`--trace` は記録を標準出力に書き、パイプやリダイレクトで受けられるようにする。
このとき、標準出力には記録だけを書き、ふだんの診断の表示は書かない。
出した診断は、記録の `candidate` の行に含まれる。
`--trace=<FILE>` は記録を `<FILE>` に書き、標準出力はふだんのとおりとする。
どちらの形でも、記録を書けたときの標準エラー出力と終了コードは、`--trace` の有無で変えない。

記録の出力先は、`=` でつないだ形でだけ受ける。
`panini lint` は位置引数に原稿のパスを並べるので、`--trace a.md` の `a.md` が記録の出力先か原稿かを決められないからである。
`--trace a.md` は、記録を標準出力に書き、`a.md` を原稿として検査する。
判定の記録は機械で読むためのもので、人が読む詳しい表示は作らない。

記録は、四つの群の行から成る。
`trace` の行は文書の始まりを示し、入力のハッシュと、結果に効く設定と、辞書の形式を持つ。
解析結果の群は、`--emit-ir` と同じ `header`、`span`、`sentence`、`token`、`syntax` の行である。
記録の `token` の行だけは、`--emit-ir` のキーの後に、活用形 `conj_form`、正規化表記 `norm`、読み `reading` を足す。
`--emit-ir` と外部プラグインへの入力は変えない。
`decision` の行は、規則が一つの位置で下した判定と、その根拠を示す。
`candidate` の行は、絞り込みの前の候補を一件ずつ示し、診断として出たか、どの絞り込みで除いたかを `fate` に持つ。

`norm` と `reading` のため、システム辞書の形式を `PANDAT04` に上げ、SudachiDict の CSV の正規化表記と読みを項目ごとに保存する。
複数の行をまとめた項目は、基本形と同じく、コストの最も低い行の正規化表記と読みを持つ。
`panini dict-build` は、13 列目の辞書形が数字のとき、0 から数えたその行の表層を基本形にする。
これで、配布の CSV から作った辞書でも、基本形が `~/.local/share/panini/` の辞書と同じ形になる。
`panini dict-build` は `PANDAT04` を書き、解析は `PANDAT03` と `PANDAT04` の両方を読む。
`PANDAT03` の辞書と組み込みの最小辞書では、`norm` と `reading` を `null` とする。
基本形の決め方と形態素の分け方は、形式を上げても変えない。

この ADR では、次の規則に `decision` の行を出させる。
`decision` の `range` は、その規則が診断を出すときの範囲と同じにし、組の相手の位置は `evidence` に入れる。
表にない規則は、`candidate` の行だけを出す。

| 規則 (`rule`) | 判定を記録する位置 | 判定 (`outcome`) | 根拠 (`evidence`) |
| --- | --- | --- | --- |
| `ja-usage/ra-nuki`、`ja-usage/sa-ire` | 候補として拾った語 | `match` | 使った形態素の範囲、基本形、品詞、活用 |
| `ja-usage/okurigana` | 表の項目に当たった語 | `match`、`allowed-variant` | 当たった表記、採用形、告示の許容形か |
| `ja-usage/style-mix` | 文末ごと | `plain`、`polite`、`unclassified` | 根拠にした述語の範囲、組の番号 |
| `ja-usage/style-mix` | 組ごと | 基準にした文体 (`plain`、`polite`) | 常体と敬体の数、`mode` |
| `typo` | 第 1 位の候補が `keep` を上回った検査位置 | `warn`、`below-keep-margin`、`below-runner-up-margin` | `keep`、上位の候補と各スコア、`margin` |
| `P02006` | 形態素の `score_milli` が -11500 を下回った位置 | `match`、`known` | 前後の形態素、`score_milli`、組をモデルが持つか、語をモデルが持つか |
| `P03001` | 不定冠詞の位置 | `match`、`agree` | 冠詞、次の語とその範囲、母音の音で始まるとした根拠 (綴りかプレースホルダ)、求める冠詞 |
| `P03002` | 重複した後ろの語の位置 | `match` | 語、前の語の範囲 |

`typo` の判定は、警告した位置に加えて、しきい値に届かなかった位置も記録する。
第 1 位と `keep` の差が `margin` に届かないときは、第 2 位との差によらず `below-keep-margin` とする。
その差は届いて、第 2 位との差が届かないときは `below-runner-up-margin` とする。
しきい値に届かなかった位置を残すと、しきい値を変えたときに増える警告を、もう一度解析せずに数えられる。
ADR 0004 の文脈頻度のモデルでも、`keep` を 0 として同じ判定を記録する。

`candidate` の `fate` は、`emitted`、`superseded`、`disabled`、`silenced` のいずれかとする。
`superseded` は、`ja-usage` か prh の規則に置き換えた候補で、置き換えた側の名前を `by` に持つ。
`disabled` は、プロファイル、Emet の注記、`--disable` で `off` にした候補である。
`silenced` は、`--no-notices` と `--silence-info` で黙らせた候補である。
`candidate` の `severity` は作り手が付けた重大度とする。
`emitted` の候補は、絞り込みで書き換えたかどうかによらず、診断として出した重大度を `emitted_severity` に持つ。

### 公開コーパスの取得と計測

`bin/` に、取得と計測のための三つのシェルスクリプトと、次の節の `bin/panini-corpus-profile` を置く。
四つとも、macOS の BSD 版のコマンドと GNU 版のコマンドのどちらでも動き、ほかに `curl`、`unzip`、`iconv`、`jq` と、`shasum` か `sha256sum` を使う。
取得した本文と計測の結果は、リポジトリの外に置く。
リポジトリの中を出力先にしたときに備え、`.gitignore` に `.corpus/` を足し、スクリプトの使い方の例でも `.corpus/` を使う。

`bin/panini-corpus-select` は、人が取得した青空文庫の作品一覧の CSV か Gutenberg の目録の CSV を読み、10 人の著者から 10 作品ずつ、最大 100 件を選んで TSV に書く。
選んだ一覧は、`docs/research/corpus/aozora.tsv` と `docs/research/corpus/gutenberg.tsv` としてコミットする。
一覧は見出しの行と、作品の ID、題、著者の ID、著者、本文の URL、底本、入力者の 7 列を持ち、本文は持たない。
青空文庫の底本は、CSV の底本名1、底本出版社名1、底本初版発行年1 を ` / ` でつないだ値とし、入力者は CSV の入力者の値とする。
Gutenberg の底本と入力者は空とする。
著者の ID は、青空文庫では人物ID、Gutenberg では `Authors` の値そのものとする。
目録が更新されても、コミットした一覧を使えば同じ作品を取り直せる。

作品は次の手順で選ぶ。
まず、出典ごとの条件を満たす行を取る。
同じ作品の ID の行が二つ以上あるときは、CSV で先にある行を残す。
次に、10 作品以上を持つ著者を、著者の ID の UTF-8 のバイト列の昇順に並べ、下の均等な抜き出しで 10 人を選ぶ。
最後に、選んだ著者ごとに作品を作品の ID の数の昇順に並べ、同じ抜き出しで 10 作品を選ぶ。
均等な抜き出しは、並べた N 個から k 個を取る処理で、N が k 以下ならすべてを取り、N が k を超えるなら 0 から k − 1 までの i について、0 から数えて `floor(i × N / k)` 番目を取る。
一覧は、著者の ID、作品の ID の順に並べる。

| 出典 | 条件 |
| --- | --- |
| 青空文庫 | 役割フラグが「著者」、文字遣い種別が「新字新仮名」、作品著作権フラグが「なし」、分類番号が `NDC 91` で始まる、テキストファイルURL が `https://www.aozora.gr.jp/` の zip |
| Gutenberg | `Type` が `Text`、`Language` が `en` だけ、`LoCC` が `P` で始まる、`Authors` が空でなく、一人 (`;` を含まない) で `[` を含まず、`Anonymous`、`Various`、`Unknown` で始まらない |

分類番号を `NDC 91` で始まるものに絞るのは、翻訳 (`NDC 93` など) と児童書 (`NDC K913` など) の文体を、一般向けの日本語の原文と混ぜないためである。
`LoCC` を `P` に絞るのは、表や辞書を除き、言語と文学の本文を測るためである。
`Authors` の条件は、編者や訳者の作品と、特定の著者を表さない作品を除く。

著者をかたよらせるのは、一人の著者の本文を十分な量にして、表記の癖を推測できるようにするためである。
英語も同じ選び方にするのは、著者ごとの誤警告の偏りを、日本語と同じ形で比べられるようにするためである。
10 作品以上を持つ著者のうちから均等に選ぶので、作品の多い一部の著者だけに寄ることはない。

`bin/panini-corpus-fetch` は、出典、一覧の TSV、出力先のディレクトリを受け取り、本文を取得して UTF-8 の平文にする。
同じホストへの要求の間は 2 秒空け、平文がすでにある作品は取り直さない。
Gutenberg の本文はミラー `https://gutenberg.pglaf.org/` から取り、環境変数 `PANINI_GUTENBERG_MIRROR` で別のミラーを指定できる。
出力先には、作品ごとの `<ID>.txt`、ID と URL と取得した生のファイルの SHA-256 と取得日を並べた `manifest.tsv`、取得や変換に失敗した作品の ID と URL と理由を並べた `failures.tsv` を書き、取得した生のファイルを `raw/` に残す。
失敗した作品は飛ばして続け、一件でも失敗があれば終了コード 1 で終える。
ミラーに無い作品は失敗として記録し、ほかのミラーやウェブサイトから取り直すことはしない。

平文にする処理は、出典ごとに次のとおりとする。
青空文庫は、CP932 から UTF-8 に変え、`底本：` で始まる行から後を除く。
`-------` の行があれば、最初の `-------` の行より前の題と著者と、二つの `-------` の行で囲んだ記号の説明を除く。
`-------` の行がない作品は、`底本：` より前をすべて残す。
本文中のルビ `《…》`、ルビの始まりの `｜`、注記 `［＃…］` を除く。
Gutenberg は、CRLF を LF に変え、`*** START OF` の行と `*** END OF` の行の間だけを残す。

`bin/panini-corpus-measure` は、出典、一覧の TSV、平文のディレクトリ、結果のディレクトリを受け取り、一覧の作品ごとに `panini lint --json --trace=<結果のディレクトリ>/<ID>.trace.jsonl` を動かして、診断を `<ID>.json` に書く。
`panini lint` の終了コード 0 と 1 (エラーの診断がある) は計測できたとし、ほかの終了コードの作品は ID と理由を `failures.tsv` に書いて続ける。
`panini lint` に渡すオプションは、スクリプトの引数の `--` の後にそのまま並べる。
日本語の計測では、`ja-usage` の 4 規則を有効にした `docs/research/corpus/panini.toml` を `--config` で渡し、`PANDAT04` のシステム辞書を `--dict` で渡す。
`--lang ja` の計測で、記録の `trace` の行の `options.dict` が `null` の作品があれば、システム辞書なしの計測になるので、スクリプトを失敗で終える。

結果のディレクトリには、作品ごとの二つのファイルに加えて、次の三つの TSV を書く。
`works.tsv` は作品ごとに一行で、出典、ID、著者の ID、文字数、文の数、辞書のハッシュを持ち、診断が 0 件の作品も含める。
`counts.tsv` は作品と診断コードの組ごとに一行で、出典、ID、著者の ID、コード、件数を持つ。
`sample.tsv` は、診断コードごとに最大 30 件の診断を抜き出し、出典、ID、著者の ID、範囲、コード、前後 40 文字の本文を持つ。
抜き出しは、`panini-0006`、出典、ID、範囲の始点をタブでつないだ文字列の SHA-256 が小さい順とする。

### 著者ごとの表記の癖

`bin/panini-corpus-profile` は、日本語の一覧の TSV と計測の結果のディレクトリを受け取り、記録の `token` の行をグループごとに集める。
グループは、既定では著者とし、`--by edition` を付けると著者と底本の組とする。
青空文庫の本文は、底本の出版社が表記を改めたものや、入力者が底本から起こしたものなので、同じ著者でも底本によって表記が変わり得るからである。
結果は、同じディレクトリの `profile/` に、著者の ID の列を持つ一つずつの TSV として書く。
品詞が `補助記号`、`記号`、`空白`、`助詞`、`助動詞`、`名詞-数詞`、`名詞-固有名詞`、`名詞-未知語`、`名詞-語彙ロック` で始まる形態素は、表記の選択ではないので除く。
`norm` か `reading` が `null` の形態素も除く。
除いた後の形態素が一つも無いときは、`PANDAT04` の辞書で計測していないので、スクリプトを失敗で終える。

表記の比べ方は、違いの種類によって組の作り方を変える。
まず、正規化表記、品詞、活用形が同じ形態素を一つの組 (`norm` の組) にする。
辞書が同じ正規化表記にそろえる語は、送り仮名、漢字、仮名と漢字のどの違いもこの組で比べられる。
次に、正規化表記がそろわない「こと」と「事」のような語のため、読み、品詞、活用形が同じで、正規化表記が違う形態素を一つの組 (`reading` の組) にする。
`reading` の組は、正規化表記ごとの代表の表層形を比べるので、`norm` の組で比べた違いを二度数えない。
`reading` の組で漢字を含む正規化表記が二つ以上あれば、同音の別の語が混ざるので、その組を比べない。
`profile/profile.tsv` には、組の種類 (`norm` か `reading`)、グループの ID、組のキー、表層形、出現数を書く。

組の中で最も多い表層形を、その著者の方針と推測する。
最も多い出現数を持つ表層形が二つ以上ある組は、方針を推測できない組として `tie` に数え、外れた表記を数えない。
そのほかの組では、方針以外の表層形を方針から外れた表記とし、方針の表層形との違いで次の種類に分ける。
`norm` の組からは四つの種類を、`reading` の組からは `hiraku` だけを数える。

| 種類 | 違い | 例 |
| --- | --- | --- |
| `okurigana` | 漢字の並びは同じで、仮名が違う | 「終る」と「終わる」 |
| `kanji` | どちらも漢字を含み、漢字の並びが違う | 「解る」と「分かる」 |
| `hiraku` | 一方だけが漢字を含む | 「分かる」と「わかる」、「事」と「こと」 |
| `other` | 上のどれでもない (平仮名と片仮名など) | |

`profile/variants.tsv` は、著者と組の種類ごとの行と、著者と違いの種類ごとの行を持つ。
前者は、比べた組の数、表層形が一つだけの組の数、`tie` の組の数を持つ。
後者は、その種類の外れた表記を持つ組の数と、外れた表記の出現数を持つ。
ここでの著者は、`--by edition` を付けたときは著者と底本の組である。
一つの組が二つの種類の外れた表記を持つときは、それぞれの種類に数える。
`profile/examples.tsv` には、外れた表記を持つ組を著者と種類ごとに最大 20 組、出現数の多い順に、方針の表層形と外れた表層形と出現数をつけて書く。
`profile/variants.tsv` と `profile/examples.tsv` は、グループの ID の列を持つ。
`profile/okurigana-diagnostics.tsv` には、`ja-usage/okurigana` の診断ごとに、指摘した表層形が著者の方針と推測した表層形かどうかを書く。

外れた表記の件数は、新しい診断として出さず、計測の記録に書く。
混ぜ書きの扱いと、診断にするかどうかは、件数を見た後の ADR で決める。

### 誤警告と適合率の測り方

取得する作品には、人が付けた誤りの正解の印がない。
そこで、校正を経て公開された本文には誤りがほとんど無いと仮定し、二つの値で今の状態を表す。

一つ目は、診断コードごとの 1 万字あたりの診断の件数で、`works.tsv` の文字数の和を分母にする。
仮定が成り立つなら、この値は誤警告の密度にほぼ等しい。
二つ目は、`sample.tsv` の診断を人が「誤り」「許容される表記」「誤警告」に分けた結果である。
旧字の残り、方言、作者の意図した表記は「許容される表記」とする。
`ja-usage/okurigana` の診断では、`profile/okurigana-diagnostics.tsv` を分類の参考に並べる。
適合率は「誤り」の数を三つの分類の和で割った値とし、「許容される表記」を分母から除いた値も並べて書く。

再現率は、正しい本文に誤りを入れて測る必要がある。
誤りの入れ方は調査で決め、後の ADR で定める。
計測の結果、分類、著者ごとの表記の癖の件数は、`docs/research/` に記録する。

### 文書と CI

仕様書に `--trace` の記録の形、`PANDAT04`、四つのスクリプトの使い方を書く。
README には、`--trace` の呼び出し例を一つと、仕様書への参照を書く。
[ADR 0005](0005-set-ci-and-lint-budgets.md) の CI のジョブで、四つのスクリプトのテストを Ubuntu の runner で動かす。
BSD 版のコマンドでの動作は、macOS で手で確かめる。

## 実装しないこと

表にない規則 (`P01001`、`P01002`、`P02001` から `P02005`、`P02007`、`P03003`、`P03004`、`P04001`、`P04002`、prh、外部プラグイン、設定の読み込み) に `decision` の行を足すことは、この ADR では行わない。
調査で根拠が必要になった規則から、後の ADR で足す。

人が読む詳しい表示 (`--verbose`) は作らない。
`--trace` の JSONL を `jq` などで読めば足りるからである。

英語の著者ごとの表記の癖 (綴りの英米差、ハイフンの付け方など) は推測しない。
再現率を測るための誤りの注入と、取得した本文の再配布も行わない。

## 型とデータ構造

`poc-core` に `trace` モジュールを足す。
`no_std` と `alloc` だけで動く。

```rust
pub enum TraceValue {
    Int(i64),
    Str(String),
    Bool(bool),
    Null,
    Range(ByteRange),
    List(Vec<TraceValue>),
    Object(Vec<(String, TraceValue)>),
}

pub struct TraceDecision {
    pub rule: String,
    pub range: ByteRange,
    pub sentence_id: Option<u32>,
    pub outcome: String,
    pub evidence: Vec<(String, TraceValue)>,
}

pub enum Fate {
    Emitted { severity: Severity },
    Superseded { by: String },
    Disabled,
    Silenced,
}

pub struct TraceCandidate {
    pub id: u32,
    pub source: String,
    pub diagnostic: Diagnostic,
    pub fate: Fate,
}

pub trait TraceSink {
    fn decision(&mut self, make: impl FnOnce() -> TraceDecision);
}

pub struct NoTrace;
pub struct VecTrace(pub Vec<TraceDecision>);
```

`decision` の行を出す規則の関数は、`TraceSink` を型引数で受け取る。
`NoTrace` は何もしないので、`--trace` を付けないときには判定の記録を組み立てない。
既存の関数は、`NoTrace` を渡す薄い包みとして残す。

`Token` に `norm: Option<String>` と `reading: Option<String>` を足す。
`PANDAT04` は、`PANDAT03` の語ごとの項目に、正規化表記と読みの文字列への参照を足した形とする。

JSONL の各行は次の形とし、キーの順をこの順に固定する。

```text
{"kind":"trace","version":1,"path":"a.md","input_hash":"…","model_hash":"…","options":{…,"dict":"…"}}
{"kind":"header",…} {"kind":"span",…} {"kind":"sentence",…} {"kind":"syntax",…}
{"kind":"token","sentence_id":1,"range":[28,34],"surface":"終っ","pos":"動詞-非自立可能","lemma":"終る","score_milli":…,"conj_form":"連用形-促音便","norm":"終わる","reading":"オワッ"}
{"kind":"decision","rule":"typo","range":[10,13],"sentence_id":0,"outcome":"below-keep-margin","evidence":{"keep":-1200,"margin":64,"candidates":[{"replacement":"the","score":-1180}]}}
{"kind":"candidate","id":0,"source":"en","code":"P03002","range":[19,22],"severity":"warning","message":"…","fate":"emitted","emitted_severity":"warning"}
{"kind":"candidate","id":1,"source":"vm","code":"P02002","range":[28,40],"severity":"notice","message":"…","fate":"superseded","by":"ja-usage"}
```

`options` は、`AnalysisConfig` の全フィールドの値を持つ。
言語、ロジバンの文法のプロファイル、`--grammar` のパス、会話の規範の検査を抑えるか、`--no-notices`、`--silence-info`、プロファイル、`--config` のパス、Emet のパス、`--disable` の値、WASI とパイプのプラグインの名前とパス、プラグインのデータと SHA-256 の指定、`--rules` のパス、prh の variant、誤字モデルの言語と SHA-256、`--ja-alnum-space` である。
これに、`ja-usage` を有効にしたかと、その文書の解析でシステム辞書を読んだときはそのハッシュを `dict` として、形式 (`PANDAT03` か `PANDAT04`) を `dict_format` として足す。
システム辞書を読まなかった文書では、`dict` を `null` とする。

`candidate` の `source` は、作り手の名前 (`structure`、`config`、`ja`、`en`、`typo`、`jbo`、`vm`、`ja-usage`、`prh`、`peg`、`plugin:<名前>`) とする。
`emitted_severity` は、`fate` が `emitted` の行だけが持つ。
行の順は文書の入力順とし、文書の中では `trace`、解析結果、`decision`、`candidate` の順とする。
`decision` は範囲の始点、終点、規則の名前の順、`candidate` は `id` の順に並べる。
`id` は、絞り込みの前に候補を `sort_diagnostics` の順に並べたときの番号とする。

## CLI の呼び出しとヘルプ

```text
panini lint <FILE...> [既存のオプション] [--trace | --trace=<FILE>]
panini lint --lang en --typo-model en.model --trace book.txt | jq -c 'select(.kind == "candidate")'
panini lint --lang en --typo-model en.model --trace=trace.jsonl book.txt
bin/panini-corpus-select aozora|gutenberg <CATALOG.csv> > <LIST.tsv>
bin/panini-corpus-fetch aozora|gutenberg <LIST.tsv> <OUT_DIR>
bin/panini-corpus-measure aozora|gutenberg <LIST.tsv> <TEXT_DIR> <RESULT_DIR> [-- <panini lint のオプション>...]
bin/panini-corpus-profile [--by author|edition] <LIST.tsv> <RESULT_DIR>
```

```sh
bin/panini-corpus-select aozora list_person_all_extended_utf8.csv > docs/research/corpus/aozora.tsv
bin/panini-corpus-fetch aozora docs/research/corpus/aozora.tsv .corpus/aozora
bin/panini-corpus-measure aozora docs/research/corpus/aozora.tsv .corpus/aozora .corpus/measure-aozora -- --lang ja --config docs/research/corpus/panini.toml --dict sudachi_small.panini.dict
bin/panini-corpus-profile docs/research/corpus/aozora.tsv .corpus/measure-aozora
```

`panini --help` に次の行を足す。

```text
  --trace         Write how each diagnostic was decided, as JSONL, to stdout instead of the usual diagnostics.
  --trace=<FILE>  Write the same JSONL to FILE. Output on stdout is unchanged.
```

`--trace=<FILE>` の `<FILE>` は上書きする。
次の場合は、検査の前に、理由を標準エラー出力に書いて終了コード 2 で止まる。

- `<FILE>` を開けない、または `--trace=` の後が空である。
- `--trace` と `--trace=<FILE>` を両方指定した。
- `--trace` と、`--json`、`--emit-ir`、`--fix` のどれかを同時に指定した。`--fix` は `--in-place` の有無によらない。

`--trace=<FILE>` は、`--json`、`--emit-ir`、`--fix` と同時に指定できる。
`--trace` は `lint` だけのオプションで、ほかのサブコマンドでは、今の知らないオプションと同じく終了コード 2 で止まる。
四つのスクリプトは、引数が足りないときと入力を読めないときに、理由を標準エラー出力に書いて終了コード 2 で止まる。

## 不変条件

- `I1`: 同じ入力と設定で記録を書けたとき、`--trace=<FILE>` の有無で標準出力、標準エラー出力、終了コードは同じであり、`--trace` の有無で標準エラー出力と終了コードは同じである。
- `I2`: 同じ入力と設定に対し、記録はバイト単位で同じであり、`--jobs` の値と、`--trace` と `--trace=<FILE>` のどちらで書いたかによらない。
- `I3`: `--trace=<FILE>` を付け、`--emit-ir` と `--fix` を付けないとき、`fate` が `emitted` の `candidate` の行と標準出力の診断は、コード、範囲、`emitted_severity` と重大度、メッセージで一対一に対応する。
- `I4`: 記録の各行は `kind` を持つ JSON オブジェクトで、範囲は始点が終点以下、終点が文書のバイト長以下である。
- `I5`: `typo` の `decision` の `outcome` が `warn` であることと、同じ範囲の `P07001` の `candidate` があることは同値である。
- `I6`: `ja-usage/style-mix` の組の `decision` の常体と敬体の数の和は、その組の文末の `decision` のうち `unclassified` でないものの数と等しい。
- `I7`: `outcome` が `match` の `decision` には、同じ範囲で、規則に対応するコードの `candidate` がちょうど一つある。
- `I8`: `bin/panini-corpus-select` は、同じ CSV に対して同じ TSV を出し、見出しを除く行は 100 行以下で、作品の ID に重複がなく、著者は 10 人以下で、著者ごとの作品は 10 件以下である。
- `I9`: `bin/panini-corpus-fetch` の出力の平文は UTF-8 として正しく、青空文庫の平文は、行頭が `底本：` の行と、同じ行で閉じたルビ `《…》` と注記 `［＃…］` と `｜` を含まず、Gutenberg の平文は `*** START OF` と `*** END OF` の行を含まない。
- `I10`: `bin/panini-corpus-profile` の結果で、著者と組の種類ごとに、表層形が一つだけの組の数と `tie` の組の数の和は比べた組の数以下であり、各違いの種類の外れた表記を持つ組の数は、比べた組の数からその二つを引いた数以下である。
- `I11`: `profile/profile.tsv` の `norm` の組の出現数の和は、除く品詞と `null` を除いた `token` の行の数と等しく、その数が 0 ならスクリプトは終了コード 1 で終わる。
- `I12`: 「CLI の呼び出しとヘルプ」で終了コード 2 とした指定は、記録も診断も書かずに終了コード 2 で止まる。

| 入力 | 期待 | 不変条件 |
| --- | --- | --- |
| 空の文書 | `trace` と `header` の行だけを書き、診断は 0 件 | I1, I3, I4 |
| コードブロックだけの文書 | `decision` と `candidate` の行がない | I1, I3, I4 |
| 一文で `P03002` が 1 件 | `match` の `decision` と `emitted` の `candidate` が 1 行ずつ、範囲は後ろの語 | I3, I7 |
| `--disable P03002` を付けた同じ文書 | `candidate` の `fate` が `disabled`、診断は 0 件 | I1, I3 |
| `--silence-info` と `ja-usage` の `info` の診断 | `fate` が `silenced` | I1, I3 |
| プロファイルで重大度を `warning` にした `ja-usage/ra-nuki` | `severity` が `info`、`emitted_severity` が `warning` | I3 |
| 重大度を書き換えない `ja-usage/ra-nuki` | `severity` も `emitted_severity` も `info` | I3 |
| システム辞書を読まない環境で `ja-usage` を有効にした `食べれる` | 組み込みの `P02002` が `superseded`、`ja-usage/ra-nuki` が `emitted` | I3, I7 |
| `a apple` と `an apple` | 冠詞の範囲で、前者は `match`、後者は `agree` | I7 |
| 第 1 位と `keep` の差がちょうど `margin`、第 2 位との差もちょうど `margin` | `warn` | I5 |
| 第 1 位と `keep` の差が `margin - 1`、第 2 位との差も `margin - 1` | `below-keep-margin` | I5 |
| 第 1 位と `keep` の差が `margin`、第 2 位との差が `margin - 1` | `below-runner-up-margin` | I5 |
| 候補が一つで、`keep` との差が `margin` | `warn` | I5 |
| 常体 2 文と敬体 1 文の組 | 組の数が 2 と 1、基準は常体 | I6 |
| 二つの文書を `--jobs 1` と `--jobs 4` で検査 | 記録が同じ | I2 |
| 日本語と英語の文書を `--jobs 1` と `--jobs 4` で検査 | 英語の文書の `dict` は `null`、記録が同じ | I2 |
| `--trace` と `--trace=<FILE>` で同じ文書を検査 | 標準出力の記録とファイルの記録が同じ | I2 |
| `--trace` と `--json` を同時に指定 | 終了コード 2 | I12 |
| `--trace=` と、開けない `<FILE>` | 終了コード 2 | I12 |
| `--trace` と `--trace=<FILE>`、`--trace` と `--emit-ir`、`--trace` と `--fix -i` | 終了コード 2 | I12 |
| 数字の辞書形を持つ数行の CSV から `panini dict-build` で作った辞書 | 「終っ」の基本形が「終る」、`norm` が「終わる」、`reading` が「オワッ」 | I4 |
| `--trace a.md` | `a.md` を検査し、記録を標準出力に書く | I1 |
| 条件を満たす行が 0 行の CSV | 見出しの行だけ | I8 |
| 10 作品の著者がちょうど 10 人の CSV | 100 行をすべて選ぶ | I8 |
| 10 作品の著者が 11 人の CSV | 10 人を選ぶ | I8 |
| 9 作品の著者と 11 作品の著者がいる CSV | 前者を選ばず、後者から 10 作品を選ぶ | I8 |
| 同じ作品ID の行が二つある青空文庫の CSV | 先の行を残す | I8 |
| ルビと注記と底本を含む青空文庫の zip | 本文だけの UTF-8 | I9 |
| `-------` の行がなく底本を含む青空文庫の zip | `底本：` より前の UTF-8 | I9 |
| ライセンスの文を前後に持つ CRLF の Gutenberg の本文 | 二つの区切りの間だけの LF の本文 | I9 |
| 「終わる」3 回と「終る」1 回の著者 | 方針は「終わる」、`okurigana` の外れた表記が 1 組 1 回 | I10, I11 |
| 「事」2 回と「こと」2 回の著者 | `reading` の組で `tie` が 1 組、外れた表記は 0 | I10 |
| 「買う」1 回、「飼う」1 回、「かう」1 回の著者 | 漢字の正規化表記が二つあるので、`reading` の組で比べない | I10 |
| 「分かる」3 回と「わかる」1 回の著者 | `norm` の組で `hiraku` の外れた表記が 1 回 | I10 |
| 同じ著者の二つの底本で「終わる」と「終る」を使い分け、`--by edition` を付ける | 底本ごとの組で、外れた表記が 0 | I10 |
| `norm` を持つ形態素が一つも無い記録 | 終了コード 1 | I11 |
| 「御飯」だけを使う著者 | 表層形が一つだけの組に数える | I10, I11 |

## 受けいれ条件

- `A1`: 青空文庫と Gutenberg の一覧が、見出しを除いてそれぞれ 100 行で、10 人の著者から 10 作品ずつを持ち、コミットされている。
- `A2`: 二つの一覧の全作品を取得し、`bin/panini-corpus-measure` で計測できる。取得できなかった作品は、ID と理由を計測の記録に書く。
- `A3`: 計測の記録が、診断コードごとの 1 万字あたりの件数と、`sample.tsv` の診断の分類と適合率を持つ。
- `A4`: 計測の記録が、日本語の著者ごとに、`profile/variants.tsv` の種類ごとの件数と、`profile/examples.tsv` から選んだ例を持つ。
- `A5`: 計測の後、`git status --short` が取得した本文と計測の結果を示さない。
- `A6`: `--trace` を付けない `panini lint` が、[ADR 0005](0005-set-ci-and-lint-budgets.md) の lint の予算を満たす。

## テスト設計

`I1` から `I7` と `I12` は、`poc/crates/poc-cli/tests/adr0006.rs` で、境界の表の文書を CLI で検査して確かめる。
システム辞書を読まない条件は、`HOME` を空の一時ディレクトリにし、`PANINI_DICT` を外して作る。
`typo` の境界は、`margin` を小さくしたモデルを `panini typo-build` で作り、差がちょうど `margin` の位置と `margin - 1` の位置を持つ原稿で確かめる。
`norm` と `reading` は、`panini dict-build` で数語の CSV から作った `PANDAT04` の辞書で確かめ、`PANDAT03` の辞書では `null` になることも確かめる。
各テストの名前は `adr0006_i1_…` の形とする。

`I8` から `I11` は、`bin/tests/` に置く小さな CSV、zip、Gutenberg の本文、記録の `token` の行を使うシェルのテストで確かめる。
テストはネットワークを使わず、`bin/panini-corpus-fetch` は環境変数 `PANINI_CORPUS_LOCAL` で取得の代わりにローカルのディレクトリのファイルを読み、要求の間を空けない。
テストの名前は `adr0006_i8_…` の形とする。

`A1` から `A5` は手で確かめる。
`A1` は、コミットした二つの一覧の行数と、著者ごとの作品の数を数える。
`A2` は、実際に取得と計測を行った日付とコミットを計測の記録に書く。
`A3` と `A4` は、計測の記録にその表と例があることを見る。
`A5` は、計測の後に `git status --short` が取得物を示さないことを見る。
`A6` は、[ADR 0005](0005-set-ci-and-lint-budgets.md) の予算の計測で確かめる。

## トレードオフ

判定の記録を規則の関数の中で組み立てるので、規則の関数に `TraceSink` の型引数が増える。
記録をとらないときは `NoTrace` で組み立てを省くので、通常の lint の速さは変わらない見込みである。
これは推測であり、`A6` で確かめる。

`typo` のしきい値に届かなかった位置まで記録すると、長い作品では記録が大きくなる。
第 1 位が `keep` を上回った位置に限ったのは、しきい値を下げたときに警告に変わり得るのがその位置だけだからである。

辞書の形式を `PANDAT04` に上げると、利用者が作った `PANDAT03` の辞書では、記録の `norm` と `reading` が `null` になり、著者の表記の癖を測れない。
基本形を正規化表記に変えれば辞書の形式は変えずに済むが、既存の規則の判定が変わるので選ばなかった。

一覧をコミットして目録の更新から切り離すと、目録に新しく加わった作品は計測に入らない。
同じ作品で前後の版を比べられることを優先した。

最も多い表層形を著者の方針とする推測は、混ぜ書きをする著者や、作品ごとに方針を変えた著者では外れる。
推測を診断にせず件数として記録するのは、この外れ方の大きさを見てから扱いを決めるためである。
送り仮名と漢字の違いは、辞書の正規化表記がそろえる語しか数えられない。
ひらくか閉じるかの違いは読みで組を作るので、漢字の語が一つだけの読みに限って数え、同音の語が多い読みは数えない。

著者を 10 人に絞ると、著者の幅が狭くなり、計測の結果が選んだ著者の文体に寄る。
表記の癖を推測できる量の本文を著者ごとに持つことを優先した。

校正済みの本文に誤りがほとんど無いという仮定は、青空文庫の入力の誤りや、Gutenberg の本文に残った誤りを誤警告に数える。
抜き出した診断を人が分類することで、この偏りの大きさを見積もる。

## 参考文献

- 青空文庫「公開中　作家リスト：全て（CSV形式、UTF-8、zip圧縮）」 https://www.aozora.gr.jp/index_pages/list_person_all_extended_utf8.zip
- Project Gutenberg, "Offline Catalogs and Feeds" https://www.gutenberg.org/ebooks/offline_catalogs.html
- Project Gutenberg, "Information About Robot Access to our Pages" https://www.gutenberg.org/policy/robot_access.html
- WorksApplications, SudachiDict の README と辞書の元データ (2026-10-15 版 `small_lex.csv`) https://github.com/WorksApplications/SudachiDict
