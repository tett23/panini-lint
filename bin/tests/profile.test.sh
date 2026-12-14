# Tests of bin/panini-corpus-profile (docs/adr/0006 I10, I11, I12).
# The traces are hand-written token lines in the shape of the ADR's "型とデータ構造".

PROFILE_HEADER='set	group	author_id	key	surface	count'
VARIANTS_HEADER='group	author_id	set	kind	compared	single	tie	deviant_groups	deviant_count'

# Tokens that the profile must leave out.
excluded_tokens() {
  token は は ハ 助詞-係助詞 '*'
  token 。 。 。 補助記号-句点 '*'
  token だ だ ダ 助動詞 終止形-一般
  token 三 三 サン 名詞-数詞 '*'
  token 東京 東京 トウキョウ 名詞-固有名詞-地名-一般 '*'
  token 終る null null
  token 終る 終わる null
}

# variants_of GROUP: the variants rows of GROUP without the group and author columns.
variants_of() {
  awk -F '\t' -v g="$1" 'NR > 1 && $1 == g' result/profile/variants.tsv | cut -f 3- | tr "\t" " " | sed "s/ *\$//"
}

adr0006_i10_i11_okurigana_three_to_one() {
  list_header > list.tsv
  list_row 1 000001 >> list.tsv
  mkdir result
  {
    trace_head
    excluded_tokens
    repeat 3 token 終わる 終わる オワル
    token 終る 終わる オワル 動詞-一般 終止形-一般 30 36
    printf '{"kind":"candidate","id":0,"source":"ja-usage","code":"ja-usage/okurigana","range":[30,36],"severity":"info","message":"m","fate":"emitted","emitted_severity":"info"}\n'
  } > result/1.trace.jsonl
  "$BIN/panini-corpus-profile" list.tsv result
  assert_file_eq "$PROFILE_HEADER
norm	000001	000001	終わる|動詞-一般|終止形-一般	終わる	3
norm	000001	000001	終わる|動詞-一般|終止形-一般	終る	1
" result/profile/profile.tsv
  assert_eq "norm all 1 0 0 norm okurigana    1 1 norm kanji    0 0 norm hiraku    0 0 norm other    0 0 reading all 0 0 0 reading hiraku    0 0" \
    "$(variants_of 000001 | tr '\n' ' ' | sed 's/ $//')" "variants"
  assert_eq "000001	000001	okurigana	norm	終わる|動詞-一般|終止形-一般	終わる	3	終る	1" \
    "$(tail -n +2 result/profile/examples.tsv)" "examples"
  assert_eq "000001	000001	1	30-36	終る	終わる|動詞-一般|終止形-一般	終わる	no" \
    "$(tail -n +2 result/profile/okurigana-diagnostics.tsv)" "okurigana diagnostics"
  check_i10_i11 result
}

adr0006_i10_koto_and_kanji_koto_tie_in_reading_set() {
  list_header > list.tsv
  list_row 1 000001 >> list.tsv
  mkdir result
  {
    trace_head
    repeat 2 token 事 事 コト 名詞-普通名詞-一般 '*'
    repeat 2 token こと こと コト 名詞-普通名詞-一般 '*'
  } > result/1.trace.jsonl
  "$BIN/panini-corpus-profile" list.tsv result
  assert_eq "norm all 2 2 0 norm okurigana    0 0 norm kanji    0 0 norm hiraku    0 0 norm other    0 0 reading all 1 0 1 reading hiraku    0 0" \
    "$(variants_of 000001 | tr '\n' ' ' | sed 's/ $//')" "variants"
  assert_eq "reading	000001	000001	コト|名詞-普通名詞-一般|*	こと	2 reading	000001	000001	コト|名詞-普通名詞-一般|*	事	2" \
    "$(awk -F '\t' '$1 == "reading"' result/profile/profile.tsv | tr '\n' ' ' | sed 's/ $//')" "reading rows"
  assert_eq 0 "$(body_lines result/profile/examples.tsv)" "examples"
  check_i10_i11 result
}

