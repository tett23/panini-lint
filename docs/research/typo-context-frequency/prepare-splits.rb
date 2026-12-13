require_relative 'base'
require 'digest'

def keys(text)
  ([text] + text.split(/(?<=[。！？.!?\n])/)).map do |part|
    part.unicode_normalize(:nfc).split(/\p{White_Space}+/).reject(&:empty?).join(' ')
  end.reject(&:empty?)
end

def digest_order(row)
  value = row.fetch('post_rev').to_s
  [Digest::SHA256.hexdigest(value), value]
end

def read_exclusions(paths)
  pages = Set.new
  texts = Set.new
  paths.each do |path|
    File.foreach(path) do |line|
      row = JSON.parse(line)
      pages << row.fetch('page').to_i
      texts.merge(keys(row.fetch('text')))
    end
  end
  [pages, texts]
end

def rows(path, pages, texts, maximum, require_one:)
  output = []
  File.foreach(path).map { |l| JSON.parse(l) }.sort_by { |r| digest_order(r) }.each do |row|
    page = row.fetch('page').to_i
    next if pages.include?(page) || (require_one && row.fetch('diffs').size != 1)
    before, after = row.values_at('pre_text', 'post_text')
    next if before == after || before.include?("\r") || after.include?("\r")
    variants = keys(before) + keys(after)
    next if variants.any? { |text| texts.include?(text) }
    start, finish, replacement = edit(before, after, 0)
    next if replacement.match?(/[[:cntrl:]]/)
    common = {page: page, pre_rev: row.fetch('pre_rev'), post_rev: row.fetch('post_rev')}
    output << common.merge(text: before, corrections: [{start: start, end: finish, replacement: replacement}])
    output << common.merge(text: after, corrections: [])
    pages << page
    texts.merge(variants)
    break if output.size == 2 * maximum
  end
  output
end

confirmation = ARGV.first == '--confirmation'
ARGV.shift if confirmation
gold, test, *exclude = ARGV
abort 'Usage: ruby prepare-splits.rb [--confirmation] GOLD TEST EXCLUSION...' unless gold && test
pages, texts = read_exclusions(exclude)
groups = if confirmation
           {
             confirm_manual: rows(gold, pages, texts, 200, require_one: false),
             confirm_mined: rows(test, pages, texts, 500, require_one: true)
           }
         else
           {
             manual: rows(gold, pages, texts, 300, require_one: false),
             dev: rows(test, pages, texts, 350, require_one: true),
             mined: rows(test, pages, texts, 500, require_one: true)
           }
         end
groups.each do |group, entries|
  File.open("#{group}.ndjson", 'w') { |f| entries.each { |row| f.puts(JSON.generate(row)) } }
  warn "#{group}: #{entries.size / 2} pairs"
end
