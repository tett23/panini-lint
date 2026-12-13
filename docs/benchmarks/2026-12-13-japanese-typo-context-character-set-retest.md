# 日本語の文脈頻度モデルの文字種をそろえた再評価

2026年12月13日、macOS arm64 で [ADR 0004](../adr/0004-context-frequency-typo-model.md) の学習と検査を再評価した。
[前回の製品計測](2026-12-13-japanese-typo-context-frequency.md)では、試作の文字種の条件に該当しない全角閉じ括弧を文脈に含む規則が、修正済みの評価文に警告を1件出した。
今回は[試作](../research/typo-context-frequency/train-patterns.rb)と同じ文字種の条件を、編集前後の文字列と左右の文脈に適用した。
学習入力は前回と同じ95,000記事を使い、スコア式と評価の判定方法を維持した。

## 分割としきい値

既存の Wikipedia 開発350組でしきい値を選び直し、決まった値を既存の評価3群と新しい確認2群に適用した。
既存の人手確認済み300組は、追加の警告を調べた後の再評価に当たる。
独立した確認用に、JWTD v2.0 の人手確認済み44組と自動抽出500組を追加した。
記事IDと正規化した文で、学習入力、既存の評価と開発分割、過去の試作に使った分割との重複を除いた。

## 結果

開発用データで選んだしきい値は673で、前回と同じ値だった。
生成した規則は42,867件で、モデルは1,237,561バイトだった。

| 評価データ | v1 正解 / 全警告 | 修正前 v2 正解 / 全警告 | 修正後 v2 正解 / 全警告 | 修正後 v2 適合率 | 修正後 v2 再現率 | 修正済み文への警告（v1 / 修正前 v2 / 修正後 v2） |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 開発350組 | 30 / 85 | 75 / 135 | 71 / 131 | 54.2% | 20.3% | 24 / 25 / 25 |
| 人手確認済み300組 | 31 / 64 | 47 / 92 | 47 / 90 | 52.2% | 15.7% | 15 / 16 / 15 |
| 自動抽出500組 | 37 / 105 | 105 / 188 | 102 / 183 | 55.7% | 20.4% | 34 / 33 / 32 |
| 外部技術文書51組 | 0 / 14 | 6 / 14 | 6 / 14 | 42.9% | 11.8% | 7 / 3 / 3 |
| 追加の人手確認済み44組 | 1 / 2 | 7 / 8 | 7 / 8 | 87.5% | 15.9% | 0 / 0 / 0 |
| 追加の自動抽出500組 | 41 / 119 | 107 / 196 | 103 / 192 | 53.6% | 20.6% | 37 / 38 / 38 |

人手確認済み300組では、修正前 v2 と同じ47件が正解し、修正済み文への警告は16件から15件に減った。
v1 の正解31件を上回り、修正済み文への警告は v1 と同じ15件だったため、[ADR 0004](../adr/0004-context-frequency-typo-model.md) A2 を満たした。

追加の人手確認済み44組では、修正前 v2 と修正後 v2 は双方7件が正解し、修正済み文への警告は0件だった。
追加の自動抽出500組では、v1 の41件に対して修正後 v2 は103件が正解した。
修正済み文への警告は v1 より1件多い38件で、修正前 v2 と同数だった。

## 版とハッシュ

計測した実装は `c97c53039c2802adfeb9b66766be63618992dc0f` のリリースビルドである。
Rust 1.100.0 と Ruby 4.0.9 を使った。
修正後のモデルは抽出器 `reviewed-parent-pairs-context-frequency-v2` をマニフェストに記録した。

| 入力またはモデル | SHA-256 |
| --- | --- |
| 修正後 v2 モデル | `5473b40d2ef3330d138a86e2516637a89bcd94e894f4c7d9b0cd5b904e8eb76a` |
| 学習履歴 | `05acbacd239f5a75312347f2457a01cdabdc785e66b3faafb1f5413b9c8d0aa5` |
| 追加の人手確認済み44組 | `586c291f2ea617478975a5a92cc4ac6397e5f2de18e40fe660a46825f0471c41` |
| 追加の自動抽出500組 | `465c0f7338b4f3e05677ec9325f9b577ac5174a3dfc9655acd72d4d22aea893e` |

## 再現

[前回の学習と計測手順](2026-12-13-japanese-typo-context-frequency.md#再現)を使い、生成時のソースをこの計測の版にする。
追加の確認分割は、過去の4入力と2つの追加分割、95,000記事の学習履歴、前回の3分割を [prepare-splits.rb](../research/typo-context-frequency/prepare-splits.rb) に渡すと作成できる。

```sh
ruby "$scripts/prepare-splits.rb" --confirmation "$jwtd/gold.jsonl" "$jwtd/test.jsonl" \
  "$prior/current.ndjson" "$prior/history.ndjson" "$prior/dev.ndjson" "$prior/gold.ndjson" \
  old-additional.ndjson old-confirmation.ndjson history.ndjson manual.ndjson dev.ndjson mined.ndjson
ruby "$scripts/evaluate-product.rb" panini ja-context.model evaluate \
  confirm_manual.ndjson confirm_mined.ndjson
```

変数 `jwtd`、`prior`、`scripts` には、JWTD v2.0、以前の日本語 v1 再現データ、リポジトリの `docs/research/typo-context-frequency` の各パスを設定する。
比較する v1 と修正前 v2 にも同じ評価コマンドを使う。
