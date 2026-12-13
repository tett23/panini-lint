require_relative 'common'
require 'open3'
require 'tmpdir'

def native_warnings(rows, panini, model, directory)
  paths = rows.each_with_index.map do |row, index|
    path = File.join(directory, format('%04d.txt', index))
    File.write(path, row.fetch('text'))
    path
  end
  stdout, stderr, status = Open3.capture3(
    panini, 'lint', *paths, '--lang', 'ja', '--json', '--typo-model', model
  )
  abort "panini lint failed (#{status.exitstatus}): #{stderr}" unless [0, 1].include?(status.exitstatus) && stderr.empty?
  warnings = Array.new(rows.size) { Set.new }
  stdout.each_line do |line|
    diagnostic = JSON.parse(line)
    next unless diagnostic.fetch('code') == 'P07001'
    index = Integer(File.basename(diagnostic.fetch('path'), '.txt'), 10)
    first, last = diagnostic.fetch('range')
    observed = rows.fetch(index).fetch('text').byteslice(first...last)
    replacement = diagnostic.fetch('message').match(/訂正候補「(.*)」\z/)&.captures&.first
    abort 'Missing correction in P07001' unless replacement
    warnings.fetch(index) << edit(observed, replacement, first)
  end
  warnings
end

def pattern_table(rules_path, counts_path)
  counts = File.foreach(counts_path).to_h do |line|
    key, count = line.chomp.split("\t")
    [key, Integer(count)]
  end
  rules = Hash.new { |h, k| h[k] = [] }
  File.foreach(rules_path) do |line|
    prefix, original, replacement, suffix, support = line.chomp.split("\t", -1)
    positive = Integer(support)
    next if positive < 2

    source = prefix + original + suffix
    target = prefix + replacement + suffix
    score = Math.log((positive + 0.25) / (counts.fetch(source, 0) + 8.0)) +
            0.12 * (prefix.length + suffix.length) + 0.20 * Math.log1p(counts.fetch(target, 0))
    rules[source] << [prefix.bytesize, original.bytesize, replacement, score]
  end
  [rules, rules.keys.map(&:length).uniq.sort]
end

def rank_patterns(text, rules, sizes)
  chars = text.chars
  offsets = [0]
  chars.each { |char| offsets << offsets.last + char.bytesize }
  candidates = {}
  chars.each_index do |position|
    sizes.each do |width|
      break if width > chars.size - position
      source = chars[position, width].join
      rules.fetch(source, []).each do |prefix, length, replacement, score|
        first = offsets[position] + prefix
        delta = [first, first + length, replacement]
        candidates[delta] = [candidates.fetch(delta, -Float::INFINITY), score].max
      end
    end
  end
  candidates
end

def overlap?(a, b)
  a[0] < [b[0] + 1, b[1]].max && b[0] < [a[0] + 1, a[1]].max
end

PATTERN_THRESHOLD = 0.6953804436762084
FALLBACK_THRESHOLD = 2.838670288619827

def summarize(cases)
  totals = {edits: 0, corrected_texts: 0, candidate_covered: nil, correct: 0,
            warnings: 0, warnings_on_corrected: 0, corrected_flagged: 0}
  cases.each do |gold, ranked, found|
    totals[:edits] += gold.size
    if ranked
      totals[:candidate_covered] ||= 0
      totals[:candidate_covered] += gold.count { |delta| ranked.key?(delta) }
    end
    totals[:correct] += (gold & found).size
    totals[:warnings] += found.size
    next unless gold.empty?

    totals[:corrected_texts] += 1
    totals[:warnings_on_corrected] += found.size
    totals[:corrected_flagged] += 1 unless found.empty?
  end
  totals
end

panini, model, rules_path, counts_path, holdout = ARGV
verify_sha256(model, '2febf1fb3c3df233116c237704c4b551d6f73ab947299b82925ddb84d87bea17')
verify_sha256(rules_path, '2b43399fbda52d70dc9677c2414d66b711342f9af38ff47d8db7003c347b0b44')
verify_sha256(counts_path, '1a949bd125a0fe6558cf05e983ecd7a9289e7c7b0201db3757e35531e3fd9a86')
rows = File.foreach(holdout).map { |line| JSON.parse(line) }
abort 'No evaluation rows' if rows.empty?
native = Dir.mktmpdir('panini-external-eval') do |directory|
  native_warnings(rows, File.expand_path(panini), File.expand_path(model), directory)
end
rules, sizes = pattern_table(rules_path, counts_path)
cases_by_method = {native: [], context_frequency: [], native_with_fallback: []}
rows.each_with_index do |row, index|
  gold = row.fetch('corrections').map { |change| change.values_at('start', 'end', 'replacement') }.to_set
  ranked = rank_patterns(row.fetch('text'), rules, sizes)
  base = native.fetch(index)
  pattern = ranked.select { |_, score| score >= PATTERN_THRESHOLD }.keys.to_set
  fallback = ranked.select do |delta, score|
    score >= FALLBACK_THRESHOLD && base.none? { |original| overlap?(original, delta) }
  end.keys
  cases_by_method[:native] << [gold, nil, base]
  cases_by_method[:context_frequency] << [gold, ranked, pattern]
  cases_by_method[:native_with_fallback] << [gold, ranked, base | fallback]
end

cases_by_method.each do |method, cases|
  puts JSON.generate(method: method, source: 'all', **summarize(cases))
  rows.map { |row| row.fetch('repository') }.uniq.sort.each do |repo|
    restricted = cases.zip(rows).filter_map { |data, row| data if row.fetch('repository') == repo }
    puts JSON.generate(method: method, source: repo, **summarize(restricted))
  end
end
