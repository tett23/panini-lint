# 設計前の技術調査

本調査は、[docs/idea.md](../idea.md) の「ADRで決めること」および同文書内で未確認とされていた技術項目について、設計判断に必要な一次情報を整理したものである。
調査は 2026 年 12 月 7 日時点で `ghq` により取得した各リポジトリのソースコード、仕様書、および Web 検索結果に基づいている。

## 調査対象の一覧

各領域の調査に用いたローカルリポジトリの一覧は次のとおりである。
以下の本文および表で根拠として記すファイルパスは、この表のローカルパス列を起点とする。

| リポジトリ | 参照リビジョン | ライセンス | 調査対象領域 | ローカルパス (`~/repositories/src/github.com/...`) |
| --- | --- | --- | --- | --- |
| `daac-tools/vaporetto` | `ea801a5` (`main`) | `MIT OR Apache-2.0` | 日本語前段（点予測法による分割と品詞） | `daac-tools/vaporetto` |
| `sbintuitions/npbnlp` | `9173c29` (`main`) | `Apache-2.0` | 日本語前段（NPYLM と PYHSMM の参照実装） | `sbintuitions/npbnlp` |
| `lindera/lindera` | `17ecc76c` (`main`) | `MIT`（辞書は別ライセンス） | 日本語前段（IPADIC と UniDic の出力と埋め込み） | `lindera/lindera` |
| `lojban/ilmentufa` | `778ea13` (`master`) | `MIT` | ロジバン前段（標準と派生の PEG 文法、構文木） | `lojban/ilmentufa` |
| `lojban/camxes-rs` | `b14def7` (`main`) | `MIT` | ロジバン前段（動的 PEG インタプリタと Earley） | `lojban/camxes-rs` |
| `lojban/jbogenturfahi` | `95a53fe` (`master`) | `rust/` に記載なし | ロジバン前段（Pest 文法による Rust 実装） | `lojban/jbogenturfahi` |
| `La-Lojban/vlazba` | `55a0cf0` (`main`) | `GPL-3.0` | ロジバン前段（lujvo の生成と分解） | `La-Lojban/vlazba` |
| textlint 日本語ルール群 | [textlint 調査参照](textlint-architecture-and-bottlenecks.md) | `MIT`（一部ルールは省略あり） | 後段（要求するトークン素性とテスト形式） | `textlint-ja/*`、`lostandfound/*`、`textlint-rule/*` |

## 日本語前段の候補技術

日本語のトークン分割と品詞付与については、点予測法、教師なしベイズ言語モデル、固定辞書解析器の 3 系統を調査した。

### 点予測法による品詞と分割: Vaporetto

`daac-tools/vaporetto` は `MIT OR Apache-2.0` のデュアルライセンスで提供され、`daachorse`、`hashbrown`、`postcard`、`serde` のみを必須依存として `no_std` と `alloc` 環境に対応する (`vaporetto/vaporetto/Cargo.toml:8,15-21`、`vaporetto/vaporetto/src/lib.rs:54-61`)。
推論時は `Predictor::new(model, predict_tags)` から `predictor.predict(&mut sentence)` と `sentence.fill_tags()` を呼ぶ API 構成を採り、ダブル配列アホコラシック (`daachorse`) と 16bit 量子化重み、8 要素固定長配列による SIMD 演算、文字種スコアキャッシュによって KyTea 比 8.7 倍の高速化を達成している (`vaporetto/vaporetto/src/lib.rs:19-28`、`vaporetto/vaporetto/src/predictor.rs:27-40,234-240,666-853`、`vaporetto/README-ja.md:250`)。

