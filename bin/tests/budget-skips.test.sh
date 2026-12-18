# Tests of bin/measure-test-skips and bin/check-budget-results (docs/adr/0011 I1, I2, I4).

budget_results_header() {
  us=$(printf '\037')
  printf 'budget-check-results 1%sdocs/budgets.md%s0123456789abcdef0123456789abcdef01234567\n' "$us" "$us"
}

budget_row() {
  us=$(printf '\037')
  printf 'R%s%s%s%s%s%s%s%s%s%s%s%s%s%s\n' \
    "$us" "$1" "$us" "$2" "$us" "$3" "$us" "$4" "$us" "$5" "$us" "$6" "$us" "$7"
}

adr0011_i1_single_zero_result_prints_zero() {
  out=$(printf 'running 10 tests\ntest result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s\n' | "$BIN/measure-test-skips" --parse-stdin)
  assert_eq "0" "$out" "single zero result"
}

adr0011_i1_sums_ignored_and_filtered_across_multiple_suites() {
  out=$(cat <<'EOF' | "$BIN/measure-test-skips" --parse-stdin
     Running unittests src/lib.rs
running 5 tests
test result: ok. 4 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.01s
     Running tests/extra.rs
running 8 tests
test result: ok. 3 passed; 0 failed; 2 ignored; 0 measured; 3 filtered out; finished in 0.02s
   Doc-tests poc_core
running 0 tests
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
EOF
)
  assert_eq "6" "$out" "sum of ignored and filtered out"
}

adr0011_i2_empty_or_missing_summary_exits_nonzero_without_stdout() {
  set +e
  : | "$BIN/measure-test-skips" --parse-stdin > out.empty 2> err.empty
  rc=$?
  set -e
  [ "$rc" -eq 1 ] || fail "empty stdin should exit 1, got $rc"
  [ ! -s out.empty ] || fail "empty stdin should not write to stdout"
  grep -q 'measure-test-skips:' err.empty || fail "empty stdin should report error"

  set +e
  printf 'running 0 tests\n' | "$BIN/measure-test-skips" --parse-stdin > out.nosum 2> err.nosum
  rc=$?
  set -e
  [ "$rc" -eq 1 ] || fail "missing test result line should exit 1, got $rc"
  [ ! -s out.nosum ] || fail "missing test result line should not write to stdout"
  grep -q 'measure-test-skips:' err.nosum || fail "missing test result line should report error"

  set +e
  printf 'test result: ok. 1 passed; 0 failed\n' | "$BIN/measure-test-skips" --parse-stdin > out.bad 2> err.bad
  rc=$?
  set -e
  [ "$rc" -eq 1 ] || fail "malformed test result line should exit 1, got $rc"
  [ ! -s out.bad ] || fail "malformed test result line should not write to stdout"
  grep -q 'measure-test-skips:' err.bad || fail "malformed test result line should report error"

  set +e
  "$BIN/measure-test-skips" --unknown > out.arg 2> err.arg
  rc=$?
  set -e
  [ "$rc" -eq 1 ] || fail "unknown option should exit 1, got $rc"
  [ ! -s out.arg ] || fail "unknown option should not write to stdout"
  grep -q 'Usage: bin/measure-test-skips' err.arg || fail "unknown option should print usage"
}

adr0011_i2_cargo_failure_exits_nonzero_without_stdout() {
  cat > fake-cargo <<'EOF'
#!/bin/sh
printf 'test result: FAILED. 1 passed; 1 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.01s\n'
exit 101
EOF
  chmod +x fake-cargo
  set +e
  PANINI_CARGO="$T/fake-cargo" "$BIN/measure-test-skips" > out.fail 2> err.fail
  rc=$?
  set -e
  [ "$rc" -eq 1 ] || fail "failing cargo test should exit 1, got $rc"
  [ ! -s out.fail ] || fail "failing cargo test should not write to stdout"
  grep -q 'test result: FAILED' err.fail || fail "failing cargo test should forward output to stderr"
}

