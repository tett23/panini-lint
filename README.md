# panini-lint

日本語や英語の文章と、ロジバンやその改造版などの人工言語を対象にした校正ツール。
textlint の再実装ではなく、文法による構文解析と、統計による形態素解析・言語モデルを組み合わせて、textlint では書けない検査を行うことを目指す。

名前は、サンスクリットの文法を形式的な規則の体系として記述した古代インドの文法家パーニニから取った。

## 状態

Rust の PoC は `poc/` にある。
これまでの検討は [docs/idea.md](docs/idea.md) にまとめてある。
設計判断は `docs/adr/` にADRとして記録し、仕様は [docs/specifications.md](docs/specifications.md) に書く。

## 誤字候補と和欧間のスペース

日本語と英語の誤字候補は、対象言語のモデルを指定したときに表示する。
モデルの作成と評価の手順は[仕様](docs/specifications.md#誤字候補のオフラインモデル)を参照。

```sh
cargo run --manifest-path poc/Cargo.toml -p poc-cli -- lint --lang en --typo-model en.model article.md
```

和文と英数字の境界にスペースを入れるかは `--ja-alnum-space require|forbid|ignore` で選べる。
組版側でアキを付ける原稿には `forbid` を使える。

## 開発

クローン後、gitのhookを有効化する。

```sh
git config core.hooksPath .githooks
```

pre-commit hook は [adr-guard](https://github.com/tett23/adr-guard) で、コミット済みのADRが書きかえられていないかを検査する。
adr-guard の入れ方は、adr-guard の README を参照。
CI でも adr-guard v0.14.0 で同じ検査を行う。

## License

[MIT](LICENSE)
