# textlint と関連ライブラリの設計とボトルネック

本調査は、`panini-lint` の設計判断に向けた基礎資料として、textlint 本体と日本語向け関連ライブラリの設計、直近の高速化施策、設計上残っているボトルネックと最適化の余地を整理したものである。
調査は 2026 年 12 月 6 日時点で `ghq` により取得した各リポジトリのソースコード、設計ドキュメント、リリースブログ、および Web 検索結果に基づいている。

なお、`sentence-splitter` はローカルの作業ツリーが旧検証ブランチ (`a3e0366`、`perf/source-code-paragraph-only`) を指していたため、v5.1.0 以降の設計確認には同リポジトリの `origin/master` (`e5c308c`) を参照した。

## 調査対象の一覧

textlint の実行基盤と日本語エコシステムを構成する対象リポジトリの一覧は次のとおりである。

| リポジトリ | 参照リビジョン | 主な役割 | ローカルパス (`~/repositories/src/github.com/...`) |
| --- | --- | --- | --- |
| `textlint/textlint` | `06a64b071` (`master`) | CLI、設定読込、実行制御、`@textlint/kernel`、自前パーサ | `textlint/textlint` |
| `azu/kuromojin` | `4b62c4a` (`master`, v3.1.0) | 独自辞書と解析器による形態素解析、キャッシュ | `azu/kuromojin` |
| `takuyaa/kuromoji.js` | `71ea847` (`master`) | 従来の JavaScript 形態素解析器 | `takuyaa/kuromoji.js` |
| `textlint-rule/sentence-splitter` | `a3e0366` / `origin/master` (`e5c308c`, v5.1.0) | `TxtParagraphNode` からの文分割 | `textlint-rule/sentence-splitter` |
| `textlint-ja/textlint-rule-preset-ja-technical-writing` | `3a9833d` (`master`, v12.1.0) | 技術文書向け日本語ルールプリセット | `textlint-ja/textlint-rule-preset-ja-technical-writing` |
| `textlint-ja/textlint-rule-preset-jtf-style` | `9bed7a0` (`master`, v3.1.0) | JTF スタイルガイド準拠プリセット | `textlint-ja/textlint-rule-preset-jtf-style` |
| `textlint-ja/textlint-rule-no-doubled-joshi` | `4d4e95e` (`master`) | 同一助詞の連続出現を検出するルール | `textlint-ja/textlint-rule-no-doubled-joshi` |
| `textlint-ja/textlint-rule-no-mix-dearu-desumasu` | `86a115a` (`master`) | 敬体と常体の混在を検出するルール | `textlint-ja/textlint-rule-no-mix-dearu-desumasu` |
| `textlint-ja/textlint-rule-ja-no-redundant-expression` | `22e4b74` (`master`) | 冗長な表現を検出するルール | `textlint-ja/textlint-rule-ja-no-redundant-expression` |
| `lostandfound/textlint-rule-ja-hiragana-fukushi` | `b53570f` (`master`) | 漢字表記の副詞をひらがなへ開くルール | `lostandfound/textlint-rule-ja-hiragana-fukushi` |
| `textlint-ja/analyze-desumasu-dearu` | `6e70176` (`master`, v6.0.2) | 文末の敬体と常体を判定するライブラリ | `textlint-ja/analyze-desumasu-dearu` |
| `azu/nlp-pattern-match` | `2b3dc53` (`master`) | `nlcst-parse-japanese` とパターン照合 | `azu/nlp-pattern-match` |
| `textlint-rule/textlint-rule-prh` | `ed251f8` (`master`) | YAML 辞書による表記統一ルール | `textlint-rule/textlint-rule-prh` |

## textlint 本体の設計

textlint は自然言語のためのプラガブルな Lint ツールであり、コア自身はマークアップ言語にも自然言語にも依存しない設計を採っている (`textlint/docs/products/textlint/product.ja.md:7-14,105`)。
以下では、各パスの先頭に「調査対象の一覧」の略称またはリポジトリ名を付記して根拠を示し、パッケージの責務分離と実行パイプラインの構造を確認する。

### パッケージ分離と共通 AST

textlint はファイル探索や設定管理を担う CLI 層 (`textlint/packages/textlint`) と、環境に依存しない純粋 JavaScript の実行エンジンである `@textlint/kernel` に分離されている (`textlint/packages/@textlint/kernel/src/textlint-kernel.ts:41-53`)。
カーネルは仮想パス (`filePath`) と文字列のみを受け取るため、Node.js だけでなくブラウザや拡張機能でもそのまま動作する (`textlint/docs/products/textlint/product.ja.md:56-59,110`)。

