# [ADR 0009](../adr/0009-exclude-dash-speech-from-style-mix.md) の後の公開コーパスでの計測 (2026-12-15)

## 概要

[ADR 0009](../adr/0009-exclude-dash-speech-from-style-mix.md) を実装した `panini` で、2026-12-14 に取得した青空文庫の 100 作品を、`dash-speech` を書かない設定と `dash-speech = true` を足した設定で計測した。
`dash-speech` を書かない計測の診断は、[ADR 0008 の後の計測](public-corpus-measurement-2026-12-15-adr0008.md)と、作品、診断コード、範囲がすべて同じだった (A2)。
`dash-speech = true` の計測では、`ja-usage/style-mix` が 61 件から 51 件になり、ほかの診断は `dash-speech` を書かない計測と同じだった (A3)。
どちらも [ADR 0009](../adr/0009-exclude-dash-speech-from-style-mix.md) の受けいれ条件を満たし、件数は ADR の試算と一致した。

## 範囲と方法

計測には、`feat/adr0009-0010` のコミット `fb4fa7d` を Apple M1 Max、macOS 27.0 の上で `cargo build --release` した `panini` を使った。
本文、一覧、辞書は [ADR 0008](../adr/0008-judge-style-mix-by-neighboring-endings.md) の後の計測と同じである。
`dash-speech = true` の計測では、[panini.toml](corpus/panini.toml) の `[plugins.ja-usage.style-mix]` に `dash-speech = true` の一行を足した設定を、リポジトリの外に置いて使った。

```text
bin/panini-corpus-measure aozora docs/research/corpus/aozora.tsv <TEXT_DIR> <RESULT_DIR> -- --lang ja --config <CONFIG> --dict <small.pandat04.panini.dict>
```

診断の比べ方は、二つの計測の `<ID>.json` の診断を、作品、診断コード、範囲の組で集めて同じかを見た。
計測の結果はリポジトリの外 (`/private/tmp/panini-corpus/adr0009/`) に置き、コミットしていない。

## 結果

| 診断コード | [ADR 0008](../adr/0008-judge-style-mix-by-neighboring-endings.md) の後 | `dash-speech` なし | `dash-speech = true` |
| --- | ---: | ---: | ---: |
| `ja-usage/style-mix` | 61 | 61 | 51 |
| ほかの診断 | 469 | 469 | 469 |
| 計 | 530 | 530 | 520 |

`dash-speech = true` の計測の `--trace` では、`outcome` が `dash-speech` の文末の行が 732 あり、そのうち 311 は `dash-speech` を書かない計測で常体か敬体に分類されていた文末だった。
残る 421 は、分類できない文末である。
分類できた 311 か所は、[ADR 0009](../adr/0009-exclude-dash-speech-from-style-mix.md) の試算と同じである。

## 残る問い

- `dash-speech = true` で消えた 10 件を分類していない。[ADR 0009](../adr/0009-exclude-dash-speech-from-style-mix.md) の前の標本では、「――」の行の許容が 5 件あった。
- 行の頭の判定は、記法を除いた後の本文に改行が無いので、「同じ行のほかの構造範囲の後に続いていない地の文の範囲」として実装した ([ADR 0009](../adr/0009-exclude-dash-speech-from-style-mix.md) の「範囲の頭は、記法を除いた後の本文で見る」)。Markdown の箇条書きの「- ――」の行は、記法の `- ` が本文に残るので外れない。
