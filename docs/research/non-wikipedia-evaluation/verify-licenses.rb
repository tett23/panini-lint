require_relative 'common'
require 'fileutils'
require 'open3'
require 'tempfile'

cache = ARGV.fetch(0)
FileUtils.mkdir_p(cache)
manifest = File.join(__dir__, 'cases.ndjson')
rows = File.foreach(manifest).map { |line| JSON.parse(line) }
sources = rows.map { |row| row.values_at('license_url', 'license_sha256') }.uniq
sources.each do |url, sha|
  unless url.match?(%r{\Ahttps://raw\.githubusercontent\.com/[\w.-]+/[\w.-]+/[0-9a-f]{40}/LICENSE(?:-MIT|\.txt|\.md)?\z}) &&
         sha.match?(/\A[0-9a-f]{64}\z/)
    abort "Invalid license reference: #{url}"
  end
  cached = File.join(cache, sha)
  if File.file?(cached)
    verify_sha256(cached, sha)
    next
  end

  Tempfile.create('license-', cache) do |file|
    _, error, status = Open3.capture3('curl', '--fail', '--silent', '--show-error',
                                    '--max-time', '20', '--output', file.path, url)
    abort error unless status.success?
    verify_sha256(file.path, sha)
    FileUtils.cp(file.path, cached)
  end
end
puts JSON.generate(verified_license_references: sources.size, cases: rows.size)
