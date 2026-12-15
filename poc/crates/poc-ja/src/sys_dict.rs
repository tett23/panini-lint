use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use poc_core::hash::{Sha256, hex_digest};
use poc_core::ir::PosCategory;

const MAGIC_V3: &[u8; 8] = b"PANDAT03";
const MAGIC_V4: &[u8; 8] = b"PANDAT04";
const HEADER_LEN: usize = 72;
const NODE_LEN: usize = 12;
const ENTRY_LEN_V3: usize = 16;
/// `PANDAT04` appends the normalized form and the reading (offset `u32`, length `u16` each).
const ENTRY_LEN_V4: usize = 28;

/// Binary layout of a compiled system dictionary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DictFormat {
    Pandat03,
    Pandat04,
}

impl DictFormat {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pandat03 => "PANDAT03",
            Self::Pandat04 => "PANDAT04",
        }
    }

    const fn magic(self) -> &'static [u8; 8] {
        match self {
            Self::Pandat03 => MAGIC_V3,
            Self::Pandat04 => MAGIC_V4,
        }
    }

    const fn entry_len(self) -> usize {
        match self {
            Self::Pandat03 => ENTRY_LEN_V3,
            Self::Pandat04 => ENTRY_LEN_V4,
        }
    }
}

/// Entry match returned from a compiled `PANDAT03` Double-Array Trie system dictionary.
#[derive(Debug, Clone)]
pub struct SysDictHit<'a> {
    pub entry_id: u32,
    pub surface: &'a str,
    pub lemma: &'a str,
    pub pos: PosCategory,
    pub pos_detail: &'a str,
    pub conj_form: &'a str,
    pub score_milli: i32,
    pub left_cls: u16,
    pub right_cls: u16,
}

/// Zero-copy `#![no_std]` reader over a `PANDAT03` or `PANDAT04` Double-Array Trie system dictionary.
#[derive(Debug, Clone)]
pub struct CompiledSystemDict {
    bytes: Vec<u8>,
    format: DictFormat,
    node_count: u32,
    entry_count: u32,
    entries_offset: usize,
    pos_table_offset: usize,
    string_pool_offset: usize,
    matrix_offset: usize,
    matrix_dim: usize,
    default_noun_cls: u16,
    max_surface_bytes: usize,
    dict_hash: String,
}

impl PartialEq for CompiledSystemDict {
    fn eq(&self, other: &Self) -> bool {
        self.dict_hash == other.dict_hash
    }
}

impl Eq for CompiledSystemDict {}

impl CompiledSystemDict {
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, &'static str> {
        let format = match bytes.get(0..8) {
            _ if bytes.len() < HEADER_LEN => return Err("invalid PANDAT03 header"),
            Some(magic) if magic == MAGIC_V3 => DictFormat::Pandat03,
            Some(magic) if magic == MAGIC_V4 => DictFormat::Pandat04,
            _ => return Err("invalid PANDAT03 header"),
        };
        let node_count = read_u32(&bytes, 8);
        let entry_count = read_u32(&bytes, 12);
        let entries_offset = read_u32(&bytes, 16) as usize;
        let pos_table_offset = read_u32(&bytes, 20) as usize;
        let string_pool_offset = read_u32(&bytes, 24) as usize;
        let max_surface_bytes = read_u32(&bytes, 28) as usize;
        let matrix_offset = read_u32(&bytes, 64) as usize;
        let matrix_dim = read_u16(&bytes, 68) as usize;
        let default_noun_cls = read_u16(&bytes, 70);

        let nodes_end = HEADER_LEN + (node_count as usize) * NODE_LEN;
        let entries_end = entries_offset + (entry_count as usize) * format.entry_len();
        let matrix_bytes = matrix_dim.saturating_mul(matrix_dim).saturating_mul(2);
        if nodes_end > entries_offset
            || entries_end > pos_table_offset
            || pos_table_offset > string_pool_offset
            || string_pool_offset > matrix_offset
            || matrix_offset + matrix_bytes > bytes.len()
        {
            return Err("corrupt PANDAT03 section offsets");
        }

        // O(1) header-embedded SHA-256 digest of dictionary payload (`bytes[HEADER_LEN..]`).
        let mut digest = [0u8; 32];
        digest.copy_from_slice(&bytes[32..64]);
        let dict_hash = hex_digest(&digest);

