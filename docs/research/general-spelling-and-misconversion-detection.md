# 一般的な誤字と誤変換の検出手法

## 概要

脱字や転字では、辞書と重み付き編集距離で候補を作り、原文を維持する場合と比較する方法が使える。
同音異字の誤変換では、読みから候補を作り、品詞、係り受け、共起、前後の語を使って、文中での適否を判定する。
どちらでも候補を作る段階と警告を出す段階を区別する。
候補が広くても、原文が成り立つ文で警告を出せば適合率は下がる。

Wikipedia 由来でない英語データを集計すると、Aspell の誤綴り標本では、隣接転置込みで距離1以内に正解があるペアは513件中276件、距離2以内では413件だった。
手書きや綴り試験を多く含む Birkbeck では、それぞれ34,846件中11,491件と20,181件だった。
単一の距離上限で拾える割合は誤りの由来によって変わる。［P1］

## 範囲と方法

キーボード入力による文字の脱落、余分な文字、置換、転置、語の連結・分離、IME の誤変換、実在語の取り違えを対象にする。
文法上の誤りが同じ編集操作で表現される場合は、評価時に誤綴りと種別を分ける。
文章の言い換え、事実訂正、スタイルガイドによる許容表記の統一は、誤字の正解ラベルから分ける。

調査日は 2026-12-13、panini-lint の基準は `a10408eed7a67e7f12e94674cc70c470fa4b499f` である。
既存の[校正ツールの実装調査](proofreading-tools-architecture-survey.md)を踏まえ、今回は誤りの発生経路に対する候補生成と検出の根拠を調べた。
検索には `non-word real-word spelling correction noisy channel`、`Japanese homophone error decision list`、`局所 大域 文脈 同音異義語 誤り`、`finite-state spelling POS n-gram`、`NeuSpell BEA-60K`、`Chinese spelling phonological visual similarity`、`KAGAS spacing QALB` を使い、著者の本文と配布元の資料を確認した。
前回の Wikipedia による精度調査を、手法を考える背景として参照した。［P1］［P2］

## 何を検出するかで候補と判定を変える

| 誤りの種類 | 候補を作る方法 | 警告の根拠と注意点 |
| --- | --- | --- |
| 一般的な打鍵ミス | 辞書・活用辞書から、挿入、削除、置換、隣接転置で近い語を出す。キーボードの近接キーや重複打鍵に低いコストを設定する。［P3］［P4］ | 文中で使える語かを確認する。辞書にないまれな語、活用、固有名詞、専門語はそのまま使われ得る。 |
| 語の連結・分離 | 空白やハイフンの追加・削除を候補にし、元の切り方と代替の切り方を比べる。複数トークンをまたぐ候補も持つ。［P5］ | 複合語、改行、言語ごとの分かち書きと照合する。和文と英数字の間の原稿スペースは、プロジェクトで選択する表層ルールで扱う。［P2］ |
| 日本語 IME の誤変換 | 解析で得た読みから同音・近音の語を引く。活用後の表層や、切れ目の異なる読みの連続にも候補を広げる。例えば「原因を追求する」の「追求」と「追究」を候補にする。［P6］［P7］［P8］ | 読みの一致は候補の根拠になる。選択には、係り受け相手、品詞、語の結び付きなどを使う。読みが近くても両方の用法が成り立つ場合は警告を見送る。 |
| 実在語の取り違え | 英語の `brakes` と `breaks` など、混同しやすい語の集合を作る。綴りの類似だけで届かない候補を発音や混同表から補う。［P8］［P9］ | 辞書に両方が載るため、前後の語、品詞、構文、共起の差を使う。単に頻出する方への書き換えを避ける。 |
| 中国語の誤字・誤変換 | 同音・近音と類形字を候補にする。入力方式を扱う場合は、ピンインの混在と漢字から漢字への取り違えを区別する。［P10］［P11］ | 音と字形で出した候補を文脈で検証する。簡体字・繁体字や地域の表記差を許容した対照データで調べる。 |
| 誤り方が入力経路で変わる場合 | 入力経路に応じて誤りモデルを変える。OCR では認識前後の文字列から置換の傾向を学べる。音声認識では複数の認識候補を再評価できる。［P22］［P23］ | 誤読や誤認識の評価では、それぞれの入力から得た候補と評価データを使う。 |

## 採点方式の比較

### 辞書・有限状態と重み付き編集距離

Damerau の古典的手法は、辞書外の語に対して文字の置換・欠落・追加・転置を扱う。
Brill と Moore は誤りモデルを文字の一対一の置換から一般の文字列間の編集に広げ、重みを学習した。
文字列の編集単位を広げると、複数文字にまたがる入力の癖や語境界をモデルに表せる。［P3］［P4］

