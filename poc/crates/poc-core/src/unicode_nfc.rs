use alloc::string::String;
use alloc::vec::Vec;

/// Hangul Jamo composition constants (Unicode Standard Ch. 3.12).
const S_BASE: u32 = 0xAC00;
const L_BASE: u32 = 0x1100;
const L_COUNT: u32 = 19;
const V_BASE: u32 = 0x1161;
const V_COUNT: u32 = 21;
const T_BASE: u32 = 0x11A7;
const T_COUNT: u32 = 28;
const N_COUNT: u32 = V_COUNT * T_COUNT; // 588
const S_COUNT: u32 = L_COUNT * N_COUNT; // 11172

/// Common canonical NFC compositions for Latin, Japanese Kana, and Greek combining marks.
const CANONICAL_PAIRS: &[(char, char, char)] = &[
    // Japanese voiced/semi-voiced kana (NFD MAC HFS+ / UTF-8-MAC style)
    ('か', '\u{3099}', 'が'),
    ('き', '\u{3099}', 'ぎ'),
    ('く', '\u{3099}', 'ぐ'),
    ('け', '\u{3099}', 'げ'),
    ('こ', '\u{3099}', 'ご'),
    ('さ', '\u{3099}', 'ざ'),
    ('し', '\u{3099}', 'じ'),
    ('す', '\u{3099}', 'ず'),
    ('せ', '\u{3099}', 'ぜ'),
    ('そ', '\u{3099}', 'ぞ'),
    ('た', '\u{3099}', 'だ'),
    ('ち', '\u{3099}', 'ぢ'),
    ('つ', '\u{3099}', 'づ'),
    ('て', '\u{3099}', 'で'),
    ('と', '\u{3099}', 'ど'),
    ('は', '\u{3099}', 'ば'),
    ('ひ', '\u{3099}', 'び'),
    ('ふ', '\u{3099}', 'ぶ'),
    ('へ', '\u{3099}', 'べ'),
    ('ほ', '\u{3099}', 'ぼ'),
    ('は', '\u{309A}', 'ぱ'),
    ('ひ', '\u{309A}', 'ぴ'),
    ('ふ', '\u{309A}', 'ぷ'),
    ('へ', '\u{309A}', 'ぺ'),
    ('ほ', '\u{309A}', 'ぽ'),
    ('う', '\u{3099}', 'ゔ'),
    ('カ', '\u{3099}', 'ガ'),
    ('キ', '\u{3099}', 'ギ'),
    ('ク', '\u{3099}', 'グ'),
    ('ケ', '\u{3099}', 'ゲ'),
    ('コ', '\u{3099}', 'ゴ'),
    ('サ', '\u{3099}', 'ザ'),
    ('シ', '\u{3099}', 'ジ'),
    ('ス', '\u{3099}', 'ズ'),
    ('セ', '\u{3099}', 'ゼ'),
    ('ソ', '\u{3099}', 'ゾ'),
    ('タ', '\u{3099}', 'ダ'),
    ('チ', '\u{3099}', 'ヂ'),
    ('ツ', '\u{3099}', 'ヅ'),
    ('テ', '\u{3099}', 'デ'),
    ('ト', '\u{3099}', 'ド'),
    ('ハ', '\u{3099}', 'バ'),
    ('ヒ', '\u{3099}', 'ビ'),
    ('フ', '\u{3099}', 'ブ'),
    ('ヘ', '\u{3099}', 'ベ'),
    ('ホ', '\u{3099}', 'ボ'),
    ('ハ', '\u{309A}', 'パ'),
    ('ヒ', '\u{309A}', 'ピ'),
    ('フ', '\u{309A}', 'プ'),
    ('ヘ', '\u{309A}', 'ペ'),
    ('ホ', '\u{309A}', 'ポ'),
    ('ウ', '\u{3099}', 'ヴ'),
    // Latin common acute / grave / circumflex / diaeresis / tilde / cedilla
    ('A', '\u{0300}', 'À'),
    ('A', '\u{0301}', 'Á'),
    ('A', '\u{0302}', 'Â'),
    ('A', '\u{0303}', 'Ã'),
    ('A', '\u{0308}', 'Ä'),
    ('A', '\u{030A}', 'Å'),
    ('C', '\u{0327}', 'Ç'),
    ('E', '\u{0300}', 'È'),
    ('E', '\u{0301}', 'É'),
    ('E', '\u{0302}', 'Ê'),
    ('E', '\u{0308}', 'Ë'),
    ('I', '\u{0300}', 'Ì'),
    ('I', '\u{0301}', 'Í'),
    ('I', '\u{0302}', 'Î'),
    ('I', '\u{0308}', 'Ï'),
    ('N', '\u{0303}', 'Ñ'),
    ('O', '\u{0300}', 'Ò'),
    ('O', '\u{0301}', 'Ó'),
    ('O', '\u{0302}', 'Ô'),
    ('O', '\u{0303}', 'Õ'),
    ('O', '\u{0308}', 'Ö'),
    ('U', '\u{0300}', 'Ù'),
    ('U', '\u{0301}', 'Ú'),
    ('U', '\u{0302}', 'Û'),
    ('U', '\u{0308}', 'Ü'),
    ('a', '\u{0300}', 'à'),
    ('a', '\u{0301}', 'á'),
    ('a', '\u{0302}', 'â'),
    ('a', '\u{0303}', 'ã'),
    ('a', '\u{0308}', 'ä'),
    ('a', '\u{030A}', 'å'),
    ('c', '\u{0327}', 'ç'),
    ('e', '\u{0300}', 'è'),
    ('e', '\u{0301}', 'é'),
    ('e', '\u{0302}', 'ê'),
    ('e', '\u{0308}', 'ë'),
    ('i', '\u{0300}', 'ì'),
    ('i', '\u{0301}', 'í'),
    ('i', '\u{0302}', 'î'),
    ('i', '\u{0308}', 'ï'),
    ('n', '\u{0303}', 'ñ'),
    ('o', '\u{0300}', 'ò'),
    ('o', '\u{0301}', 'ó'),
    ('o', '\u{0302}', 'ô'),
    ('o', '\u{0303}', 'õ'),
    ('o', '\u{0308}', 'ö'),
    ('u', '\u{0300}', 'ù'),
    ('u', '\u{0301}', 'ú'),
    ('u', '\u{0302}', 'û'),
    ('u', '\u{0308}', 'ü'),
    ('y', '\u{0308}', 'ÿ'),
];

