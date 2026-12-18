# 常体と敬体の混在検出に関する公開コーパスでの計測比較 (2026-12-18)

## 概要

青空文庫の 100 作品（計 1,578,608 文字、51,525 文）を対象に、組み込み規則の `ja-usage/style-mix`（[ADR 0008](../adr/0008-judge-style-mix-by-neighboring-endings.md) と [ADR 0009](../adr/0009-exclude-dash-speech-from-style-mix.md) 適用後）と、実験ブランチ `feat/plugin-style-mix`（コミット `ce88183`）の WASI プラグイン `poc-plugin-style-mix-wasi`（`style-mix/mixed-dearu` および `style-mix/mixed-desumasu`）を比較計測した [P1][P2][P3]。

実験用 WASI プラグインは 100 作品から計 1,565 件（1 万字あたり 9.91 件、39 作品）の診断を出し、組み込み規則の 51 件（1 万字あたり 0.32 件、21 作品）と比べて 30.7 倍の件数になった [P1]。
両者の範囲が重なった診断は 1,565 件中 21 件（バイト範囲完全一致 20 件）にとどまり、組み込み規則の 51 件のうち 30 件は WASI プラグインが検出しなかった [P1]。

実行時間では、100 作品の一括計測（`bin/panini-corpus-measure`）が組み込みのみの 92.76 秒に対し、WASI プラグイン併用時は 236.06 秒（2.54 倍）に増加した [P1]。
最大の単一作品（作品 `001304`、114,466 文字、341,666 バイト）を対象とした 5 回実行の比較でも、経過時間の中央値は 1,131.63 ミリ秒から 2,093.96 ミリ秒（1.85 倍）へ増えた [P1]。

残る未確認事項は、WASI プラグインが出した 1,565 件すべての全数人手分類と、単一常駐プロセス型プラグイン（プロセス内ランタイムまたは永続パイプ）での実行速度である。

## 測定経路

```mermaid
flowchart TD
  Corpus["青空文庫 100 作品 (aozora.tsv)"] --> PaniniA["経路 A: panini lint release (ce88183)"]
  Corpus --> PaniniB["経路 B: panini lint release + --wasi-plugin"]
  Dict["Sudachi 小辞書 (DAT)"] --> PaniniA
  Dict --> PaniniB
  Cfg["panini-dash.toml (ADR 0009 設定)"] --> PaniniA
  Cfg --> PaniniB
  PaniniA --> BuiltinA["ja-usage/style-mix (近傍 window=3 + dash-speech)"]
  PaniniB --> BuiltinB["ja-usage/style-mix (同じ組み込み判定)"]
  PaniniB -->|"IR JSONL 直列化 + wasmtime run"| Wasi["style-mix/mixed-dearu, style-mix/mixed-desumasu (文書全体多数決)"]
  BuiltinA --> Compare["works.tsv / counts.tsv / sample.tsv / JSON 突合"]
  BuiltinB --> Compare
  Wasi --> Compare
```

経路 A（ベースライン）と経路 B（組み込み規則と WASI プラグインの併用）を同一の `panini` バイナリ、同一辞書、同一コーパス入力で計測し、出力 JSON とトレースを突合した [P1]。

## 環境と方法

計測対象は `feat/plugin-style-mix` ブランチのコミット `ce88183`（同ブランチ分岐元の旧 `main` である `6f3f995` に実験用 WASI プラグイン群を載せた版。執筆時の最新 `main` は `2b6d4f0`）であり、未コミット変更は無い [P2]。
比較のベースラインとして、同じ `panini` 実行ファイルで `--wasi-plugin` を外した設定（[ADR 0009](../adr/0009-exclude-dash-speech-from-style-mix.md) の `dash-speech = true` を含む `panini-dash.toml`）を用いた [P1][P5]。

