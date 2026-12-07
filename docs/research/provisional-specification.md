# panini-lint 仮仕様

本資料は、これまでの検討 ([docs/idea.md](../idea.md))、設計要件 ([docs/specifications.md](../specifications.md#L7-L33))、および各種技術調査を踏まえてまとめた `panini-lint` の仮仕様である。
本書の内容は ADR 採択前の叩き台であり、確定した仕様は今後の ADR 採択にあわせて [docs/specifications.md](../specifications.md) へ記録する。

## 1. プロダクト原則と対象範囲

`panini-lint` は、日本語の文章とロジバンおよびその改造版などの人工言語を対象とする、高速かつ記述的な校正ツールである。
設計全体は、プロダクト哲学に基づく 4 つの原則と、システム設計上の 5 つの要件に従う。

### 哲学と運用の原則

- **言語使用の尊重**: ソフトウェアが人間の言語使用を縛らず、一般規範の強制を既定動作にしない ([japanese-rule-ecosystem-and-descriptive-design.md](japanese-rule-ecosystem-and-descriptive-design.md#L34-L55))。
- **話者起点の規範**: 言葉のルールは話者や作品コーパスの実使用から立ち上げ、ツールは分布の可視化や自己一貫性の確認を助ける。
- **文脈ごとの柔軟な指摘**: 地の文、会話文、引用、話者、章などの文脈に応じて、指摘の有無や重大度、適用する文法を切り替える。
- **小さい初期ルール**: 使いはじめはゼロ誤検知の最小コアまたは観察のみにとどめ、利用者が納得した規則と語彙だけを段階的に育てる。

### 技術要件と制約

- **決定性の最優先**: 同一の入力テキスト、同一の保存済みモデル、同一の辞書、および同一の設定に対し、実行 OS、CPU アーキテクチャ、並列数によらず常に同一の解析結果と診断結果を返す ([docs/specifications.md](../specifications.md#L11-L15))。
- **Rust と `no_std` + `alloc` 方針**: 実装言語は Rust とし、コアおよび解析クレートは `no_std` と `alloc` のみで動作させ、CLI クレートのみ `std` を用いる ([docs/specifications.md](../specifications.md#L17-L21))。
- **第一級ターゲット**: `x86_64-unknown-linux-gnu`、`x86_64-unknown-linux-musl`、`aarch64-unknown-linux-gnu`、`aarch64-apple-darwin`、`wasm32-unknown-unknown`、`wasm32-wasip1`、`wasm32-wasip2` を第一級ターゲットとする ([docs/specifications.md](../specifications.md#L23-L33))。
- **解析と検査の分離**: 前段が文書ごとに 1 回だけ解析して共通の中間表現を生成し、後段の全検査器がそれを共有することで、textlint でボトルネックとなった重複解析を排除する ([textlint-architecture-and-bottlenecks.md](textlint-architecture-and-bottlenecks.md#L217-L228))。
- **完全再実装の方針**: 管理下と決定性を守るため、トークナイザーと言語モデル、PEG パーサを含む中核アルゴリズムは論文と既存実装を基に最小限の機能へ絞って再実装する ([tokenizer-reimplementation-strategy.md](tokenizer-reimplementation-strategy.md#L37-L52))。

### 対象フォーマットと対象言語

入力フォーマットはプレーンテキスト、Markdown (CommonMark と GFM 相当および Frontmatter)、および Golem の原稿形式 `.gm` ([golem-gm-format.md](golem-gm-format.md) 参照) とする。
自然言語は日本語を主対象とし、人工言語は標準ロジバンおよび利用者が PEG 文法ファイルで定義する改造版ロジバンを対象とする。

## 2. システム全体構成とクレート境界

システムは前段 (Frontend)、中間表現 (IR)、後段 (Backend)、および CLI 制御層で構成する。

```mermaid
flowchart TD
    IN["入力テキスト (PlainText, Markdown, Golem .gm)"] --> S1["文書構造と文脈スパン抽出"]
    S1 --> S2{"言語判定 / 指定"}
    S2 -- "日本語 (ja)" --> JA["panini-ja: 分割, 品詞, 言語モデル (1回解析)"]
    S2 -- "ロジバン (jbo)" --> JBO["panini-jbo: 字句消去, 動的PEG解析"]
    JA --> IR["共通中間表現 (オフセット + トークン + スパン + 構文木)"]
    JBO --> IR
    IR --> B1["宣言ルール統合VM (表層, prh, 品詞, 構文)"]
    IR --> B2["記述的分析 (言語分布の鏡, 統計違和感)"]
    IR --> B3["外部拡張 (WASIコンポーネント / JSONLパイプ)"]
    B1 --> SC["文脈スコープ適用とサイドカー抑制"]
    B2 --> SC
    B3 --> SC
    SC --> OUT["診断結果 / 分布レポート (遅延loc計算)"]
```

各クレートの責務と `std` 要件は次のとおり分ける案とする。

| クレート（仮） | 実行環境要件 | 主な責務 |
| --- | --- | --- |
| `panini-core` | `no_std` + `alloc` | 中間表現の型定義、バイト位置から行と列への遅延変換、配列ベース汎用データ構造、統一照合 VM とスコープ制御 |
| `panini-markup` | `no_std` + `alloc` | プレーンテキスト、Markdown、および Golem `.gm` の構造解析、構造スパン抽出、バイト位置写像 |
| `panini-ja` | `no_std` + `alloc`（学習のみ別クレートまたは `std` feature） | NPYLM と点予測法の推論器、階層 Pitman-Yor 言語モデルによる確率評価、凍結モデルの読込 |
| `panini-jbo` | `no_std` + `alloc` | 動的 PEG インタプリタ、`zoi` デリミタ処理、省略終止語復元、`SI`/`SA`/`SU` 前処理消去 |
| `panini-trainer`（仮） | `std` | コーパスからの NPYLM 学習、点予測モデル重み生成、語彙ロック候補の抽出、モデルと辞書のビルド |
| `panini-lint` (CLI) | `std` | ファイル探索、内容ハッシュキャッシュ、並列ファイル実行、設定読込、WASI または JSONL 外部プロセス連携、出力整形 |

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

前段は、マークアップと会話構造の解析、日本語解析、ロジバン解析の 3 つの要素から成る。

### 文書構造と文脈スパンの抽出

マークアップパーサは Markdown (`CommonMark`、GFM、Frontmatter) および Golem `.gm` ([golem-gm-format.md](golem-gm-format.md)) のブロックとインライン構造を解析し、コードブロック、インラインコード、Frontmatter、式文脈 (`[= ...]`)、およびコメント (`%%...%%`) といった非自然言語領域を分離する。
`.gm` 入力では `paragraph-separator` (`line` または `blank-line`) に応じた段落境界と `SoftBreak` の連結を処理し、`[ruby 読み: 親文字]` や `[style ...: ...]` の散文スロットからは本文だけを連結して展開後の文字位置と元ファイルの UTF-8 バイト範囲の対応を保持する。
また、`[ruby]` の読みは補助メタデータとして分離し、`[note]` や `@note` などの注本文は独立した検査単位として切り出し、`##N##`、`[cite]`、`[ref-*]` などは文脈を壊さない非リテラルまたはプレースホルダとして扱う。
あわせて、日本語の会話括弧 (`「…」`、`『…』`) や引用領域 (`>` や `.gm` の `@style quote` 等)、および Frontmatter、`@lang`、`[lang]`、見出し注釈で指定された言語、話者、レジスター属性を構造スパンとして抽出する。
これにより、後段の各検査器が元のマークアップ記法を再走査したり事後フィルタで文字列を照合したりする必要をなくす。

### 日本語前段

日本語前段は、論文と既存実装 (`npbnlp`、`vaporetto`、`kuromojin`) を基に再実装したモデルを用いる ([tokenizer-reimplementation-strategy.md](tokenizer-reimplementation-strategy.md#L10-L35))。
役割分担は次の 2 層を基本案とする（最終選択は ADR で確定する）。

1. **語彙適応と単語分割と言語モデル (NPYLM)**: 対象作品のコーパスから語彙と分割、および単語と文字の階層 Pitman-Yor 言語モデルを学習し、造語と固有名詞の分割および統計的確率の算出を担う。
2. **品詞付与と辞書統合（点予測法と併用辞書）**: 既存日本語ルールが要求する品詞細分類、活用型、活用形、原形、および読みを、辞書による確定制約と点予測分類器によって付与する ([pre-design-technology-survey.md](pre-design-technology-survey.md#L102-L115))。

決定性を担保するため、推論時は次の制約を必須とする ([determinism-in-statistical-tokenizer.md](determinism-in-statistical-tokenizer.md#L16-L54))。

- 推論時のサンプリングを禁止し、Viterbi 1-best デコードのみを用いる。
- 推論コアのスコア演算とタイブレークを `i32` または固定小数点 `i64` の整数演算に限定し、同点時の比較順序（開始位置、辞書語優先、語長、エントリー順）を全順序として固定する。
- 学習は `std` 側の `panini-trainer` に閉じ、固定シード PRNG、パス名昇順の読込、シングルスレッドまたは決定的集約でモデルを生成したうえで、バイナリモデルを凍結してハッシュ管理する。

### ロジバンおよび改造ロジバン前段

ロジバン前段は `lojban/camxes-rs` (`MIT`) の方式を基に再実装し、実行時に任意の PEG 文法文字列を読み込める動的 PEG インタプリタとする ([pre-design-technology-survey.md](pre-design-technology-survey.md#L84-L96))。

- **文脈依存構文への対応**: `zoi` 等のデリミタ一致を扱う `PUSH`、`PEEK-DIFF`、`POP-EQ` 相当のスタック注釈をインタプリタに組み込む。
- **省略終止語の保持**: `ilmentufa` の `PARSE_TREE.md` と同様に、省略された終止語 (`cu`、`vau`、`boi` 等) が一致した空ノードを破棄せず `elided` として構文木へ残し、後段で省略スタイルを検査できるようにする。
- **`SI`、`SA`、`SU` の扱い**: 派生 PEG 文法では `*_sa` 規則が未参照または不整合になりやすいため、PEG 内の規則で消費する方式に加え、字句列上の前処理として消去するモード (`apply_erasure` 相当) を選択または併用できるようにする。

## 5. 後段仕様（仮）

後段は前段が生成した中間表現のみを読み、表層、品詞、構文木、統計違和感の検査を行う。

### 宣言的ルールと統一パターン照合 VM

標準ルールおよび `prh` 相当の辞書置換は、すべて宣言的定義から単一の照合計画またはバイトコード VM へコンパイルして 1 回の走査で評価する ([japanese-rule-ecosystem-and-descriptive-design.md](japanese-rule-ecosystem-and-descriptive-design.md#L14-L32))。
宣言的ルールは、文字列と正規表現 (`prh` の `expected`、`pattern`/`patterns`、`$1`、および `specs` 互換部分)、トークン列パターン（表層、品詞、活用、原形、確信度）、ロジバン構文木セレクタを条件として記述できる。
これにより `no_std` と `alloc` の環境および `wasm32-unknown-unknown` 上で依存を増やさずに高速かつ決定的に動作する。

### 記述的分析と統計的違和感検出

ツールの原則に基づき、通常の正誤ルールとは別に「言語分布の鏡」と「統計的違和感検出」を後段の独立機能として備える。

- **言語分布の鏡**: ら抜き表記、補助動詞の表記、漢字と仮名の割合、ロジバンの終止語省略率などを善悪判定せず集計表として出力する。
- **自己矛盾と違和感の検出**: 凍結した NPYLM 言語モデルにより、作品内で著しく確率の低い表現、綴りと文脈が近い表記揺れ候補、音素配列や語彙分布から外れた人工言語の誤字候補を提示する。
- **重大度の分離**: 統計的スコアに基づく指摘は決定的ルールによる `error` と混同しないよう、既定では `info` または `warning` として報告し、更新による境界変動が CI を不用意に止めないようにする。

### 外部拡張インターフェース

コアの宣言的表現で賄えない外部ルールや実験的検査のために、CLI およびホスト環境向けの 2 つの拡張口を用意する。

- **WASI コンポーネント拡張**: `wasm32-wasip1` または `wasm32-wasip2` としてコンパイルされたプラグインに対し、ホストが前段解析済みの中間表現を渡し、診断結果のみを受け取る（時刻、乱数、ネットワーク、不要な FS アクセスを遮断し決定性を維持する）。
- **JSONL UNIX フィルタ連鎖**: CLI 実行時に限り、中間表現の JSONL を標準入力から読み、診断 JSONL を標準出力へ返す外部実行ファイルをパイプで接続できる。

### 文脈スコープ制御と抑制

「ここでは指摘し、ここでは指摘しない」という要件を実現するため、後段は前段が付与した構造スパンと属性に基づいてスコープ規則を解決する。

- **領域セレクタとプロファイル切替**: `scope` (`prose`、`dialogue`、`quote`、`code` 等)、`speaker`、`register`、およびファイルパスを条件に、有効ルール群、重大度 (`error`、`warning`、`info`、`off`)、または閾値を CSS 的カスケードまたは優先順位表で切り替える。
- **本文非汚染型のサイドカー抑制**: 執筆中の原稿に無視コメントを書き込まずに済むよう、対象範囲の文脈ハッシュと理由を別ファイル（サイドカー抑制ファイル）へ記録し、承認済みの表現を永続的に抑制できるようにする。

## 6. 導入と運用ワークフロー（仮）

初期導入の障壁を下げつつ決定性を維持するため、利用開始から継続運用までのワークフローを次のように設計する。

### 小さい導入とラチェット型成長

1. **最小コアの既定動作**: 設定ファイルがない状態では、不正制御文字、括弧の対応崩れ、ロジバン構文エラーなどの表現を縛らない事実検査（またはエラーを出さない鏡モード）だけを動かす。
2. **観察と提案 (`init --observe`)**: 手元の原稿を一度走査し、常体と敬体の比率、表記揺れ上位候補、未知語候補をサマリ表示し、書き手が選んだ 1〜3 件だけを初期設定として生成する。
3. **ラチェット昇格と語彙ロック**: 新しい造語や採用したい表記規則が見つかった場合、書き手が承認したものだけを語彙ロックファイルまたは宣言ルール設定へ固定し、日常の Lint は凍結されたモデル、辞書、ロックファイルのみで実行する ([determinism-in-statistical-tokenizer.md](determinism-in-statistical-tokenizer.md#L56-L68))。

### キャッシュと並列処理

CLI はファイルを内容ハッシュ（設定、モデル、辞書、および入力内容の結合ハッシュ）でキャッシュし、未変更のファイルの再解析をスキップする。
実行時は読み込んだバイト列でそのままハッシュ照合を行い、textlint の `"content"` キャッシュ戦略で見られた同一ファイルの二重読込を避ける ([textlint-architecture-and-bottlenecks.md](textlint-architecture-and-bottlenecks.md#L173))。
ファイル間の処理は決定的な順序で結果を整列することを前提に並列実行し、個々のテキストの解析内部は決定的な単一経路で処理する。

## 7. 仮仕様における未決定事項（ADR 候補一覧）

本仮仕様を正式な仕様へ移すにあたり、以下の項目は個別の ADR として決定と検証を行う。

| ADR 候補テーマ | 決めるべき内容 | 参照調査 |
| --- | --- | --- |
| ワークスペースとクレート構成 | `panini-core` 等のクレート分割と `no_std + alloc` / `std` の境界、MSRV | [docs/specifications.md](../specifications.md#L17-L33) |
| 中間表現と JSONL スキーマ | スパン、トークン、構文木の厳密な型定義と JSONL レコード形式、遅延 `loc` 変換仕様 | [textlint-architecture-and-bottlenecks.md](textlint-architecture-and-bottlenecks.md#L225-L226) |
| 日本語前段のモデルと再実装仕様 | NPYLM の設計、点予測と辞書の結合仕様、品詞タグセット、モデルバイナリ形式と整数演算仕様 | [tokenizer-reimplementation-strategy.md](tokenizer-reimplementation-strategy.md#L37-L52) |
| 決定性とモデル更新運用 | タイブレーク全順序、固定シード学習仕様、語彙ロックと凍結ベースモデルの運用 | [determinism-in-statistical-tokenizer.md](determinism-in-statistical-tokenizer.md#L70-L77) |
| ロジバン前段と動的 PEG 仕様 | `camxes.peg` 系ベース文法、`zoi` 注釈、`SI`/`SA`/`SU` 消去方式、lujvo 分解の範囲 | [pre-design-technology-survey.md](pre-design-technology-survey.md#L64-L96) |
| Golem `.gm` 解析と連携仕様 | `.gm` 純 Rust パーサの範囲、ルビや注と数糖衣構文の中間表現、`manifest.toml` と `style.toml` の解決規則 | [golem-gm-format.md](golem-gm-format.md) |
| 文脈スコープとルール DSL | 構造スパン抽出規則、領域別プロファイル上書き規則、宣言的ルールフォーマット、`prh` 互換範囲 | [japanese-rule-ecosystem-and-descriptive-design.md](japanese-rule-ecosystem-and-descriptive-design.md#L105-L109) |
| 初期既定動作と `--fix` 方針 | ゼロコンフィグ時の既定ルール集合、`--fix` 対応の有無と再解析スコープ | [docs/idea.md](../idea.md#L165-L166) |
