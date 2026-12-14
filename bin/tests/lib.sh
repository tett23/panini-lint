# Helpers sourced by the shell tests of the corpus scripts (docs/adr/0006).
# bin/tests/run sets BIN (the bin/ directory), FIXTURES and T (an empty directory for the test).

TAB=$(printf '\t')

fail() {
  echo "FAIL: $*" >&2
  exit 1
}

# assert_eq EXPECTED ACTUAL MESSAGE
assert_eq() {
  [ "$1" = "$2" ] || fail "$3: expected [$1], got [$2]"
}

# assert_status EXPECTED COMMAND... (runs COMMAND and compares its exit status)
assert_status() {
  want=$1
  shift
  set +e
  "$@"
  got=$?
  set -e
  [ "$want" -eq "$got" ] || fail "exit status of $*: expected $want, got $got"
}

# assert_file_eq EXPECTED_CONTENT FILE
assert_file_eq() {
  printf '%s' "$1" > "$T/.expected"
  cmp -s "$T/.expected" "$2" || {
    echo "--- expected" >&2
    cat "$T/.expected" >&2
    echo "--- actual ($2)" >&2
    cat "$2" >&2
    fail "content of $2 differs"
  }
}

# Number of lines of a file without its header line.
body_lines() {
  tail -n +2 "$1" | wc -l | tr -d ' '
}

AOZORA_HEADER='作品ID,作品名,作品名読み,ソート用読み,副題,副題読み,原題,初出,分類番号,文字遣い種別,作品著作権フラグ,公開日,最終更新日,図書カードURL,人物ID,姓,名,姓読み,名読み,姓読みソート用,名読みソート用,姓ローマ字,名ローマ字,役割フラグ,生年月日,没年月日,人物著作権フラグ,底本名1,底本出版社名1,底本初版発行年1,入力に使用した版1,校正に使用した版1,底本の親本名1,底本の親本出版社名1,底本の親本初版発行年1,底本名2,底本出版社名2,底本初版発行年2,入力に使用した版2,校正に使用した版2,底本の親本名2,底本の親本出版社名2,底本の親本初版発行年2,入力者,校正者,テキストファイルURL,テキストファイル最終更新日,テキストファイル符号化方式,テキストファイル文字集合,テキストファイル修正回数,XHTML/HTMLファイルURL,XHTML/HTMLファイル最終更新日,XHTML/HTMLファイル符号化方式,XHTML/HTMLファイル文字集合,XHTML/HTMLファイル修正回数'

# aozora_header: the catalog header line with a UTF-8 BOM, as the published CSV has.
aozora_header() {
  printf '\357\273\277%s\r\n' "$AOZORA_HEADER"
}

# aozora_row WORK_ID PERSON_ID [name=value...]
# Prints one quoted 55-column catalog row that meets the selection conditions unless
# overridden. Names: title, ndc, kana, copyright, role, url, sei, mei, book, publisher, year, typist.
aozora_row() {
  _id=$1
  _person=$2
  shift 2
  # The overrides go in ARGV: BSD awk refuses a newline in a -v value.
  awk -v id="$_id" -v person="$_person" 'BEGIN {
    v["title"] = "作品" id
    v["ndc"] = "NDC 913"
    v["kana"] = "新字新仮名"
    v["copyright"] = "なし"
    v["role"] = "著者"
    v["url"] = "https://www.aozora.gr.jp/cards/" person "/files/" id "_ruby.zip"
    v["sei"] = "著者"
    v["mei"] = person
    v["book"] = "全集" id
    v["publisher"] = "出版社"
    v["year"] = "1990（平成2）年1月1日"
    v["typist"] = "入力者" id
    for (i = 1; i < ARGC; i++) { k = substr(ARGV[i], 1, index(ARGV[i], "=") - 1); v[k] = substr(ARGV[i], index(ARGV[i], "=") + 1) }
    for (i = 1; i <= 55; i++) f[i] = ""
    f[1] = id; f[2] = v["title"]; f[9] = v["ndc"]; f[10] = v["kana"]; f[11] = v["copyright"]
    f[15] = person; f[16] = v["sei"]; f[17] = v["mei"]; f[24] = v["role"]
    f[28] = v["book"]; f[29] = v["publisher"]; f[30] = v["year"]; f[44] = v["typist"]; f[46] = v["url"]
    line = ""
    for (i = 1; i <= 55; i++) { gsub(/"/, "\"\"", f[i]); line = line (i > 1 ? "," : "") "\"" f[i] "\"" }
    printf "%s\r\n", line
  }' "$@"
}

# aozora_catalog AUTHORS WORKS: AUTHORS authors (person IDs 000001...) with WORKS works each.
aozora_catalog() {
  aozora_header
  a=1
  while [ "$a" -le "$1" ]; do
    w=1
    while [ "$w" -le "$2" ]; do
      aozora_row "$((a * 1000 + w))" "$(printf '%06d' "$a")"
      w=$((w + 1))
    done
    a=$((a + 1))
  done
}

gutenberg_header() {
  printf 'Text#,Type,Issued,Title,Language,Authors,Subjects,LoCC,Bookshelves\n'
}