noisy channel モデルでは、候補の文脈への適合度 `log P(候補 | 文脈)` に、候補から観測された入力が生じる度合い `log P(入力 | 候補)` を加える。
編集コストは後者の近似に使える。
例えば隣接キーの置換は起きやすい方向に重みを付けられる。
採点の対象に原文を維持する選択も含めると、修正を出すか見送るかを、候補の順位とは別に判断できる。［P4］［P8］

有限状態トランスデューサは、形態素の規則で有効な語形を受理し、誤り候補への変換にコストを付けられる。
Divvunspell は重み付き有限状態のスペルチェックを実装しており、Pirinen らは英語・フィンランド語で品詞 n-gram による候補の再順位付けを検証した。
活用語や複合語の妥当性を判定する辞書と、文でどの候補が自然かを判定するモデルを組み合わせる方式である。［P12］［P13］

### 混同語集合と、文中で成立するかの判定

Golding は、周辺に現れる語と、直近の語・品詞の並びを組み合わせて実在語の取り違えを判定した。
LanguageTool の開発資料では、英語やドイツ語の混同語を Google 由来の語 n-gram で比較している。
日本語では、同音語のどちらが文脈に合うかを決定リストで選ぶ方法や、局所 n-gram に新聞記事全体の話題モデルを加える方法が報告されている。［P6］［P7］［P9］［P14］

角田らの新聞コーパスの実験では、局所モデルで訂正しにくかった一部の語に記事全体の情報が役立ったが、全体の指標の改善は小さかった。
評価用の誤りは既知の同音語の置換で人工的に作られた。
panini-lint で比べるなら、同じ候補を用いて、文字 n-gram、単語・品詞 n-gram、係り受け相手との共起を順に加え、自然に生じた誤りと正常例でそれぞれ比較する。［P7］

### 文脈モデルによる再順位付けと編集の予測

NeuSpell は、誤りを含む文脈を作る学習方法と、文脈を使う複数の英語スペルチェッカーを比較した。
BEA-60K と JFLEG に由来する自然誤りを評価に使い、人工誤りと結果を分けている。
候補の再順位付けでは、辞書や読みから得た候補を文脈モデルで採点すると、生成可能な訂正を限定した上で比較できる。［P15］

別の方式では、入力に対して維持、挿入、削除、置換などの編集を予測する。
GECToR はその例だが、対象には文法誤りも含まれる。
文全体を生成するモデルを比較に入れる場合は、出力を原文へ整列して編集位置を取り出し、正しい原稿への変更や文体の変更を集計する。
既定の実行経路に加えるかは、候補方式と同じ評価データで比較した上で判断できる。［P16］

## Wikipedia 以外の英語データで距離の到達範囲を確認した

Mitton が公開する Birkbeck、Aspell、Holbrook の配布ファイルを取得した。
Birkbeck は主に手書きの綴り試験と自由作文から採った誤綴りを含む。
Holbrook は生徒の文章と修正タグを持ち、タグには綴り以外の訂正も含まれる。
ファイルの行またはタグを一件とし、入力・訂正先の両方が ASCII 英字だけで、小文字化した後も異なるペアを比較した。
空白と句読点が関わるペアはこの距離の集計から外した。［P1］

| データ | 集計対象 | Levenshtein 距離1以内 | 隣接転置込みの OSA 距離1以内 | OSA 距離2以内 | 入力が辞書に載る |
| --- | ---: | ---: | ---: | ---: | ---: |
| Birkbeck | 34,846 | 10,773 | 11,491 | 20,181 | 4,318 |
| Aspell | 513 | 250 | 276 | 413 | 30 |
| Holbrook | 2,154 | 1,216 | 1,286 | 1,888 | 1,010 |

辞書判定には macOS の `/usr/share/dict/words` を小文字化した234,456語を使った。
この辞書に訂正先が載る条件も課すと、Aspell の距離2以内で正解まで届く上限は513件中373件である。
辞書に載る入力を警告対象から外すと348件に下がった。
Birkbeck の同じ三段階は20,181件、17,115件、14,453件だった。
この値は、正解に到達するための必要条件を数えた上限であり、候補順位や実際の適合率を測る値ではない。

## Wikipedia 以外の評価データの組み合わせ

