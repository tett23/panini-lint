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