        Ok(Self {
            bytes,
            format,
            node_count,
            entry_count,
            entries_offset,
            pos_table_offset,
            string_pool_offset,
            matrix_offset,
            matrix_dim,
            default_noun_cls,
            max_surface_bytes: max_surface_bytes.max(1),
            dict_hash,
        })
    }

    #[inline]
    pub fn has_connection_matrix(&self) -> bool {
        self.matrix_dim > 0
    }

    #[inline]
    pub fn default_noun_cls(&self) -> u16 {
        self.default_noun_cls
    }

    /// Return signed transition bonus in milli-units (`-matrix[prev_right][curr_left]`).
    #[inline]
    pub fn connection_score_milli(&self, prev_right_cls: u16, curr_left_cls: u16) -> i32 {
        if self.matrix_dim == 0 {
            return 0;
        }
        let l = prev_right_cls as usize;
        let r = curr_left_cls as usize;
        if l >= self.matrix_dim || r >= self.matrix_dim {
            return 0;
        }
        let off = self.matrix_offset + (l * self.matrix_dim + r) * 2;
        -(read_i16(&self.bytes, off) as i32)
    }

    /// Explicitly verify the entire dictionary payload against the header SHA-256 digest.
    pub fn verify_checksum(&self) -> bool {
        if self.bytes.len() < HEADER_LEN {
            return false;
        }
        let mut h = Sha256::new();
        h.update(&self.bytes[HEADER_LEN..]);
        let computed = h.finalize();
        computed == self.bytes[32..64]
    }

    pub fn entry_count(&self) -> u32 {
        self.entry_count
    }

    pub fn node_count(&self) -> u32 {
        self.node_count
    }

    pub fn dict_hash(&self) -> &str {
        &self.dict_hash
    }

    pub fn format(&self) -> DictFormat {
        self.format
    }

    /// Normalized form and reading of the entry with `entry_id` (`None` in `PANDAT03`).
    pub fn norm_reading<'a>(
        &'a self,
        entry_id: u32,
        surface: &'a str,
    ) -> (Option<&'a str>, Option<&'a str>) {
        if self.format != DictFormat::Pandat04 || entry_id == 0 {
            return (None, None);
        }
        let base = self.entries_offset + (entry_id as usize - 1) * ENTRY_LEN_V4;
        if base + ENTRY_LEN_V4 > self.pos_table_offset {
            return (None, None);
        }
        let field = |at: usize| {
            let off = read_u32(&self.bytes, base + at) as usize;
            let len = read_u16(&self.bytes, base + at + 4) as usize;
            (off, len)
        };
        let (norm_off, norm_len) = field(16);
        let (reading_off, reading_len) = field(22);
        let norm = if norm_len == 0 {
            Some(surface)
        } else {
            self.pool_str(norm_off, norm_len)
        };
        let reading = (reading_len > 0)
            .then(|| self.pool_str(reading_off, reading_len))
            .flatten();
        (norm, reading)
    }

    /// Return all dictionary entries that match prefixes of `rest` in a single `O(L)` Double-Array Trie walk.
    #[inline]
    pub fn lookup_prefixes<'a>(&'a self, rest: &'a str, out: &mut Vec<SysDictHit<'a>>) {
        out.clear();
        let bytes = rest.as_bytes();
        let limit = bytes.len().min(self.max_surface_bytes);
        if self.node_count == 0 || limit == 0 {
            return;
        }

        let mut state = 0u32;
        for (depth, &byte) in bytes[..limit].iter().enumerate() {
            let base = self.node_base(state);
            if base == 0 {
                break;
            }
            let child = base + (byte as u32);
            if child >= self.node_count || self.node_check(child) != state {
                break;
            }
            state = child;
            let val = self.node_val(state);
            if val != 0 {
                let surface = &rest[..depth + 1];
                let start = (val >> 8) as usize;
                let count = (val & 0xFF) as usize;
                for idx in start..start + count {
                    if let Some(hit) = self.decode_entry(idx, surface) {
                        out.push(hit);
                    }
                }
            }
        }
    }

    #[inline(always)]
    fn node_base(&self, state: u32) -> u32 {
        let off = HEADER_LEN + (state as usize) * NODE_LEN;
        read_u32(&self.bytes, off)
    }

    #[inline(always)]
    fn node_check(&self, state: u32) -> u32 {
        let off = HEADER_LEN + (state as usize) * NODE_LEN + 4;
        read_u32(&self.bytes, off)
    }

    #[inline(always)]
    fn node_val(&self, state: u32) -> u32 {
        let off = HEADER_LEN + (state as usize) * NODE_LEN + 8;
        read_u32(&self.bytes, off)
    }

    fn pool_str(&self, off: usize, len: usize) -> Option<&str> {
        let start = self.string_pool_offset + off;
        let end = start.checked_add(len)?;
        if end > self.matrix_offset {
            return None;
        }
        core::str::from_utf8(&self.bytes[start..end]).ok()
    }

    fn pos_table_str(&self, id: u16) -> &str {
        if self.pos_table_offset + 2 > self.string_pool_offset {
            return "*";
        }
        let count = read_u16(&self.bytes, self.pos_table_offset) as usize;
        let idx = id as usize;
        if idx >= count {
            return "*";
        }
        let slot = self.pos_table_offset + 2 + idx * 6;
        if slot + 6 > self.string_pool_offset {
            return "*";
        }
        let off = read_u32(&self.bytes, slot) as usize;
        let len = read_u16(&self.bytes, slot + 4) as usize;
        self.pool_str(off, len).unwrap_or("*")
    }

    #[inline]
    fn decode_entry<'a>(&'a self, idx: usize, surface: &'a str) -> Option<SysDictHit<'a>> {
        let entry_len = self.format.entry_len();
        let base = self.entries_offset + idx * entry_len;
        if base + entry_len > self.pos_table_offset {
            return None;
        }
        let lemma_off = read_u32(&self.bytes, base) as usize;
        let lemma_len_pos = read_u16(&self.bytes, base + 4);
        let lemma_len = (lemma_len_pos & 0x0FFF) as usize;
        let pos_byte = (lemma_len_pos >> 12) as u8;
        let pos_detail_id = read_u16(&self.bytes, base + 6);
        let conj_form_id = read_u16(&self.bytes, base + 8);
        let cost = read_i16(&self.bytes, base + 10);
        let left_cls = read_u16(&self.bytes, base + 12);
        let right_cls = read_u16(&self.bytes, base + 14);

        let lemma = if lemma_len == 0 {
            surface
        } else {
            self.pool_str(lemma_off, lemma_len).unwrap_or(surface)
        };
        let pos = pos_from_u8(pos_byte);
        let pos_detail = self.pos_table_str(pos_detail_id);
        let conj_form = self.pos_table_str(conj_form_id);

        Some(SysDictHit {
            entry_id: idx as u32 + 1,
            surface,
            lemma,
            pos,
            pos_detail,
            conj_form,
            score_milli: -(cost as i32),
            left_cls,
            right_cls,
        })
    }
}

struct PendingEntry {
    lemma: String,
    norm: String,
    reading: String,
    pos: PosCategory,
    pos_detail: String,
    conj_form: String,
    cost: i16,
    left_cls: u16,
    right_cls: u16,
    is_special: bool,
}

/// Compile a SudachiDict CSV lexicon (e.g. `small_lex.csv`) into a `PANDAT03` Double-Array Trie binary.
pub fn compile_sudachi_csv(csv: &str) -> Result<Vec<u8>, String> {
    compile_sudachi_csv_with_matrix(csv, None)
}

