# panini-lint の構想

2026年11月9日から10日にかけての検討をまとめる。
ADRを書くまえの材料であり、ここに書いたことはまだ決定ではない。

## 発端：textlint が重い

小説の原稿（trapahi）で使っている textlint が重い。
Rust で再実装できるかを検討し、まず時間の内訳を計測した。

### 計測の条件

- trapahi の `.textlintrc`、`config/`（prh と auto-ruby の設定）、`body/` を作業用のディレクトリに写して計測した。
- 対象は `_memo.md` を除く11ファイル、約6.3万字。
- textlint 10.2.1、Node v26.11.1。時間は実時間。

### textlint の全体時間

| 条件 | 時間 |
|---|---|
| 全ルール、11ファイル | 2.28〜2.34秒 |
| 全ルール、1字だけのファイル（固定費） | 0.85秒 |
| ルールなし、11ファイル | 0.16秒 |

### 内訳

- kuromoji の辞書を4回読んでいる（固定費の約0.7秒）。
  - node_modules に kuromojin が4か所ある。トップレベル、textlint-rule-max-ten の fork、nlcst-parse-japanese、analyze-desumasu-dearu の下。
  - `kuromoji.builder` の呼び出しをフックで数えると4回だった。
  - 辞書の読み込みは1回0.15〜0.2秒。辞書を1つ読んだ node プロセスの RSS は約500MB。
- 同じ本文を何度も形態素解析している（本文の処理の約1.45秒）。
  - kuromoji.js で本文全体を1回解析すると0.13〜0.15秒。
  - 形態素解析を使うルールが約12個あり、それぞれが別々に解析していると見ている。kuromojin のキャッシュはコピーをまたいで共有されず、解析する単位（文、段落など）もルールごとに違う。ルールごとの内訳は計測していない。
- ルールを1つずつ有効にしたときの時間（11ファイル）。
  - 形態素解析を使うルール：0.54〜0.91秒。最も遅いのは ja-hiragana-fukushi。
  - 正規表現などのルール（prh、max-kanji-continuous-len、general-novel-style-ja、auto-ruby など）：0.16〜0.23秒で、ルールなしとほぼ同じ。
  - no-insert-dropping-sa は、11ファイルのほうが1字のファイルより速いという原因不明の結果になったので除外する。

### Rust（lindera 6.2、IPADIC 埋め込み）との比較

| | kuromoji.js | lindera |
|---|---|---|
| 辞書の読み込み | 150〜200ms | 0.4ms |
| 本文全体の解析 | 130〜150ms | 11〜12ms |
| プロセス全体 | — | 0.02秒（2回目以降） |

1ファイル（約1,070トークン）で2つの解析器の出力を比べると、差の大部分は空白と改行をトークンにするかどうかだった。
区切り方の違いは1か所で、kuromoji.js は「それから」を1語にし、lindera は「それ」と「から」に分けた。
接続詞を見るルール（no-doubled-conjunction など）の結果に直接響く。

### 計測からの結論

重さの原因は形態素解析の重複であり、Rust で書けば速くなる。
ただし、要点は言語ではなく、解析を1回だけ行い、その結果を全ルールで共有する設計にある。

## 方針の転換：textlint 以上のものを作る

textlint の互換（npm のルールを動かすこと）は目指さない。
JS のルールを動かすには JS エンジンを埋め込むことになり、重さの原因が残るからである。
代わりに、次の2つを扱える校正ツールを作る。

- 日本語の文章（小説の原稿など）
- ロジバンと、それを改造した人工言語

## 全体の構成：二段に分ける

前段で文を解析し、後段で検査する。

| | 日本語 | ロジバン、改造ロジバン |
|---|---|---|
| 前段：区切りと品詞 | 統計で語彙と区切りを学び、点予測法で品詞を付ける | PEG 文法から生成した解析器で、語と selma'o と構文木を得る |
| 後段：検査 | 規則による検査と、言語モデルによる違和感の検出 | 同じ |

前段と後段は、範囲（ファイル中の位置）とタグが付いたトークン列、必要なら構文木、という共通の中間表現でつなぐ。
前段はその中間表現を JSONL で出力する小さな道具にし、後段の検査器はそれを読むだけにする。
言語を足しても、検査器には手を入れずに済む。

crate は workspace の中で `panini-` を前に付けて分ける案がある（例：`panini-core`、`panini-ja`、`panini-jbo`、`panini-lint`）。
crates.io では `panini` が別のプロジェクト（構文解析器の生成器。版は 0.0.0、最終更新は2016年）に使われている。
`panini-lint` と `panini-rs` は2026年11月10日の時点で空いていた。そのほかの名前は調べていない。

## 日本語の前段

### 教師なし形態素解析

