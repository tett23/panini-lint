# panini-lint 仮ロードマップ (v1 実用目標)

本資料は、正式な仕様と `docs/roadmap.md` および個別 ADR を起こす前の叩き台として、`panini-lint` を v1 で実用できる水準へ導くための仮ロードマップをまとめたものである。
現在の確定要件は [docs/specifications.md](../specifications.md) に、仮仕様の全体像は [provisional-specification.md](provisional-specification.md) にある。
本仮ロードマップでは未実装の機能だけを扱い、正式版 `docs/roadmap.md` へ移行した後は各項目を着手時に ADR 化し、実装と仕様反映を終えた時点で項目を削除して運用する。

## リリースの予定

最初の実用版となる v1.0.0 を目標に、基盤と各解析層を段階的な内部マイルストーン (v0.1.0 以降) として積み上げる。
この予定は現時点の計画であり、各段階の ADR と性能および精度の評価結果に応じて変わりうる。

- **v0.x (内部検証と基盤構築)**: ワークスペース、`no_std` 境界、決定性と予算検証のテスト基盤、日本語とロジバンの前段、および統一照合 VM を順に構築する。
- **v1.0.0 (実用初版)**: PlainText、Markdown、および Golem `.gm` に対し、日本語とロジバンの決定的解析、記述的ルール群、「言語分布の鏡」、導入観察フロー (`init --observe`)、サイドカー抑制、および高速なキャッシュ付き CLI を備えた実運用可能なリリースとする。

## v1.0.0

各項目は、依存関係に従って上から順に設計 ADR と実装を進められるよう並べている。

### 基盤と品質保証

