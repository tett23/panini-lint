# [ADR 0007](../adr/0007-suppress-false-alarms-found-in-public-corpora.md) の後の公開コーパスでの計測 (2026-12-15)

## 概要

[ADR 0007](../adr/0007-suppress-false-alarms-found-in-public-corpora.md) を実装した `panini` で、2026-12-14 に取得した青空文庫の 100 作品と Project Gutenberg の 99 作品を計測し直した。
直した五つの診断は、青空文庫の `ja-usage/ra-nuki` が 324 件から 5 件、`P02004` が 168 件から 2 件、`P01002` が 156 件から 38 件に、Gutenberg の `P03001` が 457 件から 78 件、`P03002` が 350 件から 77 件に減った。
診断の密度は、青空文庫で 1 万字あたり 14.49 件から 9.58 件に、Gutenberg で 0.19 件から 0.04 件になった。

[ADR 0007](../adr/0007-suppress-false-alarms-found-in-public-corpora.md) の受けいれ条件のうち、A2 (件数の上限) は満たした。
A3 (ほかの診断が変わらないこと) は、新しく出た `P02005` が 1 件あり、満たしていない。
A4 (標本の分類) は、この記録の分類で行った。
分類は Claude が付けた一次の分類で、メンテナーの確認を待つ。

## 範囲と方法

計測には、`feat/adr0007-suppress-false-alarms` のコミット `84537f7` の直前の作業ツリーを Apple M1 Max、macOS 27.0 の上で `cargo build --release` した `panini` を使った。
計測の直前に `cargo build --release` を掛け直すと何も作り直さず、そのとき作業ツリーは `84537f7` と同じだった (`git status --short` が、この記録と分類のほかに何も示さなかった) ので、中身は `84537f7` と同じと見ている。
本文は、[前の計測](public-corpus-measurement-2026-12-14.md)で 2026-12-14 に取得したものをそのまま使い、取り直していない。
一覧、設定、作品の数 (Gutenberg の 1630 は取れずに 99 作品) も前の計測と同じである。
文字数は前の計測と同じく、青空文庫が 1,578,608 字、Gutenberg が 41,495,714 字である。

辞書は、[ADR 0007](../adr/0007-suppress-false-alarms-found-in-public-corpora.md) の `ら抜き候補` の印を付けるため、同じ SudachiDict small (2026-10-15 版の `small_lex.csv`) から `panini dict-build` で作り直した。
作り直した辞書のファイルの SHA-256 は `feb459518588431bd301fa90fc439370a89826725d3e863a1d48db0e8abd7e8b` で、`works.tsv` の `dict` (辞書のヘッダを除く中身の SHA-256) は `44f05b1f41fa065c755025e9a83e23da297f7db29315945e4d08859b72b3adbd`、項目の数は 725,869 である。

```text
panini dict-build small_lex.csv <small.pandat04.panini.dict>
bin/panini-corpus-measure aozora docs/research/corpus/aozora.tsv <TEXT_DIR> <RESULT_DIR> -- --lang ja --config docs/research/corpus/panini.toml --dict <small.pandat04.panini.dict>
bin/panini-corpus-measure gutenberg docs/research/corpus/gutenberg.tsv <TEXT_DIR> <RESULT_DIR> -- --lang en
```

計測の時間は、青空文庫が 1 分 48 秒、Gutenberg が 6 分 16 秒だった。
監査の指摘を直す前のコミット `facfb2b` でも同じ計測をし、二つの計測の診断の件数はすべての診断コードで同じだった。
計測の結果はリポジトリの外 (`/private/tmp/panini-corpus/adr0007b/`) に置き、コミットしていない。

## 診断の件数

| コーパス | 診断コード | 2026-12-14 | 2026-12-15 | 1 万字あたり (2026-12-15) |
| --- | --- | ---: | ---: | ---: |
| 青空文庫 | `ja-usage/style-mix` | 1,216 | 1,043 | 6.61 |
| 青空文庫 | `P02005` | 403 | 404 | 2.56 |
| 青空文庫 | `ja-usage/ra-nuki` | 324 | 5 | 0.03 |
| 青空文庫 | `P02004` | 168 | 2 | 0.01 |
| 青空文庫 | `P01002` | 156 | 38 | 0.24 |
| 青空文庫 | `ja-usage/okurigana` | 12 | 12 | 0.08 |
| 青空文庫 | `P02001` | 7 | 7 | 0.04 |
| 青空文庫 | `ja-usage/sa-ire` | 1 | 1 | 0.01 |
| 青空文庫 | 計 | 2,287 | 1,512 | 9.58 |
| Gutenberg | `P03001` | 457 | 78 | 0.02 |
| Gutenberg | `P03002` | 350 | 77 | 0.02 |
| Gutenberg | 計 | 807 | 155 | 0.04 |