NPYLM（Mochihashi ら 2009）は、辞書も正解データも使わず、生の文字列から単語分割を学ぶ。
単語の階層 Pitman-Yor 言語モデルの中に文字の綴りのモデルを入れ子にし、ブロック化 Gibbs サンプリングで分割をサンプリングする。

PYHSMM（Uchiumi ら 2015）は NPYLM を拡張し、単語分割と品詞のクラスを同時に教師なしで学ぶ。
論文の本文から確かめたこと：

- クラスの数 K は手で決める（実験では10〜50）。無限 HMM への拡張は可能だと書かれているが、実装はされていない。
- 教師なしで得られる品詞の精度は、正しく分割できた語に限っても Kyoto で57.4%、BCCWJ で50.2%。使われないクラスや、統語的に違う語が混ざったクラスが残る。
- タグ付きの文を1万文混ぜる半教師あり学習で、分割は88〜92%、品詞は83〜87%になる。
- 人が決めた基準に合わせるには、識別モデルによる半教師あり学習が重要だと著者たちは結んでいる。

作品のコーパスから語彙を学ぶので、「日輪草修道会」「〈姉妹〉」のような造語でも区切りを誤りにくくなると期待できる。
ただし、教師なしで得られるクラスには「助詞」「副詞」のような名前が付かない。

### 品詞の付け方（二段に分ける）

前段をさらに分け、語彙と区切りは NPYLM や PYHSMM で学び、品詞は点予測法で付ける案を有望とした。

- 点予測法（KyTea、Neubig ら 2011）は、文字と文字の間ごとに区切るかどうかを分類器で判定する。部分的な正解と能動学習で、別の分野へ簡単に合わせられる。
- Vaporetto（赤部ら 2022、2024）は点予測法を Rust で高速に実装したもので、MIT と Apache-2.0 のデュアルライセンス。

ほかに検討した品詞の付け方：

- 半教師あり学習で、タグ付きの文を少し混ぜる（PYHSMM の論文で確かめられている）。
- 語とその語がとれる品詞の対応表で学習を絞る。PYHSMM に組み込んだ例があるかは確かめていない。
- 教師なしのクラスに、頻度の高い語を見て人が名前を付ける。再学習でクラスの番号が入れ替わるので、目印の語で対応づけ直す必要がある。

## ロジバンの前段

ロジバンでは、統計で分割する段は要らない。

- 語の区切りは、語の形（子音と母音の並び方）から機械的に決まる。`lenu`（= `le nu`）のように続けて書かれた cmavo も一意に分けられる。
- 構文も一意に決まるので、PEG 文法から解析器を作れば構文木が得られる。
- cmavo には selma'o（文法上の類）があり、brivla や cmevla は語の形でわかる。品詞より細かい情報が得られる。

改造したロジバンは、自分の PEG 文法のファイルを1つ持てば同じように扱える。
ilmentufa は、標準の `camxes.peg` のほか、実験的な文法を足した派生文法（camxes-beta、cbm、ckt など）を別々の PEG ファイルとして持ち、そこから解析器を生成している。

ロジバンについての上の記述は知識にもとづくもので、文法書で確かめてはいない。

### 注意点

- 正式な文法は『The Complete Lojban Language』（1997）の YACC 文法だという指摘があり、PEG 文法の位置づけには議論がある。
- SA（直前の語を取り消す cmavo）の扱いは、標準の camxes 以外の PEG では壊れているか、削除されているという指摘がある。
- Rust の既存実装として camxes-rs と jbogenturfahi（Pest 文法）を見つけたが、動かしていない。改造版の文法を書くことを考えると、PEG を読み込んで解析器を作る部分を自分で実装するほうが合っているかもしれない。

## 後段：検査

### 表層の規則

いまの textlint の設定のうち、prh、文の長さ、読点の数、漢字の連続、ルビ（auto-ruby）は品詞を使っていない。
これらはトークン列か文字列だけで書ける。

### 品詞と構文木の規則

- 日本語：品詞と表記の組み合わせで書く（例：補助動詞をひらがなに開く、同じ助詞が1文に2回出る）。
- ロジバン：構文木を見る規則を書ける。
  - 省略してよい終止語（`ku`、`kei`、`vau` など）を、省くか書くかのスタイル規則。ilmentufa の構文木では、省略された終止語は解析器が補ったノードとして表される。
  - 項構造に対する sumti（項）の数や並び。

### 言語モデルによる違和感の検出

規則に頼らない検査で、textlint にはない部分である。

- 単語モデルで、作品の中で確率がきわだって低い言い回しを指摘する。
- 綴りが似ていて出てくる文脈も似ている語の組を、表記の揺れの候補として挙げる。
- 文字モデルで、語らしくない綴りを指摘する。人工言語では、音素配列の規則を破った綴りや誤字の検出に使える。
- ロジバンでは、1文字の誤字が文法的に正しい別の語になることがよくある。構文解析では捕まえられないので、「この selbri がこの文脈で使われることはまずない」という判定が特に役立つ。