/// Compile a SudachiDict CSV lexicon into the older `PANDAT03` format (no normalized forms or readings).
pub fn compile_sudachi_csv_pandat03(csv: &str) -> Result<Vec<u8>, String> {
    compile(csv, None, DictFormat::Pandat03)
}

/// Compile SudachiDict CSV lexicon(s) with an optional `matrix.def` connection-cost table into `PANDAT04`.
pub fn compile_sudachi_csv_with_matrix(
    csv: &str,
    matrix_def: Option<&str>,
) -> Result<Vec<u8>, String> {
    compile(csv, matrix_def, DictFormat::Pandat04)
}

/// The first column of each CSV line, indexed from 0 like SudachiDict's numeric dictionary forms.
fn line_surfaces(csv: &str) -> Vec<String> {
    csv.lines()
        .map(|line| {
            let line = line.strip_suffix('\r').unwrap_or(line);
            if line.starts_with('"') {
                parse_csv_row(line).into_iter().next().unwrap_or_default()
            } else {
                line.split(',').next().unwrap_or("").to_string()
            }
        })
        .collect()
}

/// CSV line indices of verbs whose base form fuses the potential `れる` into an ichidan
/// verb (ADR 0007): the base form `L` ends in `れる`, and a terminal row of `B` (`L` with
/// `れる` replaced by `る`) of an ichidan conjugation type gives `L`'s reading when its final
/// `ル` becomes `レル`, with the same normalized form.
fn fused_potential_lines(csv: &str) -> BTreeSet<usize> {
    let verbs: BTreeMap<usize, Vec<String>> = csv
        .lines()
        .enumerate()
        .filter(|(_, line)| line.contains(",動詞,"))
        .map(|(index, line)| {
            (
                index,
                parse_csv_row(line.strip_suffix('\r').unwrap_or(line)),
            )
        })
        .filter(|(_, cols)| cols.len() >= 13 && cols[5] == "動詞")
        .collect();
    let mut terminal: BTreeMap<&str, Vec<&Vec<String>>> = BTreeMap::new();
    for cols in verbs.values().filter(|cols| cols[10].contains("終止")) {
        terminal.entry(cols[0].as_str()).or_default().push(cols);
    }
    let reading = |cols: &Vec<String>| first_field(&cols[11]).map(str::to_string);
    let norm = |cols: &Vec<String>| first_field(&cols[12]).unwrap_or(&cols[0]).to_string();
    // The row of the base form: a numeric dictionary form names its line, `*` the row itself.
    let base_rows = |index: usize, cols: &Vec<String>| -> Vec<&Vec<String>> {
        match cols.get(13).map(|raw| raw.trim()) {
            Some(raw) if !raw.is_empty() && raw.bytes().all(|b| b.is_ascii_digit()) => raw
                .parse::<usize>()
                .ok()
                .and_then(|line| verbs.get(&line))
                .into_iter()
                .collect(),
            None | Some("" | "*") => verbs.get(&index).into_iter().collect(),
            Some(raw) => first_field(raw)
                .and_then(|form| terminal.get(form))
                .cloned()
                .unwrap_or_default(),
        }
    };
    let fused = |base: &Vec<String>| {
        let Some(stem) = base[0].strip_suffix("れる").filter(|stem| !stem.is_empty()) else {
            return false;
        };
        let Some(fused_reading) = reading(base) else {
            return false;
        };
        terminal
            .get(format!("{stem}る").as_str())
            .into_iter()
            .flatten()
            .filter(|original| {
                original[9].starts_with("上一段") || original[9].starts_with("下一段")
            })
            .any(|original| {
                reading(original)
                    .and_then(|r| r.strip_suffix('ル').map(|r| format!("{r}レル")))
                    .is_some_and(|r| r == fused_reading)
                    && norm(original) == norm(base)
            })
    };
    verbs
        .iter()
        .filter(|(index, cols)| base_rows(**index, cols).into_iter().any(|base| fused(base)))
        .map(|(index, _)| *index)
        .collect()
}