| 言語・対象 | 使える評価データ | 対象を揃える際の判断 |
| --- | --- | --- |
| 英語の綴り・打鍵 | Birkbeck、Aspell、Holbrook。文脈つき比較には NeuSpell が用いた BEA-60K と JFLEG。［P1］［P15］ | 単語ペアで候補の網羅を測り、文脈つきの原稿で検出と訂正を評価する。手書き、学習者作文、実際の打鍵の結果は別に集計する。 |
| 日本語の誤変換 | GitHub Typo Corpus の日本語の自然な訂正と、入力誤りの種類を人手で確認した対象原稿。読みや共起の候補には UniDic と BCCWJ の資源がある。［P17］［P18］ | コード、英語、Markdown、意味の変更をラベルで分ける。新聞の人工同音語置換は候補生成の診断に使い、実変換の性能は自然な訂正で測る。［P7］ |
| 中国語の同音・類形 | SIGHAN 2015 の学習者作文、ピンイン混在も扱う RCSCB。［P11］［P19］ | 文字の取り違えと IME の入力途中の表記を分け、正しい簡繁・地域表記も評価に加える。 |
| 韓国語の語境界、アラビア語の入力誤り | 韓国語は Kor-Native、Kor-Learner、Kor-Lang8 と KAGAS。アラビア語は QALB の母語話者コメントと学習者テキスト。［P20］［P21］ | 文法訂正データから綴りと語境界のラベルを取り出し、学習者と母語話者の結果を分ける。 |

## panini-lint で比較する順序

現行の PoC は言語別の候補、編集距離、文字・語の n-gram、混同表、警告しきい値を備えている。
日本語は書記素単位、英語は Unicode の語境界で走査する。
前回の評価では改善モデルで正解候補を得たのが150件中15件で、そのうち13件を正しく警告した。
正解を候補に入れる段階の強化を優先する根拠になる。［P2］

一般の打鍵ミスには、現行の編集距離1を基準に、距離2を許す条件、近接打鍵の重み、挿入・削除と語境界の候補を一つずつ追加して比べる。
日本語の誤変換では、読みから引いた単語・活用形・複合語の候補と、現行の表層候補を比較する。
同音語だけを増やした場合と、品詞や係り受け・共起の判定を加えた場合を分ければ、見逃しと誤警告の両方を追える。

評価は、候補集合の網羅率、正解が含まれる場合の順位、位置検出の適合率・再現率、正しい置換を添えた診断の適合率・再現率を別々に測る。
正しい原稿1,000書記素あたりの誤警告数も報告する。
学習と開発と評価を記事やリポジトリで分け、修正前後の近い重複を除く。
検出方式を比較するときは同程度の誤警告数で拾えた件数を、採点方式を比較するときは同じ候補集合で第1位の正解率を比べる。

## 再現と残る問い

配布ページの表示上の `birkbeck.dat` は実際には `missp.dat` へのリンクだった。
配布元が示す実ファイルを、研究用の Ruby スクリプトに渡して集計した。
ASCII 英字ペアの距離は Levenshtein と隣接転置を許す Optimal String Alignment（OSA）で計算した。
集計では行やタグを一実例として扱い、小文字化後の重複を改めて除いていない。
［P1］の三ファイルと `/usr/share/dict/words` の取得時の SHA-256、および実行スクリプトは再現資料にまとめた。

今回は距離と辞書条件の到達範囲を測った。
打鍵位置の重み、読みからの候補生成、文脈による採点の効果は、同じ非 Wikipedia の評価用データで比較する余地がある。
日本語の対象原稿で自然な誤変換をどれだけ集められるか、辞書やコーパスをモデル配布に使える条件は未確認である。

## 参考文献

