#!/bin/sh
set -eu
if [ "$#" -ne 6 ]; then
    printf '%s\n' 'Usage: sh run.sh panini japanese-precision.model rules.tsv counts.tsv github-typo-corpus.jsonl.gz rust-book-checkout' >&2
    exit 2
fi
root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
ruby "$root/prepare.rb" "$root/cases.ndjson" "$5" "$6" > "$work/holdout.ndjson"
ruby "$root/evaluate.rb" "$1" "$2" "$3" "$4" "$work/holdout.ndjson"