弱みは、指摘の理由を説明しにくいことと、しきい値の調整が要ることである。

## ADRで決めること

- 中間表現（トークン、範囲、タグ、構文木）のデータ構造と、JSONL の形式。
- 日本語の前段：NPYLM、PYHSMM、点予測法のどれを、どの順に実装するか。依存に入れるか、再実装するか。
- 品詞の体系：IPADIC の品詞に合わせるか、独自にするか。
- ロジバンの前段：どの PEG 文法を基にするか。SA をどう扱うか。PEG の解析器を自作するか。
- 教師なしのクラスを規則から参照する方法（目印の語による固定など）。
- 言語モデルによる検出のしきい値と、指摘の出し方。
- `--fix` による自動修正を扱うか。
- テスト：textlint のルールを移すなら、upstream のテストにある例文を fixture にする。

## 名前

パーニニは、サンスクリットの文法を形式的な規則の体系として書き上げた古代インドの文法家である。
BNF が「Panini-Backus form」と呼ばれることもあり、文法から解析器を作る設計に合う。
ほかに検討した候補は、masora、tikkun、gloss、suiko（推敲）、koshu（校讎）、stet などである。

## 参考文献

### textlint と計測

- textlint discussion #1286（常駐プロセスによる高速化の提案）：https://www.github.com/textlint/textlint/discussions/1286
- lindera：https://github.com/lindera/lindera
- autocorrect（CJK の空白と句読点を整える Rust のツール）：https://www.lib.rs/crates/autocorrect
- zhlint（中国語向けの linter）：https://lib.rs/crates/zhlint

### 形態素解析と単語分割

- Daichi Mochihashi, Takeshi Yamada, Naonori Ueda. "Bayesian Unsupervised Word Segmentation with Nested Pitman-Yor Language Modeling." ACL-IJCNLP 2009, pp. 100–108. https://aclanthology.org/P09-1012.pdf
- Kei Uchiumi, Hiroshi Tsukahara, Daichi Mochihashi. "Inducing Word and Part-of-Speech with Pitman-Yor Hidden Semi-Markov Models." ACL-IJCNLP 2015, pp. 1774–1782. https://aclanthology.org/P15-1171.pdf
- Graham Neubig, Yosuke Nakata, Shinsuke Mori. "Pointwise Prediction for Robust, Adaptable Japanese Morphological Analysis." ACL 2011, pp. 529–533. https://aclanthology.org/P11-2093.pdf
- 赤部晃一, 神田峻介, 小田悠介, 森信介.「Vaporetto: 点予測法に基づく高速な日本語トークナイザ」言語処理学会 第28回年次大会, 2022. https://www.anlp.jp/proceedings/annual_meeting/2022/pdf_dir/D2-5.pdf
- Koichi Akabe, Shunsuke Kanda, Yusuke Oda, Shinsuke Mori. "Vaporetto: Efficient Japanese Tokenization Based on Improved Pointwise Linear Classification." arXiv:2406.17185, 2024. https://arxiv.org/abs/2406.17185
- Vaporetto の実装：https://github.com/daac-tools/vaporetto
- Taku Kudo, John Richardson. "SentencePiece: A simple and language independent subword tokenizer and detokenizer for Neural Text Processing." EMNLP 2018. https://arxiv.org/abs/1808.06226
- Rico Sennrich, Barry Haddow, Alexandra Birch. "Neural Machine Translation of Rare Words with Subword Units." ACL 2016. https://aclanthology.org/P16-1162.pdf

### ロジバン

- ilmentufa（ロジバンの PEG 文法と JavaScript の解析器）：https://github.com/lojban/ilmentufa
- ilmentufa の構文木の説明：https://github.com/lojban/ilmentufa/blob/master/PARSE_TREE.md
- lojban メーリングリスト「Where is the latest/official PEG grammar?」：https://groups.google.com/g/lojban/c/8inwnU-vgsk/m/5XQHIy5dAgAJ
- lojban メーリングリスト「questions about camxes PEG grammar」：https://groups.google.com/g/lojban/c/a205tqvyY3I/m/7OfwMvp0AQAJ
- camxes-rs（Rust）：https://docs.rs/crate/camxes-rs/1.1.1
- jbogenturfahi（Rust、Pest 文法）：https://github.com/lojban/jbogenturfahi
- johaus（Go）：https://pkg.go.dev/within.website/johaus/parser
- tersmu（意味解析、Haskell）：https://github.com/lojban/tersmu
- vlazba（lujvo の生成と解析、Rust）：https://docs.rs/crate/vlazba/0.7.9

### 名前

- crates.io の `panini`：https://crates.io/crates/panini