文書形式の違いはプラグインが吸収し、すべての入力を共通の抽象構文木である `TxtAST` に変換する (`textlint/docs/products/textlint/product.ja.md:65-67`)。
`TxtAST` の各ノード (`TxtNode`) は `type`、`raw`、`range`、`loc` を必須プロパティとして持ち、シリアライズ可能なプレーンなオブジェクトとして定義される (`textlint/docs/txtnode.md:30-79`、`textlint/docs/products/textlint/features/markdown-parsing/design.ja.md:149-157`)。
また、共通ノード型は PascalCase で命名され、特定形式に固有の拡張ノードは小文字で始まる命名規約により形式横断の互換性を区別する (`textlint/docs/products/textlint/product.ja.md:81`)。

しかし、この設計原則には、カーネルがマークアップ内の自然言語を解釈しないという前提がある (`textlint/docs/products/textlint/product.ja.md:10`)。
ルールは `TxtAST` とテキストを包む `TextlintSourceCode` しか受け取らず、言語固有のトークン列や構文情報をカーネル側で共有する枠組みは持たない (`textlint/packages/@textlint/kernel/src/context/TextlintRuleContextImpl.ts:77-93`)。

### 実行パイプラインとデータフロー

CLI からルール実行、後処理に至るデータの流れは次の図のとおりである。

```mermaid
flowchart TD
    A["CLI / createLinter"] --> B["searchFiles (globSync)"]
    B --> C["ExecuteFileBackerManager + CacheBacker"]
    C --> D["fs.readFileSync で順番時に読込"]
    D --> E["プラグイン preProcess (TxtAST 生成)"]
    E --> F{"実行モード"}
    F -- "lintText" --> G["LinterProcessor: 1回走査で全ルールを並列 Promise 実行"]
    F -- "fixText" --> H["FixerProcessor: 修正可能ルールを1件ずつ直列実行"]
    H --> I{"修正発生?"}
    I -- "Yes" --> J["sourceText 更新し次ルール前に再パース"]
    J --> H
    I -- "No" --> K["AST 再利用して次ルールへ"]
    K --> H
    G --> L["postProcess + MessageProcessManager"]
    H --> L
    L --> M["CacheBacker 更新 / formatter / ファイル書込"]
```

通常の Lint では、`LinterProcessor` が `LinterTask` へ全ルールとフィルタールールを登録し、`TraverseController.traverse` で `TxtAST` を 1 回走査して各ノードのリスナーを発火する (`textlint/packages/@textlint/kernel/src/linter/linter-processor.ts:49-56`、`textlint/packages/@textlint/kernel/src/task/textlint-core-task.ts:186-206`)。
このとき `PromiseEventEmitter.emit` は、Promise を返した非同期リスナーだけを `promiseQueue` に積み、`TaskRunner.process` が `Promise.all` で完了を待機する (`textlint/packages/@textlint/kernel/src/task/promise-event-emitter.ts:78-91`、`textlint/packages/@textlint/kernel/src/task/task-runner.ts:15-30`)。

一方、自動修正 (`--fix`) では修正位置の衝突を防ぐため、`FixerProcessor` が `fixableDescriptors` を 1 ルールずつ `for...of` ループで直列実行する (`textlint/packages/@textlint/kernel/src/fixer/fixer-processor.ts:79-146`)。
各反復では対象ルール 1 件と全フィルタールールを実行して `applyFixesToSourceCode` でテキストへ適用し、変更が生じた場合にのみ次のルールの前に再パースを行う (`textlint/packages/@textlint/kernel/src/fixer/fixer-processor.ts:80-96,140-145`)。

## 関連ライブラリの設計

textlint の処理時間の大部分はパーサと日本語向けエコシステムが占めており、周辺ライブラリは独自のデータ構造で高速化を図っている。

### パーサと文分割

`@textlint/markdown-to-ast` は v16.0.0 で remark 依存を廃止し、CommonMark 0.31.2 と GFM に準拠した自前パーサへ移行した (`textlint/website/blog/2026-11-15-textlint-16.md:207-208`)。
内部ではノードの各フィールドをモジュールレベルの型付き配列に保持する配列の構造体 (SoA) のノードプールを用い、出力フェーズでのみ `TxtNode` オブジェクトを組み立てる (`textlint/docs/products/textlint/features/markdown-parsing/design.ja.md:47-62,149-165`)。

