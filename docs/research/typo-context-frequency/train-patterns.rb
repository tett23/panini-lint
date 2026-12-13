require_relative 'base'
require 'digest'

SHAPES = [[0, 3], [1, 1], [1, 2], [2, 1], [3, 0], [1, 3], [2, 2], [3, 1], [2, 3], [3, 2], [3, 3]].freeze
JAPANESE = /\A[\p{Han}\p{Hiragana}\p{Katakana}ー。、！？「」・]*\z/

def text_keys(text)
  ([text] + text.split(/(?<=[。！？.!?\n])/)).map do |part|
    part.unicode_normalize(:nfc).split(/\p{White_Space}+/).reject(&:empty?).join(' ')
  end.reject(&:empty?)
end

source, train_clean, *other_sets = ARGV
excluded_pages = Set.new
excluded_texts = Set.new
other_sets.each do |path|
  File.foreach(path) do |line|
    row = JSON.parse(line)
    excluded_pages << row.fetch('page').to_i
    excluded_texts.merge(text_keys(row.fetch('text')))
  end
end

limit = Integer(ENV.fetch('TRAIN_LIMIT', '95000'))
abort 'TRAIN_LIMIT must be positive' unless limit.positive?
pages = Set.new
rules = Hash.new(0)
history_path = ENV['HISTORY_NDJSON']
history = File.open(history_path, 'w') if history_path
begin
  File.open(train_clean, 'w') do |clean|
    File.foreach(source) do |line|
      row = JSON.parse(line)
      page = row.fetch('page').to_i
      next if excluded_pages.include?(page) || pages.include?(page) || row.fetch('diffs').size != 1
      next unless Digest::SHA256.hexdigest(row.fetch('post_rev').to_s)[0, 2].to_i(16) < 96
      before, after = row.values_at('pre_text', 'post_text')
      next if before == after || before.include?("\r") || after.include?("\r")
      start, finish, replacement = edit(before, after, 0)
      original = before.byteslice(start...finish)
      next if original.length > 3 || replacement.length > 3
      next unless JAPANESE.match?(original) && JAPANESE.match?(replacement)
      next if [before, after].flat_map { |text| text_keys(text) }.any? { |part| excluded_texts.include?(part) }
      left = before.byteslice(0...start).chars
      right = before.byteslice(finish..).chars
      SHAPES.each do |l, r|
        next if left.size < l || right.size < r
        prefix = left.last(l).join
        suffix = right.first(r).join
        next unless JAPANESE.match?(prefix) && JAPANESE.match?(suffix)
        rules[[prefix, original, replacement, suffix]] += 1
      end
      if history
        parent, child = row.values_at('pre_rev', 'post_rev').map(&:to_i)
        history.puts JSON.generate(page: page, revision: parent, text: before, parent: nil, classification: nil)
        history.puts JSON.generate(page: page, revision: child, text: after, parent: parent, classification: 'typo')
      end
      clean.puts(after)
      pages << page
      break if pages.size == limit
    end
  end
ensure
  history&.close
end
warn "training_pages=#{pages.size} rules=#{rules.size}"
rules.each { |fields, count| puts (fields + [count]).join("\t") }
