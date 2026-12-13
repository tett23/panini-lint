# Wikipedia 以外の実際の訂正例

## 概要

公開コミット、出版社の正誤表、論文に掲載された自然な誤りから、[訂正例31件の出典](non-wikipedia-correction-index.tsv)を整理した。
内訳は日本語22件、英語5件、中国語2件、スペイン語2件である。
出典索引の各行に、誤りの種類、資料と掲載位置を記録した。
名前や語の取り違えも含めたため、文字列だけで判定できる誤植と、原文の文脈や補足資料を要する事例を評価時に区別できる。［P1–P7］

GitHub Typo Corpus 1.0.0 の保存版を取得し、圧縮ファイルの整合性と SHA-256 を確認した。
全文を走査すると、日本語の文章ファイルから条件に合う重複のない候補が870件見つかった。
この数は自動分類と抽出条件を通過した候補数であり、31件のように個別に確認した事例の数とは異なる。［P1］

## 範囲と方法

2026年12月13日に調査した。
出版社の正誤表は訂正前後が確認できる箇所を選び、数値の更新、記述の撤回、単なる表記統一は除いた。
公開リポジトリでは、Rust 日本語版と CommonMark 仕様の訂正コミットを親コミットと比較した。
GitHub Typo Corpus から採用した8件は、そのコーパスの訂正前後と照合した。
論文の医療記録と自然誤りデータの例からは、著者が挙げた短い語句を採った。［P1–P7］

## 収集結果

| 用途 | 索引の項目 | 出典 |
| --- | --- | --- |
| 日本語の同音語の判定 | ja12、ja13 | Rust 日本語版の公開コミット。［P2］ |
| 日本語の助詞の脱落と重複 | ja04、ja05 | GitHub Typo Corpus の公開文書。［P1］ |
| 専門用語の誤変換 | ja14、ja16 | 医療記録の観察例。［P4］ |
| 出版物の転置と脱字 | ja18、ja20 | 出版社の正誤表。［P5］ |
| 英語の綴りと実在語 | en01、en05 | CommonMark のコミットと実在語誤りのコーパス。［P3］ |
| 中国語の近音による語の取り違え | zh01 | LEMON の自然な誤りの例。［P6］ |
| スペイン語の余分な文字 | es02 | FundéuRAE の正誤表。［P7］ |

GitHub Typo Corpus の全353,055編集を走査し、編集前後で自動判定の言語とファイルパスが一致し、配布元の `is_typo` が真の行から候補を得た。
文章用の拡張子に限り、短すぎる行、長い行、差分が大きい行、同じ前後文の組を除いた。
抽出後は日本語870件、英語61,318件、簡体字中国語1,561件だった。
配布元の自動判定により、文字の誤りに加えて文法訂正や言い換えが残る。
日本語の候補については、文を同梱せず、リポジトリ・コミット・ファイル・編集番号を引ける索引を用意した。［P1］

## 再現と残る問い

候補索引と抽出スクリプトは `non-wikipedia-correction-sources.tar.gz` に収録した。
保存版の圧縮ファイルを入力にすると、前後の文と出典の対応を手元で確認できる。
原文を改めて配布する場合は、コーパス全体で一律に扱わず、当該リポジトリの利用条件を確認する。［P1］

```sh
ruby inspect-corpus.rb github-typo-corpus.v1.0.0.jsonl.gz > screened.ndjson 2> corpus-counts.json
```

文脈を含む評価では、公開差分から訂正前後の同じ文を取り出し、文脈のない正誤表の語句は語単位の事例として使う。
修正済みの対照文以外の正常原稿と、候補870件すべての個別判定は未整備である。

## 本文を同梱しない外部評価

日本語の技術文書51件を、ローカルでの比較に用いた。
GitHub Typo Corpus の Angular 日本語版7件、Docker 日本語版32件、Doma 1件は、前後の文を読んで誤字・脱字・誤変換と判断した。
Rust 日本語版の11件は訂正コミットとその親の差分から採った。
修正済みの文を同数用意し、前後を合わせて102件の入力テキストはすべて異なることを確認した。
この51件は誤りの種類を確かめて選んだ小規模な技術文書の標本であり、元コーパスの無作為標本ではない。［P1］［P2］

採用した GitHub 訂正時点のライセンスを48参照で照合した。
Angular 日本語版は MIT、Docker 日本語版と Doma は Apache-2.0、Rust 日本語版は提供されている選択肢のうち MIT を記録した。
評価対象の内訳は MIT 18件と Apache-2.0 33件である。
本文の商用利用に制約があった JavaScript Primer の旧版と LEMON、および再配布条件を個別に確認していない出版物の抜粋は、この測定に入れていない。
[評価用の出典一覧](non-wikipedia-evaluation/cases.ndjson)には、コミット、行または編集番号、ライセンス文への固定リンクとハッシュ、前後文のハッシュだけを記録した。［P1］［P2］

評価は前回の日本語モデルと、[95,000記事で学習した文脈頻度方式](typo-context-frequency-experiment.md)を比較した。
旧モデルのスコア差48と、新方式単独のしきい値0.6953804、旧モデルに追加する場合のしきい値2.8386703は、いずれも Wikipedia の評価で決めた値を固定した。
訂正位置と訂正文字列の両方が一致した警告を正解とした。
「全警告」は訂正前後の102文で出した警告数で、修正済み文に残った警告は別に数えた。