| 項目 | 値 |
| --- | --- |
| OS | macOS 27.0 (`BuildVersion: 26A428`) |
| CPU | Apple M1 Max |
| メモリ | 68,719,476,736 バイト (64 GiB) |
| Rust コンパイラ | `rustc 1.100.1 (20ddd0171 2026-11-25)` |
| WASI ランタイム | `wasmtime 50.0.1 (c307ec81d 2026-10-29)` |
| ビルド設定 | `cargo build --locked --release`（`poc-cli` および `poc-plugin-style-mix-wasi`、`wasm32-wasip1`） |
| `panini` SHA-256 | `0a9f159471fd41dc5dbb57f19fb62508906ec8050bb6d04a7ac0efbe6e106be2` |
| WASI `.wasm` SHA-256 | `dc379a6b1f273f506788ac9e28a5bdacb1af71b2d4b35cffd116fc4631f1df9c` |
| 辞書ファイル | `/private/tmp/panini-corpus/sudachi/small.pandat04.panini.dict` (`ba127e4623b63da995143516fdb541b9531c160c333b3f6d41ca1c249d23f7c4`) |
| コーパス一覧 | [aozora.tsv](corpus/aozora.tsv)（100 作品、本文 `/private/tmp/panini-corpus/v3/aozora/`） |

一括計測では、[ADR 0006](../adr/0006-trace-lint-decisions-and-measure-public-corpora.md) の `bin/panini-corpus-measure` を各経路 1 回ずつ連続実行し、終了状態と失敗件数（`failures.tsv`）が 0 件であることを確かめた [P1]。

単一作品の実行時間は、作品 `001304.txt` を対象に `panini lint --lang ja --json --config ... --dict ...` をウォームアップなしで 5 回実行し、経過時間の中央値を採った [P1]。
上位 6 作品の常体文数と敬体文数は `panini mirror` に `--wasi-plugin` を渡して出力した鏡指標から取得した [P1]。

計測結果と生ログ（`corpus-measure.log`、`bench-001304.log`、`mirror-top6.log`）はリポジトリ外の `/private/tmp/panini-corpus/style-mix-wasi/` に置き、コミットしていない。

## 結果

### 100 作品での診断件数と処理時間

| 経路と診断コード | 件数 | 1 万字あたり | 該当作品数 | 所要時間 (`bin/panini-corpus-measure`) | 根拠 |
| --- | ---: | ---: | ---: | --- | --- |
| 経路 A 組み込み `ja-usage/style-mix` | 51 | 0.32 | 21 | 92.76 秒（user 28.23 秒 / sys 15.98 秒） | [P1][P5] |
| 経路 B 併用時 `ja-usage/style-mix` | 51 | 0.32 | 21 | 236.06 秒（user 65.86 秒 / sys 41.48 秒） | [P1] |
| 経路 B 併用時 `style-mix/mixed-desumasu` | 1,126 | 7.13 | 26 | 上記併用ラン内で採取 | [P1] |
| 経路 B 併用時 `style-mix/mixed-dearu` | 439 | 2.78 | 13 | 上記併用ラン内で採取 | [P1] |
| WASI プラグイン合計 (`style-mix/*`) | 1,565 | 9.91 | 39 | 経路 A 比 +143.30 秒（2.54 倍） | [P1] |
| その他の診断（`P02005`、`P01002` 等） | 467 | 2.96 | — | 経路間で件数と範囲ともに同一 | [P1] |

組み込み規則 `ja-usage/style-mix` の 51 件という数値は、[ADR 0009 の後の計測](public-corpus-measurement-2026-12-15-adr0009.md)と完全に一致した [P5]。
一方、WASI プラグインを併用しても他の診断 467 件と `ja-usage/style-mix` 51 件の件数は変化せず、WASI 側の 1,565 件がそのまま上乗せされた [P1]。

### 単一作品の実行時間比較（`001304.txt`、5 回実行）

| 経路 | 中央値 (ミリ秒) | 最小 (ミリ秒) | 最大 (ミリ秒) | ベースライン比 | 根拠 |
| --- | ---: | ---: | ---: | ---: | --- |
| 経路 A 組み込みのみ | 1,131.63 | 1,083.07 | 1,313.81 | 1.00 倍 | [P1] |
| 経路 B WASI プラグイン併用 | 2,093.96 | 1,647.85 | 2,341.47 | 1.85 倍 | [P1] |

単一作品でも 962.33 ミリ秒の遅延が生じており、100 作品全体での遅延（+143.30 秒、1 作品あたり平均 +1.43 秒）と傾向が一致する [P1]。

### 上位作品での多数決結果と `panini mirror` 指標