# gutenberg_row ID AUTHORS [TYPE LANGUAGE LOCC]
gutenberg_row() {
  printf '%s,%s,2001-01-01,"Title %s",%s,"%s","Fiction",%s,"Category: Novels"\n' \
    "$1" "${3:-Text}" "$1" "${4:-en}" "$2" "${5:-PR}"
}

# Checks the I8 properties of a list: at most 100 rows, unique IDs, at most 10 authors
# and at most 10 works per author.
check_i8() {
  [ "$(body_lines "$1")" -le 100 ] || fail "more than 100 rows in $1"
  [ -z "$(tail -n +2 "$1" | cut -f 1 | sort | uniq -d)" ] || fail "duplicate IDs in $1"
  [ "$(tail -n +2 "$1" | cut -f 3 | sort -u | wc -l | tr -d ' ')" -le 10 ] || fail "more than 10 authors in $1"
  [ -z "$(tail -n +2 "$1" | cut -f 3 | sort | uniq -c | awk '$1 > 10')" ] || fail "an author with more than 10 works in $1"
}

# Checks the I9 properties of the plain texts in a directory.
check_i9() {
  for f in "$1"/*.txt; do
    iconv -f UTF-8 -t UTF-8 "$f" > /dev/null 2>&1 || fail "$f is not valid UTF-8"
    if [ "$2" = aozora ]; then
      ! grep -q '^底本：' "$f" || fail "$f has a colophon line"
      ! grep -q '《[^》]*》' "$f" || fail "$f has ruby"
      ! grep -q '［＃[^］]*］' "$f" || fail "$f has a note"
      ! grep -q '｜' "$f" || fail "$f has a ruby start mark"
    else
      ! grep -q -e '^\*\*\* *START OF' -e '^\*\*\* *END OF' "$f" || fail "$f has a Gutenberg marker"
      ! grep -q "$(printf '\r')" "$f" || fail "$f has CR"
    fi
  done
}

# list_row ID AUTHOR_ID [EDITION]: one row of a 7-column list.
list_row() {
  printf '%s\t題%s\t%s\t著者%s\thttps://www.aozora.gr.jp/cards/%s/files/%s_ruby.zip\t%s\t入力者\n' \
    "$1" "$1" "$2" "$2" "$2" "$1" "${3:-全集 / 出版社 / 1990}"
}

list_header() {
  printf 'id\ttitle\tauthor_id\tauthor\turl\tedition\ttypist\n'
}

# token SURFACE NORM READING [POS CONJ_FORM START END]: one token line of a trace.
token() {
  jq -cn --arg s "$1" --arg n "$2" --arg r "$3" --arg p "${4:-動詞-一般}" --arg c "${5:-終止形-一般}" \
    --argjson a "${6:-0}" --argjson b "${7:-0}" \
    '{kind: "token", sentence_id: 0, range: [$a, $b], surface: $s, pos: $p, lemma: $s, score_milli: -100,
      conj_form: $c, norm: (if $n == "null" then null else $n end), reading: (if $r == "null" then null else $r end)}'
}

trace_head() {
  printf '{"kind":"trace","version":1,"path":"x.txt","input_hash":"0","model_hash":"0","options":{"lang":"ja","dict":"abc","dict_format":"PANDAT04"}}\n'
  printf '{"kind":"header","version":1}\n'
}

# SHA-256 of a file, or of standard input without an argument.
sha256() {
  if command -v shasum > /dev/null 2>&1; then shasum -a 256 ${1+"$1"}; else sha256sum ${1+"$1"}; fi | cut -d ' ' -f 1
}

# repeat N COMMAND...: runs COMMAND N times.
repeat() {
  n=$1
  shift
  while [ "$n" -gt 0 ]; do "$@"; n=$((n - 1)); done
}

# Checks I10 on a profile/variants.tsv and I11 on profile/profile.tsv against the traces.
check_i10_i11() {
  awk -F '\t' 'NR > 1 {
      k = $1 SUBSEP $3
      if ($4 == "all") { if ($6 + $7 > $5) bad = bad " " $1 "/" $3 ": single+tie > compared"; free[k] = $5 - $6 - $7 }
      else rows[++n] = k SUBSEP $4 SUBSEP $8
    }
    END {
      for (i = 1; i <= n; i++) { split(rows[i], r, SUBSEP); if (r[4] > free[r[1] SUBSEP r[2]]) bad = bad " " r[1] "/" r[2] "/" r[3] ": deviant groups > free" }
      if (bad != "") { print bad; exit 1 }
    }' "$1/profile/variants.tsv" || fail "I10 does not hold"
  sum=$(awk -F '\t' 'NR > 1 && $1 == "norm" { s += $6 } END { print s + 0 }' "$1/profile/profile.tsv")
  tokens=$(cat "$1"/*.trace.jsonl | jq -c 'select(.kind == "token" and .norm != null and .reading != null)
    | select(.pos as $p | ["補助記号", "記号", "空白", "助詞", "助動詞", "名詞-数詞", "名詞-固有名詞", "名詞-未知語", "名詞-語彙ロック"]
      | map(. as $e | $p | startswith($e)) | any | not)' | wc -l | tr -d ' ')
  assert_eq "$tokens" "$sum" "I11 norm occurrences"
}
