# Tests of bin/panini-corpus-measure (docs/adr/0006 "公開コーパスの取得と計測", I12).
# A fake panini writes the trace: one sentence per non-empty line, and the emitted
# candidates listed in <ID>.cands (code, start, end) next to the text.

fake_panini() {
  cat > fake-panini <<'EOF'
#!/bin/sh
printf '%s\n' "$*" >> "$FAKE_LOG"
trace=
last=
for a in "$@"; do
  case $a in --trace=*) trace=${a#--trace=} ;; esac
  last=$a
done
id=$(basename "$last" .txt)
case " ${FAKE_FAIL:-} " in *" $id "*) echo "fake failure" >&2; exit 3 ;; esac
cands=$(dirname "$last")/$id.cands
{
  printf '{"kind":"trace","version":1,"path":"%s","input_hash":"0","model_hash":"0","options":{"dict":%s}}\n' "$last" "${FAKE_DICT:-\"d1\"}"
  printf '{"kind":"header","version":1}\n'
  grep -v '^$' "$last" | while IFS= read -r _; do printf '{"kind":"sentence","id":0,"range":[0,0]}\n'; done
  printf '{"kind":"candidate","id":0,"source":"ja","code":"P9","range":[0,1],"severity":"info","message":"m","fate":"disabled"}\n'
  if [ -f "$cands" ]; then
    awk -F '\t' '{ printf "{\"kind\":\"candidate\",\"id\":%d,\"source\":\"ja\",\"code\":\"%s\",\"range\":[%d,%d],\"severity\":\"info\",\"message\":\"m\",\"fate\":\"emitted\",\"emitted_severity\":\"info\"}\n", NR, $1, $2, $3 }' "$cands"
  fi
} > "$trace"
if [ -f "$cands" ]; then
  awk -F '\t' '{ printf "{\"path\":\"x\",\"range\":[%d,%d],\"severity\":\"info\",\"code\":\"%s\",\"message\":\"m\"}\n", $2, $3, $1 }' "$cands"
fi
exit "${FAKE_EXIT:-0}"
EOF
  chmod +x fake-panini
  PANINI=$T/fake-panini
  FAKE_LOG=$T/fake.log
  export PANINI FAKE_LOG
}

measure_fixture() {
  mkdir -p texts
  {
    list_header
    list_row 1 000001
    list_row 2 000002
  } > list.tsv
  a=$(repeat 50 printf 'あ')
  i=$(repeat 50 printf 'い')
  printf '%sX%s\n二行目。\n' "$a" "$i" > texts/1.txt
  printf 'P1\t150\t151\n' > texts/1.cands
  k=0
  while [ "$k" -lt 35 ]; do printf 'P2\t%d\t%d\n' "$((k * 3))" "$((k * 3 + 3))" >> texts/1.cands; k=$((k + 1)); done
  printf 'abc def\n' > texts/2.txt
  printf 'P2\t0\t3\n' > texts/2.cands
}

adr0006_measure_writes_works_counts_and_samples() {
  fake_panini
  measure_fixture
  "$BIN/panini-corpus-measure" aozora list.tsv texts result -- --lang ja --config c.toml
  grep -q -e "--json --trace=$T/result/1.trace.jsonl --lang ja --config c.toml $T/texts/1.txt" -e "--json --trace=result/1.trace.jsonl --lang ja --config c.toml texts/1.txt" fake.log ||
    fail "unexpected arguments: $(cat fake.log)"
  [ -s result/1.json ] && [ -s result/1.trace.jsonl ] && [ -s result/2.json ] || fail "per-work files are missing"
  assert_file_eq "source	id	author_id	chars	sentences	dict
aozora	1	000001	107	2	d1
aozora	2	000002	8	1	d1
" result/works.tsv
  assert_file_eq "source	id	author_id	code	count
aozora	1	000001	P1	1
aozora	1	000001	P2	35
aozora	2	000002	P2	1
" result/counts.tsv
  assert_eq "source	id	author_id	range	code	context" "$(head -n 1 result/sample.tsv)" "sample header"
  assert_eq "aozora	1	000001	150-151	P1	$(repeat 40 printf 'あ')X$(repeat 40 printf 'い')" \
    "$(awk -F '\t' '$5 == "P1"' result/sample.tsv)" "P1 sample"
  # The 30 P2 samples are the ones with the smallest SHA-256 of "panini-0006\tsource\tid\tstart".
  {
    k=0
    while [ "$k" -lt 35 ]; do
      printf '%s\t1\t%d-%d\n' "$(printf 'panini-0006\taozora\t1\t%d' "$((k * 3))" | sha256)" "$((k * 3))" "$((k * 3 + 3))"
      k=$((k + 1))
    done
    printf '%s\t2\t0-3\n' "$(printf 'panini-0006\taozora\t2\t0' | sha256)"
  } | LC_ALL=C sort | head -n 30 | cut -f 2,3 > expected
  awk -F '\t' '$5 == "P2" { print $2 "\t" $4 }' result/sample.tsv > actual
  cmp -s expected actual || fail "P2 samples: $(paste expected actual)"
  # Line breaks and tabs in the context become spaces.
  assert_eq "aozora	2	000002	0-3	P2	abc def " "$(awk -F '\t' '$5 == "P2" && $2 == 2' result/sample.tsv)" "context at the start of a text"
}

adr0006_measure_lint_exit_1_counts_as_measured() {
  fake_panini
  measure_fixture
  FAKE_EXIT=1 "$BIN/panini-corpus-measure" aozora list.tsv texts result
  assert_eq 2 "$(body_lines result/works.tsv)" "works"
  assert_eq 0 "$(body_lines result/failures.tsv)" "failures"
}

adr0006_measure_other_exit_status_is_recorded_and_continues() {
  fake_panini
  measure_fixture
  assert_status 1 env FAKE_FAIL=1 "$BIN/panini-corpus-measure" aozora list.tsv texts result
  assert_eq "1" "$(tail -n +2 result/failures.tsv | cut -f 1)" "failed IDs"
  assert_eq "aozora	2	000002	8	1	d1" "$(tail -n +2 result/works.tsv)" "works"
}

adr0006_measure_japanese_trace_without_dictionary_fails() {
  fake_panini
  measure_fixture
  assert_status 1 env FAKE_DICT=null "$BIN/panini-corpus-measure" aozora list.tsv texts result -- --lang ja
  assert_status 1 env FAKE_DICT=null "$BIN/panini-corpus-measure" aozora list.tsv texts result2 -- --lang=ja
  FAKE_DICT=null "$BIN/panini-corpus-measure" gutenberg list.tsv texts result3 -- --lang en
  assert_eq "" "$(tail -n +2 result3/works.tsv | cut -f 6 | sort -u)" "dict column of an English measurement"
}

adr0006_i12_measure_exits_2_on_bad_arguments_or_unreadable_input() {
  fake_panini
  measure_fixture
  assert_status 2 "$BIN/panini-corpus-measure" aozora list.tsv texts
  assert_status 2 "$BIN/panini-corpus-measure" wikipedia list.tsv texts result
  assert_status 2 "$BIN/panini-corpus-measure" aozora missing.tsv texts result
  assert_status 2 "$BIN/panini-corpus-measure" aozora list.tsv missing result
  assert_status 2 env PANINI="$T/no-such-panini" "$BIN/panini-corpus-measure" aozora list.tsv texts result
  [ ! -e result ] || fail "result was created"
}