| 作品 ID | `dearu_sentences` | `desumasu_sentences` | `dominant_style` | WASI 検出件数 | 組み込み `style-mix` 件数 | 根拠 |
| --- | ---: | ---: | --- | ---: | ---: | --- |
| `001304` | 709 | 349 | `dearu` | 349 (`mixed-desumasu`) | 18 | [P1][P4] |
| `051271` | 366 | 248 | `dearu` | 248 (`mixed-desumasu`) | 1 | [P1] |
| `051272` | 116 | 347 | `desumasu` | 116 (`mixed-dearu`) | 1 | [P1] |
| `051270` | 83 | 342 | `desumasu` | 83 (`mixed-dearu`) | 1 | [P1] |
| `044750` | 82 | 104 | `desumasu` | 82 (`mixed-dearu`) | 4 | [P1] |
| `001797` | 219 | 71 | `dearu` | 71 (`mixed-desumasu`) | 4 | [P1][P4] |

上位 6 作品だけで WASI プラグイン検出総数の 60.6%（1,565 件中 949 件）を占めた [P1]。

## 乖離の原因

両者の出力が 30 倍以上乖離し、かつ組み込み規則の 51 件中 30 件を WASI プラグインが見落とした理由は、コードの照合と標本の観察から次の三つに分けられる。

1. **文書全体の多数決と近傍ウィンドウの判定規則の違い**
WASI プラグインは既定の `prefer=auto` で文書内の全地の文（`span_type == "paragraph"`）を集計して `dearu_count` と `desumasu_count` を比べ、少ない側の文末をすべて診断する [P2]。
そのため、作品 `001304` のように常体の地の文（709 文）の中に敬体で語る人物の一人称語り（349 文）がまとまって入る構成では、敬体側の 349 文が丸ごと `mixed-desumasu` になる [P1][P4]。
同時に、その敬体ブロックの中に 1 箇所ずつ混ざった常体の 18 件（組み込み規則が [ADR 0008](../adr/0008-judge-style-mix-by-neighboring-endings.md) で検出した箇所）が一切検出されない [P1][P4]。
これは [ADR 0008 以前の計測](public-corpus-measurement-2026-12-15-adr0008.md)で多数決方式から近傍文末方式へ切り替えた背景と一致する [P4]。

2. **行頭ダッシュ会話の未除外**
WASI プラグインの標本（`sample.tsv`）では、作品 `000195`（バイト範囲 `20048-20054`）の `――どうです、綺麗な花ですか？」` が `style-mix/mixed-desumasu` として検出された [P1]。
組み込み規則は [ADR 0009](../adr/0009-exclude-dash-speech-from-style-mix.md) の `dash-speech = true` で行頭ダッシュ会話を除外できるが、WASI プラグインは `span_type != "paragraph"` の判定しか持たないため除外できない [P2][P3]。

3. **動詞解析差による助動詞 `ぬ` の誤分類**
作品 `001796`（バイト範囲 `26835-26838`）では、`……違いございませぬ。` の末尾 `ぬ` が `style-mix/mixed-dearu` に分類された（組み込み規則では `polite` と判定し対象外） [P1]。
トレース（`001796.trace.jsonl`）を確認したところ、直前の `ませ`（バイト範囲 `26829-26835`）が `pos: "動詞-一般"`、`lemma: "ませる"` に解析されており、`classify_sentence_end` の `p.lemma == "ます"`（`L382` と `L397`）に合致せず、単独で残った助動詞 `ぬ` が末尾の `last.pos.starts_with("助動詞")`（`L463`）により常体側へ落ちた [P1][P2]。

4. **WASI サブプロセス起動と IR 直列化のオーバーヘッド**
`poc-cli` は文書ごとに IR 全体を JSONL へ直列化し、毎回外部プロセスとして `wasmtime run` を起動する [P2]。
その結果、1 作品あたり 1 秒前後の固定オーバーヘッドが加わり、[ADR 0005](../adr/0005-set-ci-and-lint-budgets.md) が定める固定原稿・最小辞書条件での 16 ミリ秒という lint 予算や大量コーパスの連続実行では支配的なコストになる [P1][P2]。

## 限界と再現条件

