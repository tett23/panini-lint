#!/bin/sh
set -eu
if [ "$#" -ne 1 ]; then
    printf '%s\n' 'Usage: sh fetch-corpus.sh /path/to/github-typo-corpus.jsonl.gz' >&2
    exit 2
fi
root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
expected=98219d275a49ad28fca832891876c255581b890d893b6d9c974ceb454ba2909d
if [ -f "$1" ]; then
    ruby -r "$root/common.rb" -e 'verify_sha256(*ARGV)' "$1" "$expected"
    exit
fi
work=$(mktemp "$(dirname -- "$1")/.github-typo-corpus.XXXXXXXX")
trap 'rm -f "$work"' EXIT
curl --fail --location --silent --show-error --retry 2 --max-time 240 --output "$work" \
    'https://web.archive.org/web/20260217103607id_/https://github-typo-corpus.s3.amazonaws.com/data/github-typo-corpus.v1.0.0.jsonl.gz'
ruby -r "$root/common.rb" -e 'verify_sha256(*ARGV)' "$work" "$expected"
ln "$work" "$1"
