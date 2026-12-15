# ADR 0010: [ADR 0007](0007-suppress-false-alarms-found-in-public-corpora.md) と [ADR 0008](0008-judge-style-mix-by-neighboring-endings.md) の実装で決めたことと直した不具合を記録する

Status: accepted-pending

## 文脈

[ADR 0007](0007-suppress-false-alarms-found-in-public-corpora.md) と [ADR 0008](0008-judge-style-mix-by-neighboring-endings.md) を実装するとき、ADR が決めていなかったことを実装の側で決め、ADR の範囲の外の不具合を一つ直した。
そのうち五つは[仕様](../specifications.md)に書いたが、会話文の中の『』の扱いと二重配列の組み立ての不具合は、仕様にも書いていない。
どれも ADR には無い。
メンテナーは、実装の側で決めたことと不具合を ADR に記録すると決めた。

また、[ADR 0007](0007-suppress-false-alarms-found-in-public-corpora.md) の受けいれ条件 A3 (ほかの診断が増えないこと) は、`P02005` が 1 件増えて満たしていない ([計測の記録](../research/public-corpus-measurement-2026-12-15-adr0007.md))。
その原因は、会話文の中の入れ子の括弧を [ADR 0007](0007-suppress-false-alarms-found-in-public-corpora.md) が考えに入れていなかったことで、これも実装の側で決めるべきことだった。
この ADR は、それらを記録し、A3 を置き換える。

## 調査した事項

調べたのは、`main` のコミット `4ab9b43` のコードと、[ADR 0007](0007-suppress-false-alarms-found-in-public-corpora.md) と [ADR 0008](0008-judge-style-mix-by-neighboring-endings.md) の実装のときの監査の結果である。

### ら抜きの印の基本形の行

[ADR 0007](0007-suppress-false-alarms-found-in-public-corpora.md) は、`dict-build` が `ら抜き候補` の印を付ける条件を、行の基本形 `L` と、`L` の終止形の行の読みで決めた。
SudachiDict の CSV の辞書形の列 (14 列目) は、行番号、`*`、表層の三つの形を取るが、[ADR 0007](0007-suppress-false-alarms-found-in-public-corpora.md) はどの行を `L` の行とするかを決めていなかった。
実装は、行番号ならその行、`*` か空ならその行自身、表層ならその表層を持つ終止形の行のすべてを `L` の行とした (`poc/crates/poc-ja/src/sys_dict.rs:410` から `:423`)。
SudachiDict の実物の CSV では、終止形の行も自分の行番号を持つので、行番号の枝だけが使われる。

### `mirror` のら抜きの観測数

`panini mirror` のら抜きの観測数は、品詞の細目に `ら抜き` を含む形態素を数える (`poc/crates/poc-ja/src/lib.rs:1195`)。
[ADR 0007](0007-suppress-false-alarms-found-in-public-corpora.md) で印の付く形態素が増えたので、lint がら抜きとしない仮定形 (「見れば」の「見れ」) も数えるようになった。
実装は数え方を変えず、仕様に、`mirror` は仮定形の除外を当てないと書いた。

### Golem の `:::` の行

[ADR 0007](0007-suppress-false-alarms-found-in-public-corpora.md) は、段落を分けた台詞の先読みを止める行に「Golem の指示行と注釈の行」を挙げた。
Golem のフェンスを閉じる `:::` の行がこれに入るかは書いていなかった。
実装は、先読みを始めた行で Golem のフェンスが開いているときだけ、`:::` の行で先読みを止める (`poc/crates/poc-markup/src/lib.rs:1659`)。
フェンスの外の `:::` の行は段落の行なので、止めない。

### 行の中の二つ目からの閉じない括弧

[ADR 0007](0007-suppress-false-alarms-found-in-public-corpora.md) は、行の中で閉じない開き括弧ごとに、続き、後で閉じる、閉じ忘れを決めるとした。
最初の実装は一つ目の開き括弧だけを分類していたが、監査の指摘で、行の中の二つ目からの開き括弧と、間の行と閉じ括弧の行の開き括弧も同じく分類するように直した。
これは [ADR 0007](0007-suppress-false-alarms-found-in-public-corpora.md) のとおりの振る舞いで、ここでは直したことだけを記録する。

### `window` の検証

[ADR 0008](0008-judge-style-mix-by-neighboring-endings.md) は、`window` に 2 以上の整数でない値を書くと `P06009` を出し、`mode` が `consistent` でないときに `window` を書いても誤りにしないとした。
実装は、どの `mode` でも、2 以上の整数は受けいれ、ほかの値は `P06009` にする (`poc/crates/poc-cli/src/ja_usage_config.rs:133` から `:140`)。

