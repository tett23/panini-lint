# ADR 0011: テストのスキップを0件にする予算を設ける

Status: accepted

## 文脈

テストのスキップが残ると、実環境での不具合や手順の陳腐化を見落とす。
指示者の要望により、予算の一覧にテストのスキップ 0件を追加し、実行環境に依存して無効化されていたテストも CI で常時実行する。

## 調査した事項

現行の `poc/Cargo.toml` ワークスペースで `cargo test --workspace --locked --manifest-path poc/Cargo.toml` を実行したところ、`poc/crates/poc-cli/tests/wasi_example.rs` にある [ADR 0003](0003-configure-japanese-usage-checks.md) A3 のテストだけが `#[ignore = "requires the Rust wasm32-wasip1 target and wasmtime"]` によりスキップされ、`test result: ok. 0 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out` となる。
`poc/` 配下でほかに `#[ignore` が付いたテストは無い。

同テストは `poc/crates/poc-cli/tests/wasi_example.rs` 内で `rustc --edition=2024 --target wasm32-wasip1` を呼び、`poc/crates/poc-cli/src/pipeline.rs` 経由で `PATH` 上の `wasmtime` を起動する。
しかし、現行の `.github/workflows/ci.yml` の `adr` ジョブは `rustup toolchain install 1.100.0 --profile minimal` で `panini` をリリースビルドするだけで、`wasm32-wasip1` ターゲットの追加、`1.100.0` の既定ツールチェイン化、`wasmtime` の導入を行っていない。

一方、[ADR 0006](0006-trace-lint-decisions-and-measure-public-corpora.md) のスクリプトテストを動かす `bin/tests/run` は、引数のパターンが空のとき `bin/tests/*.test.sh` の全テスト関数を実行し、1件も通らなければ失敗する。
現行の `corpus-scripts` ジョブは `bin/tests/run` を引数なしで呼んでおり、シェルスクリプト群のテストにスキップは無い。

予算の結果ファイルを検証する `bin/check-budget-results` は、`NR != 3` を拒否し、`bin/ci-elapsed-seconds` と `bin/measure-lint-ms` の2行だけを許可している。
そのため、予算の一覧に項目を足すときは `bin/check-budget-results` の期待値も合わせて更新する必要がある。

## 実装すること

[ADR 0005](0005-set-ci-and-lint-budgets.md) に合わせて `docs/budgets.md` に「スキップされたテスト」の行を追加し、上限を0件とする。
指標は `cargo test --workspace --locked --manifest-path poc/Cargo.toml` が出力する全 `test result:` 行の `ignored` と `filtered out` の件数の合計とし、単位は `ignored と filtered out の合計（件）`、比較は `<=`、値は `0`、計測のコマンドは `bin/measure-test-skips` とする。

この指標を測る POSIX `sh` と `awk` のスクリプト `bin/measure-test-skips` を追加する。
引数なしのときは `cargo test --workspace --locked --manifest-path poc/Cargo.toml`（環境変数 `PANINI_CARGO` で上書き可能）を実行し、その出力を解析して総和の整数を1行だけ標準出力に出す。
`--parse-stdin` を指定したときは標準入力の `cargo test` 出力を同じ解析器で集計する。
`cargo test` が非0で終了した場合、または `test result:` 行を1行も含まない場合は、標準出力に値を出さずにエラーを標準エラーへ出して非0で終了する。

スキップの原因を除くため、`poc/crates/poc-cli/tests/wasi_example.rs` から `#[ignore = "requires the Rust wasm32-wasip1 target and wasmtime"]` を削除する。
あわせて `.github/workflows/ci.yml` の `adr` ジョブで `docs_only != 'true'` のときに、`1.100.0` に `wasm32-wasip1` ターゲットを追加して `rustup default 1.100.0` で既定にし、`wasmtime v50.0.1`（`x86_64-linux`、SHA256 `685466455dd42a14774a86c36c8f2e45cbb9bd6d92a850139315df60a75498a5`）を検証して `$GITHUB_PATH` へ追加するステップを `Measure and check budgets` の前に置く。

予算検査の整合を保つため、`bin/check-budget-results` を `NR != 4` とし、`bin/ci-elapsed-seconds`、`bin/measure-lint-ms`、`bin/measure-test-skips` の3項目を各1回、`<=` で検証するように拡張する。
スキップ件数が1件以上の行は終了コード2で違反とし、行数不足、重複、未知のコマンド、計測エラーは終了コード1とする。

また、`bin/tests/run` 側（`corpus-scripts` ジョブ）も通常の実行ではパターンを指定せず全テストを実行する運用を維持する。

`docs/budgets.md` と `docs/specifications.md` の「時間予算」節にこの予算と [ADR 0011](0011-zero-skipped-tests-budget.md) へのリンクを加える。

## 実装しないこと

