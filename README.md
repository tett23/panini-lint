# panini-lint

日本語の文章と、ロジバンやその改造版などの人工言語を対象にした校正ツール。
textlint の再実装ではなく、文法による構文解析と、統計による形態素解析・言語モデルを組み合わせて、textlint では書けない検査を行うことを目指す。

名前は、サンスクリットの文法を形式的な規則の体系として記述した古代インドの文法家パーニニから取った。

## 状態

構想の段階で、実装はまだない。
これまでの検討は [docs/idea.md](docs/idea.md) にまとめてある。
設計判断は `docs/adr/` にADRとして記録し、仕様は [docs/specifications.md](docs/specifications.md) に書く。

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