fn compile(csv: &str, matrix_def: Option<&str>, format: DictFormat) -> Result<Vec<u8>, String> {
    let surfaces_by_line = line_surfaces(csv);
    let fused_lines = if format == DictFormat::Pandat04 {
        fused_potential_lines(csv)
    } else {
        BTreeSet::new()
    };
    let mut per_surface: BTreeMap<String, Vec<PendingEntry>> = BTreeMap::new();
    let mut sig_to_cls: BTreeMap<String, u16> = BTreeMap::new();
    let mut raw_to_cls: BTreeMap<u16, u16> = BTreeMap::new();
    raw_to_cls.insert(0, 0);
    let mut next_cls: u16 = 1;
    let mut default_noun_cls: u16 = 0;

    for (line_idx, raw_line) in csv.lines().enumerate() {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if line.is_empty() {
            continue;
        }
        if (line_idx == 0 && line.starts_with("IndexForm,"))
            || line.starts_with("IndexForm,LeftId,")
        {
            continue;
        }
        let cols = parse_csv_row(line);
        if cols.len() < 11 {
            continue;
        }
        let surface = &cols[0];
        if surface.is_empty() {
            continue;
        }
        let Ok(left_id_i32) = cols[1].parse::<i32>() else {
            continue;
        };
        let Ok(right_id_i32) = cols[2].parse::<i32>() else {
            continue;
        };
        if left_id_i32 < 0 || right_id_i32 < 0 {
            continue;
        }
        let Ok(cost_i32) = cols[3].parse::<i32>() else {
            continue;
        };
        let cost = cost_i32.clamp(i16::MIN as i32, i16::MAX as i32) as i16;

        let pos1 = cols[5].as_str();
        let pos2 = cols[6].as_str();
        let pos3 = cols[7].as_str();
        let pos4 = cols[8].as_str();
        let conj_type = cols[9].as_str();
        let conj_form_raw = cols[10].as_str();
        let norm_raw = cols.get(12).map(|s| s.as_str()).unwrap_or("");
        let dict_raw = cols.get(13).map(|s| s.as_str()).unwrap_or("");

        let (left_cls, right_cls) = if matrix_def.is_some() {
            let sig = format!(
                "{}\t{}\t{}\t{}\t{}\t{}",
                pos1, pos2, pos3, pos4, conj_type, conj_form_raw
            );
            let cls = *sig_to_cls.entry(sig).or_insert_with(|| {
                let c = next_cls;
                next_cls = next_cls.saturating_add(1);
                c
            });
            if default_noun_cls == 0
                && pos1 == "名詞"
                && pos2 == "普通名詞"
                && pos3 == "一般"
                && pos4 == "*"
            {
                default_noun_cls = cls;
            }
            let lid = left_id_i32 as u16;
            let rid = right_id_i32 as u16;
            let lc = *raw_to_cls.entry(lid).or_insert(cls);
            let rc = *raw_to_cls.entry(rid).or_insert(cls);
            (lc, rc)
        } else {
            (0, 0)
        };

        let (pos_cat, mut pos_detail) = map_sudachi_pos(surface, pos1, pos2, pos3);
        let is_ranuki = matches!(surface.as_str(), "見れる" | "食べれる")
            || (pos1 == "動詞"
                && pos2 == "非自立可能"
                && conj_type.contains("下一段")
                && norm_raw.contains("上一段"))
            || fused_lines.contains(&line_idx);
        let is_saire = surface == "書かさ";
        if is_ranuki && !pos_detail.contains("ら抜き") {
            pos_detail.push_str("-ら抜き候補");
        }
        if is_saire && !pos_detail.contains("さ入れ") {
            pos_detail.push_str("-さ入れ候補");
        }

        let lemma = extract_lemma(surface, dict_raw, norm_raw, &surfaces_by_line);
        let norm = first_field(norm_raw).unwrap_or(surface).to_string();
        let reading = first_field(cols[11].as_str()).unwrap_or("").to_string();
        let conj_form = if conj_form_raw.is_empty() || conj_form_raw == "*" {
            "*".to_string()
        } else {
            conj_form_raw.to_string()
        };

        let bucket = per_surface.entry(surface.clone()).or_default();
        if let Some(existing) = bucket.iter_mut().find(|e| {
            e.pos == pos_cat
                && e.pos_detail == pos_detail
                && e.conj_form == conj_form
                && e.left_cls == left_cls
                && e.right_cls == right_cls
        }) {
            if cost < existing.cost {
                existing.cost = cost;
                existing.lemma = lemma;
                existing.norm = norm;
                existing.reading = reading;
                existing.is_special |= is_ranuki || is_saire;
            }
        } else {
            bucket.push(PendingEntry {
                lemma,
                norm,
                reading,
                pos: pos_cat,
                pos_detail,
                conj_form,
                cost,
                left_cls,
                right_cls,
                is_special: is_ranuki || is_saire,
            });
        }
    }

    if per_surface.is_empty() {
        return Err("Sudachi CSV に有効な辞書エントリが見つかりませんでした".to_string());
    }

    // Prune rare homograph noise and assign contiguous `(start << 8) | count` slices in `entries`.
    let mut flat_entries: Vec<(String, PendingEntry)> = Vec::with_capacity(per_surface.len());
    let mut keys: Vec<(String, u32)> = Vec::with_capacity(per_surface.len());
    let mut max_surface_bytes = 0usize;

    for (surf, mut list) in per_surface {
        max_surface_bytes = max_surface_bytes.max(surf.len());
        list.sort_by_key(|e| (e.cost, pos_to_u8(e.pos)));
        let min_cost = list[0].cost as i32;
        let start = flat_entries.len();
        let mut kept = 0usize;
        for entry in list {
            let within_band = (entry.cost as i32) <= min_cost + 6000;
            if (entry.is_special || (kept < 8 && (kept == 0 || within_band))) && kept < 255 {
                flat_entries.push((surf.clone(), entry));
                kept += 1;
            }
        }
        if kept > 0 {
            let val_span = ((start as u32) << 8) | (kept as u32);
            keys.push((surf, val_span));
        }
    }

    // Build Double-Array Trie over sorted unique UTF-8 keys.
    let dat = build_double_array_trie(&keys);

    // Encode entries + string pool (`lemma != surface` and deduplicated POS strings).
    let mut string_pool = Vec::<u8>::new();
    let mut str_intern: BTreeMap<String, (u32, u16)> = BTreeMap::new();
    let mut pos_table: Vec<(u32, u16)> = Vec::new();
    let mut pos_intern: BTreeMap<String, u16> = BTreeMap::new();

    let mut intern_str = |s: &str| -> (u32, u16) {
        if let Some(&loc) = str_intern.get(s) {
            return loc;
        }
        let off = string_pool.len() as u32;
        let len = s.len().min(4095) as u16;
        string_pool.extend_from_slice(&s.as_bytes()[..len as usize]);
        str_intern.insert(s.to_string(), (off, len));
        (off, len)
    };

    let mut intern_pos = |s: &str, pool_fn: &mut dyn FnMut(&str) -> (u32, u16)| -> u16 {
        if let Some(&id) = pos_intern.get(s) {
            return id;
        }
        let loc = pool_fn(s);
        let id = pos_table.len() as u16;
        pos_table.push(loc);
        pos_intern.insert(s.to_string(), id);
        id
    };

    let entry_count = flat_entries.len();
    let mut encoded_entries = Vec::with_capacity(entry_count * format.entry_len());
    for (surf, e) in &flat_entries {
        let (l_off, l_len) = if e.lemma == *surf {
            (0u32, 0u16)
        } else {
            intern_str(&e.lemma)
        };
        let pos_nibble = (pos_to_u8(e.pos) as u16) & 0x0F;
        let len_pos = (l_len & 0x0FFF) | (pos_nibble << 12);
        let pd_id = intern_pos(&e.pos_detail, &mut intern_str);
        let cf_id = intern_pos(&e.conj_form, &mut intern_str);

        push_u32(&mut encoded_entries, l_off);
        push_u16(&mut encoded_entries, len_pos);
        push_u16(&mut encoded_entries, pd_id);
        push_u16(&mut encoded_entries, cf_id);
        push_i16(&mut encoded_entries, e.cost);
        push_u16(&mut encoded_entries, e.left_cls);
        push_u16(&mut encoded_entries, e.right_cls);
        if format == DictFormat::Pandat04 {
            let (n_off, n_len) = if e.norm == *surf {
                (0u32, 0u16)
            } else {
                intern_str(&e.norm)
            };
            let (r_off, r_len) = if e.reading.is_empty() {
                (0u32, 0u16)
            } else {
                intern_str(&e.reading)
            };
            push_u32(&mut encoded_entries, n_off);
            push_u16(&mut encoded_entries, n_len);
            push_u32(&mut encoded_entries, r_off);
            push_u16(&mut encoded_entries, r_len);
        }
    }

    let pos_table_offset_pre = HEADER_LEN + dat.node_count * NODE_LEN + encoded_entries.len();
    let mut encoded_pos_table = Vec::with_capacity(2 + pos_table.len() * 6);
    push_u16(&mut encoded_pos_table, pos_table.len() as u16);
    for (off, len) in pos_table {
        push_u32(&mut encoded_pos_table, off);
        push_u16(&mut encoded_pos_table, len);
    }

    let entries_offset = HEADER_LEN + dat.node_count * NODE_LEN;
    let pos_table_offset = pos_table_offset_pre;
    let string_pool_offset = pos_table_offset + encoded_pos_table.len();
    let matrix_offset = string_pool_offset + string_pool.len();

    let (matrix_dim, encoded_matrix) = if let Some(mat_str) = matrix_def {
        let dim = next_cls as usize;
        let mat_bytes = compile_matrix_section(mat_str, dim, &raw_to_cls)?;
        (dim as u16, mat_bytes)
    } else {
        (0u16, Vec::new())
    };

    let mut out = Vec::with_capacity(matrix_offset + encoded_matrix.len());
    out.extend_from_slice(format.magic());
    push_u32(&mut out, dat.node_count as u32);
    push_u32(&mut out, entry_count as u32);
    push_u32(&mut out, entries_offset as u32);
    push_u32(&mut out, pos_table_offset as u32);
    push_u32(&mut out, string_pool_offset as u32);
    push_u32(&mut out, max_surface_bytes as u32);
    out.resize(HEADER_LEN, 0);
    out[64..68].copy_from_slice(&(matrix_offset as u32).to_le_bytes());
    out[68..70].copy_from_slice(&matrix_dim.to_le_bytes());
    out[70..72].copy_from_slice(&default_noun_cls.to_le_bytes());
    out.extend_from_slice(&dat.encoded_nodes);
    out.extend_from_slice(&encoded_entries);
    out.extend_from_slice(&encoded_pos_table);
    out.extend_from_slice(&string_pool);
    out.extend_from_slice(&encoded_matrix);

    let mut h = Sha256::new();
    h.update(&out[HEADER_LEN..]);
    let digest = h.finalize();
    out[32..64].copy_from_slice(&digest);

    Ok(out)
}

