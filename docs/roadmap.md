# ロードマップ

このロードマップは、panini-lint にまだ無いものを書く。
今の振る舞いは[仕様](specifications.md)に書き、ここには書かない。
「扱う事項」の節の項目は、どれもまだ無い。
ほかに、ADR が求める手作業の確かめが残っている項目を「手で確かめる項目」に、決まっていない事項を「未決事項」にまとめる。
どの項目も、着手するときに ADR を作る。
実装を終えたら項目を消し、振る舞いを仕様に書く。

版の予定はまだ決めていない。
v1.0.0 に向けた叩き台は[仮ロードマップ](research/provisional-roadmap.md)にあり、その項目はまだこの文書に移していない。

## 扱う事項

- **「――」で始まる発話の行を常体と敬体の混在の判定から外す設定**（未実装）：`[plugins.ja-usage.style-mix]` の `dash-speech` で、行の頭が「――」の地の文の範囲の文末を判定から外せるようにする。[ADR 0009](adr/0009-exclude-dash-speech-from-style-mix.md) で決めた。
- **[ADR 0007](adr/0007-suppress-false-alarms-found-in-public-corpora.md) と [ADR 0008](adr/0008-judge-style-mix-by-neighboring-endings.md) の実装で決めたことのテスト**（未実装）：会話文の中の『』と `window = 2` のテストを足し、会話文の中の『』の扱いを仕様に書く。[ADR 0010](adr/0010-record-decisions-made-implementing-adr-0007-and-0008.md) で決めた。
- **組み込みの照合の規則を Emet に移し、wasm のビルドに差し替える**：今は Rust で書いて CLI に組み込んでいる照合の規則を、[Emet](https://github.com/tett23/emet) で書き直し、wasm にビルドしたプラグインとして読み込む形に差し替える。
  - 移す対象は、文の照合の規則 (`P02001` から `P02006`、`P03001`、`P03002` など)、既定の prh の規則、同梱プラグインの `ja-usage` である。構文の切り出しの診断 (`P01002` など)、設定の誤り (`P06009` など)、誤字のモデルの判定 (`P07001`) を移すかは、着手するときの ADR で決める。
  - 今の `.emet` のファイルは、注記ごとにレジスタと無効にする規則を切り替えるだけで、規則の本体は書けない。
  - 規則を Emet で書けば、利用者が同じ言語で規則を足せ、CLI を作り直さずに規則を入れ替えられる。
  - Emet から wasm へのビルドと、プラグインの読み込みの形 (外部の `wasmtime` を起動する今の WASI のプラグイン、`--pipe-plugin`、glossary の試作の cdylib と wasm) から何を使うかを、着手するときの ADR で決める。
  - 差し替えの前と後で、[公開コーパスでの計測](specifications.md#公開コーパスでの計測)の診断が変わらないことを確かめる。

## 手で確かめる項目

- **判定の過程の記録と公開コーパスの計測**：[ADR 0006](adr/0006-trace-lint-decisions-and-measure-public-corpora.md) の受けいれ条件のうち、二つが残っている。
  - A3 の標本の分類は Claude が付けた一次の分類で、メンテナーの確認が残っている ([計測の記録](research/public-corpus-measurement-2026-12-14.md))。
  - A6 (`--trace` を付けない `panini lint` が lint の予算を満たすこと) は、予算を決める ADR 0005 が `main` に入るまで確かめられない。ADR 0005 は、まだ別のブランチにある。
- **公開コーパスで見つかった誤警告を抑えた後の分類**：[ADR 0007](adr/0007-suppress-false-alarms-found-in-public-corpora.md) の A4 の標本の分類は Claude が付けた一次の分類で、メンテナーの確認が残っている ([計測の記録](research/public-corpus-measurement-2026-12-15-adr0007.md))。

## 未決事項

- **修飾の距離の上限**：`P02005` の上限を、文学向けのプロファイルで上げて有効にするかを決める。`fiction`、`novel`、`horror` のプロファイルは、今は `P02005` を切っている ([精度を上げる候補](research/accuracy-improvement-candidates.md)の J5)。
- **見出しをまたぐ台詞**：章の番号の見出しの後も同じ話し手の台詞が「で続く形を、閉じ忘れとしないかを決める。[ADR 0007](adr/0007-suppress-false-alarms-found-in-public-corpora.md) の後に残る `P01002` の多くがこの形である。
- **文法上正しい重複語**：`P03002` の誤警告に残る her her、caved in in のような重複を除くには、構文の解析が要る。
- **`P02001` の切り誤り**：かなを助詞と切り誤った解析による誤警告 (「ののべる」など) を、辞書を引いて除くかを決める (精度を上げる候補の「P02001 の小さな候補」)。
- **著者ごとの表記の癖の扱い**：[ADR 0006](adr/0006-trace-lint-decisions-and-measure-public-corpora.md) の著者ごとのプロファイルで、組の鍵に読みを足すか、方針の形の割合のしきい値と外れた形を報告するかを、件数を見てメンテナーが決める (精度を上げる候補の P1)。
- **近くの文末の距離**：`ja-usage/style-mix` の近くの文末は、間にある引用や会話の範囲をまたいで取るので、離れた文末と比べることがある ([ADR 0008 の後の計測](research/public-corpus-measurement-2026-12-15-adr0008.md)の 004486)。比べる距離に上限を設けるかを決める。
- **記号の無い発話と閉じない『』の段落**：地の文に埋めこまれた括弧の無い発話と、閉じ括弧の無い『で続く段落は、地の文の文末として数えられる。見分ける手がかりを調べる ([ADR 0008 の後の計測](research/public-corpus-measurement-2026-12-15-adr0008.md))。[ADR 0009](adr/0009-exclude-dash-speech-from-style-mix.md) は、行の頭が「――」の発話だけを扱う。
- **英語の文に混ざった外国語の冠詞**：`P03001` の誤警告に残るフランス語、イタリア語、ドイツ語、ラテン語の a と an は、言語の判定が要る ([ADR 0007 の後の計測](research/public-corpus-measurement-2026-12-15-adr0007.md))。
- **再現率の計測**：正しい本文に誤りを入れて見逃しを数える方法が無く、誤警告を減らす変更が見逃しを増やさないかを確かめられない。
- **英語の誤字のモデル**：配る英語の誤字のモデルが無く、公開コーパスで英語の誤字の検査を測れない。
