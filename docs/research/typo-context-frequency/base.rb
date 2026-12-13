require 'json'
require 'set'
require 'zlib'

KANJI = /\p{Han}/
WORD = /\A[\p{Han}\p{Hiragana}\p{Katakana}ー]{1,8}\z/
KANA = /\A[\p{Hiragana}\p{Katakana}ー]+\z/
def kana(s)
  s.tr("ァ-ヶ", "ぁ-ゖ")
end

def read_lexicon(path)
  groups = Hash.new { |h,k| h[k] = Set.new }
  Zlib::GzipReader.open(path) do |reader|
    reader.each_line do |raw|
      line = raw.force_encoding('EUC-JP').encode('UTF-8', invalid: :replace, undef: :replace)
      entry = line.match(/\A([^ \[]+) \[([^\]]+)\] /)
      next unless entry
      surface, reading = entry.captures
      next unless surface.match?(WORD) && surface.match?(KANJI) && reading.match?(KANA)
      groups[kana(reading)] << surface
    end
  end
  neighbors = Hash.new { |h,k| h[k] = Set.new }
  groups.each_value do |surfaces|
    next if surfaces.size < 2
    surfaces.each { |surface| neighbors[surface].merge(surfaces) }
  end
  neighbors.each { |surface, others| others.delete(surface) }
  neighbors
end

class Context
  def initialize
    @unigrams = Hash.new(0)
    @forward = Hash.new(0)
    @reverse = Hash.new(0)
    @word_counts = Hash.new(0)
    @total = 0
  end

  def add(text, wanted, maximum)
    text.split(/(?<=[。！？\n])/).each do |sentence|
      symbols = sentence.chars
      symbols.each { |symbol| @unigrams[symbol] += 1 }
      @total += symbols.size
      count_ngrams(@forward, symbols)
      count_ngrams(@reverse, symbols.reverse)
      (1..maximum).each do |width|
        symbols.each_cons(width) do |slice|
          candidate = slice.join
          @word_counts[candidate] += 1 if wanted.include?(candidate)
        end
      end
    end
  end

  def count_ngrams(table, symbols)
    [2, 3].each do |width|
      symbols.each_cons(width) { |slice| table[slice.join] += 1 }
    end
  end

  def count(word)
    @word_counts[word]
  end

  def score(left, word, right)
    replacement = word.chars
    forward = directional(@forward, left, replacement, right)
    backward = directional(@reverse, right.reverse, replacement.reverse, left.reverse)
    (forward + backward) / 2.0
  end

  def directional(table, left, replacement, right)
    phrase = left + replacement + right
    position = left.size
    total = (position...phrase.size).sum do |i|
      character = phrase[i]
      prob = (@unigrams[character] + 0.05) / (@total + 0.05 * (@unigrams.size + 1))
      if i >= 1
        prev = phrase[i - 1]
        prob = (table[prev + character] + 4 * prob) / (@unigrams[prev] + 4.0)
      end
      if i >= 2
        pair = phrase[i - 2, 2].join
        prob = (table[pair + character] + 4 * prob) / (table[pair] + 4.0)
      end
      Math.log(prob)
    end
    total / (replacement.size + right.size)
  end
end

def edit(old, new, offset)
  a,b = [old,new].map(&:chars)
  length = [a.length,b.length].min
  left = 0
  left += 1 while left < length && a[left] == b[left]
  right = 0
  right += 1 while right < length - left && a[-right - 1] == b[-right - 1]
  [offset + a.take(left).join.bytesize, offset + a.take(a.size-right).join.bytesize, b[left...(b.size-right)].join]
end
