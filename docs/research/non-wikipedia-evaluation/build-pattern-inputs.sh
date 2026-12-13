#!/bin/sh
set -eu
if [ "$#" -ne 4 ]; then
    printf '%s\n' 'Usage: sh build-pattern-inputs.sh prior-experiment-dir prior-precision-dir jwtd-v2-dir output-dir' >&2
    exit 2
fi
absolute() {
    case "$1" in
        /*) printf '%s\n' "$1";;
        *) printf '%s/%s\n' "$PWD" "$1";;
    esac
}
experiment=$(absolute "$1")
precision=$(absolute "$2")
jwtd=$(absolute "$3")
output=$(absolute "$4")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
ruby "$experiment/prepare-additional.rb" "$jwtd/gold.jsonl" "$precision/current.ndjson" "$precision/history.ndjson" \
    "$precision/dev.ndjson" "$precision/gold.ndjson" > old-additional.ndjson
ruby "$experiment/prepare-additional.rb" "$jwtd/gold.jsonl" "$precision/current.ndjson" "$precision/history.ndjson" \
    "$precision/dev.ndjson" "$precision/gold.ndjson" old-additional.ndjson > old-confirmation.ndjson
ruby "$experiment/prepare-splits.rb" "$jwtd/gold.jsonl" "$jwtd/test.jsonl" "$precision/current.ndjson" "$precision/history.ndjson" \
    "$precision/dev.ndjson" "$precision/gold.ndjson" old-additional.ndjson old-confirmation.ndjson
TRAIN_LIMIT=95000 ruby "$experiment/train-patterns.rb" "$jwtd/train.jsonl" train-clean.txt "$precision/current.ndjson" \
    "$precision/dev.ndjson" "$precision/gold.ndjson" old-additional.ndjson old-confirmation.ndjson \
    manual.ndjson dev.ndjson mined.ndjson > rules.tsv
rustc -O "$experiment/count-patterns.rs" -o count-patterns
./count-patterns rules.tsv train-clean.txt > counts.tsv
ruby -rdigest -e '
  actual = ARGV.map { |path| Digest::SHA256.file(path).hexdigest }
  expected = %w[
    2b43399fbda52d70dc9677c2414d66b711342f9af38ff47d8db7003c347b0b44
    1a949bd125a0fe6558cf05e983ecd7a9289e7c7b0201db3757e35531e3fd9a86
  ]
  abort "Historical model input hash mismatch" unless actual == expected
' rules.tsv counts.tsv
mkdir -p "$output"
cp rules.tsv counts.tsv "$output/"