fn compile_matrix_section(
    matrix_def: &str,
    dim: usize,
    raw_to_cls: &BTreeMap<u16, u16>,
) -> Result<Vec<u8>, String> {
    let max_raw = raw_to_cls.keys().copied().max().unwrap_or(0) as usize;
    let mut rep_for_raw = vec![u16::MAX; max_raw + 1];
    let mut cls_assigned = vec![false; dim];
    for (&raw_id, &cls) in raw_to_cls {
        let c = cls as usize;
        if c < dim && !cls_assigned[c] {
            rep_for_raw[raw_id as usize] = cls;
            cls_assigned[c] = true;
        }
    }

    let mut flat = vec![0i16; dim * dim];
    let bytes = matrix_def.as_bytes();
    let len = bytes.len();
    let mut pos = 0usize;
    // Skip first line (`L R\n`)
    while pos < len && bytes[pos] != b'\n' {
        pos += 1;
    }
    if pos < len {
        pos += 1;
    }

    let skip_ws = |b: &[u8], mut p: usize| -> usize {
        while p < b.len() && (b[p] == b' ' || b[p] == b'\t' || b[p] == b'\r') {
            p += 1;
        }
        p
    };
    let read_uint = |b: &[u8], mut p: usize| -> Option<(usize, usize)> {
        if p >= b.len() || !b[p].is_ascii_digit() {
            return None;
        }
        let mut v = 0usize;
        while p < b.len() && b[p].is_ascii_digit() {
            v = v * 10 + (b[p] - b'0') as usize;
            p += 1;
        }
        Some((v, p))
    };
    let read_int = |b: &[u8], mut p: usize| -> Option<(i32, usize)> {
        if p >= b.len() {
            return None;
        }
        let neg = if b[p] == b'-' {
            p += 1;
            true
        } else {
            false
        };
        if p >= b.len() || !b[p].is_ascii_digit() {
            return None;
        }
        let mut v = 0i32;
        while p < b.len() && b[p].is_ascii_digit() {
            v = v.saturating_mul(10).saturating_add((b[p] - b'0') as i32);
            p += 1;
        }
        Some((if neg { -v } else { v }, p))
    };

    while pos < len {
        pos = skip_ws(bytes, pos);
        if pos >= len || bytes[pos] == b'\n' {
            if pos < len {
                pos += 1;
            }
            continue;
        }
        if let Some((lid, p1)) = read_uint(bytes, pos) {
            if lid <= max_raw && rep_for_raw[lid] != u16::MAX {
                let p2 = skip_ws(bytes, p1);
                if let Some((rid, p3)) = read_uint(bytes, p2) {
                    if rid <= max_raw && rep_for_raw[rid] != u16::MAX {
                        let p4 = skip_ws(bytes, p3);
                        if let Some((cost, p5)) = read_int(bytes, p4) {
                            let c1 = rep_for_raw[lid] as usize;
                            let c2 = rep_for_raw[rid] as usize;
                            flat[c1 * dim + c2] =
                                cost.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
                            pos = p5;
                        }
                    }
                }
            }
        }
        while pos < len && bytes[pos] != b'\n' {
            pos += 1;
        }
        if pos < len {
            pos += 1;
        }
    }

    let mut out = Vec::with_capacity(flat.len() * 2);
    for c in flat {
        push_i16(&mut out, c);
    }
    Ok(out)
}

