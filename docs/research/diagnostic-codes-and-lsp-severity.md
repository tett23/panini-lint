# 診断コード (`PXXXXX`) と重大度および LSP 仕様設計

本資料は、`panini-lint` の CLI および LSP サーバ (`panini-lsp`) が返す診断コードと重大度の仕様を、Golem (`tett23/golem`) の設計と契約を踏襲して定義したものである。
参照した Golem の仕様は `docs/diagnostics.md:1-60`、`docs/adr/0061-five-digit-diagnostic-codes.md:1-45`、`modules/golem-syntax/src/Golem/Syntax/Diagnostic.hs:38-100, 127-179, 242-294`、および `modules/golem-lsp/src/Golem/Lsp/Server.hs:1065-1095` である。

## 1. 診断コードの形式と番号区分 (`P` と 5 桁の数字)

Golem は `.gm` 向けの `G` コードと `.emet` 向けの `E` コードを「英大文字 1 文字と 5 桁の数字 (`XXYYY`)」で表し、上 2 桁を診断が発生した段階やモジュール、下 3 桁を原因別の固有番号に割り当てている (`Diagnostic.hs:47-57, 91-99`、`docs/diagnostics.md:40-44`)。
`panini-lint` でもこの構造を踏襲し、組み込み診断コードは **`P` で始まり 5 桁の ASCII 数字が続く 6 文字 (`PXXYYY`)** とする。

| 上 2 桁 (`XX`) | 段階と対象領域 | 主な担当クレート |
| --- | --- | --- |
| `01` | 入力検証とマークアップ解析 (UTF-8、LF、Markdown、Golem `.gm`、プレースホルダ構文) | `panini-markup` |
| `02` | 日本語前段解析 (点予測、辞書統合、NPYLM、係り受け、照応) | `panini-ja` |
| `03` | 設定、辞書、凍結モデル、ルール DSL (`prh` と宣言ルール)、プロファイル読込 | `panini-lint`、`panini-core` |
| `04` | ロジバン前段と意味論 (動的 PEG、字句消去、PEG 構文、項構造整合性) | `panini-jbo` |
| `05` | 統一照合 VM と校正規則 (表記統一、文体、助詞、動詞活用、約物など) | `panini-core` |
| `06` | 外部拡張連携 (WASI コンポーネントと JSONL UNIX フィルタの入出力契約) | `panini-lint` |
| `07` | 記述的分析、統計的違和感、鏡レポート (NPYLM 低確率候補、文体偏り) | `panini-core` |
| `08` | 自動修正 (`--fix`) と LSP や出力契約 (競合スキップ、透過アンカー跨ぎ保留) | `panini-core`、`panini-lsp` |

番号運用は Golem の原則に従い、「1 つのコードに 1 つの原因 (`docs/adr/0061:11`)」および「一度使った番号は廃止後も他の意味へ再利用しない (`Diagnostic.hs:51`)」を適用する。
新規コードは各段階 `100` から `999` まで順に割り当てる (`P01100` から開始し、`000` から `099` は予約帯または基本契約コード向けに残す設計を選べる)。
また、WASI コンポーネントや JSONL パイプの外部拡張が独自コードを返す場合は、Golem のプラグインコード規約 (`docs/diagnostics.md:9-10`) と同じく `<拡張名>/<英小文字で始まり英小文字、数字、ハイフンのみの識別子>` の形式を認め、組み込み `PXXYYY` とは名前空間を分離する。

## 2. 4 段階の重大度と抑制規則

Golem (`Diagnostic.hs:38-45`、`docs/diagnostics.md:24`) と同じく、重大度は高い順に **`Error`**、**`Warning`**、**`Notice`** (お知らせ)、**`Info`** (情報) の 4 段階とする。

| 重大度 | 意味と性格 | CLI 終了コードへの影響 | CLI での出力と抑制 |
| --- | --- | --- | --- |
| `Error` | 構文破損、不正入力、解決不能な規約違反など修正が必須の誤り | 1 件以上で終了コード 1 | 常に出力し、抑制できない |
| `Warning` | 二重助詞や混在、修正競合保留など対処が推奨される指摘 | 既定は 0 (厳格プロファイル昇格対象は 1) | 常に出力し、`silence-notices` では消えない |
| `Notice` | 書き手が知っておくとよい記述的指摘や統計的違和感候補 | 影響しない (0) | 既定で出力。設定 `silence-notices` と `--no-notices` で抑制できる |
| `Info` | 処理系がルールに従って行った判断や鏡の補足記録 | 影響しない (0) | `--verbose` (`-v`) 指定時のみ出力。`silence-info` で抑制でき、`--no-notices` の対象外 |