品詞などのタグは `ModelData` 内の `TagModel` に保持され、表層トークン文字列をキーとしてタグ候補配列 `Vec<Vec<String>>` のスコアを並列計算する (`vaporetto/vaporetto/src/model.rs:16-46`、`vaporetto/vaporetto/src/predictor.rs:558-575`)。
なお、タグ候補が 1 種類しかないトークンについては学習と推論を省略して即座に確定するため、未知語以外の多くで品詞推定コストを抑えられる (`vaporetto/vaporetto/src/model.rs:29-37`、`vaporetto/vaporetto/src/tag_trainer.rs:182-185`)。

学習データには空白区切りのフルアノテーション (`--tok`) に加え、一部の境界だけを示す部分アノテーション (`--part`、`|`、`-`、` `) および単語とタグの辞書 (`--dict`) を投入できる (`vaporetto/README-ja.md:101-139`、`vaporetto/train/src/main.rs:187-288`)。
辞書語は `daachorse` で照合して Left、Inside、Right 素性に変換され、コーパス未出現語のタグも辞書タグから補完される (`vaporetto/vaporetto/src/trainer.rs:463-484`、`vaporetto/vaporetto/src/tag_trainer.rs:291-302`)。
さらに `manipulate_model` による重みの事後調整や、`vaporetto_rules` による全角化や書記素クラスタ結合といった前処理と後処理の分離も実装されている (`vaporetto/README-ja.md:163-196`、`vaporetto/vaporetto_rules/src/sentence_filters.rs:3-11`)。

ただし、モデルファイル (`b"VaporettoTokenizer 0.7.0\n"` + `postcard`) は API の外側で zstd 展開する必要があり、`daac-tools/vaporetto-models` で配布される BCCWJ 由来モデル (`bccwj-suw+unidic_pos+pron` 等) は旧バージョン形式のため変換を要するほか、モデルごとに元のコーパスに紐づくライセンス条項が付属する点に注意が必要である (`vaporetto/vaporetto/src/model.rs:14,59-69`、`vaporetto/README-ja.md:26-42,56-63`)。

### 教師なし分割と品詞学習: NPYLM と PYHSMM

Web 検索の範囲では、NPYLM または PYHSMM による教師なし日本語単語分割を実装した汎用的な Rust クレートは見つからず、研究用実装は C++ または Python や Cython に偏っている。
そこで C++ 実装の代表例として `sbintuitions/npbnlp` (`Apache-2.0`) を精査した (`npbnlp/LICENSE:1-201`)。

`npbnlp` は C++17、Boost.Serialization、ICU4C、OpenMP に依存し、NPYLM と PYHSMM のコア実装は `ma/` 配下 8 ファイル (1,830 行) と `lm/`、`rd/`、`io/` の基盤群から成る (`npbnlp/README.md:5-8`、`npbnlp/ma/src/CMakeLists.txt:14-31`)。
NPYLM は単語階層 Pitman-Yor 言語モデル (`hpyp`) と基底の文字可変長 n-gram (`vpyp`) にポアソン語長補正を組み合わせ、ラティス上の Forward-Filtering Backward-Sampling (FFBS) で学習する (`npbnlp/ma/src/npylm.cc:16-24,108-197`、`npbnlp/lm/src/hpyp.cc:430-492`)。
PYHSMM は品詞遷移 `hpyp`、品詞別単語 `hpyp`、文字 `vpyp` に加え Beta 分布を用いた slice sampling (`_slice`) と動的クラス拡張および縮小 (`_resize`、`_shrink`) を行い、`ma.cc` では NPYLM を 200 エポック回して初期化した後に PHSMM を実行する (`npbnlp/ma/src/phsmm.cc:23-30,410-505,571-635`、`npbnlp/ma/src/ma.cc:279-345`)。