/// Segment mapping a composed byte range in normalized text back to original UTF-8 byte offsets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NfcMapEntry {
    pub norm_start: usize,
    pub norm_end: usize,
    pub orig_start: usize,
    pub orig_end: usize,
}

/// Normalize Hangul Jamo + Kana/Latin NFD sequences into NFC while recording exact byte offsets.
pub fn normalize_nfc_with_map(input: &str) -> (String, Vec<NfcMapEntry>) {
    let chars: Vec<(usize, char)> = input.char_indices().collect();
    let mut out = String::with_capacity(input.len());
    let mut map = Vec::with_capacity(chars.len());

    let mut i = 0usize;
    while i < chars.len() {
        let (orig_s, ch) = chars[i];
        let mut orig_e = orig_s + ch.len_utf8();
        let mut composed = ch;
        let mut consumed = 1usize;

        // Hangul L + V (+ optional T) composition.
        let code = ch as u32;
        if (L_BASE..L_BASE + L_COUNT).contains(&code) {
            if let Some(&(v_off, v_ch)) = chars.get(i + 1) {
                let v_code = v_ch as u32;
                if (V_BASE..V_BASE + V_COUNT).contains(&v_code) {
                    let l_idx = code - L_BASE;
                    let v_idx = v_code - V_BASE;
                    let mut s_val = S_BASE + (l_idx * V_COUNT + v_idx) * T_COUNT;
                    orig_e = v_off + v_ch.len_utf8();
                    consumed = 2;

                    if let Some(&(t_off, t_ch)) = chars.get(i + 2) {
                        let t_code = t_ch as u32;
                        if (T_BASE + 1..T_BASE + T_COUNT).contains(&t_code) {
                            let t_idx = t_code - T_BASE;
                            s_val += t_idx;
                            orig_e = t_off + t_ch.len_utf8();
                            consumed = 3;
                        }
                    }
                    composed = char::from_u32(s_val).unwrap_or(ch);
                }
            }
        } else if (S_BASE..S_BASE + S_COUNT).contains(&code) && ((code - S_BASE) % T_COUNT == 0) {
            // LV syllable + trailing Jamo T.
            if let Some(&(t_off, t_ch)) = chars.get(i + 1) {
                let t_code = t_ch as u32;
                if (T_BASE + 1..T_BASE + T_COUNT).contains(&t_code) {
                    composed = char::from_u32(code + (t_code - T_BASE)).unwrap_or(ch);
                    orig_e = t_off + t_ch.len_utf8();
                    consumed = 2;
                }
            }
        } else if let Some(&(mark_off, mark_ch)) = chars.get(i + 1) {
            // Canonical Kana/Latin combining pair.
            if let Some(&(_, _, precomposed)) = CANONICAL_PAIRS
                .iter()
                .find(|&&(base, mark, _)| base == ch && mark == mark_ch)
            {
                composed = precomposed;
                orig_e = mark_off + mark_ch.len_utf8();
                consumed = 2;
            }
        }

        let norm_s = out.len();
        out.push(composed);
        let norm_e = out.len();
        map.push(NfcMapEntry {
            norm_start: norm_s,
            norm_end: norm_e,
            orig_start: orig_s,
            orig_end: orig_e,
        });
        i += consumed;
    }

    (out, map)
}

/// Normalize a standalone string to NFC.
pub fn normalize_nfc(input: &str) -> String {
    normalize_nfc_with_map(input).0
}

/// Map `[norm_start, norm_end)` in NFC-normalized string back to original byte range.
pub fn map_nfc_range_to_orig(
    map: &[NfcMapEntry],
    norm_start: usize,
    norm_end: usize,
) -> Option<(usize, usize)> {
    let mut s = None;
    let mut e = None;
    for entry in map {
        if entry.norm_start <= norm_start && norm_start < entry.norm_end {
            s = Some(entry.orig_start);
        }
        if entry.norm_start < norm_end && norm_end <= entry.norm_end {
            e = Some(entry.orig_end);
        }
    }
    Some((s?, e?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hangul_and_latin_nfd_compose_and_map_offsets() {
        // Decomposed Hangul `가` (U+1100 U+1161) + `e` + acute (U+0301)
        let nfd = "\u{1100}\u{1161} cafe\u{0301}";
        let (nfc, map) = normalize_nfc_with_map(nfd);
        assert_eq!(nfc, "가 café");
        // Match `café` inside `nfc` (byte 4..9) maps back to original `cafe\u{0301}` (bytes 7..13).
        let pos = nfc.find("café").unwrap();
        let (orig_s, orig_e) = map_nfc_range_to_orig(&map, pos, pos + "café".len()).unwrap();
        assert_eq!(&nfd[orig_s..orig_e], "cafe\u{0301}");
    }
}
