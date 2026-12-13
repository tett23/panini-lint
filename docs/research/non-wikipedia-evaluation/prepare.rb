require_relative 'common'
require 'open3'
require 'zlib'

def git_line(checkout, revision, path, line)
  content, error, status = Open3.capture3('git', '-C', checkout, 'show', "#{revision}:#{path}")
  abort error unless status.success?
  content.lines.fetch(line - 1).strip
end

manifest, corpus, rust_checkout = ARGV
verify_sha256(corpus, '98219d275a49ad28fca832891876c255581b890d893b6d9c974ceb454ba2909d')
rows = File.foreach(manifest).map { |line| JSON.parse(line) }
abort 'Repeated case IDs' unless rows.map { |row| row.fetch('id') }.uniq.size == rows.size
rows.each do |row|
  abort "Unreviewed license: #{row.fetch('id')}" unless %w[MIT Apache-2.0].include?(row.fetch('license'))
end

corpus_cases = rows.select { |row| row.fetch('origin') == 'github-typo-corpus' }.group_by do |row|
  ["https://github.com/#{row.fetch('repository')}", row.fetch('commit')]
end
pairs = {}
Zlib::GzipReader.open(corpus) do |input|
  input.each_line do |line|
    record = JSON.parse(line)
    key = record.values_at('repo', 'commit')
    selected = corpus_cases.delete(key)
    next unless selected
    selected.each do |row|
      source, target = record.fetch('edits').fetch(row.fetch('edit_index')).values_at('src', 'tgt')
      matching_source = [source, target].all? do |item|
        item.values_at('lang', 'path') == ['jpn', row.fetch('path')]
      end
      abort "Source mismatch: #{row.fetch('id')}" unless matching_source
      pairs[row.fetch('id')] = [source.fetch('text').strip, target.fetch('text').strip]
    end
    break if corpus_cases.empty?
  end
end
abort "Unresolved source revisions: #{corpus_cases.keys.inspect}" unless corpus_cases.empty?

rows.each do |row|
  id = row.fetch('id')
  before, after = case row.fetch('origin')
                  when 'github-typo-corpus'
                    pairs.fetch(id)
                  when 'git'
                    row.values_at('parent', 'commit').map do |ref|
                      git_line(rust_checkout, ref, row.fetch('path'), row.fetch('line'))
                    end
                  else
                    abort "Unknown source: #{id}"
                  end
  unless Digest::SHA256.hexdigest(before) == row.fetch('before_sha256') &&
         Digest::SHA256.hexdigest(after) == row.fetch('after_sha256')
    abort "Text hash mismatch: #{id}"
  end
  abort "Empty or unchanged case: #{id}" if before.empty? || after.empty? || before == after
  start, finish, replacement = edit(before, after)
  base = row.slice('id', 'repository', 'commit', 'path', 'license')
  puts JSON.generate(base.merge(text: before, corrections: [{start: start, end: finish, replacement: replacement}]))
  puts JSON.generate(base.merge(text: after, corrections: []))
end