- **ワークスペースと `no_std` 境界の構築**: Cargo ワークスペース (`panini-core`、`panini-markup`、`panini-ja`、`panini-jbo`、`panini-trainer`、`panini-lint`) と、[docs/specifications.md](../specifications.md#L17-L33) が定める Tier 1 ターゲット向けのビルドとテスト CI を整える。後続のすべての実装がこのクレート境界とビルド制約を前提とするため、最初に確定する。
- **決定性検証と性能予算のテスト基盤**: 同一入力と凍結モデルに対してホスト環境や並列数によらず出力が完全一致する決定性テストと、`docs/budgets.md` に基づく解析速度とメモリ使用量の予算検査を用意する。各機能を追加する前に基準値を固定し、退行を早期に検知するためである。

### 中間表現と文書構造解析 (`panini-core` と `panini-markup`)

- **共通中間表現 (IR) と遅延位置変換**: UTF-8 バイトオフセット `[start, end)` を基準とした構造スパン、文境界、トークン、構文木ノードの配列ベース表現と JSONL スキーマ、および行開始オフセット表からの遅延 `loc` 変換を実装する ([provisional-specification.md](provisional-specification.md#L63-L86))。前段と後段のデータ契約となるため、パーサより先に確定する。
- **PlainText と Markdown パーサおよび会話スパン抽出**: PlainText、CommonMark、GFM、および Frontmatter を解析し、コード領域や引用を分離しつつ日本語の会話括弧 (`「…」` と `『…』`) と話者やレジスター属性を構造スパンとして抽出する。インラインコード等の非テキスト要素には単調増加 ID を持つプレースホルダと元バイト位置の対応表を持たせる ([proofreading-tools-architecture-survey.md](proofreading-tools-architecture-survey.md#L81-L86))。
- **Golem `.gm` パーサとスパン写像**: `@manifest paragraph-separator` (`line` と `blank-line`)、`SoftBreak` と `HardBreak`、`[ruby 読み: 親文字]` の親文字と読みの分離、`[note]` と `@note` の独立抽出、`[= 式]` と `%%...%%` と `[hide]` の除外、`##N##` と `[cite]` のプレースホルダ化、`@lang` と `[lang]` の言語属性継承、およびエスケープ展開後の UTF-8 バイト位置逆写像を実装する ([golem-gm-format.md](golem-gm-format.md#L38-L89))。先行する `panini-markup` の共通スパン基盤の上に構築する。

### 日本語前段とモデル学習基盤 (`panini-ja` と `panini-trainer`)

- **点予測トークナイザと辞書統合の推論器**: [tokenizer-reimplementation-strategy.md](tokenizer-reimplementation-strategy.md) の方針に従い、`no_std` と整数演算で決定的に動作する点予測単語分割と品詞細分類、活用、原形、読み付与エンジンを再実装する。v1 の日本語ルールが品詞と活用を必要とするため、まず標準辞書制約と点予測器を確立する。
- **NPYLM 推論器と凍結モデル形式**: NPYLM と階層 Pitman-Yor 言語モデルの Viterbi 1-best 整数推論器、タイブレーク全順序、およびモデルと辞書のハッシュ検証付きバイナリ読込を `panini-ja` に実装する ([determinism-in-statistical-tokenizer.md](determinism-in-statistical-tokenizer.md))。未知語と造語の分割および文脈確率の評価を担う。
- **オフライン学習と語彙ロック生成 (`panini-trainer`)**: `std` クレートとしてコーパスからの固定シード NPYLM 学習、点予測重みビルド、および造語や表記揺れ候補を固定する語彙ロック生成を実装する。作品固有の語彙適応を推論時の決定性を保ったまま利用できるようにする。

### ロジバンおよび改造ロジバン前段 (`panini-jbo`)

- **動的 PEG インタプリタと字句前処理**: `camxes.peg` 系ベース文法と利用者が与える改造 PEG 文法を実行時に解釈する動的 PEG インタプリタ、`zoi` デリミタ用のスタック注釈、および `SI`、`SA`、`SU` の前処理消去モードを実装する ([provisional-specification.md](provisional-specification.md#L114-L120))。
- **省略終止語フラグ付き構文木抽出**: `cu`、`vau`、`boi` などの省略された終止語を `elided: bool` フラグ付きの構文木ノードとして共通 IR へ出力する ([構文木ノード列](provisional-specification.md#L79)、[省略終止語の保持](provisional-specification.md#L119))。構文エラーの検知だけでなく省略傾向の可視化を可能にする。

### 後段統一照合 VM と実用ルール群 (`panini-core`)

- **統一パターン照合 VM とスコープ制御**: 表層と正規表現、トークン列 (表層、品詞、活用、原形、ウィンドウ、境界障壁、指摘対象 `Target` の限定)、およびロジバン構文木セレクタを単一走査に近い形で評価する VM と、領域 (`prose`、`dialogue`、`quote` 等) や属性に応じたプロファイル継承を実装する ([proofreading-tools-architecture-survey.md](proofreading-tools-architecture-survey.md#L100-L103))。
- **`prh` 互換ルール読込と自己テスト機能**: YAML 等の宣言的ルール (`expected`、`pattern` と `patterns`、`$1`、半角全角展開、単語境界、`specs` 自己テスト) を読み込み統一 VM へコンパイルする機能を実装する。既存の表記辞書資産をそのまま取り込めるようにする。
- **v1 実用記述ルールセットの整備**: ゼロ誤検知の最小コア (不正制御文字、括弧対応崩れ、ロジバン構文エラー) を既定としつつ、利用者が有効化できる実用日本語ルール群 (二重助詞、ら抜き、さ入れ、助数詞と補助動詞、冗長表現、常体と敬体混在、文長、約物など) を宣言的定義として整備する ([japanese-rule-ecosystem-and-descriptive-design.md](japanese-rule-ecosystem-and-descriptive-design.md))。
- **「言語分布の鏡」と統計的違和感レポート**: 常体と敬体の比率、漢字率、ら抜き出現率、ロジバンの終止語省略率を善悪判定なしで集計出力し、凍結 NPYLM に基づく低確率表現を参考情報として提示する機能を実装する ([provisional-specification.md](provisional-specification.md#L132-L138))。

### CLI と実運用機能 (`panini-lint`)

- **初期導入ワークフロー (`init --observe`)**: 手元の原稿を観察して文体分布と表記揺れ候補の要約を提示し、利用者が選んだ最小限の規則だけを含む設定ファイルを生成する導入コマンドを実装する ([provisional-specification.md](provisional-specification.md#L158-L162))。
- **サイドカー抑制と内容ハッシュキャッシュ**: 原稿を汚さず文脈ハッシュと理由で指摘を抑制するサイドカー管理、入力バイト列と設定とモデルの結合ハッシュによるスキップキャッシュ、および決定的な順序で結果を整列する並列実行を実装する ([サイドカー抑制](provisional-specification.md#L152)、[キャッシュと並列処理](provisional-specification.md#L164-L168))。
- **出力整形と JSONL パイプ (`--emit-ir`)**: 遅延 `loc` 計算に基づく人間向け診断出力、JSONL 診断出力、および UNIX パイプで外部フィルタと IR をやり取りする入出力を実装し、実プロジェクトの CI へ組み込める状態で v1.0.0 とする ([IR 設計原則](provisional-specification.md#L69-L70)、[JSONL フィルタ連鎖](provisional-specification.md#L145))。

## v2 以降に回した事項

v1.0.0 を実用的な速度と複雑さで完成させるため、次の機能は v2 以降へ先送りする。

- **WASI コンポーネント拡張 (`wasm32-wasip1` と `wasm32-wasip2`)**: 外部の任意ロジックをサンドボックスプラグインとして読み込む機能は、v1 の統一照合 VM と JSONL パイプの運用実績を踏まえて v2 以降に導入する。
- **LSP サーバ (`panini-lsp`) と増分編集キャッシュ**: エディタ上での逐次差分解析は、v1 の CLI とファイルキャッシュが安定した後に追加する。
- **自動修正の競合解消エンジン (`--fix`)**: ルール間の編集範囲競合を解決しながら自動で原稿を書き換える機構は、破壊的変更の安全策を別 ADR で詰めてから v2 以降で扱う。
- **係り受け解析と照応解析およびロジバン意味論検査**: 日本語の主語と述語のねじれ検査やロジバンの `sumti` 項構造検査は、v1 の形態素、品詞、構文木基盤が固まった後に拡張する。
- **Golem `.emet` 展開連携**: v1 の `.gm` 対応は純 Rust パーサによる静的構文解析に絞り、`golem inspect` 出力を経由した `.emet` 関数やプラグイン結果の取り込みは必要に応じて後から検討する。

## 未決事項

v1.0.0 の各段階の ADR を起こす前に決定すべき主な未決事項は次のとおりである。

- **日本語標準辞書の選定**: 点予測器と併用する辞書の配布ライセンス、語彙網羅性、品詞体系 (`IPADIC` 系か `UniDic` 系か)、および `no_std` バイナリサイズの最適な組合せを決める。
- **単発置換候補 (`--fix` 最小版) の v1 採否**: 競合解決なしの機械的表記置換だけを v1 に含めるか、外部ツールへの差分出力のみにとどめるかを決める。
- **`.gm` 単体検査時のプロジェクト設定解決**: `@manifest` が無い `.gm` ファイルに対して上位の `manifest.toml` や `style.toml` を自動探索するかどうかを決める ([golem-gm-format.md](golem-gm-format.md#L96))。
- **非リテラル要素プレースホルダの品詞設計**: `[= 式]`、`##N##`、`[cite]`、およびインラインコードに対して、助詞や文脈規則が破綻しない品詞と素性の割当規則を決める ([golem-gm-format.md](golem-gm-format.md#L97))。