- ［P1］Roger Mitton。[Corpora of misspellings for download](https://titan.dcs.bbk.ac.uk/~roger/corpora.html) と [Birkbeck](https://titan.dcs.bbk.ac.uk/~roger/missp.dat)、[Aspell](https://titan.dcs.bbk.ac.uk/~roger/aspell.dat)、[Holbrook tagged](https://titan.dcs.bbk.ac.uk/~roger/holbrook-tagged.dat)。
- ［P2］panini-lint、`a10408eed7a67e7f12e94674cc70c470fa4b499f`。[初期モデルの設計](https://github.com/tett23/panini-lint/blob/a10408eed7a67e7f12e94674cc70c470fa4b499f/docs/adr/0002-wikipedia-typo-models.md)、[誤字候補のソース](https://github.com/tett23/panini-lint/blob/a10408eed7a67e7f12e94674cc70c470fa4b499f/poc/crates/poc-core/src/typo.rs)、[段階別の精度調査](typo-accuracy-next-investigation.md)。
- ［P3］Fred J. Damerau、1964。[A technique for computer detection and correction of spelling errors](https://doi.org/10.1145/363958.363994) の抄録と一編集の条件。
- ［P4］Eric Brill、Robert C. Moore、2000。[An Improved Error Model for Noisy Channel Spelling Correction](https://aclanthology.org/P00-1037.pdf) の編集モデル。
- ［P5］Markus Näther、2020。[An In-Depth Comparison of 14 Spelling Correction Tools on a Common Benchmark](https://aclanthology.org/2020.lrec-1.228.pdf) §§3–4。語の連結・分離の種類と採点。
- ［P6］Hiroyuki Shinnou、1999。[Detection of Japanese Homophone Errors by a Decision List Including a Written Word as a Default Evidence](https://aclanthology.org/E99-1024.pdf) §§2–5。
- ［P7］角田孝昭、乾孝司、山本幹雄、2011。[局所的及び大域的文脈を併用した日本語同音異義語誤りの訂正](https://www.anlp.jp/proceedings/annual_meeting/2011/pdf_dir/P3-14.pdf) §§2–3、表1と2。
- ［P8］Kristina Toutanova、Robert C. Moore、2002。[Pronunciation Modeling for Improved Spelling Correction](https://aclanthology.org/P02-1019.pdf) の発音モデル。
- ［P9］Andrew R. Golding、1995。[A Bayesian Hybrid Method for Context-sensitive Spelling Correction](https://aclanthology.org/W95-0104.pdf) §3。
- ［P10］Xingyi Cheng ほか、2020。[SpellGCN: Incorporating Phonological and Visual Similarities into Language Models for Chinese Spelling Check](https://aclanthology.org/2020.acl-main.81.pdf) §§1–3。
- ［P11］Yue Wang ほか、2024。[Towards More Realistic Chinese Spell Checking with New Benchmark and Specialized Expert Model](https://aclanthology.org/2024.lrec-main.1440.pdf) §§1–3。
- ［P12］Tommi A. Pirinen、Sjur N. Moshagen、2025。[Divvunspell—Finite-State Spell-Checking and Correction on Modern Platforms](https://aclanthology.org/2025.cgmta-1.9.pdf) §§2–3。
- ［P13］Tommi A. Pirinen、Miikka Silfverberg、Krister Lindén、2012。[Improving Finite-State Spell-Checker Suggestions with Part of Speech N-Grams](https://www.data.cicling.org/ijcla/2012-2/IJCLA-2012-2-pp-155-168-Improving%20Finite-State%20Spell-Checker.pdf) の候補の再順位付けと英語・フィンランド語の実験。
- ［P14］LanguageTool。[Finding errors using n-gram data](https://dev.languagetool.org/finding-errors-using-n-gram-data.html) の Background。
- ［P15］Sai Muralidhar Jayanthi、Danish Pruthi、Graham Neubig、2020。[NeuSpell: A Neural Spelling Correction Toolkit](https://aclanthology.org/2020.emnlp-demos.21.pdf) の学習データと表2。
- ［P16］Kostiantyn Omelianchuk ほか、2020。[GECToR – Grammatical Error Correction: Tag, Not Rewrite](https://aclanthology.org/2020.bea-1.16.pdf) §§2–3。
- ［P17］Masato Hagiwara、Masato Mita、2020。[GitHub Typo Corpus](https://aclanthology.org/2020.lrec-1.835.pdf) のデータ収集・選別と多言語の分析。
- ［P18］国立国語研究所。[UniDic とは](https://clrd.ninjal.ac.jp/unidic/about_unidic.html)、[BCCWJ の形態論情報](https://clrd.ninjal.ac.jp/bccwj/morphology.html)、[語彙表](https://clrd.ninjal.ac.jp/bccwj/freq-list.html)。
- ［P19］Yuen-Hsien Tseng ほか、2015。[Introduction to SIGHAN 2015 Bake-off for Chinese Spelling Check](https://aclanthology.org/W15-3106.pdf) §§1–3。
- ［P20］Soyoung Yoon ほか、2023。[Towards standardizing Korean Grammatical Error Correction: Datasets and Annotation](https://aclanthology.org/2023.acl-long.371.pdf) のコーパス、図1と誤り分類。
- ［P21］Alla Rozovskaya ほか、2015。[The Second QALB Shared Task on Automatic Text Correction for Arabic](https://aclanthology.org/W15-3204.pdf) §§2–4。
- ［P22］Okan Kolak ほか、2003。[A Generative Probabilistic OCR Model for NLP Applications](https://www.kolaks.net/okan/publications/hltNaacl03.pdf) の確率モデルと評価。
- ［P23］Yuchen Hu ほか、2024。[Listen Again and Choose the Right Answer: A New Paradigm for Automatic Speech Recognition with Large Language Models](https://aclanthology.org/2024.findings-acl.37.pdf) の複数の認識候補による再評価。