`bin/tests/run` の開発用絞り込み引数 `PATTERN` の廃止と、`corpus-scripts` ジョブへの Rust および `wasmtime` の導入は行わない。
また、`#[ignore]` 付きのテストを残して `--ignored` で別集計する運用は採らない。

## 不変条件

- I1: `bin/measure-test-skips --parse-stdin` は、すべての `test result:` 行に含まれる `ignored` と `filtered out` の件数の合計を単一の非負整数として標準出力に出す。
- I2: `bin/measure-test-skips` は、`test result:` 行が0件の入力、形式が不正な `test result:` 行、または `cargo test` の非0終了に対して非0で終了し、標準出力に値を出さない。
- I3: `poc/Cargo.toml` ワークスペースの通常テストは `wasi_example` を含めて実行され、`ignored` と `filtered out` の合計が0件である。
- I4: `bin/check-budget-results` は、ヘッダと3つの予算行（`NR == 4`、3コマンド各1回、`<=`）を受け入れ、1つでも上限を超えたときは終了コード2、形式不正または計測エラー時は終了コード1を返す。

| 入力 | 期待 | 不変条件 |
| --- | --- | --- |
| 空の標準入力または `test result:` 行が0件の入力 | 標準出力が空で終了コード1 | I2 |
| 形式が不正な `test result:` 行 | 標準出力が空で終了コード1 | I2 |
| `ignored` が0、`filtered out` が0の `test result:` 行1件 | `0` を出力して終了コード0 | I1 |
| `ignored` が1、`filtered out` が2を含む複数 `test result:` 行 | `3` を出力して終了コード0 | I1 |
| 非0で終了する `cargo test`（標準出力に `test result:` 行を含む） | 標準出力が空で終了コード1 | I2 |
| `poc/Cargo.toml` ワークスペースの全テスト実行 | `ignored` と `filtered out` の合計が `0` | I3 |
| 3予算とも閾値以内（スキップ `0`）の結果ファイル | 3行とも `pass` で終了コード0 | I4 |
| スキップ件数が `1` 以上の結果ファイル | スキップ行が `FAIL` で終了コード2 | I4 |
| 比較演算子が `<=` ではない結果ファイル | 終了コード1 | I4 |
| 予算が2行しかない古い結果ファイル、コマンド重複、または `E` 行を含む結果ファイル | 終了コード1 | I4 |

## 受けいれ条件

- A1: `poc/Cargo.toml` ワークスペースの `bin/measure-test-skips` の値が `0` 以下（`0` 件）であり、`docs/budgets.md` と `bin/check-budget-results` で比較される。
- A2: `poc/crates/poc-cli/tests/wasi_example.rs` が `#[ignore]` なしで通り、CI の `adr` ジョブ（`docs_only != 'true'`）でも `1.100.0`（`wasm32-wasip1` 付き）と検証済み `wasmtime v50.0.1` でスキップ0件のまま通る。
- A3: `bin/tests/run` がパターンなしで全テストを実行し、`bin/tests/budget-skips.test.sh` を含む全テストと `budget-check --measure-to` + `bin/check-budget-results` の3項目がすべて通る。

## テスト設計

境界表を先に `bin/tests/budget-skips.test.sh` のテストとして書いて失敗を確かめる。
`corpus-scripts` ジョブには Rust と `wasmtime` が入っていないため、`bin/tests/budget-skips.test.sh` では `cargo` を呼ばず `bin/measure-test-skips --parse-stdin` と `bin/check-budget-results` を確かめる `adr0011_i1_*`、`adr0011_i2_*`、`adr0011_i4_*` のみを置く。
`I2` の `cargo test` 非0終了は、テスト内で偽の `cargo` スクリプトを `PANINI_CARGO` に渡して確かめてよい。

`I3`、`A1`、`A2` は、`cargo test --workspace --locked --manifest-path poc/Cargo.toml`、`bin/measure-test-skips`、`budget-check --measure-to` と `bin/check-budget-results` の実測および CI の `adr` ジョブで確かめる。
`A3` は `bin/tests/run` を引数なしで実行することと、`budget-check --measure-to` および `bin/check-budget-results` を実行することで確かめる。

## トレードオフ

予算の計測で `cargo test` 全体を実行するため、CI の `adr` ジョブ（5分上限）でビルドと全テスト実行の時間が増える。
しかし、テストのスキップと実行時依存の欠落を単一の予算検査として毎回検出できるため、設定漏れや見落としを確実に防げる。

## 参考文献

- [ADR 0003: 日本語の語法と文体をプロジェクトごとに検査する](0003-configure-japanese-usage-checks.md)
- [ADR 0005: CI と lint に時間予算を設ける](0005-set-ci-and-lint-budgets.md)
- [ADR 0006: 判定の過程を記録し、公開コーパスで計測する](0006-trace-lint-decisions-and-measure-public-corpora.md)
- [wasmtime v50.0.1 リリース](https://github.com/bytecodealliance/wasmtime/releases/tag/v50.0.1)
