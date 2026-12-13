# Wikipedia を用いた多言語の誤字検出と訂正候補

## 概要

Wikipedia の記事本文から前後の文脈に合う表現を学び、編集履歴から実際に起きた取り違えを学ぶ方式を試す価値がある。
記事にほとんど出ない綴りには固有名詞や専門語も含まれるため、頻度が低いだけでは警告を出さない。
具体的な訂正候補を挙げ、原文を維持する場合よりも十分な根拠があるときに診断を出す方式を第一候補とする。

最初の比較対象には英語、ドイツ語、日本語、中国語を提案する。
英語とドイツ語では辞書に載る語どうしの取り違え、日本語では漢字変換、中国語では同音字や類形字の混同を扱い、候補生成を言語ごとに交換できるかを確かめる。
タイ語とアラビア語も調査に含め、単語境界や文字表記の違いを設計上の検証項目にする。
6 言語版の現行本文と編集履歴は配布マニフェストの取得まで確認した。
モデルの精度、必要なデータ量、配布サイズは未計測である。

## 範囲と方法

対象は、本文の脱字、余分な字、置換、転置、および意図と異なる実在語への置換である。
空白の変更は、単語の連結や分離を誤ったものと、編集方針で選ぶ文字間の空白を区別する。
文法の修正、内容の訂正、文体の改善は、教師データを選ぶ際の除外項目とする。

panini-lint の基準コミットは `926c81e72db634682e3996bcff474d9451b1e0a8` である。
手元の `origin/main` との差分は ADR 管理ツールの更新であり、対象の PoC コードに差分はなかった。
仕様の決定性と `no_std + alloc` 要件、および PoC の本文解析から診断までの経路を読んだ。［P1］

一次資料は `MediaWiki Content File Exports`、`Wikipedia revisions real-word spelling errors`、`Japanese Wikipedia typo dataset`、`German Wikipedia edits`、`Chinese Spelling Check SIGHAN`、`Arabic QALB`、`Unicode word boundaries`、`JLREQ 和欧文混植`、`noisy channel spelling correction` で検索した。
公式の配布手順と論文本文で、データの定義、採取条件、評価対象を照合した。
参照日と Wikimedia 配布元の確認日は 2026-12-13 である。

## データと先行研究

| データ | 観察した事実 | panini-lint での用途と限界 |
| --- | --- | --- |
| Wikimedia 現行本文 `mediawiki_content_current` | 言語版ごとの現行リビジョンの未解析本文を月次で配布する。［P2］ | 記事本文から語や文字の並びを数える。現行本文にも誤字は残り、百科事典の文体に偏る。 |
| Wikimedia 編集履歴 `mediawiki_content_history` | 言語版ごとの公開リビジョン本文を月次で配布する。少数の記事なら Action API の `prop=revisions` でリビジョン ID、本文、編集要約などを取得できる。［P2］［P3］ | 同一記事の親リビジョンとの比較から修正方向を得る。内容更新、表記の選択、荒らしの差し戻しも含むため、抽出結果に人手で確認した標本が要る。 |
| 英語・ドイツ語の実在語の取り違え | Zesch は各言語の 500 万リビジョンを対象とし、人手確認後に英語 466 件、ドイツ語 200 件を得た。論文では人工的に作った誤りによる評価が統計手法の適合率を過大に見積もった。［P4］ | 文脈が必要な誤りを検証できる。抽出条件の違いが件数に影響するため、この件数から言語ごとの誤字率は推定できない。 |
| 日本語 Wikipedia 誤字データセット JWTD | 2019 年 6 月の履歴から、フィルター後に 526,694 の修正前後の文ペアを抽出した。人手評価で「正しい修正」と判定された比率は種類別に 69.8–88.8% だった。［P5］ | 一文字の編集と同じ読みに対する漢字変換を扱う根拠になる。助詞、口語表現、許容表記の変更も含まれる。 |
| WikEd Error Corpus、ドイツ語 ERRANT、WikiAtomicEdits | 英語 WikEd は約 1,213 万の編集済み文ペアを報告している。Boyd はドイツ語向けに編集種別を分類した。WikiAtomicEdits は 8 言語約 4,300 万件の連続した語句の挿入または削除を収録する。［P6］［P7］［P8］ | 文の対応付けと編集の選別を参考にできる。件数は編集例全体であり、誤字として使える件数は抽出条件と人手確認で求める。 |

