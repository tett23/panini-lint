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
