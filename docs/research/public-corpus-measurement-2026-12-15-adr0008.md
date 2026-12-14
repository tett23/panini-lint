# [ADR 0008](../adr/0008-judge-style-mix-by-neighboring-endings.md) の後の公開コーパスでの計測 (2026-12-15)

## 概要

[ADR 0008](../adr/0008-judge-style-mix-by-neighboring-endings.md) を実装した `panini` で、2026-12-14 に取得した青空文庫の 100 作品を計測し直した。
`ja-usage/style-mix` は、[ADR 0007](../adr/0007-suppress-false-alarms-found-in-public-corpora.md) の後の計測の 1,043 件から 61 件に減り、ほかの診断は診断コードと範囲がすべて同じだった。
青空文庫の診断の密度は、1 万字あたり 9.58 件から 3.36 件になった。

抜き出した `ja-usage/style-mix` の 30 件は、本当の取り違えが 17 件、許容が 10 件、誤警告が 3 件だった。
2026-12-14 の標本では、取り違えが 0 件、許容が 26 件、誤警告が 4 件だった。
分類は Claude が付けた一次の分類で、メンテナーの確認を待つ。

[ADR 0008](../adr/0008-judge-style-mix-by-neighboring-endings.md) の受けいれ条件のうち、A2 (100 件以下) と A3 (ほかの診断が同じ) は満たした。
A4 (標本の分類) は、この記録の分類で行った。

## 範囲と方法

計測には、`feat/adr0008-style-mix-neighbors` のコミット `684e340` を Apple M1 Max、macOS 27.0 の上で `cargo build --release` した `panini` を使った。
このブランチの後のコミット (`b51e728` まで) は `684e340` とテストと文書だけが違い、`b51e728` で掛け直した 100 作品の `<ID>.json` は、この計測とすべて同じだった。
本文、一覧、設定は [2026-12-14 の計測](public-corpus-measurement-2026-12-14.md)と同じで、辞書は [ADR 0007 の後の計測](public-corpus-measurement-2026-12-15-adr0007.md)で作り直したもの (ファイルの SHA-256 は `feb459518588431bd301fa90fc439370a89826725d3e863a1d48db0e8abd7e8b`) を使った。
`panini.toml` に `window` を書いていないので、既定の 3 で測った。
[ADR 0008](../adr/0008-judge-style-mix-by-neighboring-endings.md) は日本語の検査だけを変えるので、Gutenberg は計測し直していない。

```text
bin/panini-corpus-measure aozora docs/research/corpus/aozora.tsv <TEXT_DIR> <RESULT_DIR> -- --lang ja --config docs/research/corpus/panini.toml --dict <small.pandat04.panini.dict>
```

計測の時間は 28 秒だった。
A3 の比べる相手は、[ADR 0008](../adr/0008-judge-style-mix-by-neighboring-endings.md) を実装する直前の `main` と同じコードで測った [ADR 0007](../adr/0007-suppress-false-alarms-found-in-public-corpora.md) の後の計測 (`84537f7`) である。
計測の結果はリポジトリの外 (`/private/tmp/panini-corpus/adr0008/`) に置き、コミットしていない。

## 診断の件数

| 診断コード | 2026-12-14 | [ADR 0007](../adr/0007-suppress-false-alarms-found-in-public-corpora.md) の後 | [ADR 0008](../adr/0008-judge-style-mix-by-neighboring-endings.md) の後 | 1 万字あたり ([ADR 0008](../adr/0008-judge-style-mix-by-neighboring-endings.md) の後) |
| --- | ---: | ---: | ---: | ---: |
| `ja-usage/style-mix` | 1,216 | 1,043 | 61 | 0.39 |
| `P02005` | 403 | 404 | 404 | 2.56 |
| `P01002` | 156 | 38 | 38 | 0.24 |
| `ja-usage/okurigana` | 12 | 12 | 12 | 0.08 |
| `P02001` | 7 | 7 | 7 | 0.04 |
| `ja-usage/ra-nuki` | 324 | 5 | 5 | 0.03 |
| `P02004` | 168 | 2 | 2 | 0.01 |
| `ja-usage/sa-ire` | 1 | 1 | 1 | 0.01 |
| 計 | 2,287 | 1,512 | 530 | 3.36 |