同様に `sentence-splitter` も `origin/master` の v5.1.0 で設計を刷新した (`sentence-splitter (origin/master):src/sentence-splitter.ts:96-105`)。
旧実装 (ローカルの v5.0.1 系 `a3e0366`) では文字単位ループと `input.split("")` による 1 文字配列生成が走っていた (`sentence-splitter:src/sentence-splitter.ts:204-283`、`sentence-splitter:src/parser/SourceCode.ts:22-29`)。
これに対し v5.1.0 の `scanner.ts` はテキストを走査して平坦な `Int32Array` (`[kind, a, b]`) のみを出力し、`builder.ts` が最後の 1 回だけ `Sentence` などのオブジェクトと `loc` を構築する (`sentence-splitter (origin/master):src/parser/scanner.ts:24-61`、`sentence-splitter (origin/master):src/parser/builder.ts:69-85,134-184`)。

### 日本語形態素解析とラッパー

従来の `kuromoji.js` は 12 個の `.dat.gz` ファイルを個別展開し、解析のたびに `SurrogateAwareString` や `ViterbiNode` オブジェクト、部分文字列 `sentence.slice(pos)` を生成するため、辞書読込と GC の負荷が極めて高かった (`kuromoji.js/src/loader/DictionaryLoader.js:47-125`、`kuromoji.js/src/viterbi/ViterbiBuilder.js:42-67`)。

これに対し `kuromojin` v3.1.0 は `kuromoji.js` 依存を完全に外し、独自の単一辞書ファイル `kuromojin.dict` と独自 `Analyzer` を実装した (`textlint/website/blog/2026-11-23-textlint-performance.md:127-128`、`kuromojin/src/analyzer/loader/kuromojinFormat.ts:11-33`)。
設計上の特徴は次の 4 点に集約される。

- **並列展開とゼロコピー辞書**: 先頭 12 バイトのヘッダと JSON 目次に続いて各パートを独立した gzip ストリームとして配置し、Node.js では `zlib.gunzip`、ブラウザでは `DecompressionStream` で並列展開する (`kuromojin/src/analyzer/loader/kuromojinFormat.ts:151-219`、`kuromojin/src/analyzer/loader/platform.ts:28-51`)。
- **幅優先 UTF-16 `CharTrie` とデータ圧縮**: Double-Array を廃止して `Uint16Array` と `Int32Array` による `CharTrie` へ置換し、単語 ID を `BitSet.countBelow` で算出するとともに、連接コストや索引を差分圧縮およびプレーン圧縮で格納している (`kuromojin/src/analyzer/CharTrie.ts:13-73`、`kuromojin/src/analyzer/loader/kuromojinFormat.ts:136-148`)。
- **インプレース Viterbi と SoA 配列**: `Analyzer` は候補をオブジェクト化せず型付き配列の列 (`nodeEntry`、`nodeStart`、`nodeEnd` 等) に書き込み、返却トークンのみをオブジェクトとして生成する (`kuromojin/src/analyzer/Analyzer.ts:13-22,172-375`)。
- **プロセス内 LRU キャッシュ**: モジュール変数に双方向連結リスト付き `LeastRecentlyUsedMap` (上限 1,000 件) とロード Promise を保持し、同一テキストと辞書バージョンの組に対するトークンを再利用する (`kuromojin/src/LeastRecentlyUsedMap.ts:18-73`、`kuromojin/src/kuromojin.ts:187-221`)。

### 日本語ルールと補助ライブラリ

調査した主要日本語ルールと補助ライブラリでは、形態素解析や文分割の呼び出し単位がパッケージごとに異なっている。
下の表の根拠欄は、各行の左端に示すパッケージ内の相対パスを示す。

