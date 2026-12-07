# textlint と日本語に限らない校正ツールの方式と実装調査

本調査では、`textlint` や日本語に限定せず、英語、多言語、低資源言語、人工言語、およびソースコードを含む代表的な文章校正ツールとスペルチェッカー、文法検査器を対象に、検査方式、機能範囲、および内部実装を比較調査した。
設計上の教訓を抽出するため、`ghq` で取得した主要オープンソースリポジトリの実装と、学術および周辺ツールに関する Web 調査の結果を整理している。

## 1. 調査対象と調査方法

ローカル環境にリポジトリを取得してソースコードを直接確認した対象は、`Automattic/harper`、`errata-ai/vale`、`languagetool-org/languagetool`、`ltex-plus/ltex-ls-plus`、`retextjs/retext`、`syntax-tree/mdast-util-to-nlcst`、`redpen-cc/redpen`、`prh/prh`、`proofdict/proofdict`、`crate-ci/typos`、`nuspell/nuspell`、`GrammarSoft/cg3`、`amperser/proselint`、および `azu/nlp-pattern-match` の 14 リポジトリである。
これらに加えて、`CSpell`、`SymSpell`、`Hunspell`、`Divvun` と `GiellaLT`、`Bunkai`、`JUST Right!`、`GECToR`、およびロジバンパーサ群 (`jbofihe`、`camxes`、`ilmentufa`) については公開仕様と技術資料の Web 調査から方式を補った。
以下では、まず実装方式ごとの全体像を示し、続いて各アプローチの具体的実装、横断的な設計技術、`panini-lint` への示唆を述べる。

## 2. 検査方式の分類と全体像

既存の校正ツールは、テキストをどの表現水準 (文字、単語辞書、形態素と品詞、構文木、制約列、統計やニューラルモデル) で扱い、どのように規則を表現するかによって次の 6 系統に大別できる。

| 方式分類 | 主な対象言語と入力 | 代表ツール | 検査できること | 主な弱点 |
| --- | --- | --- | --- | --- |
| 表層パターンと辞書照合 | 日本語、英語、コード | `prh`、`proofdict`、`proselint`、`typos`、`CSpell` | 表記揺れ、禁止語、既知タイポ、簡易文脈置換 | 活用変化や係り受けを伴う文法誤りに弱い |
| 形態素と編集距離スペルチェック | 多言語 (屈折や膠着言語を含む) | `Hunspell`、`Nuspell`、`SymSpell` | 接辞展開を含む語単位の綴り正誤判定と修正候補提示 | 文脈や品詞の誤用、同音異義誤字を見抜けない |
| マークアップ AST と文書モデル走査 | 多形式マークアップ + 日本語や英語 | `textlint`、`retext`、`RedPen`、`Vale` | マークアップ除外、文長、表記統一、基本品詞列と文体検査 | ルール間の再走査負荷やプラグイン依存の肥大化が起きやすい |
| 品詞やチャンク解析と文法や制約規則 | 英語、多言語、少数言語 | `Harper`、`LanguageTool` と `LTeX+`、`VISL CG-3` | 一致誤り、語法、句読点、前後確率比較による混同語検出 | 辞書と品詞タガーと文法規則の構築と保守のコストが高い |
| 形式文法パーサ特化 | 人工言語 (ロジバン) | `jbofihe`、`camxes`、`ilmentufa` | 形態素境界、語類、文法構造の厳密な受理判定と構文木構築 | 項構造の意味的妥当性や文体検査は対象外 |
| 統計とニューラル GEC や LLM | 英語や多言語一般 | `GECToR` (Seq2Edit)、Seq2Seq、LLM | 語順や欠落を含む文全体の文法誤り訂正や自然な言い換え | 非決定性、推論コスト、計算環境制約 (`no_std` 非対応) |

## 3. 各方式の代表実装と仕組み

### 表層パターン、辞書照合、および識別子検査

表層パターン型は、設定ファイルや辞書に書いた文字列と正規表現を入力テキストへ照合し、表記統一や定型誤記を高速に検出する方式である。
形式構文や品詞解析を持たない代わりに、規則の追加が容易で動作も予測しやすい。