### 動詞「います」の分類

[ADR 0008](0008-judge-style-mix-by-neighboring-endings.md) は、文末が表層「います」の動詞のときは敬体とするとした。
実装は、辞書が「います」を一つの形態素の動詞 (文語の「坐す」) に解析したときだけを当てる (`poc/crates/poc-ja/src/ja_usage.rs:684`)。
「い」と「ます」に分かれた解析は、前から敬体に分類されている。

### 二重配列の組み立ての不具合

`dict-build` の二重配列の組み立て (`DatBuilder`) は、節点の置き場所が見つからないときの代わりの置き場所を、確保した配列の長さの位置にしていた。
分岐の多い小さな辞書では、この代わりの置き場所を使うたびに配列が倍に伸び、[ADR 0007](0007-suppress-false-alarms-found-in-public-corpora.md) のテスト用の辞書で組み立てが終わらなかった。
実装は、代わりの置き場所を、使っている最も後ろの枠の次にした (`poc/crates/poc-ja/src/sys_dict.rs:974`)。
辞書の形式は変わらないが、代わりの置き場所を使った節点の位置が変わるので、同じ CSV から作った辞書のバイト列は変わる。

### 会話文の中の入れ子の括弧

会話文の構造範囲の中にある『』は、入れ子の引用の範囲にならない (`poc/crates/poc-markup/src/lib.rs:719` から `:724`)。
一行で閉じる台詞「彼は『行く』と言った」も、[ADR 0007](0007-suppress-false-alarms-found-in-public-corpora.md) の前から、行全体が一つの会話文の範囲になる。
[ADR 0007](0007-suppress-false-alarms-found-in-public-corpora.md) で段落を分けた台詞の行が会話文になると、その行の中の『』も入れ子の範囲にならなくなった。
青空文庫 000475 の 215 行目では、前は『』の前で文が切れていたが、会話文になった後は文が続き、修飾の距離が 9 文節になって `P02005` が出た。

## 実装すること

振る舞いは変えない。
上の「調査した事項」の各節の振る舞いを、この ADR の決定とする。
足りないテストを足し、仕様に書いていない決定を仕様に書く。

- ら抜きの印の基本形の行は、`sys_dict.rs:410` から `:423` のとおりに決める。
- `mirror` のら抜きの観測数は、印の付いた形態素をすべて数え、仮定形の除外を当てない。
- 段落を分けた台詞の先読みは、先読みを始めた行で Golem のフェンスが開いているときだけ、`:::` の行で止める。
- `window` は、どの `mode` でも 2 以上の整数を受けいれ、ほかの値を `P06009` にする。
- 動詞「います」の分類は、一つの形態素の動詞に解析されたときだけを当てる。
- `DatBuilder` の代わりの置き場所は、使っている最も後ろの枠の次とする。
- `poc-markup` が作る構造範囲としては、会話文の範囲の中の『』を、一行で閉じる台詞でも段落を分けた台詞でも、入れ子の引用の範囲にしない。`ja-usage` の `scopes` が括弧の中を数える扱い (`poc/crates/poc-ja/src/ja_usage.rs:146` から `:169`) は変えない。

[ADR 0007](0007-suppress-false-alarms-found-in-public-corpora.md) の受けいれ条件 A3 を、次の A3 で置き換える。

- `A3`: [ADR 0007](0007-suppress-false-alarms-found-in-public-corpora.md) の A2 の計測で、[ADR 0007](0007-suppress-false-alarms-found-in-public-corpora.md) が直す五つの診断コードのほかの診断のうち、2026-12-14 の計測から変わったもの (消えたものと新しく出たもの) は、すべて新しく会話文になった行の中にある。ただし、`ja-usage/style-mix` は、範囲の文末の多数決の母数から会話文になった文末が抜けて基準の文体が変わった範囲では、その範囲の診断を別に数えて記録する。

[ADR 0007](0007-suppress-false-alarms-found-in-public-corpora.md) の記録では、消えた `ja-usage/style-mix` の 173 件と新しく出た `P02005` の 1 件が、すべて新しく会話文になった行の中にあり、基準の文体が変わった範囲は無かった。
そのため、置き換えた A3 は満たしている。

採択の後、[ADR 0007](0007-suppress-false-alarms-found-in-public-corpora.md) と [ADR 0008](0008-judge-style-mix-by-neighboring-endings.md) のステータスを次にする。