一部のコードは実行プロファイル (`dev` と `prod` または厳格 CI 設定) に応じて重大度を切り替える (`adjustForProfile`: `Diagnostic.hs:248`)。
たとえば `Warning` や `Notice` として扱うルールを厳格モードでは `Error` へ昇格でき、逆に `Info` や `Notice` に抑制するプロファイル上書きも可能とする。

## 3. LSP サーバ (`panini-lsp`) における仕様と写像

`panini-lsp` が `Aleph` をはじめとするエディタへ返す LSP `Diagnostic` は、`Golem.Lsp.Server.toDiagnostic` (`Server.hs:1069-1094`) の変換規則をそのまま踏襲する。

- **LSP `DiagnosticSeverity` への写像**:
  - `Error` → `DiagnosticSeverity_Error` (`1`)
  - `Warning` → `DiagnosticSeverity_Warning` (`2`)
  - `Notice` → `DiagnosticSeverity_Information` (`3`)
  - `Info` → `DiagnosticSeverity_Hint` (`4`。LSP には `--verbose` がないため、`Hint` として問題一覧を汚さず静かに示す: `Server.hs:1065-1067`)
- **コードと `codeDescription`**: `code` フィールドには `"PXXYYY"` の文字列を入れ、組み込み `P` コードに対しては `docs/diagnostics.md#pxxyyy` を指す `codeDescription` URI を付与する (`Server.hs:1087-1089`、`docs/diagnostics.md:6-7`)。外部拡張コードには `codeDescription` を付けない。
- **`source` と位置エンコーディング**: `source` は `"panini-lint"` とする。位置 (`Range`) はクライアントの `positionEncoding` が UTF-8 に対応していれば UTF-8 ベース、未対応なら UTF-16 ベースで変換する (`README.md` と `Server.hs:1085`)。
- **`relatedInformation` とクイックフィックス**: 表記揺れの初出位置や `.emet` とマクロ由来の展開元などの関連位置は `relatedInformation` に順番どおり格納する (`Server.hs:1076-1078, 1093`)。単発置換候補および競合解消済み編集は `CodeAction` (`Quick Fix`) として返せるようにする。
- **可視化フィルタ (`publishable`)**: LSP では `manifest` やプロジェクト設定の `silence-notices` と `silence-info` を適用した結果を発行する (`Workspace.hs:369, 409`)。

## 4. 決定的な整列と `explain` および検証契約

診断出力の決定性を保つため、最終出力の直前に Golem の `finishDiagnostics` および `sortDiagnostics` (`Diagnostic.hs:242-294`) と同等の処理順序と全順序比較キーを必須とする。

1. **パイプライン適用順**: `settleDiagnostic` (関連位置の解決) → `adjustForProfile` (プロファイル適用) → `silenceNotices` → `silenceInfo` → (CLI 非 `--verbose` 時は `dropInfo`) → `sortDiagnostics`。
2. **決定的な整列キー**: 重大度層 (`Error` と `Warning` を層 `0`、`Notice` を層 `1`、`Info` を層 `2`) を第一キーとし、同一層内では `Error` と `Warning` を分けずに `diagCode`、ファイル、開始オフセット、終了オフセット、メッセージ、その他付帯情報の辞書順で整列する。
3. **`docs/diagnostics.md` と `explain` の整合検証**: すべての使用中 `P` コードを `docs/diagnostics.md` に節 (`## PXXYYY`) として記載し、CLI の `panini explain <CODE>` で参照できるようにするとともに、ソース内の全コード定義と `docs/diagnostics.md` の重大度および状態の一致を自動テストで強制する (`docs/diagnostics.md:30-36`)。

## 5. エラーおよび診断メッセージの構成要素

[provisional-specification.md](provisional-specification.md#L23) の仮仕様における原則に従い、組み込み処理、CLI の設定エラー、プラグイン実行失敗、および通常の校正診断を含むすべてのメッセージは、次の 3 要素を欠かさず提示する。

- **起きたこと**: どの処理または検査で何が発生したかを、位置と対象を添えて明示する。
- **原因**: その結果を引き起こした具体的な要因 (構文誤り、循環、署名不一致、該当規則など) を示す。
- **対処方法**: 設定ファイルの修整例、フラグの切り替え、単発置換候補 (`Suggestion`) など、利用者が取るべき次の手順を示す (`panini explain` の解説にも必ず含める)。
