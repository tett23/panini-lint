use std::collections::{HashMap, HashSet};
use std::env;
use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Write};

fn main() -> io::Result<()> {
    let paths: Vec<_> = env::args().skip(1).collect();
    let rules = BufReader::new(File::open(&paths[0])?);
    let mut counters: HashMap<Vec<char>, usize> = HashMap::new();
    let mut sizes = HashSet::new();
    for line in rules.lines() {
        let line = line?;
        let fields: Vec<_> = line.split('\t').collect();
        for value in [fields[1], fields[2]] {
            let key: Vec<_> = fields[0]
                .chars()
                .chain(value.chars())
                .chain(fields[3].chars())
                .collect();
            sizes.insert(key.len());
            counters.entry(key).or_default();
        }
    }
    let corpus = BufReader::new(File::open(&paths[1])?);
    for line in corpus.lines() {
        let chars: Vec<_> = line?.chars().collect();
        for size in &sizes {
            for window in chars.windows(*size) {
                if let Some(count) = counters.get_mut(window) {
                    *count += 1;
                }
            }
        }
    }
    let mut rows: Vec<_> = counters.into_iter().collect();
    rows.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    let mut out = BufWriter::new(io::stdout().lock());
    for (key, count) in rows {
        if count > 0 {
            writeln!(out, "{}\t{}", key.into_iter().collect::<String>(), count)?;
        }
    }
    out.flush()
}