| パッケージ | 呼び出し単位 | 主な内部処理と依存 | 根拠 |
| --- | --- | --- | --- |
| `textlint-rule-preset-ja-technical-writing` | 23 ルールの集合 | `preset-jtf-style` からは `2.2.2` のみ使用し、各ルールを独立実行 | `lib/textlint-rule-preset-ja-technical-writing.js:3-29` |
| `textlint-rule-preset-jtf-style` | 全ルールが個別に `Str` 等を購読 | v3.1.0 で `prh` 依存を削除し、`anyPattern` による一括スキップを導入 | `src/index.js:3-48`、`src/util/dictionary-checker.js:108-161` |
| `textlint-rule-no-doubled-joshi` | `Paragraph` で `splitAST`、各 `Sentence` で `tokenize` | `StringSource` で `Code` を `"ー"` に置換後、`kuromojin` (`^3.1.0`) を呼出 | `src/no-doubled-joshi.ts:200-228` |
| `textlint-rule-no-mix-dearu-desumasu` | `Header`、`ListItem`、`Paragraph` 単位 | `analyze-desumasu-dearu` (`^5.0.2`) をキュー直列化して呼出 | `src/no-mix-dearu-desumasu.js:61-86`、`src/MixedChecker.js:21-50` |
| `textlint-rule-ja-no-redundant-expression` | `Paragraph` 単位で `tokenize` | `StringSource` 文字列化後、`kuromojin` (`^3.1.0`) と `morpheme-match-all` を実行 | `src/index.ts:170-175` |
| `textlint-rule-ja-hiragana-fukushi` | `Str` 単位で `tokenize` | ファイルごとの初期化時に 1,206 行の YAML 読込と `kuromojin` (`^2.1.1`) 呼出 | `src/index.js:38-46`、`package.json:34-35` |
| `analyze-desumasu-dearu` | 呼び出し元が渡す `text` 単位 | v6.0.2 で `kuromojin` (`^3.1.0`) を直接呼び、`analyzeDesumasu` と `analyzeDearu` は別個に実行 | `src/analyze.ts:143-146,200-215` |
| `azu/nlp-pattern-match` | 行単位などで `nlcst-parse-japanese` | `kuromojin` (`^1.4.0`) を利用し、NLCST 木と文字配列を都度構築 | `packages/nlcst-parse-japanese/src/nlcst-parse-japanese.ts:228-311` |
| `textlint-rule-prh` | `Str` と `CodeBlock` 単位 | 初期化時に YAML をマージして `prhEngine` を生成し、`CodeBlock` は `@babel/parser` で解析 | `src/textlint-rule-prh.js:185-286` |

## textlint v16 系と周辺ライブラリで解消されたボトルネック

2026 年 11 月の textlint v16.0.0 から v16.1.4 にかけての改修と周辺ライブラリの更新により、API 互換性を保ったまま大幅な高速化と省メモリ化が達成された。
公式ブログのベンチマーク (Node.js 22.23.5、4 CPU、3 回実行の中央値) では、MDN Web Docs 日本語訳 (10,452 ファイル) への `preset-jtf-style` 実行が 75.5 秒 (1,022 MB) から 7.17 秒 (475 MB) へ、`js-primer` (105 ファイル) への `preset-ja-technical-writing` 実行が 40.6 秒 (905 MB) から 4.10 秒 (290 MB) へ短縮されている (`textlint/website/blog/2026-11-23-textlint-performance.md:16-18,235`)。

各コンポーネントで解消された具体的なボトルネックは次のとおりである。