## 訂正方法の比較

| 比較する方式 | 役割 | 確かめる点 |
| --- | --- | --- |
| 辞書と編集距離 | 辞書にない綴りを拾い、挿入、削除、置換、隣接転置が少ない語を候補にする。 | 比較の基準にする。専門語や活用形の誤検知と、実在語の取り違えの見逃しを数える。 |
| Wikipedia 現行本文の n-gram | 候補を前後の文脈に入れ、短い語列または文字列の出現傾向を比較する。 | 編集距離と同じ候補集合で順位を測る。短い文脈で根拠が薄い場合に診断を見送れるかを確かめる。 |
| 編集履歴の誤りモデルと n-gram | 修正方向つきの編集例から、意図した表記が観測された表記に化ける傾向を推定する。 | 並び順や頻度だけでは選びにくい修正の改善量と、新しい誤りを拾える範囲を測る。 |

採点の第一候補は noisy channel モデルで、原文と各候補に対して `log P(候補 | 前後の文脈) + log P(原文 | 候補)` を比較する。
前者には記事本文から作った平滑化済みの n-gram を使い、後者には編集履歴から得た置換の傾向と、編集距離によるフォールバックを使う。
編集履歴には修正された例が多いため、その件数だけでは原文を維持すべき確率を推定しにくい。
原文を保持する候補も採点し、保持する候補と次点の両方に対する差、および観測例数を、誤字を含まない文も入れた検証用データで調整する。
Kernighan らと Brill・Moore は、候補の出現確率と文字列の取り違えを組み合わせる手法を示している。
LanguageTool の公開資料には、混同しやすい実在語を前後の n-gram で比較した例がある。［P9］［P10］［P11］

## 言語ごとに変える処理

単語または短い文字列から候補を出す処理は言語別に用意し、候補を採点して診断の要否を決める処理は共有する。
Unicode の書記素クラスタ境界を考慮して編集単位を定義し、正規化前のソース範囲も保持する。
Unicode UAX #29 は、タイ語、ラオ語、中国語、日本語の単語境界を得るには辞書などの追加処理が要ると説明している。［P12］

| 言語 | 候補生成と誤検知の論点 |
| --- | --- |
| 英語 | 単語単位の編集距離と実在語の混同ペアを試す。米英の綴りの差は許容表記として評価する。 |
| ドイツ語 | 複合語と活用形を考慮する。単語頻度が低いときに誤検知が増えるかを、文字 n-gram と比較する。［P7］ |
| 日本語 | 文字単位の候補と、読みの一致で得た漢字変換候補を比較する。形態素境界をまたぐ誤りと、両方自然な表記を評価に含める。［P5］ |
| 中国語 | 文字単位の候補に同音・類形字を加える。簡体字・繁体字の変換や地域表記の差は許容例に含める。SIGHAN 2015 は百科事典と異なる文章種別での検証候補になる。［P13］ |
| タイ語 | 単語間の空白に依存せず、書記素クラスタ単位のモデルを出発点として辞書分割と比べる。履歴から得られる誤字例の量は未計測である。［P12］ |
| アラビア語 | 結合する前置詞や接続詞、母音記号の有無を含む入力で検証する。QALB には文法や句読点などの修正も含まれるため、綴りの評価には種別を確認して使う。［P14］ |

### 和文と英数字の間のスペース

和文に隣接する英字・数字の前後は、`本文にRustを使う` と `本文に Rust を使う` のように、原稿の運用に応じてスペースの有無を選べるようにする。
panini-lint の表層ルールは、原稿にスペースを入れる、入れない、検査しない、のいずれかを選ぶ案とする。
この境界の空白だけが変わった編集は、どの方針を選んでも誤字の教師データから外す。
英語の単語を誤って連結した場合など、語の境界を変える誤りは評価対象に残す。

