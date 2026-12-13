require 'digest'
require 'json'
require 'set'
require_relative 'base'

def text_keys(text)
  ([text] + text.split(/(?<=[。！？.!?\n])/)).map do |part|
    part.unicode_normalize(:nfc).split(/\p{White_Space}+/).reject(&:empty?).join(' ')
  end.reject(&:empty?)
end

source, *excluded = ARGV
pages = Set.new
texts = Set.new
excluded.each do |path|
  File.foreach(path) do |line|
    row = JSON.parse(line)
    pages << row.fetch('page').to_i
    texts.merge(text_keys(row.fetch('text')))
  end
end
# Hash order independent from the release file order, with at most one edit per article.
rows = File.foreach(source).map { |line| JSON.parse(line) }
rows.sort_by! { |r| [Digest::SHA256.hexdigest(r.fetch('post_rev').to_s), r.fetch('post_rev').to_s] }
pairs = 0
rows.each do |row|
  page = row.fetch('page').to_i
  next if pages.include?(page)
  before, after = row.values_at('pre_text', 'post_text')
  next if before == after || before.include?("\r") || after.include?("\r")
  originals = text_keys(before) + text_keys(after)
  next if originals.any? { |key| texts.include?(key) }
  first, last, replacement = edit(before, after, 0)
  next if replacement.match?(/[[:cntrl:]]/)
  common = {page: page, pre_rev: row.fetch('pre_rev'), post_rev: row.fetch('post_rev')}
  puts JSON.generate(common.merge(text: before, corrections: [{start: first, end: last, replacement: replacement}]))
  puts JSON.generate(common.merge(text: after, corrections: []))
  pages << page
  texts.merge(originals)
  pairs += 1
  break if pairs == 300
end
warn "additional_pairs=#{pairs}"
