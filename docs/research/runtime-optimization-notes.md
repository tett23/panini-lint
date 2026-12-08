# 前段と後段の実行時最適化メモ

本メモは、[provisional-specification.md](provisional-specification.md) で整理した `panini-lint` の構成を前提に、参照実装 (`lojban/camxes-rs`、`daac-tools/vaporetto`、`sbintuitions/npbnlp`、`Automattic/harper`) の精査から得られた実行時最適化の着眼点をまとめたものである。
前提となる要件は、[docs/specifications.md](../specifications.md#L7-L33) が定める決定性の最優先、`no_std` と `alloc` の分離、および `wasm32` を含む第一級ターゲットの 3 点である。

## 1. 中間表現とメモリ再利用 (`panini-core` と `panini-lint`)

`textlint` のボトルネック分析 ([textlint-architecture-and-bottlenecks.md](textlint-architecture-and-bottlenecks.md#L156-L158)) が示すとおり、全ノードへの `raw` と `loc` の先行生成とオブジェクト配列のポインタ追跡は大きな負荷になる。
これに対して、配列の構造体 (SoA) と文字列の整数識別子 (`SymbolId`) による管理を組み合わせることで、キャッシュ効率とメモリ消費を大きく改善できる。

- **UTF-8 `u32` 半開区間と整数識別子**: 4 GiB 未満の入力を前提にバイト範囲を `u32` の組 (`start`, `end`) で表し、品詞名や規則名や PEG 非終端記号名は文字列を複製せず整数識別子へ解決する。
- **スパンマスクの前計算**: `panini-markup` が構造スパンを抽出する際、領域ごとの有効ルールビットマスク (`ProfileMask`) を前段で確定させておき、後段での事後除外を不要にする。
- **スレッドローカル `WorkerScratch`**: 並列実行する各ワーカーに IR 配列、Viterbi DP 配列、PEG メモ表、および照合 VM スタックを集約した作業領域を持たせ、ファイルごとに容量を保ったまま `clear()` で再利用する。例外的な巨大ファイルの後に常駐メモリが高止まりしないよう、閾値超過時のみ縮小する。
- **ゼロコピー凍結モデル読込**: 凍結済み辞書と重みテーブルは固定長ヘッダと BLAKE3 ハッシュおよびアラインメント検証のうえ、ヒープへ全展開せず不変バイトスライスのまま参照する。

## 2. 日本語前段の計算削減 (`panini-ja`)

日本語前段の計算量は、有効ルールが必要とする素性の深さと、推論時のデータ構造に大きく左右される。
参照実装である `daac-tools/vaporetto` と `sbintuitions/npbnlp` を精査すると、次の 3 点に最適化の余地がある。

1. **要求駆動の 4 段階素性ゲート (`DemandLevel`)**: [pre-design-technology-survey.md](pre-design-technology-survey.md#L104-L111) で整理した依存水準に基づき、有効ルールと「言語分布の鏡」が必要とする最大素性（表層のみ、分割と品詞、活用と原形、読みと NPYLM 確率）を起動時に判定する。表層ルールしか動かない場合は形態素解析器そのものを呼ばず、統計的違和感検出が無効な場合は NPYLM の確率評価を省略する。
2. **点予測推論器のハッシュ削減**: `vaporetto` は `CharWeightMerger` による接尾辞重みの事前統合、`i32` 固定長配列またはポータブル SIMD (`[i32; 8]` と `Simd<i32, 8>`) による整数積和、および単一候補タグの推論省略によって高速化している (`vaporetto/vaporetto/src/char_scorer.rs:28-79`、`predictor.rs:27-40,79-103`、`model.rs:29-37`)。一方で `tag_predictor` の検索では部分文字列の切り出しと `HashMap` 引きが残っているため (`predictor.rs:794-795`)、再実装時は単語トライから得た単語 ID の配列添字アクセスへ置き換える余地がある。
3. **NPYLM の固定小数点化と既知区間バイパス**: `npbnlp` の `npylm::parse` は `double` 確率と動的 `vt` マップで全遷移を評価し、ループ内で `vector<double>` を確保している (`sbintuitions/npbnlp/ma/src/npylm.cc:154-196`)。再実装では凍結モデルの対数確率を固定小数点 `i32` へ量子化し、辞書と語彙ロックで境界が確定する区間を分割候補から外して未知語周辺に絞ってデコードする。

## 3. ロジバン動的 PEG インタプリタの高速化 (`panini-jbo`)

`lojban/camxes-rs` (`Engine::Peg`) は任意の PEG 文法を実行時に読み込める反面、ホットパスに多数のヒープ確保と文字列照合を含んでいる (`camxes-rs/src/peg/rule/core.rs:14-31,107,148-163,331-377`)。
具体的には、`(String, usize)` キーによるメモ表の毎回の `String` 生成、`HashMap<String, Rule>` の名前引き、`HashSet<String>` を走査する `parse_class`、バックトラック失敗ごとの `Arc<Err(ParseError)>` 生成、`&` と `!` の内部での `ParseNode` 複製、およびネイティブスタック再帰が確認できた。

これらを解消するため、動的 PEG 実行器をコンパイル済みバイトコード VM として設計すると次の改善が得られる。

- **ID 化と明示的フレームスタック**: 非終端記号名を初期化時に `RuleId(u16)` へ変換して配列参照へ置き換え、ネイティブ再帰の代わりに明示的スタック配列で実行する。あわせて、非再帰かつ単一呼出の補助規則をインライン展開し、末尾再帰を反復命令へ変換する。
- **ASCII ビットセットと `FirstSet` 先読み分岐**: `HashSet<String>` の走査を ASCII 128 bit ビットマスク `[u64; 2]` へ置換し、`OrderedChoice` の各枝に先頭一致バイト集合 (`FirstSet`) を持たせて不適合な枝を 1 ビット演算で飛ばす。
- **選択的メモ化と木構築なしモード (`RecognizeOnly`)**: 再帰または合流点にあたる規則だけを `(RuleId, u32)` キーでメモ化し、`&` と `!` の内部や非捕捉規則では構文木ノードを構築せず成否と終端位置だけを返す。ただし、`zoi` デリミタ用の `PUSH`、`PEEK-DIFF`、および `POP-EQ` のスタック退避と復元は `RecognizeOnly` 内でも維持する必要がある (`camxes-rs/src/peg/rule/core.rs:321-342`)。
- **エラー遅延構築**: バックトラック時の失敗では `ParseError` を作らず最遠失敗位置と規則 ID のみを更新し、入力全体が受理できなかった場合にだけ失敗近傍を再実行して診断を構築する。

## 4. 統一照合 VM とコンパイル最適化 (`panini-core`)

`Automattic/harper` の `Weir` エンジンでは `optimize_expr` が AST 上の単一要素 `Seq` と `Arr` の縮約や連続 `UPOSSet` 統合を行い (`Automattic/harper/harper-core/src/weir/optimize.rs:21-61`)、`errata-ai/vale` はリテラル事前照合で不要な正規表現を弾いている ([proofreading-tools-architecture-survey.md](proofreading-tools-architecture-survey.md#L92))。
`panini-lint` の統一照合 VM でも同様に、重いランタイムや外部 JIT コンパイラ（LLVM 等）を埋め込まずに、ルール読込時の軽量な前処理パスと 3 段階の実行フィルタを組み合わせる設計が有効である。

1. **ルール読込時の事前正規化と共有オートマトン融合**: `prh` の半角全角展開、現在設定で無効な規則の事前除外、および全固定文字列アンカーの単一 `Double-Array Aho-Corasick` への融合を行う。
2. **文単位の要約ビットマスク (`SentenceSummary`)**: 前段が文ごとの素性要約 (`u64`) を計算しておき、各規則が必要とする素性ビットと `AND` 照合するだけで無関係な文の大半をスキップする。
3. **Anchor-First 並べ替え**: トークン列規則を左端から順に評価せず、辞書頻度から最も稀な品詞や原形を起点 (`Anchor`) として一致位置の前後へ照合を広げる。

## 5. Rust ビルド構成と決定性上の注意

ビルド時の最適化設定においても、Wasm ターゲットと決定性要件に由来する制約を確認しておく必要がある。

- **推論コアでの浮動小数点禁止**: FMA 命令の縮約やアーキテクチャ間の演算差を防ぐため、推論と判定の経路では `f32` と `f64` を使わず固定小数点または整数演算のみに限定する。
- **`wasm-opt` と `strip` の扱い**: `Automattic/harper/Cargo.toml:12-18` では `opt-level = 3`、`panic = "abort"`、`lto = "fat"` を採る一方、`strip = true` が `wasm-opt` の不具合を誘発するため無効化している記録がある。`panini-lint` の `wasm32` リリース手順を定める際も、`strip` と `wasm-opt` の組み合わせを実機検証した上で採用可否を決める必要がある。
