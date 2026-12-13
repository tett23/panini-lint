require 'digest'
require 'json'
require 'set'

def verify_sha256(path, expected)
  actual = Digest::SHA256.file(path).hexdigest
  abort "SHA-256 mismatch: #{path}" unless actual == expected
end

def edit(before, after, offset = 0)
  a = before.chars
  b = after.chars
  comparable = [a.length, b.length].min
  left = 0
  left += 1 while left < comparable && a[left] == b[left]
  right = 0
  right += 1 while right < comparable - left && a[-right - 1] == b[-right - 1]
  [offset + a.take(left).join.bytesize,
   offset + a.take(a.length - right).join.bytesize,
   b[left...(b.length - right)].join]
end