adr0006_i10_homophones_with_two_kanji_norms_are_not_compared() {
  list_header > list.tsv
  list_row 1 000001 >> list.tsv
  mkdir result
  {
    trace_head
    token 買う 買う カウ
    token 飼う 飼う カウ
    token かう かう カウ
  } > result/1.trace.jsonl
  "$BIN/panini-corpus-profile" list.tsv result
  assert_eq "norm all 3 3 0 norm okurigana    0 0 norm kanji    0 0 norm hiraku    0 0 norm other    0 0 reading all 0 0 0 reading hiraku    0 0" \
    "$(variants_of 000001 | tr '\n' ' ' | sed 's/ $//')" "variants"
  assert_eq "" "$(awk -F '\t' '$1 == "reading"' result/profile/profile.tsv)" "reading rows"
  check_i10_i11 result
}

adr0006_i10_wakaru_in_kana_is_hiraku_in_norm_set() {
  list_header > list.tsv
  list_row 1 000001 >> list.tsv
  mkdir result
  {
    trace_head
    repeat 3 token 分かる 分かる ワカル
    token わかる 分かる ワカル
  } > result/1.trace.jsonl
  "$BIN/panini-corpus-profile" list.tsv result
  assert_eq "norm all 1 0 0 norm okurigana    0 0 norm kanji    0 0 norm hiraku    1 1 norm other    0 0 reading all 0 0 0 reading hiraku    0 0" \
    "$(variants_of 000001 | tr '\n' ' ' | sed 's/ $//')" "variants"
  assert_eq "000001	000001	hiraku	norm	分かる|動詞-一般|終止形-一般	分かる	3	わかる	1" \
    "$(tail -n +2 result/profile/examples.tsv)" "examples"
  check_i10_i11 result
}

adr0006_i10_kanji_variant_is_kanji_kind() {
  list_header > list.tsv
  list_row 1 000001 >> list.tsv
  mkdir result
  {
    trace_head
    repeat 2 token 分かる 分かる ワカル
    token 解る 分かる ワカル
  } > result/1.trace.jsonl
  "$BIN/panini-corpus-profile" list.tsv result
  assert_eq "norm kanji    1 1" "$(variants_of 000001 | grep 'norm kanji')" "kanji row"
  check_i10_i11 result
}

adr0006_i10_by_edition_separates_editions() {
  list_header > list.tsv
  list_row 1 000001 E1 >> list.tsv
  list_row 2 000001 E2 >> list.tsv
  mkdir result
  {
    trace_head
    repeat 3 token 終わる 終わる オワル
  } > result/1.trace.jsonl
  {
    trace_head
    token 終る 終わる オワル
  } > result/2.trace.jsonl
  "$BIN/panini-corpus-profile" --by edition list.tsv result
  assert_eq "000001 | E1
000001 | E2" "$(tail -n +2 result/profile/variants.tsv | cut -f 1 | uniq)" "groups"
  assert_eq "" "$(tail -n +2 result/profile/variants.tsv | awk -F '\t' '$4 != "all" && $8 != 0')" "deviants by edition"
  assert_eq 0 "$(body_lines result/profile/examples.tsv)" "examples by edition"
  check_i10_i11 result
  "$BIN/panini-corpus-profile" --by author list.tsv result
  assert_eq "norm okurigana    1 1" "$(variants_of 000001 | grep 'norm okurigana')" "okurigana by author"
  check_i10_i11 result
}

adr0006_i10_i11_single_surface_group() {
  list_header > list.tsv
  list_row 1 000001 >> list.tsv
  mkdir result
  {
    trace_head
    repeat 2 token 御飯 御飯 ゴハン 名詞-普通名詞-一般 '*'
  } > result/1.trace.jsonl
  "$BIN/panini-corpus-profile" list.tsv result
  assert_eq "norm all 1 1 0" "$(variants_of 000001 | head -n 1)" "single group"
  check_i10_i11 result
}

adr0006_i11_trace_without_norm_tokens_exits_1() {
  list_header > list.tsv
  list_row 1 000001 >> list.tsv
  mkdir result
  {
    trace_head
    excluded_tokens
  } > result/1.trace.jsonl
  assert_status 1 "$BIN/panini-corpus-profile" list.tsv result
}

adr0006_i12_profile_exits_2_on_bad_arguments_or_unreadable_input() {
  list_header > list.tsv
  list_row 1 000001 >> list.tsv
  mkdir result
  assert_status 2 "$BIN/panini-corpus-profile" list.tsv
  assert_status 2 "$BIN/panini-corpus-profile" --by work list.tsv result
  assert_status 2 "$BIN/panini-corpus-profile" missing.tsv result
  assert_status 2 "$BIN/panini-corpus-profile" list.tsv missing
}