- **`prh` (`prh/prh`)**: TypeScript 製で、YAML ルールを段落単位 (`Paragraph`) で正規表現照合し、修正候補の提示と自動置換を行う (`lib/engine.ts:53-72`)。`pattern` 省略時には `spreadAlphaNum` が半角と全角や大文字小文字を自動展開し (`lib/rule.ts:73-80`)、`specs` でルール内に単体テストを同梱できる (`lib/rule.ts:65-69`)。段落内の `prh:disable` プラグマと範囲指定 (`includes` と `excludes`) により適用箇所を制御する (`lib/paragraph.ts:10-63`、`lib/engine.ts:74-113`)。
- **`proofdict` (`proofdict/proofdict`)**: YAML と JSON の用語辞書を `textlint` ルールおよび単体テスタへ変換する仕組みであり、タグ絞り込み (`allowTags` と `denyTags`) と `allows` 例外を持つ (`README.md:15-50`、`TagFilter.ts:15-27`)。`noun` タグ付きの語には `\b` 境界を補い、`{{COMBINATION_WORD}}` で `node-webkit` のようなハイフン結合語を誤検知から除外する (`proofdict-tester.ts:64-68, 84-142`、`AllowPatterns.ts:4-55`)。内部では 1 パターン 1 ルールへ分解して `prh` の `Engine` へ橋渡しする (`proofdict-tester.ts:46-78`)。
- **`proselint` (`amperser/proselint`)**: Python 製で、英語の修辞や冗長表現など 24 カテゴリのスタイル検査を提供する (`proselint/checks/__init__.py:5-33`)。品詞タガーは持たないが、正規表現エンジンを `google-re2` ベースの `Fast` (線形時間保証、`re2.Set` による `FastSet` 集合照合) と後方参照向けの `Fancy` (標準 `re`) に分け、語彙リストを 150 件単位のバッチへ分割して高速化している (`proselint/registry/checks/__init__.py:18`、`engine.py:117-233`)。引用符内を除外するかどうかの判定 (`allow_quotes`) には `bisect_left` による二分探索を用いる (`tools.py:190-245`)。
- **`crate-ci/typos`**: Rust 製のソースコード向けタイポ検査器であり、汎用辞書との編集距離ではなく「既知の誤綴りから修正候補への写像」だけに絞ることで誤検知を極小化している (`docs/design.md:27-32`)。`winnow` ベースのトークナイザで `XID_Continue` 列を抽出し、最初に識別子全体を完全ハッシュ `phf::Map` (`typos_dict::WORD`) と地域変種トライ (`typos_vars::VARS` / `dictgen::Trie`) で引き、未登録のときだけ `snake_case` や `camelCase` を単語分割して再照合する (`crates/typos/src/check.rs:25-45`、`tokens.rs:49-176, 880-947`)。UUID、URL、JWT、Base64、長い 16 進ハッシュなどはトークナイザ段階でスキップする (`tokens.rs:178-211`)。
- **`CSpell` (Web 調査)**: TypeScript 製のコードと文書向けスペルチェッカーであり、圧縮されたトライ構造 (`cspell-trie-lib`) に一般語とプログラミング言語の予約語を保持し、識別子の大小文字分割や複合語許可を組み合わせて検査する。

### 形態素と編集距離を用いたスペルチェック

単語単位のスペルチェックでは、辞書サイズを抑えつつ活用や複合語を扱う接辞圧縮型と、実行時の候補探索を定数時間へ近づける事前削除索引型の 2 系統が確立されている。

- **`Hunspell` と `Nuspell` (`nuspell/nuspell`)**: C++17 で `Hunspell` の `.aff` (接辞、複合語、文字置換規則) と `.dic` (語幹とフラグ) 互換実装を現代化したライブラリである (`src/nuspell/dictionary.hxx:45-68`)。`check_simple_word` が最大 2 接尾辞と 1 接頭辞の剥離組合せを試行し、一致しない場合は `check_compound` が複合語境界を探索する (`src/nuspell/checker.cxx:276-360, 1440-1600`)。候補生成 (`Suggester::suggest_priv`) は大文字小文字補正、置換表 (`rep_suggest`)、近接キー置換、1 文字編集群を実行し、良い候補が無ければ辞書の 3-gram 類似度と最左共通部分列 (LCS) による `ngram_suggest` を行う (`suggester.cxx:40-246, 912-1000`)。Unicode 境界とロケール大小文字変換には `ICU::uc` を必須依存とする (`CMakeLists.txt:19`、`unicode.hxx:36-120`)。
- **`SymSpell` (Web 調査)**: Symmetric Delete (対称削除) アルゴリズムにより、登録語から指定最大編集距離までの「削除のみ」のバリエーションを事前計算してハッシュ表へ格納し、実行時は入力語に対しても削除だけを生成して照合することで、Damerau-Levenshtein 編集距離ベースの候補検索を高速化する。

