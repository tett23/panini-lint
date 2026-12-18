# ADR 0012: adr-guard を v0.18.0 に更新する

Status: proposed

## 文脈

CI で ADR と変更不可の記録を検査するために使う adr-guard を v0.18.0 に更新し、関連文書の記述を最新の運用にそろえる。

## 調査した事項

現在の `.github/workflows/ci.yml` の 46 行目は、コミット `2e71582` で `tett23/adr-guard@8b29a58e4469a0b7dc83ff178cf8318f1bf02f7b # v0.18.0` に更新されている。

しかし、関連する文書と過去の決定は旧版のまま残っている。
`docs/specifications.md` の 3 行目は `v0.14.0` と [ADR 0001](0001-update-adr-guard-to-v0.14.0.md) を参照しており、`README.md` の 101 行目も `v0.14.0` のまま残っている。
また、[ADR 0001](0001-update-adr-guard-to-v0.14.0.md) 自体のステータスも `accepted` のままである。

一方、`tett23/adr-guard` `v0.18.0` ではサブコマンド体系と出力形式が拡張された。
このリリースでは `trace --both` と `--depth`、`--ai` JSON 出力、ステータス行の `depends` と `deps` サブコマンド、`fix` サブコマンド、`help` サブコマンド、および引数なし実行の概要出力が追加され、`--help` と `-h` フラグが削除された。

## 実装すること

- `docs/specifications.md` の 3 行目を `v0.18.0` と本 ADR への参照に更新する。
- `README.md` の 101 行目を `v0.18.0` に更新する。
- 採択時に `docs/adr/0001-update-adr-guard-to-v0.14.0.md` のステータスを `superseded [{"part":null,"by":["docs/adr/0012-update-adr-guard-to-v0.18.0.md"]}]` に変える。
- `.github/workflows/ci.yml` の 46 行目はそのまま維持する。

## 実装しないこと

既存 ADR のステータス形式の一括移行、および `.github/workflows/ci.yml` に渡す検査オプションの変更は対象外とする。

## 不変条件

なし。
CI と文書が参照する adr-guard の版を定める。

## 受けいれ条件

- A1: `.github/workflows/ci.yml`、`docs/specifications.md`、`README.md` が `v0.18.0` で一致し、[ADR 0001](0001-update-adr-guard-to-v0.14.0.md) が本 ADR によって `superseded` になり、`adr-guard` の検査（`check-status`、`check-numbers`、`links`、`check-range`、`trace`）が通る。

## テスト設計

- A1: `adr-guard` の `check-status`、`check-numbers`、`links`、`check-range`、`trace` を実行し、PR 上で CI の `adr` ジョブの結果を確かめる。

## トレードオフ

更新済みのワークフローをそのまま維持しつつ、関連文書の記述と [ADR 0001](0001-update-adr-guard-to-v0.14.0.md) のステータスを後追いでそろえる。
そのため、ワークフローの動作を変えずに文書と ADR の整合を回復できる。

## 参考文献

- [ADR 0001: adr-guard を v0.14.0 に更新する](0001-update-adr-guard-to-v0.14.0.md)
- [adr-guard v0.18.0 のリリースノート](https://github.com/tett23/adr-guard/releases/tag/v0.18.0)