| 対象 | リリースと PR | 解消したボトルネックと手法 | 公開されている改善数値 |
| --- | --- | --- | --- |
| Markdown パーサ | textlint v16.0.0 (`#2188`) | remark 廃止、依存 96 パッケージ削減、型付き配列プールによる自前パース | `js-primer` パース: 1,070 ms → 18 ms (`textlint/website/blog/2026-11-15-textlint-16.md:57,61`) |
| AST 走査と発火 | textlint v16.0.0 (`#2202`) | 非 Promise 時の配列と `Promise.all` 生成回避、WeakMap 排除、`TxtElement` ラッパー廃止 | 2,691 ファイル no-op: 696 ms → 約 490 ms (`textlint/website/blog/2026-11-23-textlint-performance.md:86`) |
| 出力と起動時間 | textlint v16.1.1 (`#2214`, `#2218`, `#2219`) | `--mcp` 時のみ MCP サーバを動的読込、`stylish` 計測キャッシュ、`read-package-up` 置換 | `--version`: 300 ms → 約 150 ms、整形: 4.7 s → 0.66 s (`textlint/website/blog/2026-11-23-textlint-performance.md:90-92`) |
| ファイル I/O 制御 | textlint v16.1.2 (`#2222`) | `ExecuteFileBackerManager` で同時処理数を最大 8 に制限し、順番時に `fs.readFileSync` | MDN 日本語訳: 7.78 s → 6.67 s、peak RSS: 980 MB → 713 MB (`textlint/website/blog/2026-11-23-textlint-performance.md:96`) |
| GC と old 世代滞留 | textlint v16.1.2 (`#2227`) | `TextlintRuleContextImpl` 等のメソッドをファクトリ返却に変更し V8 pretenuring 回避 | MDN 日本語訳 minor GC pause: 約 470 ms → 約 210 ms (`textlint/website/blog/2026-11-23-textlint-performance.md:97-101`) |
| `--fix` 処理 | textlint v16.1.3 (`#2233`) | 修正時のみ再パース、`applyFixesToSourceCode` を `slice` 結合へ変更 | MDN 日本語訳 `--fix --dry-run`: 33.2 s → 18.4 s (`textlint/website/blog/2026-11-23-textlint-performance.md:105`) |
| `sentence-splitter` | v5.1.0 (`#70`) | 段落テキストのみ保持し、平坦な `Int32Array` スキャナでノードを 1 回生成 | `splitAST()`: v5.0.0 比 1,300〜1,600 倍 (`textlint/website/blog/2026-11-23-textlint-performance.md:120`) |
| `kuromojin` | v3.1.0 | 単一辞書 `kuromojin.dict` と独自 SoA `Analyzer` による解析と省メモリ化 | 辞書読込: 440 ms → 51 ms、メモリ: 182 MB → 27.2 MB (`textlint/website/blog/2026-11-23-textlint-performance.md:132-135`) |
| `preset-jtf-style` | v3.1.0 | 正規表現の事前コンパイル、`anyPattern` と文字判定による早期スキップ、`prh` 削除 | MDN 日本語訳ベンチ: 36.0 s → 10.1 s (`textlint/website/blog/2026-11-23-textlint-performance.md:147-150`) |

## 設計上残っている構造的ボトルネックと最適化の余地

v16 系までの最適化は「ルール API と `TxtAST` を変えない」という制約の下で行われた (`textlint/website/blog/2026-11-23-textlint-performance.md:43-46`)。
そのため、コードベースにはアーキテクチャに根ざした構造的ボトルネックと、互換性を保ったまま改善できる余地の両方が残っている。

### 構造上残る 5 つのボトルネック

第一に、ルール間での前処理と形態素解析の非共有である。
カーネルはルールへ `TextlintSourceCode` のみを渡し、共有の解析結果や共有設定を受け渡す機構を持たない (`textlint/packages/@textlint/kernel/src/context/TextlintRuleContextImpl.ts:77-93`、`textlint/docs/products/textlint/features/markdown-parsing/design.ja.md:305-307`)。
そのため、各ルールが `Paragraph`、`Sentence`、`Str` といった異なる単位で `kuromojin` や `sentence-splitter` を独立に呼び出し、`kuromojin` の LRU キャッシュ (キーは入力文字列の完全一致、上限 1,000 件) が効かずに同一文章が何度も解析される (`kuromojin/src/kuromojin.ts:199-221`)。
公式ブログの `--profile` 計測例でも、`js-primer` への `preset-ja-technical-writing` 実行時間 5,871.34 ms のうち `parse` は 1.3% に過ぎず、ルール実行が 78.8% (4,623.91 ms) を占めている (`textlint/website/blog/2026-11-23-textlint-performance.md:167-179`)。

第二に、npm 依存関係による辞書とキャッシュの分断、およびルール初期化コストである。
`kuromojin` は辞書と LRU キャッシュを `globalThis` ではなくモジュール変数に保持するため、依存バージョンが異なるパッケージが混在すると `node_modules` 内に複数コピーが配置され、辞書読込もキャッシュも共有されない (`kuromojin/src/kuromojin.ts:187-202`、`kuromojin/README.md:357-368`)。
実際、`textlint-rule-ja-hiragana-fukushi` は `kuromojin: ^2.1.1`、`nlcst-parse-japanese` は `kuromojin: ^1.4.0` に依存しており、最新の `^3.1.0` 依存ルールと併用すると別モジュールとして読み込まれる (`textlint-rule-ja-hiragana-fukushi/package.json:34`、`nlp-pattern-match/packages/nlcst-parse-japanese/package.json:45`)。
さらに、ルール API がラン全体で 1 回だけ初期化するフックを持たず、ファイルごとに `TextLintCoreTask._setupRules` が `ruleCreator` を呼ぶため、モジュールキャッシュを持たない `ja-hiragana-fukushi` や `textlint-rule-prh` のようなルールではファイル数ぶん YAML パースや辞書構築が繰り返される (`textlint/packages/@textlint/kernel/src/task/linter-task.ts:48-58`、`textlint-rule-ja-hiragana-fukushi/src/index.js:38-40`、`textlint-rule-prh/src/textlint-rule-prh.js:185-196`)。