### マークアップ AST と文書モデル走査型

文書全体を対象とする校正ツールは、Markdown や LaTeX、ソースコードコメントなどの非自然言語領域を除外したうえで、文やトークン単位の検査を実行する。

- **`retext` と `mdast-util-to-nlcst` (`retextjs/retext`、`syntax-tree/mdast-util-to-nlcst`)**: JavaScript の `unified` エコシステム上で動作し、自然言語向けの具象構文木 (`nlcst`: `RootNode`、`ParagraphNode`、`SentenceNode`、`WordNode`、`WhiteSpaceNode`、`PunctuationNode`、`SourceNode`、`EmoticonNode`) を構築する (`retext/test.js:28-46`、`mdast-util-to-nlcst/lib/index.js:145-224`)。Markdown との橋渡しを行う `mdast-util-to-nlcst` は、`table` 等の無視対象 (`defaultIgnore`) を落とし、`inlineCode` (`defaultSource`) を自然言語トークン化しない `SourceNode` へ変換し、`toString` の文字長と `vfile-location` を用いて全ノードへ元位置 `position` を再付与する (`lib/index.js:63-64, 200-212, 299-369`)。ただし変換は `mdast` から `nlcst` への片方向のみである (`mdast-util-to-nlcst/readme.md:33-41`)。
- **`RedPen` (`redpen-cc/redpen`)**: Java 製で、Plain、Wiki、Markdown (`PegDown`)、LaTeX、AsciiDoc、Properties、Re:VIEW、reST の各パーサが共通モデル (`Document`、`Section`、`Paragraph`、`Sentence`、`TokenElement`) を構築する (`DocumentParser.java:73-94`、`Document.java:38-40`、`Sentence.java:36-63`)。日本語時は Lucene Kuromoji NEologd 版 (`NeologdJapaneseTokenizer`) で形態素、品詞階層、活用、読みを付与し、英語等では空白分割 (`WhiteSpaceTokenizer`) を使う (`Configuration.java:68-74`、`NeologdJapaneseTokenizer.java:35-89`)。文長制限、カタカナ表記揺れ (Levenshtein 距離)、助詞の連続 (`DoubledJoshiValidator`)、敬体常体混在などの組込み `Validator` 群に加え、Nashorn 経由の JavaScript ルールと `PreprocessorRule` (`SUPPRESS`) を備える (`ValidatorFactory.java:48-150`、`RedPen.java:153-162`)。
- **`Vale` (`errata-ai/vale`)**: Go 製のマルチフォーマット校正器であり、Markdown (`goldmark`)、HTML、reST、AsciiDoc、LaTeX、Typst (`typst2vast`)、Org、および Tree-sitter Wasm によるプログラムコード内のコメントを解析し、テキスト抽出ブロック `nlp.Block` を生成する (`internal/lint/md.go:22`、`typst.go:20`、`code/comments.go:166`、`nlp/provider.go:18-78`)。YAML で定義できる 12 種類の拡張ポイント (`existence`、`substitution`、`occurrence`、`repetition`、`consistency`、`conditional`、`capitalization`、`metric`、`readability`、`spelling`、`sequence`、`script`) を備える (`internal/check/manager.go` 配下の各実装)。特に `sequence` は `prose/v3` の Penn Treebank 品詞または Universal POS (`UPOS`) と前後語ウィンドウ (`Skip` と `Min`) や誤記箇所限定 (`Target`) を記述でき (`internal/check/sequence.go:16-77`)、`script` と `metric` は埋め込みスクリプト言語 `tengo` を 2 秒のタイムアウト制限付きで実行する (`internal/check/script.go:29, 100-173`)。
- **日本語周辺のその他ツール (`azu/nlp-pattern-match`、`Bunkai`、`JUST Right!`、一部 Web 調査)**: `azu/nlp-pattern-match` は `nlcst` 上で日本語や英語の形態素パターン照合を提供するライブラリである (`README.md:3-64`)。文境界判定に特化した `Bunkai` (Web 調査) は句点以外の改行や記号を含む日本語の文分割を補い、商用エンジンの `JUST Right!` (Web 調査) は係り受け構文解析を用いて主語と述語のねじれや修飾関係の破綻まで検査する。