- [ADR 0007](0007-suppress-false-alarms-found-in-public-corpora.md): `superseded-pending [{"part":"受けいれ条件 A3","by":["docs/adr/0010-record-decisions-made-implementing-adr-0007-and-0008.md"]},{"part":null,"by":["docs/adr/0010-record-decisions-made-implementing-adr-0007-and-0008.md"],"kind":"supplement"}]`
- [ADR 0008](0008-judge-style-mix-by-neighboring-endings.md): `superseded [{"part":null,"by":["docs/adr/0010-record-decisions-made-implementing-adr-0007-and-0008.md"],"kind":"supplement"}]`

[ADR 0007](0007-suppress-false-alarms-found-in-public-corpora.md) の A4 の標本の分類は Claude が付けた一次の分類で、計測の記録は分類をメンテナーの確認待ちとしている。
[ADR 0006](0006-trace-lint-decisions-and-measure-public-corpora.md) の分類と同じく、メンテナーが確かめるまで [ADR 0007](0007-suppress-false-alarms-found-in-public-corpora.md) は `superseded-pending` とし、確かめた後に `superseded` にする。

[ロードマップ](../roadmap.md)の「会話文の中の入れ子の括弧を決める」を、この ADR で消す。
[ADR 0007](0007-suppress-false-alarms-found-in-public-corpora.md) の「手で確かめる項目」は、A4 の分類の確認として残す。
[仕様](../specifications.md)の「会話文の括弧」の節に、会話文の範囲の中の『』を入れ子の引用の範囲にしないことを書く。

## 実装しないこと

会話文の中の『』を入れ子の引用の範囲にすることはしない。
入れ子の範囲にすると、一行で閉じる台詞の振る舞いも変わり、[ADR 0007](0007-suppress-false-alarms-found-in-public-corpora.md) の前からの会話文の規則の抑制が『』の中だけ外れる。
その変更が要るときは、別の ADR で決める。

`mirror` のら抜きの観測数から仮定形を除くことはしない。
`mirror` は辞書の印の観測を数える道具で、lint の診断と数を合わせる要求は今は無い。

## 不変条件

- `I1`: `poc-markup` が作る構造範囲では、会話文の範囲の中の『』は入れ子の引用の範囲にならない。
- `I2`: Golem のフェンスの外の `:::` の行は、段落を分けた台詞の先読みを止めない。
- `I3`: `mode = "plain"` でも、`window = 2` は受けいれ、`window = 1` は `P06009` になる。
- `I4`: 分岐の多い小さな CSV から、`dict-build` の組み立てが終わる。

| 入力 | 期待 | 不変条件 |
| --- | --- | --- |
| 「彼は『行く』と言った」 | 範囲は会話文の一つだけ | I1 |
| `「一行目`、`　彼は『行く』と言った`、`三行目」` | 三行とも会話文の範囲で、引用の範囲は無い | I1 |
| `.gm` で `「一行目`、`:::` (フェンスの外)、`二行目」` | `P01002` なし | I2 |
| `.gm` で フェンスの中の `「一行目`、`:::` | `P01002` が一件 | I2 |
| `mode = "plain"`、`window = 2` | 誤りなし | I3 |
| `mode = "plain"`、`window = 1` | `P06009` | I3 |
| 分岐の多い小さな CSV | `dict-build` が終わる | I4 |

## 受けいれ条件

- `A1`: 上の不変条件のテストがすべて通る。

この ADR は振る舞いを変えないので、計測し直さない。

## テスト設計

I2 は `poc/crates/poc-markup/tests/adr0007.rs:216`、I4 は `poc/crates/poc-ja/src/sys_dict.rs:1249` の、[ADR 0007](0007-suppress-false-alarms-found-in-public-corpora.md) の実装で足したテストで確かめる。
I1 の二行 (一行で閉じる台詞と段落を分けた台詞の中の『』) は、`poc/crates/poc-markup` のテストに足す。
I3 の `window = 2` は、`poc/crates/poc-cli` のテストに足す (`window = 1` は `poc/crates/poc-cli/tests/adr0008.rs:99` にある)。
テストの名前は、`adr0010_i1_...` の形にする。
すでにある同じ中身のテストは、名前を変えずに残し、この ADR の不変条件との対応を、テストの注釈に書く。

## トレードオフ

置き換えた A3 は、会話文になった行の中の診断が増えることを許す。
会話文の中の『』が範囲にならないので、長い台詞の中で文が切れず、修飾の距離の診断が増えることがある。
計測では 1 件だったので、許すことにした。
件数が増えたときは、会話文の中の『』を入れ子の範囲にする ADR を作る。

## 参考文献

- [ADR 0007 の後の公開コーパスでの計測 (2026-12-15)](../research/public-corpus-measurement-2026-12-15-adr0007.md)
- [ADR 0007](0007-suppress-false-alarms-found-in-public-corpora.md)、[ADR 0008](0008-judge-style-mix-by-neighboring-endings.md)