紙面上の和欧文間のアキは組版側の字間設定で扱う。
JLREQ §3.2.6 はプロポーショナルな欧字・数字と和文の境界に四分アキを示し、行頭・行末や約物の前後で扱いを変えている。
組版側でアキを付ける原稿では、スペースを入れない方針を選べば同じ箇所にアキが重なるのを防げる。［P15］

## panini-lint への組み込み案

誤字検出は、PoC の言語解析と同じく本文のソース範囲を辿れる段で動かす。
PoC には言語つきの範囲、本文と原文の範囲対応、プレースホルダ、および診断に訂正候補を一つ添える型がある。
英語 PoC の単語切り出しは ASCII が中心で、`LangCode` にはドイツ語、タイ語、アラビア語が無いため、多言語への適用にはそれぞれ境界処理とモデルの選択経路が要る。［P1］

データの整形、集計、モデル生成は lint の外で行い、実行時は言語や表記の変種に対応する固定済みモデルを読む。
入力とモデルと設定が同じなら診断も同じになるように、整数化したスコア、候補上限、同点順、正規化と境界処理の版を固定する。
コード、URL、数式などのプレースホルダを候補の探索範囲から外し、原文のバイト範囲へ対応付けられる場合に訂正候補を返す。
未知の言語やモデルのない言語範囲では誤字診断を見送り、既知語もプロジェクトの許容語で抑制できるようにする。
Wikipedia 由来の学習データと生成物には出典を記録し、本文を含む場合の帰属・ライセンス表示と、統計や候補表の配布条件を成果物ごとに確認する。［P1］［P16］

## 再現と残る問い

次のコマンドで 2026-12-01 付の配布マニフェストを調べた。
シェルのネットワーク制限を解除した取得で全 12 件が HTTP 200 を返した。
括弧内の値はマニフェスト自体の取得バイト数である。

```sh
for kind in current history; do
  for wiki in enwiki dewiki jawiki zhwiki arwiki thwiki; do
    url="https://dumps.wikimedia.org/other/mediawiki_content_${kind}/${wiki}/2026-12-01/xml/bzip2/SHA256SUMS"
    status=$(curl -sSL --max-time 8 -o /dev/null -w '%{http_code} %{size_download}' "$url")
    printf '%s %s %s\n' "$wiki" "$kind" "$status"
  done
done
```

| wiki | 現行本文 | 編集履歴 |
| --- | ---: | ---: |
| `enwiki` | 200 (2,208) | 200 (379,838) |
| `dewiki` | 200 (433) | 200 (69,942) |
| `jawiki` | 200 (321) | 200 (28,602) |
| `zhwiki` | 200 (321) | 200 (21,049) |
| `arwiki` | 200 (213) | 200 (8,179) |
| `thwiki` | 200 (103) | 200 (3,750) |

次の検証では、記事 ID とリビジョン ID を固定した少数の親子リビジョンと、別記事の現行本文で三方式を比較する。
本文の名前空間に絞り、テンプレート、表、出典、URL などを除いてから、前後が一致する短い変更を候補にする。
編集要約は抽出を補助する信号として使う。
ボットによる置換、差し戻し、事実変更、異表記を人手選別の対象にし、抽出の適合率と言語あたりの有効件数をまず記録する。
抽出条件を決めるために読んだ例とは別の標本を人手でラベル付けする。

比較時は、同じ記事や重複文が学習と評価にまたがらないように分け、未知の誤字・訂正ペアも別集計する。
正しい文、固有名詞、専門語、許容表記を含む文章と、Wikipedia 以外の対象原稿を用意する。
同じ候補集合での順位比較に加え、各方式を候補生成から通して評価し、候補集合に正解が入る割合も測る。
言語別・誤り種別に、検出の適合率・再現率、訂正候補の第 1 位と上位 3 件の正解率、正しい文章 1,000 書記素クラスタあたりの誤警告数を報告する。
診断を見送った割合、モデルサイズ、処理時間、ピークメモリも比較する。