### 品詞、チャンク、制約規則、確率モデルによる文法検査

誤字や表層語句にとどまらず文法誤りや文脈依存の誤用を捉えるシステムでは、品詞タグ付け、曖昧性解消、チャンク化、単一化、n-gram 統計が組み合わされる。

- **`Harper` (`Automattic/harper`)**: Rust 製のオフライン英語文法検査器であり、CLI、LSP (`harper-ls`)、および WebAssembly (`harper-wasm`) として単体動作する (`Cargo.toml:2`、`harper-wasm/Cargo.toml:9-16`)。入力を `Lrc<[char]>` に展開して `Token` (`Span<char>`) 列を抽出し (`harper-core/src/document.rs:18-21`)、辞書は `fst::Map` と `levenshtein_automata` (`EXPECTED_DISTANCE = 3`) による `FstDictionary` を用いる (`spell/fst_dictionary.rs:18-26`)。品詞と名詞句チャンク付けを行う `harper-brill` は、規則ベースの Brill タガー (`BrillTagger<FreqDict>`) に加え、Burn ベースのニューラル CPU チャンカー (`BurnChunkerCpu`) を LRU キャッシュ (`CachedChunker`) 付きで内蔵している (`harper-brill/src/lib.rs:9-57`)。検査規則は `Expr` パターンコンビネータと専用の自然言語検査言語 `Weir` で書かれ、`Weir` ファイル自体に `test` と `allows` アサーションを埋め込み、`Weirpack` として辞書ごと ZIP 配布できる (`weir/mod.rs:53-80`、`weir/ast.rs:61-66`、`weirpack/mod.rs:23-60`)。公式の比較表 (`COMPARISON.md:3-8`) では提案応答時間の目安を 10ms としている。
- **`LanguageTool` と `LTeX+` (`languagetool-org/languagetool`、`ltex-plus/ltex-ls-plus`)**: `LanguageTool` は Java 製の 30 言語以上向け文法検査器であり、SRX 規則による文分割 (`SRXSentenceTokenizer`)、`WordTokenizer` による単語分割、辞書ベース `Tagger`、初期 `Chunker`、`Disambiguator` による品詞曖昧性解消、後段 `Chunker` の順に `AnalyzedSentence` を構築する (`JLanguageTool.java:1016-1048`、`AnalyzedSentence.java:33-80`)。検査は `<pattern>`、`<antipattern>` (誤検知箇所の免疫化)、`<unify>` (`Unifier` による性や数や格の素性単一化)、`<filter>` を持つ XML パターンルール (`PatternRuleHandler.java`、`Unifier.java:33-59`) に加え、全文規則 (`TextLevelRule`) と `ConfusionProbabilityRule` (3-gram と 4-gram の言語モデル確率比による `their` と `there` 等の混同語検出、`ConfusionProbabilityRule.java:46, 325-336`) で行う。LSP サーバの `LTeX+` (`ltex-ls-plus`) は LaTeX、Markdown、Org、Typst 等の多様な記法を `AnnotatedTextBuilder` でプレーンテキストとマークアップ部へ分離し、`LanguageTool` の診断位置を元の文書位置へ戻す (`DocumentChecker.kt:166, 627-640`、`LtexTextDocumentItem.kt:162`)。
- **`VISL CG-3` と `Divvun` と `GiellaLT` (`GrammarSoft/cg3` と Web 調査)**: CG-3 (Constraint Grammar) は C++ 製の文脈制約書き換えエンジンであり、1 単語 (`Cohort`) に複数の曖昧な形態素読み (`Reading`) を持った状態でウィンドウ (`SingleWindow`) を構成し、固定点に到達するまで反復適用する (`GrammarApplicator_runRules.cpp:2949-3003`)。`ContextualTest` により左右の相対位置、走査 (`*`、`**`)、停止障壁 (`BARRIER`、`CBARRIER`)、全読み一致条件 (`C`)、依存親子の参照 (`p`、`c`) を評価し、`SELECT` や `REMOVE` による曖昧性解消と `ADD`、`MAP`、`SUBSTITUTE` による誤りタグ付けを統一機構で実行する (`manual/rules.xml:22-80`、`GrammarApplicator_runContextualTest.cpp:31-137`)。北欧と先住民族言語のインフラである `GiellaLT` と `Divvun` (Web 調査) では、HFST や Foma の有限状態トランスデューサ (FST) による形態素解析と `CG-3` を組み合わせ、大規模コーパスに乏しい低資源で屈折の豊かな言語に対しても高精度で決定的な文法検査器を実現している。