第三に、シングルスレッド実行と並列化の難しさである。
CLI は単一スレッドで基本 1 ファイルずつ処理しており (`textlint/packages/textlint/src/engine/execute-file-backer-manager.ts:6-12`)、v11.4.0 で実験導入された `--parallel` と `--maxConcurrency` は v14.0.0 で削除された (`textlint/website/blog/2024-02-03-textlint-14.md:42-50`)。
外部パッケージのルールが個別に辞書や状態をロードする設計に加え、`TextlintKernelOptions` が関数やクラスインスタンスを直接受け取るため Worker Threads へ `postMessage` で転送できず、スレッドごとのルールと辞書の再ロードコストが並列化の障壁として残っている (`textlint/packages/@textlint/kernel/src/textlint-kernel-interface.ts:18-52`、`textlint/website/blog/2026-11-23-textlint-performance.md:247-250`)。

第四に、`TxtAST` 規約とトラバース方式に由来するオーバーヘッドである。
`@textlint/markdown-to-ast` と `sentence-splitter` は内部で型付き配列を使っても、互換性とシリアライズ性のため出力時に全ノードをプレーンな JS オブジェクトとして生成し、`raw` と `loc` を先行計算する (`textlint/docs/products/textlint/features/markdown-parsing/design.ja.md:149-157,282-286`、`sentence-splitter (origin/master):src/parser/builder.ts:134-184`)。
カーネルの走査でも全ノードの `enter` で `Object.defineProperty(node, "parent", ...)` を実行し、`ast-traverse` が毎回 `Object.keys(node)` で全プロパティを調べる (`textlint/packages/@textlint/kernel/src/task/textlint-core-task.ts:188-189`、`textlint/packages/@textlint/ast-traverse/src/index.ts:128-147`)。

第五に、`kuromojin` とルール個別の実装コストである。
`kuromojin` v3.1.0 でもトークナイズ結果の返却時には `Token` オブジェクトと `surface_form` 文字列を全トークンぶん生成し、`pos` しか見ないルールでも `reading` や `basic_form` などの全フィールドが展開される (`kuromojin/src/analyzer/Analyzer.ts:356-374`、`kuromojin/src/analyzer/loader/kuromojinFormat.ts:108-128`)。
また `preset-jtf-style` 3.1.0 は `anyPattern` ヒット時に辞書全件を逐次 `exec` し (`textlint-rule-preset-jtf-style/src/util/dictionary-checker.js:51-64,93-102`)、`nlcst-parse-japanese` は行単位で NLCST 木とサロゲートペア配列を再構築する (`nlp-pattern-match/packages/nlcst-parse-japanese/src/nlcst-parse-japanese.ts:51-53,228-311`)。

### 互換を保って改善できる余地と設計変更が要る余地

ソースコード精査により判明した未解消箇所のうち、既存 API 互換の範囲で最適化できる項目と設計変更が必要な項目を次の表に整理する。

