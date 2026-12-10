# panini-lint 仮仕様

本資料は、これまでの検討 ([docs/idea.md](../idea.md))、設計要件 ([docs/specifications.md](../specifications.md#L7-L33))、および各種技術調査を踏まえてまとめた `panini-lint` の仮仕様である。
本書の内容は ADR 採択前の叩き台であり、確定した仕様は今後の ADR 採択にあわせて [docs/specifications.md](../specifications.md) へ記録する。

## 1. プロダクト原則と対象範囲

`panini-lint` は、日本語、英語、中国語、韓国語などの自然言語と、ロジバンおよびその改造版などの人工言語を対象とする、高速かつ記述的な校正ツールである。
設計全体は、プロダクト哲学に基づく 4 つの原則と、システム設計上の 6 つの要件に従う。

### 哲学と運用の原則

- **言語使用の尊重**: ソフトウェアが人間の言語使用を縛らず、一般規範の強制を既定動作にしない ([japanese-rule-ecosystem-and-descriptive-design.md](japanese-rule-ecosystem-and-descriptive-design.md#L34-L55))。
- **話者起点の規範**: 言葉のルールは話者や作品コーパスの実使用から立ち上げ、ツールは分布の可視化や自己一貫性の確認を助ける。
- **文脈ごとの柔軟な指摘**: 地の文、会話文、引用、話者、章などの文脈に応じて、指摘の有無や重大度、適用する文法を切り替える。
- **小さい初期ルール**: 使いはじめはゼロ誤検知の最小コアまたは観察のみにとどめ、利用者が納得した規則と語彙だけを段階的に育てる。

### 技術要件と制約

- **決定性の最優先**: 同一の入力テキスト、同一の保存済みモデル、同一の辞書、および同一の設定に対し、実行 OS、CPU アーキテクチャ、並列数によらず常に同一の解析結果と診断結果を返す ([docs/specifications.md](../specifications.md#L11-L15))。
- **Rust と `no_std` + `alloc` 方針**: 実装言語は Rust とし、コアおよび解析クレートは `no_std` と `alloc` のみで動作させ、CLI クレートのみ `std` を用いる ([docs/specifications.md](../specifications.md#L17-L21))。
- **第一級ターゲット**: `x86_64-unknown-linux-gnu`、`x86_64-unknown-linux-musl`、`aarch64-unknown-linux-gnu`、`aarch64-apple-darwin`、`wasm32-unknown-unknown`、`wasm32-wasip1`、`wasm32-wasip2` を第一級ターゲットとする ([docs/specifications.md](../specifications.md#L23-L33))。
- **エラーおよび診断メッセージの原則**: 出力されるすべてのエラーおよび診断には、利用者が即座に行動できるよう「起きたこと」「原因」「対処方法」の 3 要素を含める ([diagnostic-codes-and-lsp-severity.md](diagnostic-codes-and-lsp-severity.md#L62-L68))。
- **解析と検査の分離**: 前段が文書ごとに 1 回だけ解析して共通の中間表現を生成し、後段の全検査器がそれを共有することで、textlint でボトルネックとなった重複解析を排除する ([textlint-architecture-and-bottlenecks.md](textlint-architecture-and-bottlenecks.md#L217-L228))。
- **パーサの `peg-hs` 活用と中核アルゴリズムの再実装**: 構文パーサ (Golem `.gm`、`CommonMark`、およびロジバン系文法) は `tett23/peg-hs` (`peg-hs ffi` と `peg-hs.wasm`) を優先的に活用する ([multilingual-peghs-and-corpus-isolation.md](multilingual-peghs-and-corpus-isolation.md#L7-L16))。一方で統計トークナイザーや統一照合エンジンなどの言語処理中核は、管理下と決定性を守るため論文と既存実装を基に最小限の機能へ絞って Rust (`no_std + alloc`) で再実装する ([tokenizer-reimplementation-strategy.md](tokenizer-reimplementation-strategy.md#L37-L52))。

### 対象フォーマットと対象言語

入力フォーマットはプレーンテキスト、Markdown (CommonMark、GFM、Frontmatter、Wikilink)、および Golem の原稿形式 `.gm` ([golem-gm-format.md](golem-gm-format.md) 参照) とする。
自然言語は日本語 (`ja`) に加え、英語 (`en`)、中国語 (`zh`)、韓国語 (`ko`) を対象とし、人工言語は標準ロジバンおよび利用者が PEG (`.hpeg` または `.peg`) 文法ファイルで定義する改造版ロジバンを対象とする。

## 2. システム全体構成とクレート境界

システムは前段 (Frontend)、中間表現 (IR)、後段 (Backend)、および CLI 制御層で構成する。

```mermaid
flowchart TD
    IN["入力テキスト (PlainText, Markdown, Golem .gm)"] --> S1["文書構造と文脈スパン抽出 (peg-hs / 純Rust)"]
    S1 --> S2{"言語判定 / 指定"}
    S2 -- "日本語 / 中国語 (ja, zh)" --> CJK["panini-ja / panini-zh: 点予測, NPYLM, 辞書 (1回解析)"]
    S2 -- "韓国語 (ko)" --> KO["panini-ko: 音節分解, 辞書, 助詞接続"]
    S2 -- "英語 (en)" --> EN["panini-en: FST辞書, Brill POS, 文法前段"]
    S2 -- "ロジバン (jbo)" --> JBO["panini-jbo: peg-hs / zantufa風整理, 構文と項検査"]
    CJK --> IR["共通中間表現 (オフセット + トークン + スパン + 構文木)"]
    KO --> IR
    EN --> IR
    JBO --> IR
    IR --> B1["宣言ルール統合VM (表層, prh, 品詞, 構文)"]
    IR --> B2["記述的分析 (言語分布の鏡, 統計違和感)"]
    IR --> B3["外部拡張 (Wasm ABI / WASI / JSONLパイプ)"]
    B1 --> SC["文脈スコープ適用, 著者切替, サイドカー抑制"]
    B2 --> SC
    B3 --> SC
    SC --> OUT["診断結果 / 分布レポート / 構造可視化 (viz, LSP)"]
```

各クレートの責務と `std` 要件は次のとおり分ける案とする。

| クレート（仮） | 実行環境要件 | 主な責務 |
| --- | --- | --- |
| `panini-core` | `no_std` + `alloc` | 中間表現の型定義、バイト位置から行と列への遅延変換、配列ベース汎用データ構造、構造可視化整形器、統一照合 VM とスコープ制御 |
| `panini-markup` | `no_std` + `alloc` (ネイティブ CLI/LSP は `peg-hs ffi` アダプタ併用) | プレーンテキスト、Markdown、および Golem `.gm` の構造解析 (`peg-hs` 活用を含む)、構造スパン抽出、バイト位置写像 |
| `panini-ja` / `panini-zh` / `panini-ko` / `panini-en` | `no_std` + `alloc`（学習のみ `panini-trainer`） | 日本語と中国語 (NPYLM と点予測)、韓国語 (`mecab-ko-dic` とハングル音節解析)、英語 (FST 辞書と Brill POS) の決定的前段推論器 |
| `panini-jbo` | `no_std` + `alloc` (または `peg-hs ffi` / `peg-hs.wasm`) | `zantufa` 風プロファイルを含む PEG 文法解析、`zoi` デリミタ処理、省略終止語復元、`SI`/`SA`/`SU` 前処理消去、項構造意味論検査 |
| `panini-trainer` | `std` | コーパスからの NPYLM 学習、モデルと辞書のビルド、学習モデルのハッシュキャッシュ、著者別プロファイルと語彙ロック管理 |
| `panini` (`panini-cli`) / `panini-lsp` | `std` | ファイル探索、`peg-hs ffi` 連携、内容ハッシュキャッシュ、並列実行、設定とユーザー辞書読込、著者切替、LSP と Wasm プラグインホストと JSONL 連携 |

## 3. 中間表現（仮）

前段と後段をつなぐ中間表現は、解析の共有と `no_std` での高速処理、およびプロセス間や外部フィルタとの JSONL 連携を両立させるデータ契約である。

### 表現とメモリ設計の原則

- **UTF-8 バイトオフセット基準**: すべての範囲は元の入力テキスト先頭からのバイトオフセット `[start, end)` で表す。行番号と列番号 (`loc`) および部分文字列 (`raw`) は事前生成せず、エラー報告または外部 JSONL 出力時に行開始オフセット表から遅延計算する ([textlint-architecture-and-bottlenecks.md](textlint-architecture-and-bottlenecks.md#L226))。
- **インメモリと直列化の分離**: 同一プロセス内では構造体の配列 (SoA) やスライス参照としてゼロコピーに近い形で受け渡し、外部プロセスまたは `--emit-ir` 出力時にのみ JSONL へ直列化する。
- **不変ハッシュの添付**: 中間表現のヘッダまたはメタデータには、入力テキスト、使用した保存モデル、辞書、および PEG 文法の内容ハッシュを記録する。

### 中間表現が含む要素

1. **文書ヘッダ**: 対象パス、入力ハッシュ、解析器バージョン、モデルおよび文法のハッシュ。
2. **構造スパン列**: 見出し、段落、コードブロック、引用、Frontmatter、ルビ、注 (`[note]` と `@note`)、会話文 (`「…」`) などの領域種別、バイト範囲、および継承される属性 (`lang`、`register`、`speaker`、`style`)。
3. **文境界列**: 段落またはスパンをまたがない文のバイト範囲一覧。
4. **トークン列**: バイト範囲、表層への参照、正規化見出しや原形、品詞と活用または selma'o のタグ、確信度または確率スコア。
5. **構文木ノード列（主にロジバン）**: 規則名ラベル、バイト範囲、親と子のインデックス、および解析器が補完した省略終止語フラグ (`elided: bool`)。

```json
{"kind":"header","path":"body/01.md","input_hash":"...","model_hash":"..."}
{"kind":"span","span_type":"dialogue","range":[120,168],"attrs":{"speaker":"char_a","register":"colloquial","lang":"ja"}}
{"kind":"sentence","range":[123,165]}
{"kind":"token","range":[123,129],"pos":"動詞","conj_form":"未然形","lemma":"見る"}
```

## 4. 前段仕様（仮）

前段は、マークアップと会話構造の解析、自然言語別の解析、ロジバン解析の 3 つの要素から成る。

### 文書構造と文脈スパンの抽出

マークアップパーサは Markdown (`CommonMark`、GFM、Frontmatter) および Golem `.gm` ([golem-gm-format.md](golem-gm-format.md)) のブロックとインライン構造を解析し、コードブロック、インラインコード、Frontmatter、式文脈 (`[= ...]`)、およびコメント (`%%...%%`) といった非自然言語領域を分離する。
`.gm` 入力では `paragraph-separator` (`line` または `blank-line`) に応じた段落境界と `SoftBreak` の連結を処理し、`[ruby 読み: 親文字]` や `[style ...: ...]` の散文スロットからは本文だけを連結して展開後の文字位置と元ファイルの UTF-8 バイト範囲の対応を保持する。
また、`[ruby]` の読みは補助メタデータとして分離し、`[note]` や `@note` などの注本文は独立した検査単位として切り出す。
さらに、Markdown のインラインコードや数式と `.gm` の `[= 式]`、`##N##`、`[cite]`、`[ref-*]`、裸 URL、`[hide]` などの非リテラル要素、および `[index]` 等のゼロ幅透過要素に対しては、[dictionary-and-placeholder-pos-design.md](dictionary-and-placeholder-pos-design.md#L47-L76) で定義した 7 分類の品詞アンカー、ハード境界制約、単調 ID、および透過位置写像を適用する。
あわせて、日本語の会話括弧 (`「…」`、`『…』`) や引用領域 (`>` や `.gm` の `@style quote` 等)、および Frontmatter、`@lang`、`[lang]`、見出し注釈で指定された言語、話者、レジスター属性を構造スパンとして抽出する。
これにより、後段の各検査器が元のマークアップ記法を再走査したり事後フィルタで文字列を照合したりする必要をなくす。

### 日本語前段

日本語前段は、論文と既存実装 (`npbnlp`、`vaporetto`、`kuromojin`) を基に再実装したモデルを用いる ([tokenizer-reimplementation-strategy.md](tokenizer-reimplementation-strategy.md#L10-L35))。
役割分担は次の 2 層を基本案とする（最終選択は ADR で確定する）。

1. **語彙適応と単語分割と言語モデル (NPYLM)**: 対象作品のコーパスから語彙と分割、および単語と文字の階層 Pitman-Yor 言語モデルを学習し、造語と固有名詞の分割および統計的確率の算出を担う。
2. **品詞付与と辞書統合（点予測法と併用辞書）**: 既存日本語ルールが要求する品詞細分類、活用型、活用形、原形、および読みを、辞書による確定制約と点予測分類器によって付与する ([pre-design-technology-survey.md](pre-design-technology-survey.md#L102-L115))。標準辞書候補は `SudachiDict-small` (Apache-2.0) または `UniDic` (Modified BSD 選択) とし、これに加えて利用者が指定するシステム辞書とユーザー辞書および語彙ロックを階層解決する ([dictionary-and-placeholder-pos-design.md](dictionary-and-placeholder-pos-design.md#L15-L36))。

決定性を担保するため、推論時は次の制約を必須とする ([determinism-in-statistical-tokenizer.md](determinism-in-statistical-tokenizer.md#L16-L54))。

- 推論時のサンプリングを禁止し、Viterbi 1-best デコードのみを用いる。
- 推論コアのスコア演算とタイブレークを `i32` または固定小数点 `i64` の整数演算に限定し、同点時の比較順序（開始位置、辞書語優先、語長、エントリー順）を全順序として固定する。
- 学習は `std` 側の `panini-trainer` に閉じ、固定シード PRNG、パス名昇順の読込、シングルスレッドまたは決定的集約でモデルを生成したうえで、バイナリモデルを凍結してハッシュ管理する。

### 英語、中国語、および韓国語前段

日本語以外の主要自然言語についても、共通中間表現と決定性原則に従う前段を備える ([multilingual-peghs-and-corpus-isolation.md](multilingual-peghs-and-corpus-isolation.md#L18-L41))。

- **英語 (`panini-en`)**: `Automattic/harper` と `Vale` を参考に、縮約形対応トークナイザ、FST 編集距離辞書、決定的な Brill 規則ベース品詞タガーを備え、プレースホルダには冠詞や数一致向けの単数、複数、母音始まり素性を付与する。
- **中国語 (`panini-zh`)**: 日本語と点予測および NPYLM 分割基盤を共有し、簡体字と繁体字の混在、地域差約物、量詞接続を扱う (既定辞書は MIT 等の許容的ライセンス資源を優先し、`CC BY-SA` の `CC-CEDICT` 等は任意ユーザー指定とする)。
- **韓国語 (`panini-ko`)**: Unicode ハングル音節の決定的分解と `Apache-2.0` の `mecab-ko-dic` 等を組み合わせ、分かち書きとパッチム有無に依存する助詞異形態を検査し、プレースホルダには末尾音韻または未知時の両許容属性を付与する。

### ロジバンおよび改造ロジバン前段

ロジバン前段は `tett23/peg-hs` (ネイティブ組み込みは `peg-hs ffi`、Wasm や動的文法は `peg-hs.wasm`) および `lojban/camxes-rs` 方式の動的 PEG インタプリタを用いて `.hpeg` または `.peg` 文法を解釈する ([pre-design-technology-survey.md](pre-design-technology-survey.md#L84-L96)、[multilingual-peghs-and-corpus-isolation.md](multilingual-peghs-and-corpus-isolation.md#L7-L16))。
文法プロファイルは `zantufa` ([guskant/gerna_cipra](https://github.com/guskant/gerna_cipra)) の整理方針を参考にした設計とする ([zantufa-parser-and-structure-visualization.md](zantufa-parser-and-structure-visualization.md#L6-L25))。

- **`zantufa` 風文法プロファイルとライセンス分離**: `CMEVLA` の `BRIVLA` 統合、`LA` の `LE` 統合、`selma'o` の簡素化、および対称的接続規則を取り入れたクリーンルーム `.hpeg` / `.peg` プロファイルを同梱し、原版 `zantufa-*.peg` (`GPL-2.0`) 等の外部文法は `--grammar <path>` で任意読込できるようにする。
- **文脈依存構文への対応**: `zoi` 等のデリミタ一致を扱う `PUSH`、`PEEK-DIFF`、`POP-EQ` 相当のスタック注釈をインタプリタに組み込む。
- **省略終止語の保持**: `ilmentufa` の `PARSE_TREE.md` と同様に、省略された終止語 (`cu`、`vau`、`boi` 等) が一致した空ノードを破棄せず `elided` として構文木へ残し、後段で省略スタイルを検査できるようにする。
- **`SI`、`SA`、`SU` の整理**: 派生文法で壊れやすい大量の `*_sa` 規則へ依存する方式だけでなく、`zantufa` の整理にならい、`SI`、`SA`、`SU` の消去を字句列上の決定的な前処理 (`apply_erasure` 相当) として切り替えられるようにする。

## 5. 後段仕様（仮）

後段は前段が生成した中間表現のみを読み、表層、品詞、構文木、統計違和感の検査を行う。

### 宣言的ルールと統一パターン照合 VM

標準ルールおよび `prh` 相当の辞書置換は、すべて宣言的定義から単一の照合計画またはバイトコード VM へコンパイルして 1 回の走査で評価する ([japanese-rule-ecosystem-and-descriptive-design.md](japanese-rule-ecosystem-and-descriptive-design.md#L14-L32))。
宣言的ルールは、文字列と正規表現 (`prh` 互換および第 7 節で定める多言語拡張)、トークン列パターン（表層、品詞、活用、原形、確信度）、ロジバン構文木セレクタを条件として記述できる。
これにより `no_std` と `alloc` の環境および `wasm32-unknown-unknown` 上で依存を増やさずに高速かつ決定的に動作する。
また、各ルールは単発置換候補 (`Suggestion`) を出力でき、`--fix` 実行時は範囲競合および透過アンカー境界の衝突を決定的な優先順位規則で解消して適用する ([dictionary-and-placeholder-pos-design.md](dictionary-and-placeholder-pos-design.md#L38-L45))。

### 記述的分析と統計的違和感検出

ツールの原則に基づき、通常の正誤ルールとは別に「言語分布の鏡」と「統計的違和感検出」を後段の独立機能として備える。

- **言語分布の鏡**: ら抜き表記、補助動詞の表記、漢字と仮名の割合、ロジバンの終止語省略率などを善悪判定せず集計表として出力する。
- **自己矛盾と違和感の検出**: 凍結した NPYLM 言語モデルにより、作品内で著しく確率の低い表現、綴りと文脈が近い表記揺れ候補、音素配列や語彙分布から外れた人工言語の誤字候補を提示する。
- **重大度の分離**: 統計的スコアに基づく指摘は決定的ルールによる `error` と混同しないよう、既定では `info` または `warning` として報告し、更新による境界変動が CI を不用意に止めないようにする。

### 文章構造の可視化 (`viz` と LSP 視覚支援)

前段が生成した共通中間表現 (IR) を再解析なしに整形し、ロジバンと自然言語の文章構造を可視化する機能を備える ([zantufa-parser-and-structure-visualization.md](zantufa-parser-and-structure-visualization.md#L26-L69))。

- **ロジバン構文表示 (`zantufa` の `gau melbi` 継承)**: 冗長な単一語括弧を省いた 4 層括弧 (`(...)`、`[...]`、`{...}`、`<...>` と深さ上付き数字) を基本とし、`--show-selmaho`、`--show-bripau` (`PN`/`BH`/`BT`)、省略終止語の表示切替 (`--hide-elided` / `--show-elided`)、および `bridi` 項スロット表 (`--viz bridi`) を出力できる。
- **文書スパンと係り受けの可視化**: Markdown、`.gm`、日本語などの文書に対し、見出し、会話 (`「…」` と話者)、引用、注、プレースホルダのアンカー写像 (`--viz spans`)、ならびに文節、係り受け距離、主述関係 (`--viz deps` / `--viz tree`) をテキスト木、Mermaid 図 (`--format mermaid`)、または JSON で出力できる。
- **LSP 視覚支援**: `panini-lsp` では `documentSymbol`、`inlayHint` (省略 `[CU]`/`[VAU]`、`x1`/`x2` 項番号、話者ラベル)、および `semanticTokens` を通じてエディタ上のリアルタイム構造表示を提供する。

### 外部拡張とプラグインの口

コアの宣言的表現で賄えない外部ルール、文法、辞書データ、および可視化拡張を受け入れるため、パイプライン上の 5 つの拡張ポイントと Wasm プラグイン ABI を設ける ([plugin-interface-design.md](plugin-interface-design.md))。

- **Wasm と WASI プラグイン ABI**: ブラウザおよび `Aleph` 組込向けの純 Wasm 線形メモリ ABI (`wasm32-unknown-unknown`: `panini_abi_version`、`panini_alloc`、`panini_check`、`panini_describe`、`panini_check_data`) と CLI / `panini-lsp` 向けの WASI (`wasm32-wasip1` / `wasm32-wasip2`) 双方をサポートし、時刻、乱数、ネットワーク、無許可 FS アクセスを遮断してリソース予算上限内で実行する ([plugin-interface-design.md](plugin-interface-design.md#L18-L58))。
- **診断コード名前空間と範囲検証**: プラグインが返すコード (`[a-z][a-z0-9-]*`) にはホスト側で宣言名を前置して `<plugin-name>/<code-suffix>` へ組み立て (`Golem` 準拠)、組み込み `PXXYYY` の詐称、文書範囲外の `span`、および透過アンカーを跨ぐ置換候補を不正出力として拒否する。
- **添付データとロック検証**: プラグイン専用の辞書や用語表はホスト管理の不変バイト列として渡し、プラグイン `.wasm` と添付データの SHA-256 を `panini.lock` 等で固定して `Aleph` の権限承認モデルと整合させる。
- **JSONL UNIX フィルタ連鎖**: CLI 実行時に限り、中間表現の JSONL を標準入力から読み、診断 JSONL や補助出力を標準出力へ返す外部実行ファイルをパイプで接続できる。

### 文脈スコープ制御と抑制

「ここでは指摘し、ここでは指摘しない」という要件と、小説等で本文に HTML コメントやサイドカー抑制ファイルを置かずに意図的な文法崩しや異言を許容する要件を両立するため、後段は前段が付与した構造スパンおよび表現レジスター属性に基づいてスコープ規則を解決する。

- **領域セレクタとプロファイル切替**: `scope` (`prose`、`dialogue`、`quote`、`code` 等)、`speaker`、`register`（`.gm` の `@style` / `[style ...]` や `.emet` コマンド由来のスタイル名）、およびファイルパスを条件に、有効ルール群、重大度 (`error`、`warning`、`info`、`off`)、または閾値を `panini.toml` や `--profile` で切り替える。
- **`.gm` と `.emet` 宣言注釈の連携**: `.gm` から `@import` する `.emet` モジュールのコマンド定義に対し、`tett23/emet` の宣言注釈 (`@panini(register = :..., disable = [...], train = False)`) を付与することで、原稿側の見た目や組版構造を崩さずに領域別ルール緩和と学習除外を指示できる。
- **インライン装飾の連続射影**: 文中の `[style <名前>: 散文]` や `.emet` インラインコマンドは文構造を分断しないよう連続した散文として射影しつつ、対応する元範囲へ `register` を付与して局所的に診断を抑制または降格できるようにする。
- **本文非汚染型のサイドカー抑制（補助手段）**: `.gm` やマークダウン構造で切り分けにくい例外を恒久記録したい場合に備え、対象範囲の文脈ハッシュと理由を別ファイルへ記録するサイドカー抑制方式も補助経路として併存できる。

### 診断コード、重大度、および LSP 契約

診断コードと重大度および LSP 出力契約は、Golem (`tett23/golem`) の仕様を踏襲する ([diagnostic-codes-and-lsp-severity.md](diagnostic-codes-and-lsp-severity.md))。
組み込み診断コードは `P` で始まり 5 桁の ASCII 数字が続く `PXXYYY` 形式 (上 2 桁が段階 `01` から `08`、下 3 桁が原因別番号) とし、1 コード 1 原因かつ番号非再利用で運用する。
重大度は `Error`、`Warning`、`Notice`、`Info` の 4 段階とし、LSP サーバ (`panini-lsp`) ではそれぞれ `Error` (`1`)、`Warning` (`2`)、`Information` (`3`)、`Hint` (`4`) へ写像して `source: "panini-lint"`、UTF-8 または UTF-16 位置、`codeDescription` (`docs/diagnostics.md#pxxyyy`)、`relatedInformation`、および `CodeAction` とともに決定的な整列順序で返す。
あわせて、メッセージ本文および `panini explain` の解説には「起きたこと」「原因」「対処方法」の 3 要素を必ず備える ([diagnostic-codes-and-lsp-severity.md](diagnostic-codes-and-lsp-severity.md#L62-L68))。

## 6. 導入と運用ワークフロー（仮）

初期導入の障壁を下げつつ決定性を維持するため、利用開始から継続運用までのワークフローを次のように設計する。

### 小さい導入とラチェット型成長

1. **最小コアの既定動作**: 設定ファイルがない状態では、不正制御文字、括弧の対応崩れ、ロジバン構文エラーなどの表現を縛らない事実検査（またはエラーを出さない鏡モード）だけを動かす。
2. **観察と提案 (`init --observe`)**: 手元の原稿を一度走査し、常体と敬体の比率、表記揺れ上位候補、未知語候補をサマリ表示し、書き手が選んだ 1〜3 件だけを初期設定として生成する。
3. **ラチェット昇格と語彙ロック**: 新しい造語や採用したい表記規則が見つかった場合、書き手が承認したものだけを語彙ロックファイルまたは宣言ルール設定へ固定し、日常の Lint は凍結されたモデル、辞書、ロックファイルのみで実行する ([determinism-in-statistical-tokenizer.md](determinism-in-statistical-tokenizer.md#L56-L68))。

### キャッシュと学習プロファイル分離 (`自分` と `他人` の切り替え)

CLI および LSP は 2 種類のキャッシュを保持し、他人の文章を読んでユーザーの文体学習が汚染されることを防ぐ ([multilingual-peghs-and-corpus-isolation.md](multilingual-peghs-and-corpus-isolation.md#L43-L61))。

- **解析キャッシュと学習モデルキャッシュ**: ファイル検査結果キャッシュに加え、`panini-trainer` が構築したユーザー固有の適応済み NPYLM 重みおよび語彙頻度統計を、入力コーパス、辞書群、設定、および固定シードの SHA-256 をキーとして `.panini/cache/models/` 等へキャッシュし、未変更時の再学習を省く。
- **検査時の学習非更新保証とプロファイル切替**: 通常の検査実行ではいかなるファイルを読んでも学習済みモデルや語彙ロックを書き換えない。さらに `--profile self` (自分の学習済みモデルと選好ルール)、`--profile neutral` (ベースモデルと客観基本規則のみの中立モード)、および `--profile <author-id>` (他者や別作品ごとの独立キャッシュ) を即座に切り替えられる。
- **文書内引用スパンの自動隔離**: 自分の原稿内であっても `quote` や `author != self` とマークされた領域は学習対象コーパスから除外し、他者の文章で自分のモデルを汚染しない。
- **並列処理**: 実行時は読み込んだバイト列でそのまま内容ハッシュ照合を行い、textlint の `"content"` キャッシュ戦略で見られた同一ファイルの二重読込を避けつつ ([textlint-architecture-and-bottlenecks.md](textlint-architecture-and-bottlenecks.md#L173))、ファイル間は決定的な順序で結果を整列することを前提に並列実行する。

## 7. prh 互換ルールと多言語拡張仕様（仮）

既存の `prh` (`version: 1`) は日本語と ASCII 英数字の混在文書を前提に設計されており、そのままでは英語、中国語、韓国語、ロジバン、および多言語混在文書における表記統一規則を安全かつ表現豊かに記述できない。
そこで本節では、既存の `prh.yml` 資産との後方互換性を保ちながら多言語対応へ広げる宣言的ルール拡張仕様を定める。

### 従来 prh が多言語で抱える制約

`prh` は Unicode 文字列に対する正規表現置換であるため、文字の並びを照合する範囲では任意の言語の文字種を一応書ける。
しかし、実用的な多言語校正に適用しようとすると、次の 5 つの設計制約が障壁になる。

| 制約領域 | 従来 prh (`7.0.0`) の挙動 | 多言語および混在文書での問題 |
| --- | --- | --- |
| 言語スコープの欠如 | `targets` が `file`、`includes`、`excludes` のみを持つ | 同一文書内の `@lang en` と `@lang ja` 等を切り分けられず、借用語や他言語引用へ誤爆する |
| ASCII 境界への依存 | `wordBoundary: true` が正規表現 `\b` のみを前後に付加する | 英語の縮約形やハイフン語、ハングルの助詞付き文節、アクセント付き欧文、ロジバン語境界で誤分割が起きる |
| 日本語専用の自動展開 | `pattern` 省略時の `spreadAlphaNum` が全角英数 `[aAａＡ]` へ展開する | 欧文の大文字小文字保持 (`preserve`) や簡体字と繁体字の対応、ダイアクリティカル正規化を扱えない |
| 形態論と後続助詞連携 | 置換後の単一文字列と `$1..$99` 展開のみを持つ | 英語の冠詞 `a` と `an` の切替や複数形、韓国語の置換後パッチム変化に伴う助詞異形態の追従ができない |
| 構造とプレースホルダの分離 | プレーンテキスト走査（または JS AST によるコメント限定抽出） | Markdown や `.gm` のコードブロック、ルビ読み、7 分類プレースホルダ内部を共通 IR に沿って除外できない |

### 後方互換性と安全境界の原則

この拡張仕様は、既存の `prh.yml` を書き換えずにそのまま動かせることを第一の前提とする。
そのため、新設する多言語フィールドはすべて任意項目とし、従来フィールドしか使われていない規則は upstream `prh` (`version: 1`) と同じ既定解釈（`expected` 省略時展開、`matchMode: surface`、`$1..$99`、`regexpMustEmpty`、`specs`、および `imports` の競合解決と `ignoreRules`）で評価する。

同時に、評価対象テキストには元ファイルそのままではなく、前段 IR が非自然言語スパン（`CodeBlock`、`Frontmatter`、`RubyReading`）および合成プレースホルダ位置を保護した射影テキストを用いる。
これにより、従来フォーマットのルールであってもコード例や URL 内部へ誤爆せず、`--fix` 時には透過アンカーを跨ぐ破損を防止できる。

### 多言語拡張フィールド仕様

従来の `Rule` オブジェクトおよび設定トップレベルには、次の任意フィールドを追加できるものとする。

| フィールド | 適用単位 | 値と既定値 | 振る舞いの規定 |
| --- | --- | --- | --- |
| `lang` | トップレベル / ルール | `ja`、`en`、`zh`、`ko`、`jbo`、`all`、または配列（既定: `all`） | 前段 IR のスパンと文が持つ言語タグが一致する領域だけに規則を適用する |
| `variant` | トップレベル / ルール | `en-US`、`en-GB`、`zh-Hans`、`zh-Hant-TW`、`zh-Hant-HK`、`jbo-zantufa` 等（既定: 未指定） | 実行時オプションや文書ヘッダの変種指定と一致しない規則を無効化する |
| `scope` | ルール | `heading`、`paragraph`、`dialogue`、`quote`、`note` の配列（既定: 非コード全散文） | 地の文、会話文、引用、注の文脈ごとに適用有無を制御する |
| `authorship` | ルール | `self`、`other`、または配列（既定: 両方） | 他者引用スパンを表記統一対象から外すか、対象を限定する |
| `matchMode` | ルール | `surface`（既定）、`token`、`lemma`、`selmaho` | `token` は空白やハングル境界や縮約形を含む前段トークン境界で一致させ、`lemma` は活用形を含む原形で一致させ、`selmaho` はロジバン品詞類で一致させる |
| `options.alphaNumExpand` | ルール | 真偽値（既定: `lang` が `ja` を含むまたは未指定のとき `true`、それ以外は `false`） | `pattern` 省略時の半角全角英数自動展開を制御し、欧文や人工言語への不要展開を防ぐ |
| `options.caseMode` | ルール | `exact`（既定、ただし `/i` 時は大文字小文字無視）、`ignore`、`preserve` | `preserve` は検出語の全小文字、先頭大文字、全大文字のパターンを `expected` へ引き継ぐ |
| `options.unicodeNorm` | ルール | `none`（既定）、`nfc` | 照合時に正準等価文字列を NFC として比較し、元オフセット範囲へ単一置換を作る |
| `postAdjust` | ルール | `none`（既定）、`en-article`、`ko-josa` | 置換語の音声とパッチム変化に応じて直前または直後の機能語を連動補正する |

`postAdjust` が持つ 2 つの連動補正規則は、単発の誤記ではなく隣接要素との文法的矛盾を防ぐために設ける。

- **`en-article` (英語不定冠詞連動)**: 置換先の `expected` 語が母音音価と子音音価の間で切り替わり、直前トークンが独立した `a` または `an` である場合、診断範囲を冠詞開始位置まで広げて単一の置換候補 (`FixSuggestion`) を生成する。
- **`ko-josa` (韓国語助詞連動)**: 置換直後の文字が韓国語助詞（`은`/`는`、`이`/`가`、`을`/`를`、`과`/`와`、`으로`/`로`、`아`/`야`）である場合、置換語末尾ハングル音節または数値プレースホルダのパッチム有無（および `으로`/`로` における ㄹ 終声の例外）を再計算し、必要なら助詞も含めた一括置換候補を生成する。

自己検証 (`specs`) についても、従来の `from` と `to` に加えて任意の `lang` と `variant` を書けるようにし、`matchMode`、`caseMode: preserve`、および `postAdjust` を含むルール全体をファイル読込時に評価する。
自己検証の不一致、YAML や正規表現の構文エラー、および本文への一致診断は、それぞれ `P03102`、`P03101`、`P05101` の診断コードで報告し、すべて「起きたこと」「原因」「対処方法」の 3 要素を含める ([diagnostic-codes-and-lsp-severity.md](diagnostic-codes-and-lsp-severity.md#L62-L68))。

```yaml
version: 1
rules:
  - expected: colour
    pattern: color
    lang: en
    variant: en-GB
    matchMode: lemma
    options:
      caseMode: preserve
    specs:
      - from: Color and colors
        to: Colour and colours
  - expected: hour
    pattern: second
    lang: en
    postAdjust: en-article
    specs:
      - from: a second
        to: an hour
  - expected: 프로그램
    pattern: 소프트웨어
    lang: ko
    matchMode: token
    postAdjust: ko-josa
    specs:
      - from: 소프트웨어가 필요하다.
        to: 프로그램이 필요하다.
```

## 8. 仮仕様における未決定事項（ADR 候補一覧）

本仮仕様を正式な仕様へ移すにあたり、以下の項目は個別の ADR として決定と検証を行う。

| ADR 候補テーマ | 決めるべき内容 | 参照調査 |
| --- | --- | --- |
| ワークスペースとクレート構成 | `panini-core` 等のクレート分割と `no_std + alloc` / `std` の境界、MSRV | [docs/specifications.md](../specifications.md#L17-L33) |
| 中間表現と JSONL スキーマ | スパン、トークン、構文木の厳密な型定義と JSONL レコード形式、遅延 `loc` 変換仕様 | [textlint-architecture-and-bottlenecks.md](textlint-architecture-and-bottlenecks.md#L225-L226) |
| 日本語前段のモデルと辞書仕様 | NPYLM の設計、点予測と辞書の結合仕様、標準辞書 (`SudachiDict-small` / `UniDic`) とユーザー辞書階層仕様 | [dictionary-and-placeholder-pos-design.md](dictionary-and-placeholder-pos-design.md#L15-L36) |
| `peg-hs` 組み込みと `no_std` 境界 | `peg-hs ffi` 静的リンク (CLI/LSP) と `peg-hs.wasm` / 純 Rust フォールバック (`wasm32` / `no_std`) の切り分け仕様 | [multilingual-peghs-and-corpus-isolation.md](multilingual-peghs-and-corpus-isolation.md#L7-L16) |
| 英中韓前段と多言語辞書仕様 | `panini-en` (Brill/FST)、`panini-zh` (NPYLM/MIT 辞書)、`panini-ko` (`mecab-ko-dic` とパッチム規則) の仕様 | [multilingual-peghs-and-corpus-isolation.md](multilingual-peghs-and-corpus-isolation.md#L18-L41) |
| 決定性、学習キャッシュ、著者プロファイル分離 | タイブレーク全順序、学習モデルキャッシュ仕様、`self` / `neutral` / `<author-id>` 切替と引用除外仕様 | [multilingual-peghs-and-corpus-isolation.md](multilingual-peghs-and-corpus-isolation.md#L43-L61) |
| ロジバン前段と `zantufa` 風文法および意味論 | `zantufa` 風整理を取り入れた同梱プロファイル、外部 `--grammar` 境界、`zoi` 注釈、`SI`/`SA`/`SU` 消去、`lujvo` 分解と項構造検査の範囲 | [zantufa-parser-and-structure-visualization.md](zantufa-parser-and-structure-visualization.md#L6-L25) |
| 文章構造の可視化 (`viz` と LSP 視覚支援) | `gau melbi` 括弧整形と各フラグ、`spans` / `deps` / `bridi` / `mermaid` 出力仕様、`DocumentSymbol` と `InlayHint` の契約 | [zantufa-parser-and-structure-visualization.md](zantufa-parser-and-structure-visualization.md#L26-L69) |
| プラグインの口と Wasm ABI 契約 | 5 つの拡張ポイント、`panini_abi_version` リリース同期規則、`<plugin>/<code-suffix>` 検証、データ添付と `wasmtime` 資源上限 | [plugin-interface-design.md](plugin-interface-design.md) |
| Golem `.gm` 解析と `.emet` 連携仕様 | `.gm` 純 Rust パーサの範囲、ルビや注と数糖衣構文の中間表現、`.emet` 展開連携と `manifest.toml` / `style.toml` 解決規則 | [golem-gm-format.md](golem-gm-format.md) |
| 非リテラルプレースホルダと `--fix` 仕様 | 7 分類品詞アンカー規則の細部、単発置換候補と競合解消 `--fix` の優先順位、透過アンカー保護 | [dictionary-and-placeholder-pos-design.md](dictionary-and-placeholder-pos-design.md#L38-L76) |
| 文脈スコープと `prh` 多言語拡張ルール DSL | 構造スパン抽出規則、領域別プロファイル上書き、`prh` v1 互換範囲、および第 7 節の多言語拡張 (`lang`、`matchMode`、`caseMode`、`postAdjust`) の詳細 | [japanese-rule-ecosystem-and-descriptive-design.md](japanese-rule-ecosystem-and-descriptive-design.md#L105-L109) |
| 初期既定動作と LSP や診断仕様 | ゼロコンフィグ時の既定ルール集合、`PXXYYY` コード区分と重大度変換、`panini-lsp` の増分再解析キャッシュと `Aleph` 統合契約 | [diagnostic-codes-and-lsp-severity.md](diagnostic-codes-and-lsp-severity.md) |

## 9. PoC による実証と設計上の知見

ADR 策定前の実現可能性検証として、外部クレート依存を持たない独立プロトタイプをローカルの未コミット PoC ワークスペース (`poc/`) に実装して動作を確かめた。
`no_std` と `alloc` の 6 クレート (`poc-core`、`poc-markup`、`poc-ja`、`poc-multilingual`、`poc-jbo`、`poc-viz`)、WASI プラグイン (`poc-wasi`)、および CLI と LSP (`poc-cli`) が連携し、設計上の要所が実コードで成立することを確認した。

実機で確かめた到達点とターゲット別の構築状況は次のとおりである。

- **多言語およびロジバンの一括処理**: 7 分類プレースホルダの透過写像 (`[index]` 等) と `--fix` 境界保護、日本語 Viterbi と係り受け距離と鏡レポート、英語の冠詞素性、中国語の簡繁混在、韓国語のパッチム判定、および `zantufa` 風ロジバンの `SE` と `FA` 解決と `gau melbi` 可視化まで一気通貫で動作した。
- **クロスコンパイルと外部拡張**: 全 6 つのコアが `wasm32-unknown-unknown`、`x86_64-unknown-linux-gnu`、`x86_64-unknown-linux-musl`、`aarch64-unknown-linux-gnu` で構築でき、`poc-wasi` を `wasm32-wasip1` としてコンパイルして `wasmtime` 上から CLI ホスト (`panini`) の JSONL パイプおよび名前空間 `<plugin>/<code-suffix>` で呼び出せた。
- **`prh` v1 互換および第 7 節多言語拡張 (`--rules`、`--variant`)**: 外部依存なしの `#![no_std]` YAML/正規表現/NFC 正規化エンジンを `poc-core` へ実装し、否定先読み `(?!口)`、`regexpMustEmpty`、`$1` キャプチャ展開、`imports` 継承と循環検出、`specs` 自己検証 (`P03102`) に加え、`lang`、`variant`、`scope`、`authorship`、`matchMode` (`surface` / `token` / `lemma` / `selmaho`)、`options.alphaNumExpand`、`options.caseMode: preserve`、`options.unicodeNorm: nfc`、および `postAdjust` (`en-article` / `ko-josa`) の動作と `--fix` 適用を確認した。
- **学習キャッシュと LSP**: SHA-256 キーによる `.panini/cache/models/` へのモデル保存と再学習スキップ、引用ブロックからの学習除外、および LSP (`publishDiagnostics`、`codeAction`、`documentSymbol`、`inlayHint`) の往復応答を確認した。

一方で、PoC と `peg-hs` の実機実験を通じて、今後の個別 ADR に織り込むべき具体的な設計課題も明らかになった。

- **未知 1 文字分割の抑制と辞書の網羅性**: 最小辞書を用いた日本語 Viterbi では、辞書語 (`見れる`) の誤分割を防ぐため未知 1 文字コストを負値に設定する必要があり、さらに未登録表現 (`あとで`、`ことについて`) が助詞の連続 (`P02001`) として誤検知されうるため、v1 における標準システム辞書の必須同梱が裏付けられた。
- **会話閉じ括弧を跨ぐ日本語の文境界**: 会話末の `。」` を句点直後だけで分割すると閉じ括弧 `」` 単独の文断片が生じるため、文境界抽出規則では後続の閉じ括弧や注呼び出しまでを一文の終端に含める規則を採る必要がある。
- **`peg-hs` との棲み分け**: 手元の `peg-hs` (`0.1.0.0`) で `%module` 宣言付き `.hpeg` 文法の CST 抽出は動作した一方、CLI 経路は初回 GHC コンパイルを伴い、また `peg-hs` のインタプリタ系は `%env` や任意述語を制限するため、既定文法と改造文法には純 Rust バイトコード PEG VM と `peg-hs` (`libpeghs` / `peg-hs.wasm`) の併用境界を維持する。