今回は配布マニフェストと文献の確認まで行った。
記事本文と履歴の抽出、日本語での候補順位の比較、再配布条件の確認事項は[後続の小規模検証](wikipedia-typo-detection-pilot.md)に記録した。

## 参考文献

- ［P1］panini-lint、`926c81e72db634682e3996bcff474d9451b1e0a8`。[仕様](../specifications.md)、[文書 IR](../../poc/crates/poc-core/src/ir.rs)、[診断型](../../poc/crates/poc-core/src/diag.rs#L90-L107)、[多言語 PoC](../../poc/crates/poc-multilingual/src/lib.rs#L14-L111)、[lint パイプライン](../../poc/crates/poc-cli/src/pipeline.rs#L332-L377)。
- ［P2］Wikimedia Data Engineering。[MediaWiki Content File Exports](https://wikitech.wikimedia.org/wiki/MediaWiki_Content_File_Exports) の Content と How to download。[Legacy content dumps sunset](https://wikitech.wikimedia.org/wiki/Legacy_content_dumps_sunset) の移行スケジュールも参照。
- ［P3］MediaWiki。[API:Revisions](https://www.mediawiki.org/wiki/API:Revisions) の API documentation と Examples。
- ［P4］Torsten Zesch、2012。[Measuring Contextual Fitness Using Error Contexts Extracted from the Wikipedia Revision History](https://aclanthology.org/E12-1054.pdf) §§2–3、5。
- ［P5］Yu Tanaka ほか、2020。[Building a Japanese Typo Dataset from Wikipedia’s Revision History](https://aclanthology.org/2020.acl-srw.31.pdf) §§3–5、表 2 と表 5。
- ［P6］Roman Grundkiewicz、Marcin Junczys-Dowmunt、2014。[The WikEd Error Corpus](https://www.junczys.net/publications/pdf/mjd.poltal2014.draft.pdf) §§2–3。
- ［P7］Adriane Boyd、2018。[Using Wikipedia Edits in Low Resource Grammatical Error Correction](https://aclanthology.org/W18-6111.pdf) §§2–4、表 2。
- ［P8］Manaal Faruqui ほか、2018。[WikiAtomicEdits](https://aclanthology.org/D18-1028.pdf) §3、表 2。
- ［P9］Mark D. Kernighan、Kenneth W. Church、William A. Gale、1990。[A Spelling Correction Program Based on a Noisy Channel Model](https://aclanthology.org/C90-2036.pdf) §§1–2。
- ［P10］Eric Brill、Robert C. Moore、2000。[An Improved Error Model for Noisy Channel Spelling Correction](https://aclanthology.org/P00-1037.pdf) §§2–3。
- ［P11］LanguageTool。[Finding errors using n-gram data](https://dev.languagetool.org/finding-errors-using-n-gram-data.html) の How does it work?。
- ［P12］Unicode Consortium。[UAX #29 Unicode Text Segmentation](https://www.unicode.org/reports/tr29/) §§2–4。
- ［P13］Yuen-Hsien Tseng ほか、2015。[Introduction to SIGHAN 2015 Bake-off for Chinese Spelling Check](https://aclanthology.org/W15-3106.pdf) §§1–3。
- ［P14］Alla Rozovskaya ほか、2015。[The Second QALB Shared Task on Automatic Text Correction for Arabic](https://aclanthology.org/W15-3204.pdf) §§2–3。
- ［P15］W3C、2020。[日本語組版処理の要件](https://www.w3.org/TR/jlreq/) §3.2.6、図 102–104。
- ［P16］Wikimedia Foundation。[Terms of Use](https://foundation.wikimedia.org/wiki/Policy:Terms_of_Use) §7 の Re-use と Modifications or additions to material that you reuse。