| 分類 | 対象箇所 | 原因とコスト | 最適化の余地 |
| --- | --- | --- | --- |
| 互換内で可能 | `textlint/packages/@textlint/kernel/src/textlint-kernel.ts:235-268`、`fixer/fixer-processor.ts:78-96` | `--fix` 時、カーネルで生成済みの初回 AST を `FixerProcessor` が引き継がず 1 ルール目で重複パース | 初回反復のみ、カーネルで生成済みの `sourceCode.text` と `sourceCode.ast` を `parseResult` へ再利用 |
| 互換内で可能 | `textlint/packages/@textlint/kernel/src/messages/filter-duplicated-process.ts:22-28`、`filter-ignored-process.ts:35-48` | 重複排除が `slice` と `some` で $O(M^2)$、ignore 判定が $O(M \times I)$ | `Set` と `Map` による重複排除とソート済み範囲の走査 |
| 互換内で可能 | `textlint/packages/@textlint/source-code-fixer/src/source-code-fixer.ts:25-27,130,167-178` | 修正ごとに `JSON.parse(JSON.stringify(problem))` でディープコピーし、`revertSourceCode` は $O(F \times N)$ | シャローコピー化と逆変換時のスライス一括適用 |
| 互換内で可能 | `textlint/packages/textlint/src/util/find-util.ts:79-100`、`engine/execute-file-backers/cache-backer.ts:38,72-88` | 同期 `globSync` の 2 回走査、`lintFiles` ごとの MD5 再計算、`"content"` 戦略時のファイル二重読込 | 非同期化、1 回走査、読込済みバイト列のハッシュ共有 |
| 互換内で可能 | `textlint/packages/textlint/src/createLinter.ts:129,192`、`@textlint/kernel/src/textlint-kernel.ts:83,104` | ファイルごとに `new TextlintKernelDescriptor` を生成し $O(R^2)$ の重複検査を実行 | 同一参照または `WeakMap` による Descriptor キャッシュ |
| 互換内で可能 | `textlint/packages/textlint/src/mcp/server.ts:150-153,195-198` | MCP ツール呼出ごとに `loadTextlintrc` と `createLinter` をやり直す | サーバ内での `descriptor` と `linter` の保持と更新時のみ再読込 |
| 互換内で可能 | `textlint/packages/@textlint/ast-traverse/src/index.ts:128-147` | 全ノードで `Object.keys(node)` 配列を生成 | 既知 `TxtNode` 型向けの静的 VisitorKeys テーブル利用 |
| 互換内で可能 | `kuromojin/src/analyzer/loader/kuromojinFormat.ts:89-106`、`textlint/packages/@textlint/markdown-to-ast/src/parser.ts:218-237` | デコードごとの `codes` 配列生成、パーサの拡張済み配列プール非縮小とグローバル変数依存 | 文字列デコードの配列削減、上限超過プールの縮小、パーサのインスタンス化 |
| 設計変更が必要 | 形態素解析と文分割の共有 | 各ルールが別単位で独立解析しキャッシュが効かない | 前段で文書全体のトークン列と文分割を 1 回だけ生成して全ルールへ配るパイプライン化 |
| 設計変更が必要 | `TxtNode` 生成と `parent` 付与 | プレーンオブジェクト、`loc` と `raw` の先行生成、`Object.defineProperty` の制約 | 遅延評価や配列ベース AST、または親参照を分離した走査 API |
| 設計変更が必要 | Worker 並列化とルール初期化 | ルールが外部関数や状態、辞書を持ち、ファイルごとに `ruleCreator` が呼ばれる | ラン単位の初期化フック導入、または設定から Worker 内で構築する並列モデル |

## 教師なし形態素解析の textlint に対する優位性と限界

`docs/idea.md` で検討されている教師なし形態素解析 (NPYLM と PYHSMM) を textlint と `kuromojin` の構成と比べると、語彙適応と確率的な違和感検出では textlint に対して明確な優位性がある一方、品詞名に基づく規則検査では単独では不利になる。
以下では、今回の調査で確認した `kuromojin` の辞書制約と `docs/idea.md` の検討材料から、有利な点と限界を整理する。

### textlint (`kuromojin`) に対して有利な点

第一の優位性は、作品固有の造語や専門用語に対する分割精度とコーパス適応である。
`kuromojin` の辞書は IPADIC に基づく固定辞書であり、既存ルールがトークン列に依存するため、メジャーバージョン内では既定の語彙が変更されず、利用者によるプロジェクト固有の単語追加も仕様の範囲外とされている (`kuromojin/docs/products/kuromojin/features/dictionary-versions/requirements.ja.md:9,28`)。
そのため、未知語や造語が意図しない単位で分割され、接続詞や助詞を検査するルールの誤検知につながりやすい (`docs/idea.md:47-49`)。
これに対し NPYLM や PYHSMM は辞書や正解データを使わずに生のテキストから語彙と単語分割を学ぶため、対象コーパスに繰り返し現れる造語や固有名詞を一つの語として捉えやすい (`docs/idea.md:86-97`)。

第二の優位性は、分割と確率的言語モデルを共有できる点である。
NPYLM は文字の綴りのモデルを単語の階層 Pitman-Yor 言語モデルに入れ子にして学習するため、分割結果だけでなく単語や文字の出現確率を直接計算できる (`docs/idea.md:86-87`)。
したがって、規則への一致を見るだけの textlint とは異なり、作品内で確率が極端に低い言い回しの検出や、綴りと出現文脈が似た表記揺れ候補の抽出へそのまま接続できる (`docs/idea.md:146-153`)。