| 方式 | 正解 / 全警告 | 適合率 | 再現率 | 修正済み51文への警告 |
| --- | ---: | ---: | ---: | ---: |
| 旧モデル | 0 / 14 | 0.0% | 0.0% | 7 |
| 文脈頻度方式 | 5 / 12 | 41.7% | 9.8% | 3 |
| 旧モデルを維持して文脈頻度方式で追加 | 1 / 15 | 6.7% | 2.0% | 7 |

文脈頻度方式単独の正解は、Angular 日本語版1件、Docker 日本語版2件、Doma 1件、Rust 日本語版1件だった。
正解が候補に入ったのは51件中9件で、42件では正解を候補に生成できなかった。
修正済み文への警告は、対象となった訂正とは別の箇所に潜む誤りまで人手で判定した数ではない。
他分野や他言語に結果を一般化できるかは未確認である。
[取得元ごとの集計](non-wikipedia-evaluation/results.ndjson)を記録した。

### 再現手順

[評価スクリプト](non-wikipedia-evaluation/run.sh)は出典一覧とハッシュを照合し、前後文を一時ディレクトリだけに展開する。
終了時に一時ファイルを削除し、結果には本文を出力しない。
Rust 日本語版のローカル clone には出典一覧が指すコミットと親コミットが必要である。
GitHub Typo Corpus が手元にない場合は、[取得スクリプト](non-wikipedia-evaluation/fetch-corpus.sh)で保存版を取得できる。
[ライセンス照合スクリプト](non-wikipedia-evaluation/verify-licenses.rb)は、固定リンクから取得したライセンス文を出典一覧のハッシュと比較する。

```sh
sh docs/research/non-wikipedia-evaluation/fetch-corpus.sh /path/to/github-typo-corpus.jsonl.gz
ruby docs/research/non-wikipedia-evaluation/verify-licenses.rb /path/to/license-cache
```

旧モデルは前回の `japanese-precision-reproduction.tar.gz` にある。
`rules.tsv` と `counts.tsv` が手元にない場合は、[前回の学習スクリプト](typo-context-frequency/train-patterns.rb)と既存の再現用データを使い、[学習入力の再生成スクリプト](non-wikipedia-evaluation/build-pattern-inputs.sh)を実行する。
評価スクリプトは、モデルと再生成した2ファイルのハッシュも照合する。
学習入力を再生成して測定し直し、出典別と全体の集計15行が一致することを確認した。

```sh
sh docs/research/non-wikipedia-evaluation/build-pattern-inputs.sh docs/research/typo-context-frequency prior-precision-dir jwtd_v2.0 pattern-inputs
sh docs/research/non-wikipedia-evaluation/run.sh /path/to/panini prior-precision-dir/japanese-precision.model pattern-inputs/rules.tsv pattern-inputs/counts.tsv /path/to/github-typo-corpus.jsonl.gz /path/to/rust-lang-ja/book-ja
```

## 参考資料

- ［P1］Masato Hagiwara、Masato Mita、2020。[GitHub Typo Corpus](https://aclanthology.org/2020.lrec-1.835/)、[配布情報と利用条件](https://github.com/mhagiwara/github-typo-corpus)、[2026年2月17日の配布ファイル保存版](https://web.archive.org/web/20260217103607id_/https://github-typo-corpus.s3.amazonaws.com/data/github-typo-corpus.v1.0.0.jsonl.gz)。以前の調査で原配布URLが取得できなかったため保存版を使った。
- ［P2］[Rust 文書日本語版](https://github.com/rust-lang-ja/book-ja)。個別のコミットと該当行は TSV に記載。
- ［P3］[CommonMark 仕様](https://github.com/commonmark/commonmark-spec) の訂正コミット。Jennifer Pedler、Roger Mitton、2010、[A Large List of Confusion Sets for Spellchecking Assessed Against a Corpus of Real-word Errors](https://aclanthology.org/L10-1077.pdf)、表14。
- ［P4］相良かおる、2014。[ComeJisyoの紹介と医療情報に含まれる誤字調査](https://www.jstage.jst.go.jp/article/jsik/24/2/24_2014_019/_pdf)、206–207頁。
- ［P5］[西日本出版社](https://jimotonohon.jp/news_old/teisei.html)、[みすず書房](https://www.msz.co.jp/news/misuzu/correct/)、[柏書房](https://www.kashiwashobo.co.jp/files/%E6%AD%A3%E8%AA%A4%E8%A1%A8%EF%BC%88%E8%B5%A4%E3%81%84%E9%B3%A5%E4%BA%8B%E5%85%B8%EF%BC%8920190520.pdf)の正誤表。
- ［P6］Hongqiu Wu ほか、2023。[Rethinking Masked Language Modeling for Chinese Spelling Correction](https://aclanthology.org/2023.acl-long.600.pdf)、図3。
- ［P7］FundéuRAE。[Manual de español urgente の正誤表](https://www.fundeu.es/sobre-fundeurae/manual-de-espanol-urgente-fe-de-erratas/)、44頁と130頁。
