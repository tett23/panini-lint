# panini-lint 仮ロードマップ (v1 Aleph 実用目標)

本資料は、正式な仕様と `docs/roadmap.md` および個別 ADR を起こす前の叩き台として、執筆統合環境 `Aleph` (`tett23/aleph`) 上で `panini-lint` を実用できる水準へ導くための仮ロードマップをまとめたものである。
現在の確定要件は [docs/specifications.md](../specifications.md) に、仮仕様の全体像は [provisional-specification.md](provisional-specification.md) に、辞書選定とプレースホルダ設計の詳細は [dictionary-and-placeholder-pos-design.md](dictionary-and-placeholder-pos-design.md) にある。
本仮ロードマップでは未実装の機能だけを扱い、旧検討で v2 以降に置いていた機能も含めて v1.0.0 の対象へ統合した。

## リリースの予定

最初の実用版となる v1.0.0 を目標に、基盤と各解析層を段階的な内部マイルストーン (v0.1.0 以降) として積み上げ、`Aleph` での執筆と校正の実運用を満たした段階で v1.0.0 をリリースする。
この予定は現時点の計画であり、各段階の ADR と性能および精度の評価結果に応じて変わりうる。

- **v0.x (内部検証と基盤構築)**: ワークスペース、`no_std` 境界、決定性と予算検証のテスト基盤、`peg-hs` 連携境界、日本語、英語、中国語、韓国語、および `zantufa` 風ロジバンの前段、係り受けと意味論解析、統一照合 VM、ならびに構造可視化整形器を順に構築する。
- **v1.0.0 (`Aleph` 実用初版)**: PlainText、Markdown (Wikilink と URL 除外を含む)、および Golem `.gm` と `.emet` 連携に対し、日本語、英語、中国語、韓国語、および `zantufa` 風ロジバンの決定的解析 (`peg-hs` 併用)、ライセンス適合辞書とユーザー辞書指定、学習モデルの決定的キャッシュ、自分の文章と他人の文章の切替、文章構造の可視化 (`viz` と LSP 視覚支援)、LSP サーバ、WASI 拡張、単発置換候補と `--fix` 競合解消、および「言語分布の鏡」を備えた実運用可能なリリースとする。

## v1.0.0

各項目は、依存関係に従って上から順に設計 ADR と実装を進められるよう並べている。

### 基盤と品質保証

