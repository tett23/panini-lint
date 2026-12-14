# Tests of bin/panini-corpus-select (docs/adr/0006 I8, I12).

LIST_HEADER='id	title	author_id	author	url	edition	typist'

adr0006_i8_no_qualifying_rows_prints_header_only() {
  {
    aozora_header
    aozora_row 1 000001 role=翻訳者
    aozora_row 2 000001 kana=旧字旧仮名
    aozora_row 3 000001 copyright=あり
    aozora_row 4 000001 ndc="NDC 933"
    aozora_row 5 000001 ndc="NDC K913"
    aozora_row 6 000001 url=https://example.org/6.zip
    aozora_row 7 000001 url=https://www.aozora.gr.jp/cards/000001/files/7.html
  } > aozora.csv
  "$BIN/panini-corpus-select" aozora aozora.csv > list.tsv
  assert_file_eq "$LIST_HEADER
" list.tsv
  {
    gutenberg_header
    gutenberg_row 1 "Austen, Jane" Sound
    gutenberg_row 2 "Austen, Jane" Text fr
    gutenberg_row 3 "Austen, Jane" Text "en; fr"
    gutenberg_row 4 "Austen, Jane" Text en QA
    gutenberg_row 5 ""
    gutenberg_row 6 "Austen, Jane; Brontë, Charlotte"
    gutenberg_row 7 "Austen, Jane [Editor]"
    gutenberg_row 8 "Anonymous"
    gutenberg_row 9 "Various"
    gutenberg_row 10 "Unknown"
  } > pg.csv
  "$BIN/panini-corpus-select" gutenberg pg.csv > list.tsv
  assert_file_eq "$LIST_HEADER
" list.tsv
}

adr0006_i8_ten_authors_with_ten_works_selects_all_100() {
  aozora_catalog 10 10 > aozora.csv
  "$BIN/panini-corpus-select" aozora aozora.csv > list.tsv
  assert_eq 100 "$(body_lines list.tsv)" "rows"
  check_i8 list.tsv
  "$BIN/panini-corpus-select" aozora aozora.csv > again.tsv
  cmp -s list.tsv again.tsv || fail "the same CSV gave different lists"
  assert_eq "$(tail -n +2 aozora.csv | cut -d , -f 1 | tr -d '"' | sort)" "$(tail -n +2 list.tsv | cut -f 1 | sort)" "selected IDs"
}

adr0006_i8_eleven_authors_selects_ten() {
  aozora_catalog 11 10 > aozora.csv
  "$BIN/panini-corpus-select" aozora aozora.csv > list.tsv
  check_i8 list.tsv
  assert_eq 100 "$(body_lines list.tsv)" "rows"
  # floor(i * 11 / 10) for i = 0..9 picks the authors at 0..9 and skips the last one.
  assert_eq "000001 000002 000003 000004 000005 000006 000007 000008 000009 000010" \
    "$(tail -n +2 list.tsv | cut -f 3 | uniq | tr '\n' ' ' | sed 's/ $//')" "authors"
}

adr0006_i8_nine_work_author_skipped_eleven_work_author_gives_ten() {
  {
    aozora_header
    for w in 1 2 3 4 5 6 7 8 9; do aozora_row "$w" 000001; done
    # IDs whose numeric order differs from their byte order.
    for w in 5 40 300 2000 6 70 800 9000 1 10 100; do aozora_row "$((w + 100000))" 000002; done
  } > aozora.csv
  "$BIN/panini-corpus-select" aozora aozora.csv > list.tsv
  check_i8 list.tsv
  assert_eq "000002" "$(tail -n +2 list.tsv | cut -f 3 | sort -u)" "authors"
  # Sorted numerically: 1 5 6 10 40 70 100 300 800 2000 9000; floor(i * 11 / 10) skips the last.
  assert_eq "100001 100005 100006 100010 100040 100070 100100 100300 100800 102000" \
    "$(tail -n +2 list.tsv | cut -f 1 | tr '\n' ' ' | sed 's/ $//')" "works"
}

adr0006_i8_duplicate_aozora_work_keeps_first_row() {
  {
    aozora_header
    aozora_row 7 000001 role=翻訳者
    aozora_row 7 000001
    aozora_row 7 000002
    for w in 1 2 3 4 5 6 8 9 10; do aozora_row "$w" 000001; done
    for w in 11 12 13 14 15 16 17 18 19; do aozora_row "$w" 000002; done
  } > aozora.csv
  "$BIN/panini-corpus-select" aozora aozora.csv > list.tsv
  check_i8 list.tsv
  assert_eq 10 "$(body_lines list.tsv)" "rows"
  assert_eq "000001" "$(awk -F '\t' '$1 == 7 { print $3 }' list.tsv)" "author of the shared work"
  assert_eq "000001" "$(tail -n +2 list.tsv | cut -f 3 | sort -u)" "authors"
}

adr0006_i8_aozora_row_has_seven_columns_with_edition_and_typist() {
  {
    aozora_header
    aozora_row 1 000001 title='羅生門, "上"' sei=芥川 mei=龍之介 book=芥川龍之介全集１ publisher=筑摩書房 year=1986（昭和61）年9月24日 typist=平山誠
    for w in 2 3 4 5 6 7 8 9 10; do aozora_row "$w" 000001 sei=芥川 mei=龍之介; done
  } > aozora.csv
  "$BIN/panini-corpus-select" aozora aozora.csv > list.tsv
  assert_eq "$LIST_HEADER" "$(head -n 1 list.tsv)" "header"
  assert_eq "1	羅生門, \"上\"	000001	芥川龍之介	https://www.aozora.gr.jp/cards/000001/files/1_ruby.zip	芥川龍之介全集１ / 筑摩書房 / 1986（昭和61）年9月24日	平山誠" \
    "$(sed -n 2p list.tsv)" "first row"
  [ -z "$(awk -F '\t' 'NF != 7' list.tsv)" ] || fail "a row without 7 columns"
}

adr0006_i8_gutenberg_rows_have_empty_edition_and_typist() {
  {
    gutenberg_header
    printf '1,Text,2001-01-01,"A title\nwith a newline, and ""quotes""",en,"Austen, Jane, 1775-1817","Fiction",PR,"Category: Novels"\n'
    for w in 2 3 4 5 6 7 8 9 10; do gutenberg_row "$w" "Austen, Jane, 1775-1817"; done
    for w in 11 12 13 14 15 16 17 18 19 20; do gutenberg_row "$w" "Brontë, Charlotte" Text en PS; done
  } > pg.csv
  "$BIN/panini-corpus-select" gutenberg pg.csv > list.tsv
  check_i8 list.tsv
  assert_eq 20 "$(body_lines list.tsv)" "rows"
  assert_eq "1	A title with a newline, and \"quotes\"	Austen, Jane, 1775-1817	Austen, Jane, 1775-1817	https://gutenberg.pglaf.org/cache/epub/1/pg1.txt		" \
    "$(sed -n 2p list.tsv)" "first row"
  [ -z "$(awk -F '\t' 'NF != 7' list.tsv)" ] || fail "a row without 7 columns"
}

adr0006_i12_select_exits_2_on_bad_arguments_or_unreadable_catalog() {
  assert_status 2 "$BIN/panini-corpus-select" aozora
  assert_status 2 "$BIN/panini-corpus-select" wikipedia x.csv
  assert_status 2 "$BIN/panini-corpus-select" aozora missing.csv
  [ -s missing.csv ] && fail "missing.csv was created"
  true
}