struct DatBuildOutput {
    node_count: usize,
    encoded_nodes: Vec<u8>,
}

struct DatBuilder {
    base: Vec<u32>,
    check: Vec<u32>,
    val: Vec<u32>,
    used: Vec<bool>,
    /// Circular doubly-linked free list using sentinel index `0` (root is always occupied).
    free_next: Vec<usize>,
    free_prev: Vec<usize>,
    multi_cursor: usize,
    /// One past the highest occupied slot.
    high_water: usize,
}

impl DatBuilder {
    fn new(initial_cap: usize) -> Self {
        let cap = initial_cap.max(512);
        let mut b = Self {
            base: vec![0; cap],
            check: vec![u32::MAX; cap],
            val: vec![0; cap],
            used: vec![false; cap],
            free_next: vec![0; cap],
            free_prev: vec![0; cap],
            multi_cursor: 1,
            high_water: 1,
        };
        // Mark slot 0 (root) as permanently occupied.
        b.used[0] = true;
        b.check[0] = 0;
        // Link slots 1..cap into circular free ring headed by 0.
        b.free_next[0] = 1;
        b.free_prev[0] = cap - 1;
        for i in 1..cap {
            b.free_prev[i] = i - 1;
            b.free_next[i] = if i + 1 < cap { i + 1 } else { 0 };
        }
        b
    }

    fn ensure_cap(&mut self, min_cap: usize) {
        let cur = self.used.len();
        if min_cap <= cur {
            return;
        }
        let new_cap = min_cap.max(cur * 2);
        self.base.resize(new_cap, 0);
        self.check.resize(new_cap, u32::MAX);
        self.val.resize(new_cap, 0);
        self.used.resize(new_cap, false);
        self.free_next.resize(new_cap, 0);
        self.free_prev.resize(new_cap, 0);

        let tail = self.free_prev[0];
        self.free_next[tail] = cur;
        self.free_prev[cur] = tail;
        for i in (cur + 1)..new_cap {
            self.free_prev[i] = i - 1;
            self.free_next[i - 1] = i;
        }
        self.free_next[new_cap - 1] = 0;
        self.free_prev[0] = new_cap - 1;
    }

    fn occupy(&mut self, idx: usize, parent: u32) {
        debug_assert!(idx > 0 && !self.used[idx]);
        let p = self.free_prev[idx];
        let n = self.free_next[idx];
        self.free_next[p] = n;
        self.free_prev[n] = p;
        self.used[idx] = true;
        self.check[idx] = parent;
        self.high_water = self.high_water.max(idx + 1);
        if self.multi_cursor == idx {
            self.multi_cursor = n;
        }
    }

    /// Find valid `begin >= 1` such that `begin + b` is free for all `b in edges`.
    fn find_and_reserve(&mut self, parent: u32, edges: &[u8]) -> usize {
        let first_b = edges[0] as usize;

        if edges.len() == 1 {
            let mut s = self.free_next[0];
            while s != 0 {
                if s >= first_b + 1 {
                    let begin = s - first_b;
                    self.occupy(s, parent);
                    return begin;
                }
                s = self.free_next[s];
            }
            let cur = self.used.len();
            let needed = cur + first_b + 64;
            self.ensure_cap(needed);
            let s = cur.max(first_b + 1);
            let begin = s - first_b;
            self.occupy(s, parent);
            return begin;
        }

        // Multi-edge branching node: probe free list from sliding cursor so dense holes
        // are left for single-edge chains while branching completes in O(1) probes.
        let mut s = if self.multi_cursor != 0 && !self.used[self.multi_cursor] {
            self.multi_cursor
        } else {
            self.free_next[0]
        };
        let last_b = *edges.last().unwrap() as usize;
        let mut probes = 0usize;

        while s != 0 && probes < 64 {
            if s >= first_b + 1 {
                let begin = s - first_b;
                let max_slot = begin + last_b;
                self.ensure_cap(max_slot + 1);
                if edges[1..].iter().all(|&b| !self.used[begin + (b as usize)]) {
                    self.multi_cursor = self.free_next[s];
                    for &b in edges {
                        self.occupy(begin + (b as usize), parent);
                    }
                    return begin;
                }
            }
            probes += 1;
            s = self.free_next[s];
        }

        // Fallback: place cleanly past the highest occupied slot and advance `multi_cursor`.
        // Starting at the allocated length instead doubled the arrays on every fallback.
        let begin = self.high_water;
        self.ensure_cap(begin + last_b + 2);
        for &b in edges {
            self.occupy(begin + (b as usize), parent);
        }
        self.multi_cursor = self.free_next[0];
        begin
    }
}