A2 の上限 (青空文庫の `ja-usage/ra-nuki` 15 件、`P02004` 2 件、`P01002` 50 件、Gutenberg の `P03001` 100 件、`P03002` 100 件) は、すべて満たした。
件数は [ADR 0007](../adr/0007-suppress-false-alarms-found-in-public-corpora.md) の試算 (5 件、2 件、38 件、79 件、78 件) とほぼ一致した。
`P03001` と `P03002` が試算より 1 件ずつ少ない理由は調べていない。

## ほかの診断の変化 (A3)

二つの計測の `<ID>.json` の診断を、診断コードと範囲で突き合わせた。
直した五つのほかの診断で、前の計測から消えたものは `ja-usage/style-mix` の 173 件で、すべて新しい計測の記録で会話文の範囲になった行の中にあった。
範囲の種類は、166 件が `dialogue`、7 件が `quote` ([ADR 0007](../adr/0007-suppress-false-alarms-found-in-public-corpora.md) が会話文と同じく扱う『』) である。
前の計測でその位置は地の文 (`paragraph`) の範囲だった。
`ja-usage/style-mix` の範囲の基準の文体が変わったものは無かった。母数が変わった作品は 16 あったが、組ごとの `decision` の `outcome` はすべて前と同じだった。

新しく出た診断は、`P02005` の 1 件 (青空文庫 000475、215 行目、範囲 59257-59269) である。
214 行目は「で開いて閉じず、215 行目と 216 行目は全角空白で始まり、217 行目で閉じる。
215 行目は、[ADR 0007](../adr/0007-suppress-false-alarms-found-in-public-corpora.md) の「後で閉じる」台詞の間の行で、ADR の「その間の行全体も同じ種類の範囲にする」のとおり、行全体が一つの会話文の範囲になった。
前の計測では、行の中の『』が引用 (`quote`) の範囲 (59302-59344) になり、文がその前で切れていた。
新しい計測では、行の中の『』が入れ子の引用の範囲にならず、文が 59233 から 59380 まで続いたため、修飾の距離が 9 文節になって上限 8 を超えた。

[ADR 0007](../adr/0007-suppress-false-alarms-found-in-public-corpora.md) は、後で閉じる台詞の間の行と続きの行の中にある、行の中で閉じる括弧を考えに入れていなかった。
この 1 件はそこから出たもので、A3 は満たしていない。
これらの行の中の括弧を今と同じく入れ子の範囲にするかを、修正の ADR で決める必要がある。

## 標本の分類 (A4)

`bin/panini-corpus-measure` が抜き出した標本のうち、直した五つの診断コードの 97 行を、前の計測と同じ基準で分類した。
行ごとの分類と理由は [2026-12-15-adr0007-classification.tsv](public-corpus-measurement/2026-12-15-adr0007-classification.tsv) にある。

| 診断コード | 標本 (12-14 → 12-15) | 誤り | 許容 | 誤警告 | 誤警告の割合 (12-14 → 12-15) |
| --- | --- | ---: | ---: | ---: | --- |
| `ja-usage/ra-nuki` | 30 → 5 | 0 | 0 | 5 | 100% → 100% |
| `P02004` | 30 → 2 | 0 | 2 | 0 | 100% → 0% |
| `P01002` | 30 → 30 | 0 | 0 | 29 | 100% → 97% (判定できない 1 件) |
| `P03001` | 30 → 30 | 5 | 12 | 13 | 50% → 43% |
| `P03002` | 30 → 30 | 5 | 1 | 24 | 90% → 80% |

誤警告の割合は標本の中の割合で、件数が減った分は割合に表れない。
たとえば `ja-usage/ra-nuki` の誤警告は、件数では 324 件のほとんどから 5 件に減った。

