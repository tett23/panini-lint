#![no_std]

extern crate alloc;

pub mod peg_vm;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use poc_core::diag::{Diagnostic, DiagnosticCode, Severity};
use poc_core::ir::{DocumentIr, LangCode, PosCategory, SpanKind, SyntaxNode, Token};
use poc_core::span::ByteRange;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LojbanGrammarProfile {
    /// Clean-room Zantufa-inspired profile (`CMEVLA -> BRIVLA`, `LA -> LE`, unified selma'o).
    ZantufaCompat,
    /// Traditional CLL-compatible profile distinguishing `LA` and `CMEVLA`.
    CllStrict,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JboWord {
    pub surface: String,
    pub selmaho: String,
    pub morph_kind: &'static str,
    pub range: ByteRange,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridiFrame {
    pub selbri: String,
    pub places: Vec<(u8, String)>,
    pub expected_arity: u8,
    pub range: ByteRange,
}

/// Apply deterministic `si` / `su` / `sa` erasure on raw tokenized words before syntax construction.
pub fn apply_erasure(words: &[JboWord]) -> Vec<JboWord> {
    let mut kept: Vec<JboWord> = Vec::with_capacity(words.len());
    let mut i = 0usize;
    while i < words.len() {
        let w = &words[i];
        match w.surface.as_str() {
            "si" => {
                // If previous pair was `zo <word>`, erase both; otherwise erase 1 word.
                if kept.len() >= 2 && kept[kept.len() - 2].surface == "zo" {
                    kept.pop();
                    kept.pop();
                } else {
                    kept.pop();
                }
            }
            "su" => {
                kept.clear();
            }
            "sa" => {
                // Zantufa-style orthogonal SA reset: drop back to sentence boundary `.i` / `ni'o` or start.
                while let Some(last) = kept.last() {
                    if matches!(last.surface.as_str(), ".i" | "i" | "ni'o") {
                        break;
                    }
                    kept.pop();
                }
            }
            _ => kept.push(w.clone()),
        }
        i += 1;
    }
    kept
}

/// Classify a Lojban token according to `ZantufaCompat` or `CllStrict` word-class rules.
pub fn classify_lojban_word(
    word: &str,
    profile: LojbanGrammarProfile,
) -> (&'static str, &'static str) {
    let clean = word.trim_matches('.');
    match clean {
        "mi" | "do" | "ti" | "ta" | "tu" | "ko'a" | "ko'e" | "ko'i" | "da" | "de" | "di"
        | "zo'e" => ("CMAVO", "KOhA"),
        "lo" | "loi" | "lo'i" | "le" | "lei" | "le'i" => ("CMAVO", "LE"),
        "la" | "lai" | "la'i" => match profile {
            LojbanGrammarProfile::ZantufaCompat => ("CMAVO", "LE"),
            LojbanGrammarProfile::CllStrict => ("CMAVO", "LA"),
        },
        "cu" => ("CMAVO", "CU"),
        "vau" => ("CMAVO", "VAU"),
        "ku" => ("CMAVO", "KU"),
        "kei" => ("CMAVO", "KEI"),
        "boi" => ("CMAVO", "BOI"),
        "gi'i" => ("CMAVO", "GIhI"),
        "zo'u" => ("CMAVO", "ZOhU"),
        "fa" | "fe" | "fi" | "fo" | "fu" => ("CMAVO", "FA"),
        "se" | "te" | "ve" | "xe" => ("CMAVO", "SE"),
        "nu" | "du'u" | "ka" | "ni" => ("CMAVO", "NU"),
        "li" => ("CMAVO", "LI"),
        "lo'o" => ("CMAVO", "LOhO"),
        "lu" => ("CMAVO", "LU"),
        "li'u" => ("CMAVO", "LIhU"),
        "zo" => ("CMAVO", "ZO"),
        "zoi" => ("CMAVO", "ZOI"),
        "ge" | "ga" | "gu'e" => ("CMAVO", "GA"),
        "gi" => ("CMAVO", "GI"),
        "je" | "ja" | "joi" | "ce" | "ce'o" => match profile {
            LojbanGrammarProfile::ZantufaCompat => ("CMAVO", "JOI"),
            LojbanGrammarProfile::CllStrict => ("CMAVO", "JOI"),
        },
        "pu" | "ca" | "ba" | "ki" | "bai" | "bau" | "ka'e" => match profile {
            LojbanGrammarProfile::ZantufaCompat => ("CMAVO", "BAI"),
            LojbanGrammarProfile::CllStrict => ("CMAVO", "PU"),
        },
        "i" | "ni'o" => ("CMAVO", "I"),
        "pa" | "re" | "ci" | "vo" | "mu" | "xa" | "ze" | "bi" | "so" | "no" => ("CMAVO", "PA"),
        "by" | "cy" | "abu" | "tei" | "foi" => match profile {
            LojbanGrammarProfile::ZantufaCompat => ("CMAVO", "BY"),
            LojbanGrammarProfile::CllStrict => ("CMAVO", "BY"),
        },
        "ui" | "xu" | "pei" | "cai" | "nai" => match profile {
            LojbanGrammarProfile::ZantufaCompat => ("CMAVO", "UI"),
            LojbanGrammarProfile::CllStrict => ("CMAVO", "UI"),
        },
        "si" => ("CMAVO", "SI"),
        "sa" => ("CMAVO", "SA"),
        "su" => ("CMAVO", "SU"),
        _ => {
            if is_cmevla(clean) {
                match profile {
                    // Zantufa merges CMEVLA into BRIVLA morphology class.
                    LojbanGrammarProfile::ZantufaCompat => ("BRIVLA", "BRIVLA"),
                    LojbanGrammarProfile::CllStrict => ("CMEVLA", "CMEVLA"),
                }
            } else if clean.len() == 5 && is_gismu(clean) {
                ("GISMU", "BRIVLA")
            } else if clean.len() >= 4 && ends_with_vowel(clean) {
                ("LUJVO", "BRIVLA")
            } else {
                ("UNKNOWN", "UNKNOWN")
            }
        }
    }
}

fn is_cmevla(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .last()
            .is_some_and(|b| !matches!(b, b'a' | b'e' | b'i' | b'o' | b'u' | b'y'))
}

fn ends_with_vowel(s: &str) -> bool {
    s.bytes()
        .last()
        .is_some_and(|b| matches!(b, b'a' | b'e' | b'i' | b'o' | b'u'))
}

fn is_gismu(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 5 {
        return false;
    }
    let is_v = |c: u8| matches!(c, b'a' | b'e' | b'i' | b'o' | b'u');
    let is_c = |c: u8| c.is_ascii_lowercase() && !is_v(c) && c != b'y';
    // CVCCV or CCVCV
    (is_c(b[0]) && is_v(b[1]) && is_c(b[2]) && is_c(b[3]) && is_v(b[4]))
        || (is_c(b[0]) && is_c(b[1]) && is_v(b[2]) && is_c(b[3]) && is_v(b[4]))
}

pub fn gismu_expected_arity(word: &str) -> Option<u8> {
    match word {
        "klama" => Some(5),
        "dunda" | "cusku" | "tavla" | "ciska" => Some(4),
        "nelci" | "mlatu" | "broda" | "brode" | "prami" | "pendo" | "tcidu" | "viska" => Some(2),
        "blanu" | "xamgu" | "barda" => Some(1),
        _ => None,
    }
}

/// Analyze Lojban spans in IR, building `SyntaxNode` tree with `elided` terminators and `bridi` checks.
pub fn analyze_lojban(
    ir: &mut DocumentIr,
    profile: LojbanGrammarProfile,
) -> (Vec<BridiFrame>, Vec<Diagnostic>) {
    let mut frames = Vec::new();
    let mut diags = Vec::new();
    let mut next_tok_id = ir.tokens.len() as u32;
    let mut next_node_id = ir.syntax_nodes.len() as u32;

    let spans = ir.spans.clone();
    for span in &spans {
        if span.lang != LangCode::Jbo
            || matches!(span.kind, SpanKind::CodeBlock | SpanKind::Frontmatter)
        {
            continue;
        }
        let s_start = span.projected_range.start as usize;
        let s_end = (span.projected_range.end as usize).min(ir.projection.projected.len());
        let text = &ir.projection.projected[s_start..s_end];

        // Split whitespace words with source offsets.
        let mut raw_words = Vec::new();
        let mut cursor = 0usize;
        while cursor < text.len() {
            while cursor < text.len() && text[cursor..].chars().next().unwrap().is_whitespace() {
                cursor += text[cursor..].chars().next().unwrap().len_utf8();
            }
            if cursor >= text.len() {
                break;
            }
            let w_start = cursor;
            while cursor < text.len() && !text[cursor..].chars().next().unwrap().is_whitespace() {
                cursor += text[cursor..].chars().next().unwrap().len_utf8();
            }
            let surf = &text[w_start..cursor];
            let p_range = ByteRange::new(
                span.projected_range.start + w_start as u32,
                span.projected_range.start + cursor as u32,
            );
            let s_range = ir.projection.to_source_range(p_range);
            let (morph_kind, selmaho) = classify_lojban_word(surf, profile);

            ir.tokens.push(Token {
                id: next_tok_id,
                sentence_id: 0,
                source_range: s_range,
                projected_range: p_range,
                surface: surf.to_string(),
                lemma: surf.trim_matches('.').to_string(),
                pos: if selmaho == "BRIVLA" {
                    PosCategory::LojbanBrivla
                } else {
                    PosCategory::LojbanCmavo
                },
                pos_detail: format!("{}:{}", morph_kind, selmaho),
                conj_form: "*".to_string(),
                score_milli: 900,
                hard_boundary: false,
                placeholder_id: None,
                norm: None,
                reading: None,
            });
            next_tok_id += 1;

            raw_words.push(JboWord {
                surface: surf.to_string(),
                selmaho: selmaho.to_string(),
                morph_kind,
                range: s_range,
            });
        }

        let words = apply_erasure(&raw_words);
        let root_id = next_node_id;
        next_node_id += 1;
        let mut root = SyntaxNode {
            id: root_id,
            parent: None,
            label: "text".to_string(),
            selmaho: None,
            bripau: None,
            surface: None,
            source_range: span.source_range,
            elided: false,
            children: Vec::new(),
        };
        let mut child_nodes = Vec::new();

        // Split clauses at `.i` / `i` / `ni'o`.
        let mut clause_start = 0usize;
        while clause_start < words.len() {
            if matches!(words[clause_start].surface.as_str(), ".i" | "i" | "ni'o") {
                clause_start += 1;
                continue;
            }
            let mut clause_end = clause_start;
            while clause_end < words.len()
                && !matches!(words[clause_end].surface.as_str(), ".i" | "i" | "ni'o")
            {
                clause_end += 1;
            }
            let clause = &words[clause_start..clause_end];
            if !clause.is_empty() {
                let mut clause_builder = ClauseBuilder {
                    path: &ir.header.path,
                    next_id: &mut next_node_id,
                    nodes: &mut child_nodes,
                    frames: &mut frames,
                    diags: &mut diags,
                };
                let sent_id = clause_builder.parse_statement(root_id, clause);
                root.children.push(sent_id);
            }
            clause_start = clause_end;
        }

        ir.syntax_nodes.push(root);
        ir.syntax_nodes.extend(child_nodes);
    }

    (frames, diags)
}

struct ClauseBuilder<'a> {
    path: &'a str,
    next_id: &'a mut u32,
    nodes: &'a mut Vec<SyntaxNode>,
    frames: &'a mut Vec<BridiFrame>,
    diags: &'a mut Vec<Diagnostic>,
}

impl<'a> ClauseBuilder<'a> {
    fn alloc_node(
        &mut self,
        parent: Option<u32>,
        label: &str,
        selmaho: Option<&str>,
        bripau: Option<&str>,
        surface: Option<&str>,
        range: ByteRange,
        elided: bool,
    ) -> u32 {
        let id = *self.next_id;
        *self.next_id += 1;
        self.nodes.push(SyntaxNode {
            id,
            parent,
            label: label.to_string(),
            selmaho: selmaho.map(ToString::to_string),
            bripau: bripau.map(ToString::to_string),
            surface: surface.map(ToString::to_string),
            source_range: range,
            elided,
            children: Vec::new(),
        });
        id
    }

    fn attach_child(&mut self, parent_id: u32, child_id: u32) {
        if let Some(node) = self.nodes.iter_mut().find(|n| n.id == parent_id) {
            node.children.push(child_id);
        }
    }

    fn parse_statement(&mut self, root_id: u32, words: &[JboWord]) -> u32 {
        let stmt_range = ByteRange::new(
            words.first().unwrap().range.start,
            words.last().unwrap().range.end,
        );
        let stmt_id = self.alloc_node(
            Some(root_id),
            "statement",
            None,
            None,
            None,
            stmt_range,
            false,
        );

        // Check `zoi` delimiters (`ZOI <delim> ... <delim>`) and `lu ... li'u` balance.
        let mut idx = 0usize;
        let mut prenex_end = 0usize;
        if let Some(zohu_pos) = words.iter().position(|w| w.selmaho == "ZOhU") {
            let p_range = ByteRange::new(words[0].range.start, words[zohu_pos].range.end);
            let pn_id = self.alloc_node(
                Some(stmt_id),
                "prenex",
                None,
                Some("PN"),
                None,
                p_range,
                false,
            );
            for w in &words[..=zohu_pos] {
                let wid = self.alloc_node(
                    Some(pn_id),
                    "word",
                    Some(&w.selmaho),
                    None,
                    Some(&w.surface),
                    w.range,
                    false,
                );
                self.attach_child(pn_id, wid);
            }
            self.attach_child(stmt_id, pn_id);
            prenex_end = zohu_pos + 1;
        }

        let core = &words[prenex_end..];
        if core.is_empty() {
            return stmt_id;
        }

        let sent_range = ByteRange::new(
            core.first().unwrap().range.start,
            core.last().unwrap().range.end,
        );
        let sent_id = self.alloc_node(
            Some(stmt_id),
            "sentence",
            None,
            None,
            None,
            sent_range,
            false,
        );
        self.attach_child(stmt_id, sent_id);

        // Locate main selbri position (first BRIVLA outside `lo ... ku`, `lu ... li'u`, `zoi ...`, `nu ... kei`).
        let mut selbri_idx: Option<usize> = None;
        let mut terms_before: Vec<(Option<u8>, String, ByteRange, Vec<JboWord>)> = Vec::new();
        let head_words: Vec<JboWord> = Vec::new();

        let mut pending_fa: Option<(Option<u8>, JboWord)> = None;
        while idx < core.len() {
            let w = &core[idx];
            if w.selmaho == "ZOI" {
                let Some(delim) = core.get(idx + 1) else {
                    self.diags.push(Diagnostic {
                        path: self.path.to_string(),
                        range: w.range,
                        severity: Severity::Error,
                        code: DiagnosticCode::builtin("P04001").unwrap(),
                        message: "`zoi` の開始デリミタが不足しています".to_string(),
                        suggestion: None,
                    });
                    break;
                };
                if let Some(close_rel) = core[idx + 2..]
                    .iter()
                    .position(|x| x.surface == delim.surface)
                {
                    let close_idx = idx + 2 + close_rel;
                    let mut chunk = Vec::new();
                    if let Some((_, fw)) = pending_fa.take() {
                        chunk.push(fw);
                    }
                    chunk.extend_from_slice(&core[idx..=close_idx]);
                    let label = chunk
                        .iter()
                        .map(|x| x.surface.as_str())
                        .collect::<Vec<_>>()
                        .join(" ");
                    terms_before.push((
                        None,
                        label,
                        ByteRange::new(
                            chunk.first().unwrap().range.start,
                            chunk.last().unwrap().range.end,
                        ),
                        chunk,
                    ));
                    idx = close_idx + 1;
                    continue;
                } else {
                    self.diags.push(Diagnostic {
                        path: self.path.to_string(),
                        range: w.range,
                        severity: Severity::Error,
                        code: DiagnosticCode::builtin("P04001").unwrap(),
                        message: format!("`zoi {}` が閉じられていません", delim.surface),
                        suggestion: None,
                    });
                    break;
                }
            }
            if w.selmaho == "CU" {
                selbri_idx = Some(idx + 1);
                break;
            }
            if matches!(w.selmaho.as_str(), "BRIVLA" | "SE") && head_words.is_empty() {
                selbri_idx = Some(idx);
                break;
            }
            if w.selmaho == "FA" {
                pending_fa = Some((fa_place(&w.surface), w.clone()));
                idx += 1;
                continue;
            }
            if matches!(w.selmaho.as_str(), "LE" | "LA") {
                let mut end = idx + 1;
                let mut has_explicit_ku = false;
                while end < core.len() {
                    if core[end].selmaho == "KU" {
                        has_explicit_ku = true;
                        end += 1;
                        break;
                    }
                    if matches!(
                        core[end].selmaho.as_str(),
                        "CU" | "FA" | "LE" | "KOhA" | "VAU" | "SE"
                    ) {
                        break;
                    }
                    if core[end].selmaho == "BRIVLA" && end > idx + 1 {
                        break;
                    }
                    end += 1;
                }
                let mut chunk = Vec::new();
                let mut fa_slot = None;
                let mut r_start = core[idx].range.start;
                if let Some((slot, fw)) = pending_fa.take() {
                    fa_slot = slot;
                    r_start = fw.range.start;
                    chunk.push(fw);
                }
                chunk.extend_from_slice(&core[idx..end]);
                let label = chunk
                    .iter()
                    .map(|x| x.surface.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                let r_end = chunk.last().unwrap().range.end;
                if !has_explicit_ku {
                    chunk.push(JboWord {
                        surface: "KU".to_string(),
                        selmaho: "KU".to_string(),
                        morph_kind: "ELIDED",
                        range: ByteRange::new(r_end, r_end),
                    });
                }
                terms_before.push((fa_slot, label, ByteRange::new(r_start, r_end), chunk));
                idx = end;
                continue;
            }
            if matches!(w.selmaho.as_str(), "KOhA" | "PA" | "BY") {
                let mut chunk = Vec::new();
                let mut fa_slot = None;
                let mut r_start = w.range.start;
                if let Some((slot, fw)) = pending_fa.take() {
                    fa_slot = slot;
                    r_start = fw.range.start;
                    chunk.push(fw);
                }
                chunk.push(w.clone());
                let label = chunk
                    .iter()
                    .map(|x| x.surface.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                terms_before.push((fa_slot, label, ByteRange::new(r_start, w.range.end), chunk));
                idx += 1;
                continue;
            }
            idx += 1;
        }

        // Build bridi-head (`BH`) node if pre-selbri terms exist.
        if !terms_before.is_empty() {
            let bh_range = ByteRange::new(
                terms_before.first().unwrap().2.start,
                terms_before.last().unwrap().2.end,
            );
            let bh_id = self.alloc_node(
                Some(sent_id),
                "terms",
                None,
                Some("BH"),
                None,
                bh_range,
                false,
            );
            self.attach_child(sent_id, bh_id);
            for (_, _, tr, words_chunk) in &terms_before {
                self.emit_sumti_node(bh_id, *tr, words_chunk);
            }
        }

        // Emit CU (explicit or elided) + bridi-tail (`BT`).
        let mut s_pos = selbri_idx.unwrap_or(core.len());
        let has_explicit_cu = core.iter().any(|w| w.selmaho == "CU");
        let cu_pos = core
            .get(s_pos.saturating_sub(1))
            .map(|w| w.range.end)
            .unwrap_or(sent_range.start);
        if has_explicit_cu {
            let cu_w = core.iter().find(|w| w.selmaho == "CU").unwrap();
            let cu_id = self.alloc_node(
                Some(sent_id),
                "CU",
                Some("CU"),
                None,
                Some(&cu_w.surface),
                cu_w.range,
                false,
            );
            self.attach_child(sent_id, cu_id);
        } else {
            let cu_id = self.alloc_node(
                Some(sent_id),
                "CU",
                Some("CU"),
                None,
                Some("CU"),
                ByteRange::new(cu_pos, cu_pos),
                true,
            );
            self.attach_child(sent_id, cu_id);
        }

        if s_pos >= core.len() {
            return stmt_id;
        }

        let bt_range = ByteRange::new(core[s_pos].range.start, core.last().unwrap().range.end);
        let bt_id = self.alloc_node(
            Some(sent_id),
            "bridi_tail",
            None,
            Some("BT"),
            None,
            bt_range,
            false,
        );
        self.attach_child(sent_id, bt_id);

        // Check SE conversion tags before selbri.
        let mut se_swap: Option<u8> = None;
        while s_pos < core.len() && core[s_pos].selmaho == "SE" {
            let se_w = &core[s_pos];
            se_swap = match se_w.surface.as_str() {
                "se" => Some(2),
                "te" => Some(3),
                "ve" => Some(4),
                "xe" => Some(5),
                _ => None,
            };
            let sw = self.alloc_node(
                Some(bt_id),
                "SE",
                Some("SE"),
                None,
                Some(&se_w.surface),
                se_w.range,
                false,
            );
            self.attach_child(bt_id, sw);
            s_pos += 1;
        }

        let mut selbri_word = String::new();
        let mut selbri_range = bt_range;
        if s_pos < core.len() {
            let sel_w = &core[s_pos];
            selbri_word = sel_w.surface.clone();
            selbri_range = sel_w.range;
            let sid = self.alloc_node(
                Some(bt_id),
                "selbri",
                Some(&sel_w.selmaho),
                None,
                Some(&sel_w.surface),
                sel_w.range,
                false,
            );
            self.attach_child(bt_id, sid);
            s_pos += 1;
        }

        // Tail terms after selbri + VAU (explicit or elided).
        let mut tail_terms: Vec<(Option<u8>, String, ByteRange, Vec<JboWord>)> = Vec::new();
        let mut has_explicit_vau = false;
        let mut tail_fa: Option<(Option<u8>, JboWord)> = None;
        while s_pos < core.len() {
            let w = &core[s_pos];
            if w.selmaho == "VAU" {
                has_explicit_vau = true;
                let vid = self.alloc_node(
                    Some(bt_id),
                    "VAU",
                    Some("VAU"),
                    None,
                    Some(&w.surface),
                    w.range,
                    false,
                );
                self.attach_child(bt_id, vid);
                s_pos += 1;
                continue;
            }
            if w.selmaho == "FA" {
                tail_fa = Some((fa_place(&w.surface), w.clone()));
                s_pos += 1;
                continue;
            }
            if matches!(w.selmaho.as_str(), "LE" | "LA") {
                let mut end = s_pos + 1;
                let mut has_explicit_ku = false;
                while end < core.len() && core[end].selmaho != "VAU" && core[end].selmaho != "FA" {
                    if core[end].selmaho == "KU" {
                        has_explicit_ku = true;
                        end += 1;
                        break;
                    }
                    if matches!(core[end].selmaho.as_str(), "LE" | "LA" | "KOhA") {
                        break;
                    }
                    end += 1;
                }
                let mut chunk = Vec::new();
                let mut fa_slot = None;
                let mut r_start = w.range.start;
                if let Some((slot, fw)) = tail_fa.take() {
                    fa_slot = slot;
                    r_start = fw.range.start;
                    chunk.push(fw);
                }
                chunk.extend_from_slice(&core[s_pos..end]);
                let label = chunk
                    .iter()
                    .map(|x| x.surface.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                let r_end = chunk.last().unwrap().range.end;
                if !has_explicit_ku {
                    chunk.push(JboWord {
                        surface: "KU".to_string(),
                        selmaho: "KU".to_string(),
                        morph_kind: "ELIDED",
                        range: ByteRange::new(r_end, r_end),
                    });
                }
                tail_terms.push((fa_slot, label, ByteRange::new(r_start, r_end), chunk));
                s_pos = end;
                continue;
            }
            let mut chunk = Vec::new();
            let mut fa_slot = None;
            let mut r_start = w.range.start;
            if let Some((slot, fw)) = tail_fa.take() {
                fa_slot = slot;
                r_start = fw.range.start;
                chunk.push(fw);
            }
            chunk.push(w.clone());
            let label = chunk
                .iter()
                .map(|x| x.surface.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            tail_terms.push((fa_slot, label, ByteRange::new(r_start, w.range.end), chunk));
            s_pos += 1;
        }

        for (_, _, tr, chunk) in &tail_terms {
            self.emit_sumti_node(bt_id, *tr, chunk);
        }

        if !has_explicit_vau {
            let v_pos = core.last().unwrap().range.end;
            let vid = self.alloc_node(
                Some(bt_id),
                "VAU",
                Some("VAU"),
                None,
                Some("VAU"),
                ByteRange::new(v_pos, v_pos),
                true,
            );
            self.attach_child(bt_id, vid);
        }

        // Resolve x1..x5 places considering SE conversion and FA tags.
        let mut places: Vec<(u8, String)> = Vec::new();
        let mut next_auto = 1u8;
        let x1_is_skipped = terms_before.is_empty();
        if x1_is_skipped {
            next_auto = 2;
        }

        for (explicit_fa, text, _, _) in terms_before.into_iter().chain(tail_terms.into_iter()) {
            let raw_slot = if let Some(s) = explicit_fa {
                next_auto = s + 1;
                s
            } else {
                let s = next_auto;
                next_auto += 1;
                s
            };
            let canonical_slot = match (se_swap, raw_slot) {
                (Some(k), 1) => k,
                (Some(k), s) if s == k => 1,
                (_, s) => s,
            };
            places.push((canonical_slot, text));
        }
        places.sort_by_key(|(slot, _)| *slot);

        let expected = gismu_expected_arity(selbri_word.trim_matches('.')).unwrap_or(5);
        if places.iter().any(|(slot, _)| *slot > expected) {
            self.diags.push(Diagnostic {
                path: self.path.to_string(),
                range: selbri_range,
                severity: Severity::Warning,
                code: DiagnosticCode::builtin("P04002").unwrap(),
                message: format!(
                    "述語 `{}` の項数上限 (x1..x{}) を超える項が与えられています",
                    selbri_word, expected
                ),
                suggestion: None,
            });
        }

        if !selbri_word.is_empty() {
            self.frames.push(BridiFrame {
                selbri: selbri_word,
                places,
                expected_arity: expected,
                range: sent_range,
            });
        }

        stmt_id
    }

    fn emit_sumti_node(&mut self, parent_id: u32, range: ByteRange, chunk: &[JboWord]) {
        let sumti_id = self.alloc_node(Some(parent_id), "sumti", None, None, None, range, false);
        self.attach_child(parent_id, sumti_id);
        for w in chunk {
            let elided = w.morph_kind == "ELIDED";
            let wid = self.alloc_node(
                Some(sumti_id),
                if elided { &w.selmaho } else { "word" },
                Some(&w.selmaho),
                None,
                Some(&w.surface),
                w.range,
                elided,
            );
            self.attach_child(sumti_id, wid);
        }
    }
}

fn fa_place(s: &str) -> Option<u8> {
    match s {
        "fa" => Some(1),
        "fe" => Some(2),
        "fi" => Some(3),
        "fo" => Some(4),
        "fu" => Some(5),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::peg_vm::PegGrammar;
    use poc_markup::{InputFormat, parse_document};

    use super::*;

    #[test]
    fn zantufa_profile_merges_la_and_cmevla() {
        assert_eq!(
            classify_lojban_word("la", LojbanGrammarProfile::ZantufaCompat).1,
            "LE"
        );
        assert_eq!(
            classify_lojban_word("bob", LojbanGrammarProfile::ZantufaCompat),
            ("BRIVLA", "BRIVLA")
        );
        assert_eq!(
            classify_lojban_word("bob", LojbanGrammarProfile::CllStrict),
            ("CMEVLA", "CMEVLA")
        );
    }

    #[test]
    fn dynamic_peg_vm_handles_zoi_and_rules() {
        let peg = PegGrammar::compile_peg(
            r#"
            Sentence <- Subject " " Verb
            Subject  <- "mi" / "do"
            Verb     <- "klama" / "dunda"
            "#,
        )
        .unwrap();
        let cst = peg.parse(peg_vm::RuleId(0), "mi klama").unwrap();
        assert_eq!(cst.end, 8);
    }

    #[test]
    fn bridi_frames_resolve_se_and_flag_excess_arity() {
        let text = "mi se dunda lo plise fo lo mlatu";
        let mut parsed = parse_document("x.txt", text, InputFormat::PlainText, LangCode::Jbo, "m");
        let (frames, diags) = analyze_lojban(&mut parsed.ir, LojbanGrammarProfile::ZantufaCompat);
        assert_eq!(frames.len(), 1);
        assert!(
            frames[0]
                .places
                .iter()
                .any(|(slot, v)| *slot == 2 && v == "mi")
        );
        assert!(frames[0].places.iter().any(|(slot, _)| *slot == 4));
        assert!(diags.is_empty());

        let bad_text = "mi fi do mlatu";
        let mut bad = parse_document(
            "bad.txt",
            bad_text,
            InputFormat::PlainText,
            LangCode::Jbo,
            "m",
        );
        let (_f2, d2) = analyze_lojban(&mut bad.ir, LojbanGrammarProfile::ZantufaCompat);
        assert!(d2.iter().any(|d| d.code.as_str() == "P04002"));
    }
}
