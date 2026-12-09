# プラグインの口と拡張インターフェース設計

本資料は、`panini-lint` において宣言的ルールや内蔵解析だけでは賄えない外部検査、辞書データ、文法、および可視化拡張を受け入れるための「プラグインの口」を設計したものである。
設計にあたっては `Golem` (`tett23/golem`) の Wasm プラグイン基盤と `Aleph` (`tett23/aleph`) の権限承認モデルとの親和性を前提とし、決定性、安全性、および `no_std` と `wasm32` 境界を維持する構成を採る。

## 1. パイプライン上の 5 つの拡張ポイント

前段が文書を 1 回だけ解析して共通中間表現 (IR) を生成する構成を活かし、プラグインが差し込める「口」を役割別に次の 5 層へ整理する。

| 拡張ポイント | 挿入段階 | 実装形態 | 主な用途と境界 |
| --- | --- | --- | --- |
| 1. 宣言的ルールと辞書パック | ルール読込と VM 編纂時 | YAML、TOML、`vocab_lock`、コンパイル済み辞書バイナリ | 表記規則、`prh` ルール、品詞列や係り受けルール、専門語彙の追加。統合 VM 内で 1 回の走査に融合されるため追加コストが最小 |
| 2. 文法と構造パーサ拡張 | 前段 (構文解析) | 外部 `.hpeg` / `.peg` 文法、`peg-hs.wasm`、および `peg-hs ffi` アダプタ | 改造ロジバン方言、独自マークアップ記法、プレースホルダ規則の差し替え |
| 3. インスペクタプラグイン (Wasm) | 後段 (IR 受け取り後) | `wasm32-unknown-unknown` 純 Wasm ABI、および `wasm32-wasip1` / `wasm32-wasip2` | 宣言的表現に収まらない高度な照応解析、専門領域の論理整合性検証、独自統計評価 |
| 4. プロセス外フィルタ (JSONL) | 後段 (CLI 限定) | stdin から共通 IR JSONL を読み stdout へ診断 JSONL を返す実行ファイル | Haskell やスクリプト言語による検証、ローカル辞書コマンドとの UNIX パイプ連携 |
| 5. 鏡指標と可視化拡張 | 出力段 (`mirror` / `viz`) | Wasm インスペクタの拡張返却値または JSONL 後処理フィルタ | 「言語分布の鏡」の独自集計項目、カスタム可視化ビューの生成 |

## 2. Wasm プラグイン ABI と実行契約 (`Golem` と `Aleph` 準拠)