### 人工言語パーサとニューラル、LLM アプローチ

- **ロジバン構文チェッカー (`jbofihe`、`camxes`、`ilmentufa`、Web 調査)**: `jbofihe` (C) や `camxes` / `ilmentufa` (PEG) は、`cmavo`、`gismu`、`lujvo` の形態素境界と文法の厳密な受理判定、語類 (`selma'o`) タグ付け、具象構文木の生成を行う。一方で、項構造 (`sumti` プレース) の意味論的整合性検査までは行わない。
- **統計的、ニューラル GEC と LLM (`GECToR` など、Web 調査)**: 伝統的な Seq2Seq 翻訳型は文全体を生成し直すため正しい表現まで改変する過修正と遅延が課題であった。`GECToR` (Sequence-to-Edit) は Transformer エンコーダ上で各トークンに対し `$KEEP`、`$DELETE`、`$APPEND_t`、`$REPLACE_t` の編集タグを並列分類して反復適用する方式を採り、過修正を抑えつつ Seq2Seq より高速に推論する。LLM 型は高い文脈理解を持つ一方、非決定性、推論コスト、オフラインや `no_std` 環境への非適合が制約となる。

## 4. 横断的な実装パターンの分析

複数ツールのソースコードを横断して見ると、マークアップ連携、オフセット写像、誤検知抑制、高速化の 4 点に明確な共通パターンと差異が現れている。

### マークアップ分離とオフセット逆写像

校正エンジン本体をマークアップ記法から独立させつつ、元ファイルの正確な位置に診断を返すための実装方法は次の 5 パターンに分類できる。

1. **片方向 AST 変換と位置再付与 (`mdast-util-to-nlcst`)**: Markdown AST の文字列を結合し直してから `nlcst` パーサへ通し、`vfile-location` で位置を再計算する (`mdast-util-to-nlcst/lib/index.js:299-321`)。ただし元書式との間に 1 対 1 の可逆変換はない。
2. **マークアップ記録付きプレーンテキスト写像 (`LanguageTool` と `LTeX+`、`Vale`)**: `LanguageTool` の `AnnotatedText` は平文位置とマークアップ込み位置の写像テーブルを保持する (`AnnotatedText.java:43-44`)。`Vale` でもインライン装飾を除いた抽出文字列に対し、`nlp.Run` の列を保持して元位置を割り出し、再構築不能時は `subInplace` で文字を空白へマスクして文字長を保つ戦略を併用している (`nlp/provider.go:55-61`、`lint/walk.go:772-949, 1275`)。
3. **抽出領域マスキングと位置シフト (`Harper` の `Mask<M, P>`)**: `Masker` がコメントや LaTeX 本文などの許可スパン列だけを返し、自然言語パーサ `P` が各断片を独立に解析した後に全トークンのスパンへ `span.start` を加算し、改行を跨ぐ区間には `ParagraphBreak` を補う (`harper-core/src/parsers/mask.rs:6-58`)。
4. **文字単位の論理消去と行オフセット表 (`RedPen`)**: `Line` の各文字に有効フラグを持たせて非テキスト箇所を論理消去 (`erase`) し、`Sentence.offsetMap` (`LineOffset`) で抽出文中の文字位置を元の行と列へ戻す (`Line.java:24-88`、`Sentence.java:36-63`)。
5. **非破壊具象構文木 (CST) とバイト幅累積 (`Golem` など)**: トリビアを含めて元文書と同一バイト列を復元できる CST を持ち、走査時にバイト幅を積算して元スパンを得る。

### 非テキスト要素に対するダミープレースホルダ技法

マークアップのインライン要素 (数式 `$x$`、参照 `\cite{}`、インラインコードなど) を単純に削除すると、前後の単語が不自然に連結されて品詞配列や文法検査が誤作動する。
これに対し、`LTeX+` (`ltex-ls-plus`) の実装は極めて実践的な解法を示している。
`DummyGenerator` (`DummyGenerator.kt:11-58`) は単数や複数や母音始まり (`Ina` vs `Dummy`) などの文法的素性に応じたダミー語を言語別に生成し、`CodeAnnotatedTextBuilder` (`CodeAnnotatedTextBuilder.kt:39-69`) が文書内で単調増加する連番 (`Dummy0`, `Dummy1`) を振ることで「隣接数式どうしが重複語誤検知 (`Dummy Dummy`) を起こす問題」を防いでいる。
さらに `DictionaryMasker` が複数語辞書エントリへの変換を `build()` 段階まで遅延させ、改行や LaTeX アクセント命令を跨ぐ語句を結合後に保護している点も注目に値する。

