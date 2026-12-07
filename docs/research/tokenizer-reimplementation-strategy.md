# トークナイザーの再実装とライブラリ利用の検討

本調査は、日本語前段に用いるトークナイザーを外部ライブラリとして依存に入れるか、論文と既存実装を基に完全再実装するかについて、管理下に置くことと決定性を守る観点から比較検討したものである。
[docs/specifications.md](../specifications.md#L7-L33) が定める「決定性が最重要原則」「Rust でコアと解析クレートは `no_std` と `alloc`」「`wasm32` を含む第一級ターゲット」の要件を前提に、再実装を志向する場合の設計指針と参考文献をまとめる。

## 方式別の比較: ライブラリ利用と再実装

日本語前段の候補である教師なし分割と言語モデル (NPYLM と PYHSMM)、および点予測法 (Vaporetto) では、既存クレートの有無と実装規模が大きく異なる。

### NPYLM と PYHSMM

NPYLM と PYHSMM については、既存の汎用的な Rust クレートが存在しないため、論文と既存実装を読んで再実装する選択肢のみとなる ([pre-design-technology-survey.md](pre-design-technology-survey.md#L40-L53))。
参照実装である `sbintuitions/npbnlp` (`Apache-2.0`) は C++17、Boost.Serialization、ICU4C、OpenMP に依存しており、そのまま Rust の `no_std` と `alloc` 環境へ組み込むことはできない。
さらに、[determinism-in-statistical-tokenizer.md](determinism-in-statistical-tokenizer.md#L32-L54) で整理した固定シード PRNG、走査順固定、Viterbi 1-best デコード、および辞書品詞の制約注入は `npbnlp` に備わっていないため、必要なコア機能だけを Rust で再実装するほうが決定性と保守性の両面で合理的である。

### 点予測法と Vaporetto

点予測法には `daac-tools/vaporetto` (`MIT OR Apache-2.0`) という成熟した Rust クレートが存在し、実コードを精査した結果、推論の決定性と `no_std` 要件自体はすでに高い水準で満たしていることを確認した。
具体的には、推論を担う `predictor.rs`、`char_scorer.rs`、`type_scorer.rs`、`sentence.rs` はすべて `i32` の整数スコアと固定順比較 (`*s > 0`、`s > max_score`) のみで動作しており、浮動小数点演算 (`f32` や `f64`)、乱数、時刻、および `HashMap` の反復順に依存する処理を含まない (`vaporetto/vaporetto/src/predictor.rs:558-575,736-759`)。
また、`default-features = false` で `alloc` と `tag-prediction` を有効にすれば `#![no_std]` でビルドできる (`vaporetto/vaporetto/Cargo.toml:27-32`、`vaporetto/vaporetto/src/lib.rs:54-61`)。

一方で、管理下に置く観点からは外部クレート利用の課題も確認された。
`vaporetto` のコアは合計 9,503 行あり、内訳には最適化された文処理 (`sentence.rs` 3,229 行)、推論器 (`predictor.rs` 1,347 行)、KyTea モデル変換 (`kytea_model.rs` 550 行)、および `f64::ln` のため `std` を要する学習器 (`trainer.rs` 1,245 行、`linear_solver.rs` 723 行) が含まれる (`vaporetto/vaporetto/Cargo.toml:35-37`)。
さらに、モデルバイナリ形式が 0.6 から 0.7 で非互換になった経緯があり、上流の形式変更やクレート更新の影響を完全に避けるには、自前の実装とモデル形式を握る必要がある (`vaporetto/README-ja.md:38-41`)。

ただし、点予測法の本質的な推論アルゴリズム自体は、文字 n-gram、文字種 n-gram、および辞書単語の一致素性をトライで引き、`i32` の重み配列を加算して境界とタグを argmax 判定する線形分類器である。
そのため、KyTea 互換や高度な SIMD 専用パスを省き、必要な推論機能とモデル形式だけに絞れば、元の約 9,500 行を丸ごと抱えるよりはるかに小さく再実装できる余地がある。

### 比較のまとめ

| 対象技術 | 既存クレートの適用性 | 完全再実装の規模感と難易度 | 完全再実装を採る主な利点 |
| --- | --- | --- | --- |
| NPYLM と PYHSMM | 汎用 Rust クレート不在のため不可 | C++ コア約 2,800〜3,000 行相当 | 固定シード、辞書制約、Viterbi 1-best を最初から組み込める |
| 点予測法の推論器 | `vaporetto` は `i32` かつ `no_std + alloc` で利用可 | KyTea 互換や SIMD 特化を省けば最小構成に圧縮可能 | モデル形式、依存関係、整数演算仕様を完全に自前で固定できる |
| トライと照合基盤 | `daachorse` (`MIT OR Apache-2.0`) 等がある | 探索部は `kuromojin` の `CharTrie.ts` (74 行) と `BitSet.ts` (51 行) や `DoubleArrayTrie.ts` (81 行) 程度の規模（構築側を除く） | 辞書探索やメモリ配置を前段の中間表現と一体化できる |

## 完全再実装を採る場合の設計方針

論文と既存実装を基にトークナイザーを完全再実装し、管理下と決定性を両立させる場合は、次の 4 点を設計の柱に据えるのが有効である。

1. **必要な機能だけへのスコープ限定**:
   KyTea 互換フォーマットの読み込み、外部コーパス変換 CLI の多様性、初期段階での極端な SIMD 専用分岐を省き、自前コーパスと指定辞書から学習して推論する最小経路だけを実装する。
   機能範囲を絞ることで、AI を活用した実装でもコードベース全体の見通しと監査のしやすさを保てる。
2. **推論と学習の分離および整数演算の徹底**:
   `no_std` と `alloc` のコアに置くのは推論器のみとし、すべてのスコア計算とタイブレークを `i32` または固定小数点 `i64` の整数演算と明示的な全順序比較に限定する。
   対数計算や乱数サンプリング、浮動小数点最適化を伴う学習処理は開発時ツール (`std`) へ分離し、学習結果の重みテーブルだけを固定形式で保存する。
3. **モデル形式とトライ構造の自社管理**:
   モデルファイルにスキーマ版と内容ハッシュを持たせ、トライ構造 (ダブル配列 Aho-Corasick または `CharTrie`) と重み配列の直列化形式を自前で定義する。
   過渡期として学習済み重みだけを外部ツールで生成し、自前のモデル変換スクリプトで自前形式へ流し込む段階的アプローチも採れる。
4. **本家を参照した厚いテストと全ターゲット検証**:
   アルゴリズムを自作する以上、本家実装 (`vaporetto`、`npbnlp`) と論文の例題を参照した単体テストを厚く書く必要がある。
   特に第一級ターゲット (`x86_64`、`aarch64`、`wasm32`) のあいだでトークン境界とタグが 1 バイトも違わないことを検証するゴールデンテストを CI に組み込むことで、再実装の安全性を担保できる。

## 参考文献

### 論文

- Daichi Mochihashi, Takeshi Yamada, Naonori Ueda. "Bayesian Unsupervised Word Segmentation with Nested Pitman-Yor Language Modeling." ACL-IJCNLP 2009, pp. 100–108. https://aclanthology.org/P09-1012.pdf
- Kei Uchiumi, Hiroshi Tsukahara, Daichi Mochihashi. "Inducing Word and Part-of-Speech with Pitman-Yor Hidden Semi-Markov Models." ACL-IJCNLP 2015, pp. 1774–1782. https://aclanthology.org/P15-1171.pdf
- Graham Neubig, Yosuke Nakata, Shinsuke Mori. "Pointwise Prediction for Robust, Adaptable Japanese Morphological Analysis." ACL 2011, pp. 529–533. https://aclanthology.org/P11-2093.pdf
- 赤部晃一, 神田峻介, 小田悠介, 森信介. 「Vaporetto: 点予測法に基づく高速な日本語トークナイザ」言語処理学会 第28回年次大会 (NLP2022), 2022. https://www.anlp.jp/proceedings/annual_meeting/2022/pdf_dir/D2-5.pdf
- Koichi Akabe, Shunsuke Kanda, Yusuke Oda, Shinsuke Mori. "Vaporetto: Efficient Japanese Tokenization Based on Improved Pointwise Linear Classification." arXiv:2406.17185, 2024. https://arxiv.org/abs/2406.17185
- Shunsuke Kanda, Koichi Akabe, Yusuke Oda. "Engineering faster double-array Aho-Corasick automata." Software: Practice and Experience, 53(6): 1332–1361, 2023. https://arxiv.org/abs/2207.13870

### 参照実装とドキュメント

- `daac-tools/vaporetto` (`MIT OR Apache-2.0`): https://github.com/daac-tools/vaporetto
- `sbintuitions/npbnlp` (`Apache-2.0`): https://github.com/sbintuitions/npbnlp
- `textlint/kuromojin` (`MIT`、ただし解析器と辞書生成部は Apache-2.0 の `kuromoji.js` と MIT の `doublearray` から派生): https://github.com/textlint/kuromojin
- [設計前の技術調査](pre-design-technology-survey.md)
- [保存済み統計モデルと辞書併用における決定性の確保](determinism-in-statistical-tokenizer.md)