fn build_double_array_trie(keys: &[(String, u32)]) -> DatBuildOutput {
    let mut builder = DatBuilder::new(keys.len().saturating_mul(3));
    let mut queue: Vec<(u32, usize, usize, usize)> = Vec::with_capacity(4096);
    queue.push((0, 0, keys.len(), 0));

    let mut q_idx = 0usize;
    let mut edges_buf: Vec<(u8, usize, usize)> = Vec::with_capacity(256);
    let mut edge_bytes: Vec<u8> = Vec::with_capacity(256);

    while q_idx < queue.len() {
        let (state, lo, hi, depth) = queue[q_idx];
        q_idx += 1;

        let mut cur = lo;
        if keys[cur].0.len() == depth {
            builder.val[state as usize] = keys[cur].1;
            cur += 1;
        }
        if cur >= hi {
            continue;
        }

        edges_buf.clear();
        edge_bytes.clear();
        while cur < hi {
            let b = keys[cur].0.as_bytes()[depth];
            let child_lo = cur;
            cur += 1;
            while cur < hi && keys[cur].0.as_bytes()[depth] == b {
                cur += 1;
            }
            edges_buf.push((b, child_lo, cur));
            edge_bytes.push(b);
        }

        let begin = builder.find_and_reserve(state, &edge_bytes);
        builder.base[state as usize] = begin as u32;
        for &(b, c_lo, c_hi) in &edges_buf {
            let child_state = (begin + b as usize) as u32;
            queue.push((child_state, c_lo, c_hi, depth + 1));
        }
    }

    // Trim trailing unoccupied slots.
    let mut node_count = builder.used.len();
    while node_count > 1 && !builder.used[node_count - 1] {
        node_count -= 1;
    }

    let mut encoded_nodes = Vec::with_capacity(node_count * NODE_LEN);
    for idx in 0..node_count {
        push_u32(&mut encoded_nodes, builder.base[idx]);
        push_u32(&mut encoded_nodes, builder.check[idx]);
        push_u32(&mut encoded_nodes, builder.val[idx]);
    }

    DatBuildOutput {
        node_count,
        encoded_nodes,
    }
}

fn parse_csv_row(line: &str) -> Vec<String> {
    let mut cols = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i <= bytes.len() {
        if i == bytes.len() {
            cols.push(String::new());
            break;
        }
        if bytes[i] == b'"' {
            i += 1;
            let mut val = String::new();
            while i < bytes.len() {
                if bytes[i] == b'"' {
                    if bytes.get(i + 1) == Some(&b'"') {
                        val.push('"');
                        i += 2;
                    } else {
                        i += 1;
                        break;
                    }
                } else {
                    let ch = line[i..].chars().next().unwrap();
                    val.push(ch);
                    i += ch.len_utf8();
                }
            }
            cols.push(val);
            if bytes.get(i) == Some(&b',') {
                i += 1;
            } else {
                break;
            }
        } else {
            let start = i;
            while i < bytes.len() && bytes[i] != b',' {
                i += 1;
            }
            cols.push(line[start..i].to_string());
            if i < bytes.len() && bytes[i] == b',' {
                i += 1;
            } else {
                break;
            }
        }
    }
    cols
}

/// The text before the first comma, unless it is empty or `*`.
fn first_field(raw: &str) -> Option<&str> {
    let head = raw.split(',').next().unwrap_or(raw).trim();
    (!head.is_empty() && head != "*").then_some(head)
}

/// A numeric dictionary form names the 0-based CSV line whose surface is the lemma.
fn extract_lemma(
    surface: &str,
    dict_form: &str,
    norm_form: &str,
    surfaces_by_line: &[String],
) -> String {
    if !dict_form.is_empty() && dict_form.bytes().all(|b| b.is_ascii_digit()) {
        if let Some(line_surface) = dict_form
            .parse::<usize>()
            .ok()
            .and_then(|line| surfaces_by_line.get(line))
            .filter(|s| !s.is_empty())
        {
            return line_surface.clone();
        }
    }
    let raw = if !dict_form.is_empty() && dict_form != "*" {
        dict_form
    } else if !norm_form.is_empty() && norm_form != "*" {
        norm_form
    } else {
        return surface.to_string();
    };
    let head = raw.split(',').next().unwrap_or(raw).trim();
    if head.is_empty() {
        surface.to_string()
    } else {
        head.to_string()
    }
}

fn map_sudachi_pos(surface: &str, pos1: &str, pos2: &str, pos3: &str) -> (PosCategory, String) {
    let detail = if pos2 != "*" && pos3 != "*" {
        format!("{}-{}-{}", pos1, pos2, pos3)
    } else if pos2 != "*" {
        format!("{}-{}", pos1, pos2)
    } else {
        pos1.to_string()
    };

    let cat = match pos1 {
        "名詞" => match pos2 {
            "数詞" => PosCategory::NounNumeral,
            "固有名詞" => PosCategory::NounProper,
            _ if pos3 == "助数詞可能"
                && matches!(
                    surface,
                    "版" | "年" | "章" | "節" | "回" | "個" | "件" | "冊" | "つ" | "日" | "月"
                ) =>
            {
                PosCategory::Counter
            }
            _ => PosCategory::NounGeneral,
        },
        "代名詞" => PosCategory::NounGeneral,
        "動詞" => PosCategory::Verb,
        "形容詞" | "形状詞" => PosCategory::Adjective,
        "助詞" => PosCategory::Particle,
        "助動詞" => PosCategory::AuxiliaryVerb,
        "接続詞" => PosCategory::Conjunction,
        "接尾辞" if pos3 == "助数詞" => PosCategory::Counter,
        "接尾辞" => PosCategory::NounGeneral,
        "接頭辞" if matches!(surface, "第" | "約") => PosCategory::NounNumeral,
        "接頭辞" | "副詞" | "連体詞" | "感動詞" => PosCategory::NounGeneral,
        "補助記号" | "記号" | "空白" => PosCategory::Symbol,
        _ => PosCategory::Unknown,
    };

    (cat, detail)
}

const fn pos_to_u8(pos: PosCategory) -> u8 {
    match pos {
        PosCategory::NounGeneral => 0,
        PosCategory::NounProper => 1,
        PosCategory::NounNumeral => 2,
        PosCategory::Verb => 3,
        PosCategory::Adjective => 4,
        PosCategory::Particle => 5,
        PosCategory::AuxiliaryVerb => 6,
        PosCategory::Conjunction => 7,
        PosCategory::Symbol => 8,
        PosCategory::Counter => 9,
        PosCategory::Determiner => 10,
        PosCategory::Adposition => 11,
        PosCategory::Placeholder => 12,
        PosCategory::LojbanBrivla => 13,
        PosCategory::LojbanCmavo => 14,
        PosCategory::Unknown => 15,
    }
}