### ルール表現力と最適化および誤検知対策

ルールエンジンの実装には、表現力と性能を両立するための工夫が集中している。

- **多段プレフィルタと索引化**: `Vale` は抽出ブロックごとに小文字化済み文字列 `Lower` を 1 回だけ計算してリテラル事前照合 (`MightMatch`) で不要な正規表現を弾き (`nlp/provider.go:35-38`、`existence.go:209`)、`Sequence` でも正規表現をルール構築時に 1 度だけコンパイルする (`sequence.go:49-52`)。`LanguageTool` は `AnalyzedSentence` 内で非空白トークンの表層、レンマ、POS の逆引き索引を共有キャッシュし (`AnalyzedSentence.java:41-43, 75-79`)、パターン照合でも `anchorHint` で候補位置を絞る。`proselint` は複数語句パターンを `re2.Set` (`FastSet`) へまとめて単一パスで照合する。
- **コンテキスト保護と例外処理**: 規則から意図的な引用や例外を逃がすため、`Vale` はインライン範囲表 `Inline` (`nlp/provider.go:64`) と `Scope` / `Exceptions` / `Vocab`、`LanguageTool` は `<antipattern>` によるトークン免疫化、`typos` はハッシュや URL 等のトークン除外と全識別子一致優先、`proselint` は引用範囲 `quote_bounds`、`proofdict` は結合語 `allows` をそれぞれ備えている。
- **インクリメンタル再計算と並列分離**: `LTeX+` は段落単位 (`\n\n`) にスライスして `FragmentCache` でキャッシュし、未キャッシュの連続段落だけを結合して再検査する (`DocumentChecker.kt:648, 734`)。`Vale` は状態を持たない 7 種のルールを 4KB 以上のブロックで並列実行しつつ、`consistency` のような文書横断状態を持つルールを直列に分離して実行する (`internal/lint/lint.go:645-653`)。

## 5. `panini-lint` 設計への示唆

本調査から、`panini-lint` の要件 (Rust、`no_std` と `alloc`、決定性、多様な入力と多言語、記述的ルールの尊重) に直接活かせる設計知見が 5 点得られた。

1. **文法的素性付き単調プレースホルダと `Mask` の併用**: Markdown のインラインコードや Golem `.gm` の `[= 式]`、`##N##`、`[cite]` に対しては、`Harper` の `Mask` による位置シフトと `LTeX+` の `DummyGenerator` (`CodeAnnotatedTextBuilder` の単調連番と遅延マスク) に着想を得た「品詞と単調 ID を持つ非リテラルトークン」を前段で挟むことで、助詞接続や重複語検出の誤検知を防げる。
2. **自己テスト内蔵の宣言的パターン DSL**: `Harper` の `Weir` (`test` と `allows` 埋め込み) と `prh` / `proofdict` の `specs`、さらに `Vale` の `Sequence` (`Target` による指摘範囲の限定、`Skip` によるウィンドウ指定、`Negate` による否定) と `CG-3` の `BARRIER` や全読み一致条件を統合すると、外部プラグインを実行せずに高い表現力と検証容易性を持つ統一ルール形式を設計できる。
3. **状態非依存ルールと文書横断ルールの実行分離**: `Vale` がステートレス検査とステートフル検査 (`consistency` や `metric`) を分離して決定性と並列性を両立しているように、`panini-lint` でも統一照合 VM の実行単位を「文」「段落」「文書全体」へ明確に分けるべきである。
4. **事前計算索引と線形時間マッチング**: `LanguageTool` の `AnalyzedSentence` のようなトークン、レンマ、品詞の索引と、`Vale` のリテラル事前フィルタや `proselint` の `re2` / Aho-Corasick 的集合照合を採用することで、数百から数千のルールを 1 パスに近い速度で決定的に評価できる。
5. **スクリプト言語の制約と決定性**: `Vale` は拡張性のため `tengo` に 2 秒のタイムアウトを設けているが、WASM や `no_std` と厳密な決定性を最重視する `panini-lint` では、宣言的マッチャ (`Expr` と `Weir` や `CG-3` 相当の制約言語) を主軸に据える方が設計要件と整合する。