本計測は `poc-plugin-style-mix-wasm` を既定の `prefer=auto` モードで動かした結果であり、`--plugin-data style-mix=prefer=dearu` などの明示設定を与えた場合、および `pipe-plugin`（ネイティブバイナリ）や WASM `cdylib` 側の速度は測定していない [P1][P2]。
また、WASI プラグインが出した 1,565 件のすべてを個別に正誤分類したわけではなく、上位 6 作品と決定論的抽出標本（`sample.tsv` 各最大 30 件）の範囲で確認した結論である [P1]。

手元で同一条件を再現するコマンドは次のとおりである（リポジトリルート、またはビルド成果物のある worktree で実行する）。

```sh
PANINI=.worktrees/feat-style-mix-plugin/poc/target/release/panini
CFG=/private/tmp/panini-corpus/adr0009/panini-dash.toml
DICT=/private/tmp/panini-corpus/sudachi/small.pandat04.panini.dict
WASM=.worktrees/feat-style-mix-plugin/poc/target/wasm32-wasip1/release/poc-plugin-style-mix-wasi.wasm

# 1. 経路 A（組み込みベースライン 100 作品）
PANINI="$PANINI" bin/panini-corpus-measure aozora docs/research/corpus/aozora.tsv \
  /private/tmp/panini-corpus/v3/aozora /private/tmp/panini-corpus/style-mix-wasi/builtin-dash \
  -- --lang ja --config "$CFG" --dict "$DICT"

# 2. 経路 B（WASI プラグイン併用 100 作品）
PANINI="$PANINI" bin/panini-corpus-measure aozora docs/research/corpus/aozora.tsv \
  /private/tmp/panini-corpus/v3/aozora /private/tmp/panini-corpus/style-mix-wasi/wasi-auto \
  -- --lang ja --config "$CFG" --dict "$DICT" --wasi-plugin "style-mix=$WASM"

# 3. 鏡指標の採取（上位 6 作品）
for id in 001304 051271 051272 051270 044750 001797; do
  "$PANINI" mirror --dict "$DICT" --wasi-plugin "style-mix=$WASM" "/private/tmp/panini-corpus/v3/aozora/$id.txt"
done
```

単一作品の 5 回反復計測は、作品 `001304.txt` に対して `"$PANINI" lint --lang ja --json --config "$CFG" --dict "$DICT"` を `--wasi-plugin "style-mix=$WASM"` の有無で 5 回ずつ実行し、経過時間の中央値を採った。

## 参考文献

- [P1] 本計測ログおよび集計ファイル。Apple M1 Max / macOS 27.0、2026-12-18 実施、`/private/tmp/panini-corpus/style-mix-wasi/{corpus-measure.log,bench-001304.log,mirror-top6.log}` および `{builtin-dash,wasi-auto}/{works.tsv,counts.tsv,sample.tsv,failures.tsv,001796.trace.jsonl}`（2026-12-18 参照）。
- [P2] panini-lint 実験用 WASI プラグイン実装および呼び出し処理。コミット `ce88183`（ブランチ `feat/plugin-style-mix`）、`poc/crates/poc-plugin-style-mix-wasm/src/lib.rs` L13-L475 および `poc/crates/poc-cli/src/pipeline.rs` L735-L810 と L1020-L1046（2026-12-18 参照）。
- [P3] panini-lint 組み込み語法検査および常体・敬体関連 ADR。[ADR 0003](../adr/0003-configure-japanese-usage-checks.md)、[ADR 0008](../adr/0008-judge-style-mix-by-neighboring-endings.md)、[ADR 0009](../adr/0009-exclude-dash-speech-from-style-mix.md)、および `main`（`2b6d4f0`）の `poc/crates/poc-ja/src/ja_usage.rs` L17-L752（2026-12-18 参照）。
- [P4] panini-lint 公開コーパス計測記録（[ADR 0008](../adr/0008-judge-style-mix-by-neighboring-endings.md) 時点）。[public-corpus-measurement-2026-12-15-adr0008.md](public-corpus-measurement-2026-12-15-adr0008.md)（2026-12-18 参照）。
- [P5] panini-lint 公開コーパス計測記録（[ADR 0009](../adr/0009-exclude-dash-speech-from-style-mix.md) 時点）。[public-corpus-measurement-2026-12-15-adr0009.md](public-corpus-measurement-2026-12-15-adr0009.md)（2026-12-18 参照）。