なお、[docs/idea.md](../idea.md#L110) で課題に挙げられていた「語とその語がとれる品詞の対応表で学習を絞る」機構は、`npbnlp` の `ma/` および `tg/` とも未実装である。
現在のラティスは文字種の連続長だけで構築され (`npbnlp/ma/src/lattice.cc:98-207`)、許可品詞集合 `k[t][j]` は `_slice` の確率しきい値だけで生成されている (`npbnlp/ma/src/phsmm.cc:571-605`)。
これを追加する場合は `lattice.k[t][j]` の生成箇所 (`npbnlp/ma/src/phsmm.cc:321-351,424-452`) へ辞書表のフィルタを注入する構造になる。

Rust で必要な機能だけを再実装する場合の規模は、ICU4C を Unicode 範囲表で代替し Boost.Serialization を排除すれば、`hpyp`、`vpyp`、CRP とハイパーパラメータ推定、ラティス、NPYLM または PYHSMM のコア部分は C++ 約 2,800〜3,000 行相当に収まる見積りである（全サブディレクトリの総行数は未集計）。

### 辞書ベース解析の参照系: Lindera

`lindera/lindera` はコード本体が `MIT` ライセンスである一方、同梱可能な辞書は個別のライセンスに従う (`lindera/Cargo.toml:42`、`lindera/docs/src/development/feature_flags.md:60-64`)。
具体的には IPADIC が NAIST と ICOT の無保証および再配布条件 (`lindera/lindera-ipadic/NOTICE.txt:17-78`)、UniDic 2.1.2 が 3 条項 BSD (`lindera/lindera-unidic/NOTICE.txt:17-46`) である。

`lindera` のトークン出力 `Token::details()` は共通 4 列を除いたカスタム列を返し、IPADIC (全 13 列、カスタム 9 列) と UniDic (全 21 列、カスタム 17 列) で粒度と品詞体系が大きく異なる (`lindera/lindera-segmenter/src/token.rs:126-207,369-386`、`lindera/lindera-ipadic/metadata.json:10-26`、`lindera/lindera-unidic/metadata.json:10-33`)。
特に分割単位は IPADIC が長単位寄り (`日本語`) であるのに対し UniDic は短単位 (`日本` + `語`) であり、接続行列だけでも IPADIC が 1316×1316、UniDic では `matrix.mtx` 単体で 71.5 MB に達する (`lindera/docs/src/lindera-ipadic/examples.md:13-16`、`lindera/docs/src/lindera-unidic/examples.md:13-17`、`lindera/lindera-segmenter/src/dictionary.rs:619`、`lindera/lindera-dictionary/src/macros.rs:18`)。
`docs/idea.md` で確認された `kuromoji.js` と `lindera` (IPADIC) での「それから」の分割差は、こうした辞書、未知語、コスト表の細部の差が規則結果へ直結する例となる (`docs/idea.md:47-49`)。

## ロジバンおよび改造ロジバン前段の候補技術

ロジバンと改造ロジバンの構文解析について、上流の PEG 文法群、Rust の既存パーサ実装、語形成ライブラリの 3 点を確認した。

### 文法と構文木の仕様: ilmentufa

`lojban/ilmentufa` (`MIT`) は標準 PEG 文法 `camxes.peg` (1,782 行) と複数の実験派生文法を保守している (`ilmentufa/LICENSE:1-21`、`ilmentufa/README.md:8-11`)。
派生文法の主な差分は次のとおりである。

- `camxes-beta.peg` (1,908 行): 後方互換を保った実験的 cmavo と文法拡張 (`IAU`、`JACU`、`JE.I`、`TERM JA TERM`、Enhanced `VUhO`、`JAPOI` 等) を追加している (`ilmentufa/README.md:9`、`ilmentufa/camxes-beta.peg:70-290,1254-1302`)。
- `camxes-beta-cbm.peg` (1,895 行): `std-to-cbm.js` により `CMEVLA` を `BRIVLA` へ、`LA` を `LE` へ統合した派生版である (`ilmentufa/std-to-cbm.js:26-40`)。
- `camxes-beta-cbm-ckt.peg` (1,895 行): 上記に加え `make-ckt.js` で `ce`、`ki`、`tau`、`du`、`su` 等の selma'o を置換している (`ilmentufa/make-ckt.js:27-58`)。

構文木は配列の入れ子で表現され、省略された終止語は `pegjs_conv.js` が `*_elidible` 規則の空一致を `["CU"]` や `["VAU"]`、 `["BOI"]` といった子を持たない selma'o 名単体のノードに変換することで表される (`ilmentufa/PARSE_TREE.md:34,64-75`、`ilmentufa/pegjs_conv.js:369-372`)。
なお、既定の後処理 `camxes_postproc.js` は `T` オプション未指定時にこの単体ノードを削除するため、省略された終止語を検査する規則には復元後の木を残す設定が必要になる (`ilmentufa/camxes_postproc.js:160,169`)。

`SA`、 `SI`、 `SU` による直前の語や節の取り消しについて、`camxes_preproc.js` は数字展開や翻字、`y` 挿入のみを行い取り消し処理を持たず、標準の `camxes.peg` が `si_clause`、`su_clause`、および 13 種の `*_sa` 規則 (`sentence_sa`、`bridi_tail_sa`、`term_sa` 等) として PEG 文法内で直接消費している (`ilmentufa/camxes_preproc.js:1-52`、`ilmentufa/camxes.peg:84-304,390-400`)。
しかし `camxes-beta.peg` では `JACU` 導入に伴い旧 `sentence` 規則がコメントアウトされたため `bridi_tail_sa` 等がどこからも参照されなくなっており、`camxes-beta-cbm-ckt.peg` でも `any_word_SA_handling` から `CMEVLA_pre` が、`known_cmavo_SA` から `LA_pre` が取り除かれている (`ilmentufa/camxes-beta.peg:89-120`、`ilmentufa/camxes-beta-cbm-ckt.peg:413,415`)。
さらに `intro_sa_clause` は標準文法でもコメントアウトされたままである (`ilmentufa/camxes.peg:57`)。

### Rust 既存実装の比較: camxes-rs と jbogenturfahi と vlazba

Rust の既存パーサおよび語形成クレートの調査結果は次のとおりである。

| 対象 | ライセンス | 実装方式 | `SA` と `SI` の扱い | 改造版 PEG への適性 |
| --- | --- | --- | --- | --- |
| `lojban/camxes-rs` (`Engine::Peg`) | `MIT` (`Cargo.toml:6`) | マクロ不使用の手書き動的 PEG インタプリタ (`src/peg/grammar/core.rs:14-87`) | 入力小文字化後に埋め込み `camxes.peg` 規則で処理 (`src/syntax.rs:102`、`src/grammars.rs:158-945`) | 高。`Peg::new(start, grammar)` が任意 PEG 文字列を実行時読込でき、`zoi` 用スタック注釈も実装済 (`src/peg/annotations.rs:1-75`) |
| `lojban/camxes-rs` (`Engine::Earley`) | `MIT` | vendored `tergenzalvi` による CLL EBNF と形態論 (`src/cll/mod.rs:1-8`) | Earley 前の字句列上で `apply_erasure` が前処理消去 (`src/cll/grammar/erase.rs:1-199`) | 低。CLL 固定文法だが、`apply_erasure` の前処理方式は改造 PEG 側の参考になる |
| `lojban/jbogenturfahi` (`rust/`) | 記載なし (`rust/Cargo.toml:1-13`) | `pest_derive` による静的生成 (`rust/src/lib.rs:123-125`) | 未実装 | 不適。1,113 行の `lojban.pest` は単語単位の照合以外が未接続のスタブ状態 (`rust/src/lojban.pest:153`) |
| `La-Lojban/vlazba` | `GPL-3.0` (`Cargo.toml:8`) | DP による lujvo 生成と分解、rafsi 上書き可 (`src/morphology/compound.rs:56-183`、`lookup.rs:10-17`) | 対象外 | `GPL-3.0` のため非 GPL プロジェクトへの直接組込不可。アルゴリズムの再実装が必要 |

この結果から、改造版の PEG 文法を実行時に差し替える要件に対しては、`jbogenturfahi` (静的 Pest かつ未接続スタブ) ではなく `camxes-rs` の動的 PEG インタプリタを採用するか、同方式 (`Peg::new` + `zoi` 用の `PUSH`/`PEEK-DIFF`/`POP-EQ` 注釈 + `apply_erasure` 型の前処理消去) を参考に再実装する構成が最も適合する。
また、`SA` 処理が壊れている派生 PEG に対しては、`camxes-rs` の `Engine::Earley` が採っている「構文解析の前の字句列上で `SI`/`SA`/`SU` を前処理消去する」設計を流用することで、派生文法ごとの `*_sa` 規則のメンテナンス負荷を下げられる可能性がある。

## 既存日本語ルールが要求する素性とテスト基盤

textlint の既存ルールを `panini-lint` へ移植または参考にする際、前段の中間表現にどの素性を含めるべきか、またテストフィクスチャをどう活用できるかを調査した。

### ルール別の依存情報と品詞体系の要件

調査対象の日本語ルールは、必要とする前段情報によって次の 4 段階に分かれる。

| 段階 | 対象ルールとライブラリ | 参照している情報と素性 | 根拠 |
| --- | --- | --- | --- |
| 表層テキストのみ | `textlint-rule-prh`、`preset-jtf-style` の 28 ルール | 正規表現、文字種、ペア括弧、文字数のみ（形態素解析と文分割なし） | `textlint-rule-prh/src/textlint-rule-prh.js:211-226`、`preset-jtf-style/src/index.js:5-47` |
| 文分割 + 最小品詞 | `textlint-rule-no-doubled-joshi` | 文境界、`surface_form`、`pos`、`pos_detail_1..3`、`word_position`（活用と読みは不使用） | `no-doubled-joshi/src/no-doubled-joshi.ts:51-66,207-228`、`src/token-utils.ts:9-71` |
| 活用形と原形が必要 | `analyze-desumasu-dearu` (`no-mix-dearu-desumasu`、JTF `1.1.1`/`1.1.3`/`1.1.5`) | `surface_form`、`pos`、`conjugated_type`、`conjugated_form`、`basic_form`、`word_position`（`pos_detail_1..3` と読みは不使用） | `analyze-desumasu-dearu/src/analyze.ts:82-180` |
| IPADIC 全素性を参照 | `textlint-rule-ja-no-redundant-expression`、`textlint-rule-ja-hiragana-fukushi` | 上記に加え `reading`、`pronunciation`、`pos_detail_1..3` までパターン辞書で参照 | `ja-no-redundant-expression/src/dictionary.ts:70-342`、`ja-hiragana-fukushi/dict/fukushi.yml:8-187` |

なお、`preset-ja-technical-writing` の 23 ルールのうち、今回ローカルにソースを取得した 3 ルールと `preset-jtf-style` 以外の残り 19 ルール（`max-ten`、`sentence-length`、`no-dropping-the-ra`、`no-double-negative-ja` 等）についてはローカル未収録のため個別コードは未確認である。
ただし調査済みの日本語ルールだけでも、`no-doubled-joshi` のように「助詞の種類 (`pos_detail_1`)」を問う規則、`analyze-desumasu-dearu` のように「活用型、活用形、原形」を問う規則、辞書マッチのように「読みと品詞細分類」まで問う規則が混在している。
したがって、`panini-lint` の日本語前段で独自品詞体系や Vaporetto (UniDic ベース等の単層タグ) を採る場合は、これらのルールが要求する粒度（助詞種別、活用形、原形、読み）をどのタグセットで表現するか、またはルール側のマッピング表を設計する必要がある。

### 上流テストフィクスチャの形式

`textlint-tester` は `valid` (`string` または `{ text, options, ext, inputPath }`) と `invalid` (`{ text, output?, options, errors[] }`) の配列をテスト入力として受け取り、`errors[]` に `range`、`loc`、`line`、`column`、`index`、`message` を持ち、`output` が定義されている場合は `--fix` 結果との完全一致を検証する (`textlint/packages/textlint-tester/src/textlint-tester.ts:96-150,374-396`)。
各ルールの `test/` ディレクトリには数百件規模の日本語例文が蓄積されており（例えば `no-mix-dearu-desumasu-test.js` は 656 行、`no-doubled-joshi-test.ts` は 408 行、`ja-no-redundant-expression` の `index-test.ts` は 378 行）、`preset-jtf-style` は `input.md` と `output.md` を生成する仕組みも持つ (`preset-jtf-style/tool/create-fixtures.js:11-36`)。
これらは `panini-lint` の回帰テストおよび分割品質比較用の fixture として直接流用しやすい形式である。

## 後段の言語モデルと動的 PEG の周辺エコシステム

Rust における統計的 N-gram 言語モデルおよび動的 PEG パーサの既存クレートについては、Web 検索により候補を調査した（各クレートのソースコード精読、ライセンス確認、および動作確認は未実施）。

- **N-gram 言語モデル**: Modified Kneser-Ney スムージングと可変長整数トライを実装する `libgrammstein` や軽量な `n_gram` クレートが存在する。ただし、`panini-lint` が文字と単語の NPYLM や階層 Pitman-Yor 言語モデル (HPYP) を前段で構築する場合は、同じ確率モデルを違和感検出と表記揺れ検出へそのまま流用できるため、別クレートを入れるより共通コアとして実装する余地が大きい。
- **動的 PEG パーサ**: `pest` や `rust-peg` はコンパイル時マクロで文法を固定するため、改造ロジバン用に外部 PEG ファイルを実行時読込する用途には向かない。動的読込可能なクレートとしては `dynparser` があるほか、実績のあるロジバン文法資産 (`camxes.peg` と `zoi` デリミタ注釈) をそのまま扱える `lojban/camxes-rs` (`MIT`) の動的 PEG インタプリタ (`Peg::new`) を基盤または参考にする選択肢が有力である。

## ADR に向けた整理

[docs/idea.md](../idea.md#L157-L166) で挙げられた ADR の決定事項に対する本調査からの入力は次のとおりである。

| ADR で決めること | 本調査から得られた前提と設計上の論点 |
| --- | --- |
| 日本語前段の構成と再実装範囲 | 点予測法は `vaporetto` (`MIT OR Apache-2.0`) が `no_std` 対応かつ最小依存で極めて完成度が高い。NPYLM と PYHSMM は有力な Rust クレートがなく、`npbnlp` (`Apache-2.0`) 等を参考にコア約 2,800〜3,000 行規模の自前実装を検討する材料が揃った。 |
| 品詞体系とモデル適応 | textlint の高度ルールは IPADIC の細分類、活用形、原形、読みに依存する一方、Vaporetto 配布モデルは UniDic 系などモデルごとに体系とライセンスが異なる。独自の最小共通タグセットを定義するか、IPADIC 互換に合わせるかを決める必要がある。 |
| ロジバン前段の PEG と `SA` 扱い | `jbogenturfahi` (`rust/`) は未接続スタブかつ静的 Pest、`vlazba` は `GPL-3.0` でそのまま使えない。`camxes-rs` (`MIT`) は動的 PEG と `zoi` 注釈を持ち、`Engine::Earley` 側に `SI`/`SA`/`SU` 前処理消去 (`apply_erasure`) の先例もある。これを依存にするか参考実装して再構築するかを決める。 |
| 中間表現 (JSONL) と `--fix` | 表層ルールはテキスト範囲のみで動き、構文と品詞のルールは文境界、範囲付きトークン、省略終止語を含む構文木を要求する。`--fix` を採る場合も上流 `textlint-tester` の `output` テスト群をそのまま検証用 fixture に使える。 |