`ja-usage/style-mix` の 61 件は、[ADR 0008](../adr/0008-judge-style-mix-by-neighboring-endings.md) の試算 (66 件) より少ない。
試算は [ADR 0007](../adr/0007-suppress-false-alarms-found-in-public-corpora.md) の前の記録に当て直したもので、[ADR 0007](../adr/0007-suppress-false-alarms-found-in-public-corpora.md) で会話文に移った文末の分だけ減ると見込んでいた。

`ja-usage/style-mix` のほかの診断 469 件は、[ADR 0007](../adr/0007-suppress-false-alarms-found-in-public-corpora.md) の後の計測と、作品、診断コード、範囲がすべて同じだった。

## 標本の分類 (A4)

行ごとの分類と理由は [2026-12-15-adr0008-classification.tsv](public-corpus-measurement/2026-12-15-adr0008-classification.tsv) にある。
本当の取り違え (`error`) は、[ADR 0008](../adr/0008-judge-style-mix-by-neighboring-endings.md) と同じく、同じ語り手の地の文で一文だけ文体が違うものとした。
作品全体が一人の語り (講演、陳述、独白) のときはその語りを地の文として扱い、別の語り手の地の文に埋めこまれた括弧の無い発話の中の常体は、会話として許容にした。
この境界は分類する人の読み方で変わるので、メンテナーの確認事項に含める。
001797 の 3 件 (三人称の地の文に埋めこまれた発話) を取り違えに寄せると、取り違え 20 件、許容 7 件、誤警告 3 件になる。

| 計測 | 標本 | 取り違え | 許容 | 誤警告 | 許容の割合 | 誤警告の割合 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 2026-12-14 | 30 | 0 | 26 | 4 | 87% | 13% |
| [ADR 0008](../adr/0008-judge-style-mix-by-neighboring-endings.md) の後 | 30 | 17 | 10 | 3 | 33% | 10% |

取り違えの割合は 0% から 57% になった。
2026-12-14 の標本は手紙や陳述のような塊の文末がほとんどで、[ADR 0008](../adr/0008-judge-style-mix-by-neighboring-endings.md) の判定はその塊を報告しなくなった。

取り違えの 17 件のうち 10 件は、敬体で語る老人の語り (作品 001304) に常体の文が一文だけ混ざったものである。
作者が語り口として常体を交えた可能性があり、取り違えかどうかは作者の意図の読み方で変わる。
ほかの例は、講演の敬体の中の「なくてはならぬ」(000786)、敬体の随筆の中の「怠ってはならぬ」(051794)、書簡体の中の「ご記憶ねがいたい」(044750) である。

[ADR 0008](../adr/0008-judge-style-mix-by-neighboring-endings.md) の試算で、文末の分類を直したことで新しく診断になり、分類していなかった 17 件のうち、標本に入ったのは 6 件だった。
その内訳は、取り違えが 3 件 (001304 の敬体の語り、044750 の書簡体、001796 の独白)、許容が 2 件 (001797 の括弧の無い発話)、誤警告が 1 件 (051272) である。
ほかの 11 件は標本に入らず、分類していない。

許容の 10 件は、「――」で始まる会話の行が 5 件、括弧の無い長い発話の中の常体が 3 件、間接話法が 1 件、作中の手紙が 1 件である。

誤警告の 3 件のうち 051272 は、括弧の無い敬体の発話を地の文として数えたため、その間に挟まれた語り手の常体の地の文が報告されたものである。
004486 は、閉じ括弧の無い『で続く発話の段落が地の文として数えられ、語り手の常体の文末が、引用の範囲を二つまたいだ約 4,000 バイト先の敬体と比べられたものである。
残る 1 件は、引用の前の連体形「なつた」を文末と判定した文の切り誤り (044750) である。

## 残る問い

- 「――」で始まる会話の行、括弧の無い発話、閉じ括弧の無い『で続く段落は、地の文として数えられる。会話の行として扱えば、許容と誤警告の多くが消える見込みだが、範囲の切り出しを変える ADR が要る。
- 近くの文末は、間にある引用や会話の範囲をまたいで取る。離れた文末と比べないように、距離の上限を設けるかは決めていない。
- 分類はメンテナーの確認を待つ。