const fn pos_from_u8(b: u8) -> PosCategory {
    match b {
        0 => PosCategory::NounGeneral,
        1 => PosCategory::NounProper,
        2 => PosCategory::NounNumeral,
        3 => PosCategory::Verb,
        4 => PosCategory::Adjective,
        5 => PosCategory::Particle,
        6 => PosCategory::AuxiliaryVerb,
        7 => PosCategory::Conjunction,
        8 => PosCategory::Symbol,
        9 => PosCategory::Counter,
        10 => PosCategory::Determiner,
        11 => PosCategory::Adposition,
        12 => PosCategory::Placeholder,
        13 => PosCategory::LojbanBrivla,
        14 => PosCategory::LojbanCmavo,
        _ => PosCategory::Unknown,
    }
}

fn push_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn push_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn push_i16(out: &mut Vec<u8>, v: i16) {
    out.extend_from_slice(&v.to_le_bytes());
}

#[inline(always)]
fn read_u32(bytes: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
}

#[inline(always)]
fn read_u16(bytes: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([bytes[off], bytes[off + 1]])
}

#[inline(always)]
fn read_i16(bytes: &[u8], off: usize) -> i16 {
    i16::from_le_bytes([bytes[off], bytes[off + 1]])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regression: placing a branching node that found no free slot doubled the arrays, so
    /// small dictionaries with many branching nodes never finished building.
    /// Also ADR 0010 I4: `dict-build` finishes on a small CSV with many branching nodes.
    #[test]
    fn compiles_small_csv_with_many_branching_nodes() {
        let kana: Vec<char> = "あいうえおかきくけこさしすせそたちつてとなにぬねの"
            .chars()
            .collect();
        let csv: String = kana
            .iter()
            .flat_map(|a| kana.iter().map(move |b| format!("{a}{b}")))
            .flat_map(|head| ["る", "れ", "れる", "ろ"].map(|tail| format!("{head}{tail}")))
            .map(|surface| {
                format!(
                    "{surface},1,1,5000,,動詞,一般,*,*,下一段-ラ行,終止形-一般,ア,{surface},*\n"
                )
            })
            .collect();
        let dict = CompiledSystemDict::from_bytes(compile_sudachi_csv(&csv).unwrap()).unwrap();
        let mut hits = Vec::new();
        dict.lookup_prefixes("のあれる", &mut hits);
        assert!(hits.iter().any(|hit| hit.surface == "のあれる"));
    }

    #[test]
    fn compiles_sudachi_csv_and_performs_dat_prefix_lookup() {
        let csv = concat!(
            "IndexForm,LeftId,RightId,Cost,Headword,POS1,POS2,POS3,POS4,POS5,POS6,ReadingForm,NormalizedForm,DictionaryForm\n",
            "見れる,3211,3211,9108,,動詞,非自立可能,*,*,下一段-ラ行,終止形-一般,ミレル,\"見る,動詞,非自立可能,*,*,上一段-マ行,終止形-一般,ミル\",\n",
            "鏡,5142,5142,6000,,名詞,普通名詞,一般,*,*,*,カガミ,,\n",
            "鏡面,5142,5142,7200,,名詞,普通名詞,一般,*,*,*,キョウメン,,\n",
            "鏡,5977,5977,20000,,記号,一般,*,*,*,*,カガミ,,\n",
            "無効,-1,-1,0,,名詞,普通名詞,一般,*,*,*,ムコウ,,\n",
            "に,796,796,4481,,助詞,格助詞,*,*,*,*,ニ,,\n",
        );

        let bin = compile_sudachi_csv(csv).unwrap();
        let dict = CompiledSystemDict::from_bytes(bin).unwrap();
        assert!(dict.verify_checksum());
        assert_eq!(dict.entry_count(), 4);

        let mut hits = Vec::new();
        dict.lookup_prefixes("鏡面に映る", &mut hits);
        let surfs: Vec<&str> = hits.iter().map(|h| h.surface).collect();
        assert_eq!(surfs, vec!["鏡", "鏡面"]);
        assert_eq!(hits[0].pos, PosCategory::NounGeneral);
        assert_eq!(hits[0].score_milli, -6000);

        dict.lookup_prefixes("見れる。", &mut hits);
        assert_eq!(hits.len(), 1);
        assert!(hits[0].pos_detail.contains("ら抜き"));
    }

    #[test]
    fn matrix_section_encodes_transition_costs_and_lookup() {
        let csv = concat!(
            "て,750,750,6139,,助詞,接続助詞,*,*,*,*,テ,,\n",
            "い,1895,1895,10178,,動詞,非自立可能,*,*,上一段-ア行,連用形-一般,イ,,\n",
            "いた,5142,5142,10445,,名詞,普通名詞,一般,*,*,*,イタ,,\n",
        );
        let matrix = "6000 6000\n750 1895 -5796\n750 5142 2182\n";
        let bin = compile_sudachi_csv_with_matrix(csv, Some(matrix)).unwrap();
        let dict = CompiledSystemDict::from_bytes(bin).unwrap();
        assert!(dict.verify_checksum());
        assert!(dict.has_connection_matrix());

        let mut te_hits = Vec::new();
        dict.lookup_prefixes("ていた", &mut te_hits);
        let mut i_hits = Vec::new();
        dict.lookup_prefixes("いた", &mut i_hits);
        let i_verb = i_hits.iter().find(|h| h.surface == "い").unwrap();
        let ita_noun = i_hits.iter().find(|h| h.surface == "いた").unwrap();
        assert_eq!(
            dict.connection_score_milli(te_hits[0].right_cls, i_verb.left_cls),
            5796
        );
        assert_eq!(
            dict.connection_score_milli(te_hits[0].right_cls, ita_noun.left_cls),
            -2182
        );
    }
}