インスペクタプラグインはホストやエディタ (`Aleph`) から安全に呼び出せるよう、`Golem` のプラグイン設計 ([tett23/golem docs/adr/0052](https://github.com/tett23/golem/blob/main/docs/adr/0052-plugin-abi-version-bump-rule.md)、[0108](https://github.com/tett23/golem/blob/main/docs/adr/0108-plugin-diagnostic-codes-and-spans.md)、[0139](https://github.com/tett23/golem/blob/main/docs/adr/0139-plugin-diagnostic-code-starts-with-letter.md)、[0289](https://github.com/tett23/golem/blob/main/docs/adr/0289-bound-the-input-and-the-memory-of-the-wasmtime-host.md)) と同じ契約を採用する。

### 2 種類の Wasm ABI 形態

実行環境に応じて共通の IR と診断契約を次の 2 形態で接続する。

- **純 Wasm 線形メモリ ABI (`wasm32-unknown-unknown` 互換)**: プラグインは `panini_abi_version() -> u32`、`panini_describe() -> PtrLen`、`panini_alloc(len) -> Ptr`、および `panini_check(ir_ptr, ir_len) -> PtrLen` を export する。ブラウザや `Aleph` の Wasm エディタ環境のような WASI 非依存ホストでも共通 IR バイト列 (CBOR または JSON) を直接受け渡しできる。
- **WASI プラグイン ABI (`wasm32-wasip1` および `wasm32-wasip2`)**: CLI および `panini-lsp` 上で `wasmtime` 等から呼び出す構成であり、標準入出力または WIT コンポーネント境界で前段 IR とデータを受け取る。

### ABI バージョン管理規則

プラグインの互換性を明瞭に保つため、`Golem ADR 0052` と同じくリリース基準のバージョン管理を適用する。

- ホストが持つ `ABI_VERSION` とプラグインが返す `panini_abi_version()` が一致しない場合、読み込みを拒否する。
- すでにタグとしてリリースされた ABI に互換を壊す変更を加えるときにのみバージョンを 1 つ上げ、未リリース開発中の変更では番号を跳ばさない。

### 診断コードの名前空間と位置の検証

プラグインの誤りや悪意ある出力が本体診断や他プラグインと衝突しないよう、ホストが応答を必ず検証する。

- **診断コードの組み立て (`<plugin-name>/<code-suffix>`)**: プラグインは英小文字で始まり英小文字、数字、ハイフン (`-`) のみから成る接尾辞 (`[a-z][a-z0-9-]*`) だけを返し、ホストが設定上のプラグイン宣言名を前に付けて `glossary/unknown-term` のような診断コードを組み立てる。組み込みコード形式 `PXXYYY` を返すプラグイン出力は不正出力エラー (`P06xxx`) として拒否する。
- **範囲検証と透過アンカー保護**: プラグインが返す各診断のバイト範囲 `[start, end)` は要求時に渡した対象文書の長さ以下でなければならず、`Suggestion` (単発置換候補) は `TransparentAnchor` を跨ぐ編集を禁止する。範囲外の診断や不正な置換範囲はホスト側で棄却し、プラグイン不正出力エラーとして扱う。
- **重大度と `explain` 連携**: プラグインは `Error`、`Warning`、`Notice`、`Info` の 4 段階重大度を返せる。さらに `panini_describe` で各コードの短い説明を宣言した場合は、`panini-lint explain <plugin>/<code-suffix>` でも参照できる。

### データの添付と起動時検証

専門辞書、用語表、表記チェックリストなどの外部データをプラグインへ与える口として、ホスト管理の `data` 宣言を備える。

- プラグインは `panini_check_data` により起動時に添付データを検査でき、構文誤りや欠損がある場合は対象文書先頭 `[file, 0, 0]` へ設定不備診断を報告する。
- プラグインがデータ内容を読む経路はホストから明示的に渡された不変バイト列に限定し、ホスト上の任意ディレクトリを走査させない。

## 3. 決定性、権限、および安全性の境界

Wasm プラグインと JSONL フィルタがツールの最重要原則である決定性とホストの安全性を損なわないよう、以下の制約を課す。

- **非決定要因の遮断**: WASI プラグインのサンドボックスからは壁時計 (`clock`)、乱数 (`random`)、ネットワーク、および設定外のファイルシステムアクセスをすべて遮断し、同一の IR と添付データに対して常に同一の診断列だけを返させる。
- **リソース予算の上限**: `wasmtime` ホスト側で線形メモリ上限 (例: `memory64` 無効化と最大ページ数制限)、入力サイズ上限、および fuel または epoch による実行時間上限を設け、暴走プラグインからホストと `Aleph` を保護する。
- **本文非破壊の原則**: プラグインには原稿ファイルを直接書き換える権限を与えず、返却できるのは診断、競合解消の対象となる単発置換候補 (`Suggestion`)、統計集計値 (`mirror`)、および表示用補助情報に限る。
- **`Aleph` の権限承認およびソース固定との整合**: `Aleph ADR 0120` と連動するため、設定またはロックファイル (`panini.lock`) にプラグイン `.wasm` と添付データの SHA-256 ダイジェストと要求能力 (`ir_spans`、`ir_tokens`、`ir_syntax_tree`、`plugin_data`) を記録し、署名や内容変化時に再承認または検査エラーで検知できるようにする。