残る誤警告の原因は次のとおりである。

- `ja-usage/ra-nuki`: 5 件とも、ら抜きではない「れ」を候補にしたものだった。文語の「来れ」「来れり」が 3 件、濁点の無い「見れは」(見れば) が 1 件、「塗みれた」(まみれる) を漢字の後で切ったものが 1 件である。前の計測の主な原因 (語幹が「れ」で終わる一段動詞と仮定形) は 0 件だった。
- `P02004`: 2 件とも冗長表現「することができる」の規則で、作者の文体として許容とした。見本規則による誤警告は 0 件だった。
- `P01002`: 30 件のうち 28 件は、段落を分けた台詞を閉じない慣習の形だった。うち 17 件 (すべて 001799) は、台詞が章の番号の見出しをまたいで続く形で、[ADR 0007](../adr/0007-suppress-false-alarms-found-in-public-corpora.md) の先読みは見出しで止まる。ほかの 1 件 (000475) は 10 行を超えて閉じる台詞で誤警告、1 件 (004486) は、わざと閉じない引用か底本の閉じ忘れかを本文だけでは決められず、判定できないとした。
- `P03001`: 誤警告 13 件は、フランス語、イタリア語、ドイツ語、ラテン語の a と an が 8 件、文字の名前の A (letters A and B など) が 3 件、学位の略号 A. M. が 1 件、「もし」の意味の古い接続詞 an が 1 件である。許容の 12 件はすべて台詞の方言 (a ignorant など) である。誤りの 5 件は本文の打ち誤り (an the、an comparison、As soon an、long a apprenticeship、lot a of) で、診断の直し方 (a と an の入れ替え) で直るのは long a apprenticeship だけである。
- `P03002`: 誤警告 24 件は、her her、caved in in のような文法上正しい重複が 17 件、ことわざ (never trouble trouble) が 1 件、擬音と間投詞 (pad pad、ha ha、um um) が 4 件、意図した反復 (wide wide、million million) が 2 件である。誤りの 5 件は、前置詞を重ねた打ち誤りの「in in」「on on」、二つの本に重複して入った「on the the altar」、ラテン語の引用の「das das」である。

## 分類していなかった診断の分類

[ADR 0007](../adr/0007-suppress-false-alarms-found-in-public-corpora.md) の試算で分類していなかった二つの組を、ADR の条件で当て直して分類した。
行ごとの分類と理由は [2026-12-15-adr0007-extra-classification.tsv](public-corpus-measurement/2026-12-15-adr0007-extra-classification.tsv) にある。

[ADR 0007](../adr/0007-suppress-false-alarms-found-in-public-corpora.md) で `archaic` になる `P03001` の 182 件 (前の計測の記録) は、176 件が古い用法 (an hotel、an historian、an universal、such an one など)、5 件が別の理由で正しい形 (an HTML の 3 件、文字の名前の an h、方言の綴りの an houah)、1 件が誤りだった。
誤りは 5101 の「an his preface」で、in his preface の打ち誤りと見られるが、原本とは照らしていない。

`P01002` のうち、次の行が同じ開き括弧で始まらず、閉じ括弧の行も来ない 29 件は、27 件が底本の表記、1 件が 10 行を超えて閉じる台詞、1 件が判定できないもので、本当の閉じ忘れは 0 件だった。
底本の表記の 27 件はすべて 001799 にあり、うち 22 件は章の番号の見出しの後で同じ話し手の台詞が「で続く形である。

## 再現と残る問い

- A3 の `P02005` の 1 件は、後で閉じる台詞の間の行と続きの行の中の括弧の扱いを決める修正の ADR が要る。[ADR 0007](../adr/0007-suppress-false-alarms-found-in-public-corpora.md) は、この記録の後も `accepted-pending` のままにする。
- `P01002` の残る 38 件の多くは、見出しをまたぐ台詞である。見出しの後も台詞を続きとみなすかは、閉じ忘れの見逃しとの兼ね合いで決める。
- `P03002` の文法上正しい重複 (her her、caved in in) は、[ADR 0007](../adr/0007-suppress-false-alarms-found-in-public-corpora.md) の語の表 (had、that) では除けない。構文の解析が要る。
- 分類はメンテナーの確認を待つ。
