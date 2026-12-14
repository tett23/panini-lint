# Tests of bin/panini-corpus-fetch (docs/adr/0006 I9, I12). They read PANINI_CORPUS_LOCAL, not the network.

aozora_list() {
  list_header
  printf '1\t羅生門\t000879\t芥川龍之介\thttps://www.aozora.gr.jp/cards/000879/files/1_ruby.zip\t全集 / 筑摩書房 / 1986\t入力者\n'
  printf '2\t吾輩は猫である\t000148\t夏目漱石\thttps://www.aozora.gr.jp/cards/000148/files/2_nodash.zip\t\t\n'
}

adr0006_i9_aozora_zip_with_ruby_notes_and_colophon_gives_body_only() {
  aozora_list > list.tsv
  PANINI_CORPUS_LOCAL=$FIXTURES "$BIN/panini-corpus-fetch" aozora list.tsv out
  assert_file_eq "
　ある日の暮方の事である。一人の下人が、羅生門の下で雨やみを待っていた。
二
　広い門の下には、この男のほかに誰もいない。

" out/1.txt
  check_i9 out aozora
  [ -f out/raw/1_ruby.zip ] || fail "raw zip is not kept"
  assert_eq 2 "$(body_lines out/manifest.tsv)" "manifest rows"
  assert_eq "1	https://www.aozora.gr.jp/cards/000879/files/1_ruby.zip	$(sha256 "$FIXTURES/1_ruby.zip")" \
    "$(awk -F '\t' '$1 == 1 { print $1 "\t" $2 "\t" $3 }' out/manifest.tsv)" "manifest row"
  assert_eq 0 "$(body_lines out/failures.tsv)" "failures"
}

adr0006_i9_aozora_zip_without_dashes_keeps_text_before_colophon() {
  aozora_list > list.tsv
  PANINI_CORPUS_LOCAL=$FIXTURES "$BIN/panini-corpus-fetch" aozora list.tsv out
  assert_file_eq "　吾輩は猫である。名前はまだ無い。
　どこで生れたかとんと見当がつかぬ。

" out/2.txt
  check_i9 out aozora
}

adr0006_i9_gutenberg_crlf_text_keeps_lines_between_markers() {
  {
    list_header
    printf '11\tTest\tTest, Author\tTest, Author\thttps://gutenberg.pglaf.org/cache/epub/11/pg11.txt\t\t\n'
  } > list.tsv
  PANINI_CORPUS_LOCAL=$FIXTURES PANINI_GUTENBERG_MIRROR=https://mirror.example/ "$BIN/panini-corpus-fetch" gutenberg list.tsv out
  assert_file_eq "
It was a dark night.
The end came soon.

" out/11.txt
  check_i9 out gutenberg
  assert_eq "https://mirror.example/cache/epub/11/pg11.txt" "$(awk -F '\t' '$1 == 11 { print $2 }' out/manifest.tsv)" "mirror URL"
}

adr0006_i9_failed_work_is_recorded_and_exits_1() {
  {
    aozora_list
    printf '99\t無い作品\t000001\t誰か\thttps://www.aozora.gr.jp/cards/000001/files/99_ruby.zip\t\t\n'
  } > list.tsv
  assert_status 1 env PANINI_CORPUS_LOCAL="$FIXTURES" "$BIN/panini-corpus-fetch" aozora list.tsv out
  [ -s out/1.txt ] && [ -s out/2.txt ] || fail "the other works were not fetched"
  assert_eq "99	https://www.aozora.gr.jp/cards/000001/files/99_ruby.zip" "$(tail -n +2 out/failures.tsv | cut -f 1,2)" "failure row"
  [ ! -e out/99.txt ] || fail "a text was written for the failed work"
  check_i9 out aozora
}

adr0006_i9_existing_text_is_not_fetched_again() {
  aozora_list > list.tsv
  PANINI_CORPUS_LOCAL=$FIXTURES "$BIN/panini-corpus-fetch" aozora list.tsv out
  mkdir empty
  PANINI_CORPUS_LOCAL=$T/empty "$BIN/panini-corpus-fetch" aozora list.tsv out
  assert_eq 2 "$(body_lines out/manifest.tsv)" "manifest rows"
}

adr0006_i12_fetch_exits_2_on_bad_arguments_or_unreadable_list() {
  assert_status 2 "$BIN/panini-corpus-fetch" aozora list.tsv
  assert_status 2 "$BIN/panini-corpus-fetch" wikipedia list.tsv out
  assert_status 2 "$BIN/panini-corpus-fetch" aozora missing.tsv out
  [ ! -e out ] || fail "out was created"
}
