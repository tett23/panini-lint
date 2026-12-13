# 日本語の文脈頻度モデルの検出精度

2026年12月13日、macOS arm64 で [ADR 0004](../adr/0004-context-frequency-typo-model.md) のモデルを、製品の `panini typo-build` と `panini lint` で計測した。
開発用は Wikipedia の350組、評価用は人手確認済み300組、自動抽出500組、外部技術文書51組である。
各組では訂正前の文と修正済みの文の双方を検査した。
Wikipedia の学習と評価の分割は[文脈頻度の試作](../research/typo-context-frequency-experiment.md)と同じである。
外部技術文書は[出典一覧](../research/non-wikipedia-evaluation/cases.ndjson)から復元した。

## 判定としきい値

訂正位置と置換文字列が一致した警告を正解とした。
同じ編集を表す警告は、置換前後の共通する接頭辞と接尾辞を除いて一件にまとめた。
元のバイト範囲と置換文字列が注釈にそのまま一致した件数も別に数えた。
「全警告」は前後の文を合わせた集計で、「修正済み文への警告」は対象の訂正を適用した側の集計である。
後者には、別の正誤を人手で判定していない箇所への警告も含む。

v1 は調査で使ったモデルとしきい値48を固定した。
v2 は JWTD v2.0 の95,000記事から学習し、開発用で修正済み文への警告が25件以内となる整数しきい値を選んだ。
正解が最多となる値を優先し、同数なら修正済み文への警告が少ない値、それも同じなら最も低い値を使った。
評価用の各組には同じしきい値を適用した。

## 結果

v2 のしきい値は 673、規則数は46,690件、モデルは1,349,565バイトだった。

| 評価データ | 形式 | 正解 / 全警告 | 適合率 | 再現率 | 修正済み文への警告 | 範囲そのままで一致した正解 |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Wikipedia 開発350組 | v1 | 30 / 85 | 35.3% | 8.6% | 24 | 0 |
| Wikipedia 開発350組 | v2 | 75 / 135 | 55.6% | 21.4% | 25 | 75 |
| Wikipedia 人手確認済み300組 | v1 | 31 / 64 | 48.4% | 10.3% | 15 | 0 |
| Wikipedia 人手確認済み300組 | v2 | 47 / 92 | 51.1% | 15.7% | 16 | 47 |
| Wikipedia 自動抽出500組 | v1 | 37 / 105 | 35.2% | 7.4% | 34 | 0 |
| Wikipedia 自動抽出500組 | v2 | 105 / 188 | 55.9% | 21.0% | 33 | 105 |
| 外部技術文書51組 | v1 | 0 / 14 | 0.0% | 0.0% | 7 | 0 |
| 外部技術文書51組 | v2 | 6 / 14 | 42.9% | 11.8% | 3 | 6 |

人手確認済み300組では、v2 の正解が16件増え、修正済み文への警告が1件増えた。
修正済み文への警告を v1 以下に抑えるという [ADR 0004](../adr/0004-context-frequency-typo-model.md) A2 の条件は満たさなかった。
v2 のしきい値を評価用データに合わせて選び直すと、同じデータでの評価に偏りが入るため、開発用で決めた値を使った。

外部技術文書では、v2 で51件中6件の訂正が得られた。
外部評価の結果が他の分野や言語にも当てはまるかは確認していない。

## 版とハッシュ

計測した実装は `6067d176eec5172dfb23915602353fa474568233` のリリースビルドである。
Rust 1.100.0 と Ruby 4.0.9 を使った。

| 入力またはモデル | SHA-256 |
| --- | --- |
| v1 モデル | `2febf1fb3c3df233116c237704c4b551d6f73ab947299b82925ddb84d87bea17` |
| v2 モデル | `f1dff5c8ec68d196333238ef9b061bf66c476c153e10740d5f0d44e01e5ae5b6` |
| v2 学習履歴 | `05acbacd239f5a75312347f2457a01cdabdc785e66b3faafb1f5413b9c8d0aa5` |
| v2 生成時の正解入力 | `dfdb9c0fbaef6840bd585d4ea820247aab2e703444af91a73baa94150736de14` |
| 開発350組 | `d9d70d2caab286e3854c9b1bb2e160c68e677e5ccf1bfc9f760605c1b3291938` |
| 人手確認済み300組 | `73e5b50d37c94f371407f13e92c1526ce9315334131e96983c35268c32e4f9e8` |
| 自動抽出500組 | `e55bef0ef509c25939f0bee4fb03816de414ead85c7fcf56daf83c57a92ee779` |
| 外部技術文書51組 | `d28948c978dd6684c993920380ff05677ad18dc4561a5a1e41a08cb406c95b22` |

## 再現

[試作の学習分割手順](../research/typo-context-frequency-experiment.md#再現と残る問い)で、前回までに使った記事と文を除いた95,000記事を選ぶ。
同じ [学習スクリプト](../research/typo-context-frequency/train-patterns.rb) の実行に環境変数 `HISTORY_NDJSON=history.ndjson` を指定すると、選んだ親子リビジョンが製品の履歴入力形式で出力される。
`gold.ndjson` は人手確認済みの `manual.ndjson` から `page`、`text`、`corrections` の3項目を取り出して作る。
外部技術文書の `holdout.ndjson` は、[外部評価の再現手順](../research/non-wikipedia-correction-sources.md#再現手順)と同じ入力を [prepare.rb](../research/non-wikipedia-evaluation/prepare.rb) へ渡して復元する。
`history-metadata.json` には JWTD v2.0 の版、配布元、ライセンス CC BY-SA 3.0 を指定する。

```sh
panini typo-build --mode context-frequency --lang ja --date 2026-12-13 \
  --history history.ndjson --history-metadata history-metadata.json --gold gold.ndjson \
  --margin 1 --output ja-context-calibration.model
ruby "$scripts/evaluate-product.rb" panini ja-context-calibration.model calibrate dev.ndjson
panini typo-build --mode context-frequency --lang ja --date 2026-12-13 \
  --history history.ndjson --history-metadata history-metadata.json --gold gold.ndjson \
  --margin "$margin" --output ja-context.model
ruby "$scripts/evaluate-product.rb" panini ja-context.model evaluate \
  dev.ndjson manual.ndjson mined.ndjson holdout.ndjson
ruby "$scripts/evaluate-product.rb" panini japanese-precision.model evaluate \
  dev.ndjson manual.ndjson mined.ndjson holdout.ndjson
```

`scripts` は `docs/research/typo-context-frequency` のパスで、`margin` は開発用データで選んだ整数である。
モデル、評価用の本文、学習用の本文はリポジトリに同梱しない。
