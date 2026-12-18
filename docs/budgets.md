# 時間予算

CI の予算は、GitHub-hosted runner 上の最初のステップから予算計測までの経過時間を使う。
この行を手元で再現する場合は、`PANINI_CI_STARTED_AT` に計測開始を Unix 時刻の整数秒で設定する。

lint の計測には `poc/examples/lint-budget-ja.md`、リリースビルドの `panini`、組み込みの最小辞書を使う。
標準のビルド出力先と異なる場合は、`PANINI_LINT_BIN` に実行ファイルを指定する。

| 名前 | 指標と単位 | 比較 | 値 | 計測のコマンド | ADR |
| --- | --- | --- | ---: | --- | --- |
| 日本語の lint | 21回の中央値（ミリ秒） | `<=` | 16 | `bin/measure-lint-ms` | [ADR 0005 A2](adr/0005-set-ci-and-lint-budgets.md#受けいれ条件) |
| CI の実行時間 | 予算計測までの経過時間（秒） | `<=` | 300 | `bin/ci-elapsed-seconds` | [ADR 0005 A1](adr/0005-set-ci-and-lint-budgets.md#受けいれ条件) |