- **ワークスペースと `no_std` 境界の構築**: Cargo ワークスペース (`panini-core`、`panini-markup`、`panini-ja`、`panini-jbo`、`panini-trainer`、`panini-lint`) と、[docs/specifications.md](../specifications.md#L17-L33) が定める Tier 1 ターゲット向けのビルドとテスト CI を整える。後続のすべての実装がこのクレート境界とビルド制約を前提とするため、最初に確定する。
- **決定性検証と性能予算のテスト基盤**: 同一入力と凍結モデルに対してホスト環境や並列数によらず出力が完全一致する決定性テストと、`docs/budgets.md` に基づく解析速度とメモリ使用量の予算検査を用意する。各機能を追加する前に基準値を固定し、退行を早期に検知するためである。

### 中間表現と文書構造解析 (`panini-core` と `panini-markup`)

- **共通中間表現 (IR) と遅延位置変換**: UTF-8 バイトオフセット `[start, end)` を基準とした構造スパン、文境界、トークン、構文木ノードの配列ベース表現と JSONL スキーマ、および行開始オフセット表からの遅延 `loc` 変換をパーサより先に確定して実装する ([provisional-specification.md](provisional-specification.md#L67-L90))。
- **PlainText と Markdown パーサおよび会話スパン抽出**: `peg-hs` (`peg-hs ffi` と `peg-hs.wasm`) の CST アダプタまたは純 Rust パーサにより PlainText、CommonMark、GFM、Frontmatter、Wikilink (`[[target|alias]]`)、および裸 URL を解析し、コード領域や引用やリンク先を分離しつつ日本語の会話括弧 (`「…」` と `『…』`) と話者やレジスター属性を構造スパンとして抽出する ([Aleph の Markdown と URL 除外方針](dictionary-and-placeholder-pos-design.md#L7-L11)、[peg-hs 統合方針](multilingual-peghs-and-corpus-isolation.md#L7-L16))。
- **非リテラル要素プレースホルダの品詞と透過アンカー設計**: Markdown と `.gm` の双方に現れるインラインコード、数式や `[= 式]`、`##N##`、`[cite]`、裸 URL、`[hide]`、および `[index]` や注呼び出し (`[note]`, `[^1]`) に対し、7 分類の品詞アンカー規則、ハード境界制約、文脈依存の引用判定、単調 ID 付与、ゼロ幅透過位置写像、および NPYLM 保護規則を実装する ([dictionary-and-placeholder-pos-design.md](dictionary-and-placeholder-pos-design.md#L47-L76))。
- **Golem `.gm` パーサと `.emet` 展開連携**: `peg-hs` 活用を含む構文解析の上に、`@manifest paragraph-separator` (`line` と `blank-line`)、`SoftBreak` と `HardBreak`、`[ruby 読み: 親文字]` の親文字と読みの分離、`[note]` と `@note` の独立抽出、`@lang` と `[lang]` の言語属性継承、`style.toml` 縦組み (`writing-mode`) 連携、UTF-8 バイト位置逆写像、ならびに `.emet` 関数やプラグイン展開後の構造を取り込む連携経路を `panini-markup` に実装する ([golem-gm-format.md](golem-gm-format.md#L38-L89)、[peg-hs 統合方針](multilingual-peghs-and-corpus-isolation.md#L7-L16))。

### 日本語前段とモデル学習基盤 (`panini-ja` と `panini-trainer`)

- **点予測トークナイザとライセンス適合辞書およびユーザー辞書**: [tokenizer-reimplementation-strategy.md](tokenizer-reimplementation-strategy.md) の方針に従い、`no_std` と整数演算で決定的に動作する点予測単語分割と品詞細分類、活用、原形、読み付与エンジンを再実装する。既定の標準辞書候補は `SudachiDict-small` (Apache-2.0) または `UniDic` (Modified BSD 選択) とし、これに加えてユーザーが独自のコンパイル済みシステム辞書 (`--dict`) や追加ユーザー辞書層を階層指定できる機構を実装する ([dictionary-and-placeholder-pos-design.md](dictionary-and-placeholder-pos-design.md#L15-L36))。
- **NPYLM 推論器と凍結モデル形式**: NPYLM と階層 Pitman-Yor 言語モデルの Viterbi 1-best 整数推論器、タイブレーク全順序、プレースホルダ用のハード境界と擬似シンボル評価、およびモデルと全辞書層のハッシュ検証付きバイナリ読込を `panini-ja` に実装する ([determinism-in-statistical-tokenizer.md](determinism-in-statistical-tokenizer.md))。
- **オフライン学習、決定的キャッシュ、および語彙ロック生成 (`panini-trainer`)**: `std` クレートとしてコーパスからの固定シード NPYLM 学習、各種システム辞書 CSV からのバイナリビルド、造語や表記揺れ候補を固定する語彙ロック生成、ならびに学習コーパス、辞書、設定、およびシードの結合 SHA-256 をキーにモデルを `.panini/cache/models/` 等へ保存して未変更時の再学習を省くキャッシュ機構を実装する ([multilingual-peghs-and-corpus-isolation.md](multilingual-peghs-and-corpus-isolation.md#L43-L61))。
- **日本語係り受け解析と照応解析**: `Aleph` (`docs/roadmap.md`) が求める主語と述語のねじれ、修飾距離、および代名詞や主題の照応不整合を検出できるよう、確定した文節および品詞列の上に決定的な日本語係り受け解析器と簡易照応追跡層を構築する。

### 英語、中国語、および韓国語前段と多言語辞書 (`panini-en`、`panini-zh`、`panini-ko`)

- **英語前段 (`panini-en`) と冠詞プレースホルダ素性**: `Automattic/harper` と `Vale` の手法を参考に、縮約形対応トークナイザ、FST 編集距離辞書、および決定的な Brill 規則ベース品詞タガーを `no_std + alloc` で実装し、非リテラル要素のプレースホルダへ単数、複数、および母音始まりの `a` と `an` 判定素性を付与する ([multilingual-peghs-and-corpus-isolation.md](multilingual-peghs-and-corpus-isolation.md#L23-L27))。
- **中国語前段 (`panini-zh`) と許容ライセンス辞書**: 日本語前段と点予測および NPYLM 分割基盤を共有して簡体字と繁体字の混在、地域差約物、量詞接続を解析する実装を構築し、MIT 等の許容的ライセンス辞書を既定候補としつつ `CC-CEDICT` 等のユーザー指定辞書読込に対応する ([multilingual-peghs-and-corpus-isolation.md](multilingual-peghs-and-corpus-isolation.md#L29-L34))。
- **韓国語前段 (`panini-ko`) とパッチム判定**: Unicode ハングル音節の決定的分解と `Apache-2.0` の `mecab-ko-dic` 等を組み合わせ、分かち書きとパッチム有無 (`은` と `는` 等) に依存する助詞異形態検査およびプレースホルダの `has_batchim` 判定を実装する ([multilingual-peghs-and-corpus-isolation.md](multilingual-peghs-and-corpus-isolation.md#L36-L41))。

### ロジバンおよび改造ロジバン前段 (`panini-jbo`)

- **`peg-hs` 連携、`zantufa` 風プロファイル、および字句前処理**: `tett23/peg-hs` (`peg-hs ffi` 静的ライブラリおよび `peg-hs.wasm`) 連携または `camxes.peg` 系動的 PEG インタプリタ上に、`zantufa` の整理方針 (`CMEVLA`->`BRIVLA` と `LA`->`LE` 統合、`selma'o` 整理、対称的接続規則) をクリーンルーム再構成した同梱プロファイルと外部 `--grammar <path>` (`GPL-2.0` 原版文法含む) 読込、`zoi` デリミタ注釈、ならびに `SI`、`SA`、`SU` の字句前処理消去モードを実装する ([provisional-specification.md](provisional-specification.md#L127-L135)、[zantufa 設計](zantufa-parser-and-structure-visualization.md#L6-L25)、[peg-hs 統合方針](multilingual-peghs-and-corpus-isolation.md#L7-L16))。
- **省略終止語フラグ付き構文木抽出と意味論検査**: `cu`、`vau`、`boi` などの省略された終止語を `elided: bool` フラグ付きの構文木ノードとして共通 IR へ出力したうえで ([構文木ノード列](provisional-specification.md#L83)、[省略終止語の保持](provisional-specification.md#L134))、述語 (`bridi`) の項構造 (`sumti` プレース数や不整合) を検証するロジバン意味論検査層を実装する。

### 後段統一照合 VM と実用ルールおよび自動修正 (`panini-core`)

- **統一パターン照合 VM とスコープ制御**: 表層と正規表現、トークン列 (表層、品詞、活用、原形、ウィンドウ、境界障壁、指摘対象 `Target` の限定)、係り受けエッジ、およびロジバン構文木セレクタを評価する VM と、領域 (`prose`、`dialogue`、`quote` 等)、属性、および組版方向 (`vertical` 時の全角英数字除外等) に応じたプロファイル継承を実装する ([proofreading-tools-architecture-survey.md](proofreading-tools-architecture-survey.md#L100-L103))。
- **単発置換候補と自動修正の競合解消エンジン (`--fix`)**: 採択済みの単発置換候補 (`Suggestion`) を全該当ルールから生成し、編集範囲の重複および透過アンカー (`[index]` 等) の跨ぎ衝突を優先順位規則で決定的に解消する自動修正適用エンジンを実装する ([dictionary-and-placeholder-pos-design.md](dictionary-and-placeholder-pos-design.md#L38-L45))。
- **`prh` 互換ルール読込と自己テスト機能**: YAML 等の宣言的ルール (`expected`、`pattern` と `patterns`、`$1`、半角全角展開、単語境界、`specs` 自己テスト) を読み込み統一 VM へコンパイルする機能を実装する。既存の表記辞書資産をそのまま取り込めるようにする。
- **v1 実用記述ルールセットの整備**: ゼロ誤検知の最小コア (不正制御文字、括弧対応崩れ、ロジバン構文エラー) を既定としつつ、利用者が有効化できる実用日本語ルール群 (二重助詞、一覧に頼らないら抜き、さ入れ、係り受けねじれ、敬語や受け身多用、助数詞と補助動詞、冗長表現、常体と敬体混在、文長、約物など) を宣言的定義として整備する ([japanese-rule-ecosystem-and-descriptive-design.md](japanese-rule-ecosystem-and-descriptive-design.md))。
- **「言語分布の鏡」と統計的違和感レポート**: 常体と敬体の比率、漢字率、ら抜き出現率、ロジバンの終止語省略率を善悪判定なしで集計出力し、凍結 NPYLM に基づく低確率表現を参考情報として提示する機能を実装する ([provisional-specification.md](provisional-specification.md#L148-L154))。
- **文章構造の可視化 (`panini-lint viz` と LSP 視覚支援)**: 共通 IR を再解析なしで整形し、ロジバン向けの `gau melbi` 4 層括弧表示 (`--show-selmaho`、`--show-bripau`、`--hide-elided`/`--show-elided`) と `bridi` 項スロット表、自然言語や `.gm` や Markdown 向けのアウトラインと会話スパン (`--viz spans`) や係り受け木 (`--viz deps` / `--format mermaid` / JSON)、ならびに `panini-lsp` の `documentSymbol`、`inlayHint`、`semanticTokens` を実装する ([provisional-specification.md](provisional-specification.md#L156-L162)、[可視化設計](zantufa-parser-and-structure-visualization.md#L26-L69))。

### CLI、LSP、および WASI 拡張 (`panini-lint` と `panini-lsp`)

- **LSP サーバ (`panini-lsp`) と増分編集キャッシュ**: `Aleph` をはじめとするエディタと直接統合するため、Golem 準拠の `PXXYYY` 診断コードと 4 段階重大度 (`Error`/`Warning`/`Notice`/`Info` から LSP `1..4` への写像)、`codeDescription` と `relatedInformation`、UTF-8 と UTF-16 双方の位置単位、単発および競合解消済みコードアクション (`Quick Fix`)、構造可視化用の `documentSymbol` / `inlayHint` / `semanticTokens`、ならびに段落単位の増分再解析キャッシュを備えた LSP サーバを実装する ([diagnostic-codes-and-lsp-severity.md](diagnostic-codes-and-lsp-severity.md))。
- **Wasm と WASI プラグイン実行ホストおよび ABI (`wasm32-unknown-unknown` / `wasm32-wasip1` / `wasm32-wasip2`)**: `Aleph` の Wasm プラグイン基盤や外部カスタム検査と連携できるよう、`panini_abi_version` と線形メモリ ABI ならびに WASI 実行ホストを実装し、決定性遮断 (時計、乱数、ネット禁止)、メモリと fuel 上限、`data` 添付検証 (`panini_check_data`)、`<plugin>/<code-suffix>` 診断名前空間、および範囲検証を備える ([provisional-specification.md](provisional-specification.md#L164-L173)、[プラグイン設計](plugin-interface-design.md#L18-L58))。
- **初期導入ワークフロー (`init --observe`)**: 手元の原稿を観察して文体分布と表記揺れ候補の要約を提示し、利用者が選んだ最小限の規則だけを含む設定ファイルを生成する導入コマンドを実装する ([provisional-specification.md](provisional-specification.md#L190-L194))。
- **サイドカー抑制、学習モデルキャッシュ、および著者プロファイル分離**: 原稿を汚さないサイドカー抑制、入力と設定とモデルの結合ハッシュによる解析キャッシュ、検査実行時の学習非更新保証、`--profile self | neutral | <author-id>` による自分の文章と他人の文章の切り替え、引用スパンからの自動隔離、および決定的順序整列を伴う並列実行を実装する ([サイドカー抑制](provisional-specification.md#L178)、[キャッシュとプロファイル分離](provisional-specification.md#L196-L203)、[設計詳細](multilingual-peghs-and-corpus-isolation.md#L43-L61))。
- **出力整形、診断解説 (`explain`)、および JSONL パイプ (`--emit-ir`)**: Golem 準拠の決定的な診断整列 (`sortDiagnostics`) と抑制 (`--no-notices`、`silence-notices`、`silence-info`、`--verbose`)、遅延 `loc` 計算に基づく人間向けと JSONL 診断出力、`docs/diagnostics.md` と連動する `explain` コマンド、および UNIX パイプで外部フィルタと IR をやり取りする入出力を実装し、`Aleph` での実運用へ投入できる状態で v1.0.0 とする ([IR 設計原則](provisional-specification.md#L73-L74)、[JSONL フィルタ連鎖](provisional-specification.md#L171)、[診断コード仕様](diagnostic-codes-and-lsp-severity.md))。

## 未決事項

v1.0.0 の各段階の ADR を起こす前に確定すべき残りの未決事項は次のとおりである。

- **既定同梱システム辞書の最終選定**: `SudachiDict-small` (Apache-2.0) と `UniDic` (Modified BSD 選択) のどちらを既定バイナリ同梱辞書とするか、サイズ、品詞互換性、および表記揺れ正規化精度のベンチマークで最終決定する ([dictionary-and-placeholder-pos-design.md](dictionary-and-placeholder-pos-design.md#L15-L26))。
- **`peg-hs` と `wasm32-unknown-unknown` および WASI の統合境界**: ネイティブ CLI/LSP の `peg-hs ffi` 静的リンクと Wasm 向け `peg-hs.wasm` または純 Rust パーサの運用切替境界、ならびに CBOR CST から共通 IR への変換仕様を ADR で確定する ([multilingual-peghs-and-corpus-isolation.md](multilingual-peghs-and-corpus-isolation.md#L7-L16))。
- **英中韓の既定辞書候補とプレースホルダ素性**: `panini-zh` の許容ライセンス既定辞書比較、`panini-ko` の `mecab-ko-dic` 収録範囲とパッチム判定規則、および `panini-en` の冠詞と数一致素性の対象プレースホルダを検証する ([multilingual-peghs-and-corpus-isolation.md](multilingual-peghs-and-corpus-isolation.md#L18-L41))。
- **`.gm` 単体検査時のプロジェクト設定解決**: `@manifest` が無い `.gm` ファイルに対して上位の `manifest.toml` や `style.toml` を自動探索するかどうかを決める ([golem-gm-format.md](golem-gm-format.md#L96))。
- **ロジバン既定文法プロファイル (`zantufa` 互換 vs 標準 `CLL`) と可視化既定形式**: 無指定時の既定文法を `zantufa` 風プロファイルと `CLL` 互換のどちらにするか、および `panini-lint viz` の無指定時出力形式と `InlayHint` の表示密度を ADR で決める ([zantufa-parser-and-structure-visualization.md](zantufa-parser-and-structure-visualization.md))。
- **`--fix` 競合解消の優先順位表と透過アンカー分割規則**: 重複編集の優先度規則と、内部に `[index]` 等の透過アンカーを含むスパンに対する分割置換の許可条件を ADR で厳密化する。