adr0011_i4_check_budget_results_accepts_three_passing_budgets() {
  {
    budget_results_header
    budget_row "日本語の lint" "21回の中央値（ミリ秒）" "<=" "16" "bin/measure-lint-ms" "ADR 0005 A2" "10.000000"
    budget_row "CI の実行時間" "予算計測までの経過時間（秒）" "<=" "300" "bin/ci-elapsed-seconds" "ADR 0005 A1" "100"
    budget_row "スキップされたテスト" "ignored と filtered out の合計（件）" "<=" "0" "bin/measure-test-skips" "ADR 0011 A1" "0"
  } > results
  "$BIN/check-budget-results" results > report
  [ "$(grep -c '(pass)' report)" -eq 3 ] || fail "expected 3 pass lines: $(cat report)"
}

adr0011_i4_check_budget_results_exits_2_when_skips_nonzero() {
  {
    budget_results_header
    budget_row "日本語の lint" "21回の中央値（ミリ秒）" "<=" "16" "bin/measure-lint-ms" "ADR 0005 A2" "10.000000"
    budget_row "CI の実行時間" "予算計測までの経過時間（秒）" "<=" "300" "bin/ci-elapsed-seconds" "ADR 0005 A1" "100"
    budget_row "スキップされたテスト" "ignored と filtered out の合計（件）" "<=" "0" "bin/measure-test-skips" "ADR 0011 A1" "1"
  } > results
  assert_status 2 "$BIN/check-budget-results" results > report
  grep -q 'スキップされたテスト: 1 .* <= 0 (FAIL)' report || fail "expected FAIL for skipped tests: $(cat report)"
}

adr0011_i4_check_budget_results_rejects_two_rows_duplicates_or_errors() {
  {
    budget_results_header
    budget_row "日本語の lint" "21回の中央値（ミリ秒）" "<=" "16" "bin/measure-lint-ms" "ADR 0005 A2" "10"
    budget_row "CI の実行時間" "予算計測までの経過時間（秒）" "<=" "300" "bin/ci-elapsed-seconds" "ADR 0005 A1" "100"
  } > two_rows
  assert_status 1 "$BIN/check-budget-results" two_rows 2> err.two

  {
    budget_results_header
    budget_row "日本語の lint" "21回の中央値（ミリ秒）" "<=" "16" "bin/measure-lint-ms" "ADR 0005 A2" "10"
    budget_row "CI の実行時間" "予算計測までの経過時間（秒）" "<=" "300" "bin/ci-elapsed-seconds" "ADR 0005 A1" "100"
    budget_row "スキップされたテスト" "ignored と filtered out の合計（件）" "<=" "0" "bin/measure-test-skips" "ADR 0011 A1" "0"
    budget_row "スキップされたテスト2" "ignored と filtered out の合計（件）" "<=" "0" "bin/measure-test-skips" "ADR 0011 A1" "0"
  } > dup_rows
  assert_status 1 "$BIN/check-budget-results" dup_rows 2> err.dup

  us=$(printf '\037')
  {
    budget_results_header
    budget_row "日本語の lint" "21回の中央値（ミリ秒）" "<=" "16" "bin/measure-lint-ms" "ADR 0005 A2" "10"
    budget_row "CI の実行時間" "予算計測までの経過時間（秒）" "<=" "300" "bin/ci-elapsed-seconds" "ADR 0005 A1" "100"
    printf 'E%sスキップされたテスト%s計測失敗\n' "$us" "$us"
  } > err_rows
  assert_status 1 "$BIN/check-budget-results" err_rows 2> err.err

  {
    budget_results_header
    budget_row "日本語の lint" "21回の中央値（ミリ秒）" "<=" "16" "bin/measure-lint-ms" "ADR 0005 A2" "10"
    budget_row "CI の実行時間" "予算計測までの経過時間（秒）" "<=" "300" "bin/ci-elapsed-seconds" "ADR 0005 A1" "100"
    budget_row "スキップされたテスト" "ignored と filtered out の合計（件）" ">=" "0" "bin/measure-test-skips" "ADR 0011 A1" "0"
  } > op_rows
  assert_status 1 "$BIN/check-budget-results" op_rows 2> err.op
}