第三の優位性は、外部辞書パッケージ依存と辞書重複からの解放である。
textlint 環境では npm パッケージの依存ツリー次第で複数バージョンの `kuromojin` が入り込み、辞書の重複読込とキャッシュの分断が発生する (`kuromojin/README.md:357-368`、`docs/idea.md:27-33`)。
コーパスから学習したモデルを前段で一度だけ読み込む構成を採れば、依存コピーによる固定費の増大を構造的に避けられる。

### textlint (`kuromojin`) より不利な点と限界

一方で、教師なし形態素解析だけで textlint 互換の日本語ルールを置き換えるには、品詞の精度とラベルの欠如が大きな壁となる。
`docs/idea.md` が PYHSMM の原論文から確認しているとおり、教師なしで得られる品詞クラスの精度は、正しく分割できた語に限っても Kyoto で 57.4%、BCCWJ で 50.2% にとどまる (`docs/idea.md:90-93`)。
加えて、教師なしで得られるクラスには「助詞」や「副詞」といった品詞名が付かず、再学習のたびにクラス番号も入れ替わるため、品詞や活用形を名指しで検査する規則をそのまま書きにくい (`docs/idea.md:98,111`)。

また、学習コーパスの量と実行の決定性でも固定辞書に劣る側面がある。
十分な量のコーパスがない単発の文書を一度だけ検査する場合や、入力に対して常に同一の分割結果を保証したい場合は、学習済み辞書を持つ `kuromojin` や教師あり解析器のほうが即座に安定した結果を返せる。

### 二段構成による折衷の妥当性

以上の対比から、教師なし形態素解析は単独で textlint の代替とするのではなく、点予測法などの教師ありまたは半教師あり手法と組み合わせるのが現実的である。
実際、PYHSMM の論文でもタグ付きの文を 1 万文混ぜる半教師あり学習で分割 88〜92%、品詞 83〜87% へ向上することが確認されており、`docs/idea.md` でも語彙と区切りを NPYLM や PYHSMM で学び、品詞を Vaporetto などの点予測法で付ける二段案を有望としている (`docs/idea.md:94,100-105`)。
この二段構成を採ることで、textlint が抱える固定辞書の誤分割と重複解析の両方を解消しつつ、品詞ベース規則の実用精度も確保できる。

## panini-lint の設計への示唆

以上の調査結果は、`docs/idea.md` に示された `panini-lint` の方向性（前段の解析と後段の検査の二段構成）の妥当性を裏付けている。
textlint v16 系と `kuromojin` 3.1.0、および `sentence-splitter` 5.1.0 が到達したのは、既存プラグインやルール API との互換性を保ったまま単一スレッドで削れるコストの限界に近い領域である。
しかし、それでもなお実行時間の約 8 割はルール側での重複した形態素解析や個別処理が占め、依存コピーの分断やファイル単位の初期化といった枠組み上の課題が残っている (`textlint/website/blog/2026-11-23-textlint-performance.md:179`、`docs/idea.md:27-34,53-54`)。

したがって、`panini-lint` が根本的な高速化と拡張性を両立させるには、次の 4 点を設計の核に据えるのが有効である。

1. **解析と検査の明確な分離**: 文分割、形態素解析、構文解析は前段で文書あたり 1 回だけ実行し、文字範囲とタグを持つ共通の中間表現として後段の検査器へ渡す。これによりルールごとの重複解析、異なる単位の切り出しによるキャッシュミス、依存コピーによる辞書重複を構造的に排除できる。
2. **必要な情報だけを作る遅延評価とデータ指向設計**: `markdown-to-ast` v16 や `kuromojin` 3.1.0、`sentence-splitter` 5.1.0 が証明したとおり、解析中は型付き配列やオフセット表現 (SoA) を使い、`loc` や文字切り出しなどの重い表現はエラー報告時など必要な範囲に限定して計算することで、GC とメモリ圧迫を劇的に抑えられる。
3. **初期化とキャッシュの設計**: 辞書や言語モデルはプロセス内で 1 回だけロードするか共有メモリで扱い、変更のないファイルのスキップはメタデータではなく内容ハッシュを基準に 1 回のファイル読込で完結させる。
4. **`--fix` の再解析コストへの配慮**: 自動修正を扱う場合、修正後の再解析は変更が入ったファイルと段落に対してのみ最小限に走らせるか、修正範囲のオフセット管理によって不要な全体再パースを避ける設計にする必要がある。
