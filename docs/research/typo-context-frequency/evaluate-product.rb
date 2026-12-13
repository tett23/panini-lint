require_relative 'base'
require 'open3'
require 'tmpdir'

def lint(panini, model, group, rows, directory)
  inputs = rows.each_with_index.map do |row, index|
    path = File.join(directory, "#{group}-#{index}.txt")
    File.write(path, row.fetch('text')) unless File.exist?(path)
    path
  end
  exact_edits = rows.map do |row|
    row.fetch('corrections').map { |item| item.values_at('start', 'end', 'replacement') }.to_set
  end
  expected = exact_edits.zip(rows).map do |edits, row|
    edits.map do |first, last, replacement|
      edit(row.fetch('text').byteslice(first...last), replacement, first)
    end.to_set
  end
  out, err, status = Open3.capture3(panini, 'lint', '--lang', 'ja', '--json', '--typo-model', model, *inputs)
  raise "lint #{status.exitstatus}: #{err.lines.first(5).join}" unless err.empty? && [0, 1].include?(status.exitstatus)
  observed = Array.new(rows.size) { Set.new }
  raw_observed = Array.new(rows.size) { Set.new }
  out.each_line do |line|
    row = JSON.parse(line)
    next unless row.fetch('code') == 'P07001'
    index = File.basename(row.fetch('path'), '.txt').split('-').last.to_i
    start, finish = row.fetch('range')
    replacement = row.fetch('message').match(/訂正候補「(.*)」\z/m).captures.first
    raw_observed.fetch(index).add([start, finish, replacement])
    source = rows.fetch(index).fetch('text').byteslice(start...finish)
    observed.fetch(index).add(edit(source, replacement, start))
  end

  {
    correct: expected.zip(observed).sum { |gold, findings| (gold & findings).size },
    warnings: observed.sum(&:size),
    clean_warnings: expected.zip(observed).sum { |gold, findings| gold.empty? ? findings.size : 0 },
    truth: expected.sum(&:size),
    exact_range_matches: exact_edits.zip(raw_observed).sum { |gold, findings| (gold & findings).size }
  }
end

panini, model, action, *paths = ARGV
unless %w[calibrate evaluate].include?(action) && !paths.empty?
  abort 'Usage: ruby evaluate-product.rb PANINI MODEL calibrate DEV.ndjson | evaluate GOLD.ndjson...'
end
sets = paths.to_h do |path|
  group = File.basename(path).split('.').first.gsub('-', '_')
  [group, File.foreach(path).map { |line| JSON.parse(line) }]
end
Dir.mktmpdir('panini-adr4-lint') do |dir|
  if action == 'calibrate'
    header, body = File.binread(model).split("\n", 2)
    header_fields = header.split("\t")
    abort 'calibrate requires v2 and one development file named dev.ndjson' unless
      header_fields.take(2) == ['PANINI-TYPO', '2'] && sets.keys == ['dev']
    max_score = body.each_line.filter_map { |line| line.split("\t").last.to_i if line.start_with?("rule\t") }.max.to_i
    max_margin = (max_score + 1).clamp(1, 2_147_483_647)
    threshold_model = File.join(dir, 'threshold.model')
    cache = Hash.new do |results, margin|
      header_fields[-1] = margin.to_s
      File.binwrite(threshold_model, header_fields.join("\t") + "\n" + body)
      results[margin] = lint(panini, threshold_model, 'dev', sets.fetch('dev'), dir)
      warn JSON.generate(margin: margin, **results[margin])
      results[margin]
    end
    # As the margin rises, both true positives and clean warnings can only decrease.
    first = (1..max_margin).bsearch { |margin| cache[margin][:clean_warnings] <= 25 }
    abort 'No positive margin meets the development cap' unless first
    best_correct = cache[first][:correct]
    after_best = (first..(max_margin + 1)).bsearch { |margin| margin > max_margin || cache[margin][:correct] < best_correct }
    best_clean = cache[after_best - 1][:clean_warnings]
    selected = (first...after_best).bsearch { |margin| cache[margin][:clean_warnings] <= best_clean }
    puts JSON.generate(selected: selected, development: cache[selected])
  else
    sets.each do |group, rows|
      counts = lint(panini, model, group, rows, dir)
      correct, warnings, truth = counts.values_at(:correct, :warnings, :truth)
      puts JSON.generate(group: group, **counts, precision: warnings.zero? ? nil : correct.fdiv(warnings), recall: correct.fdiv(truth))
    end
  end
end
