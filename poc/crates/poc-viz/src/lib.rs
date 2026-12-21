#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use poc_core::ir::{DepEdge, DocumentIr, SpanKind, SyntaxNode, push_json_escaped, push_u32};
use poc_ja::JaMirrorStats;
use poc_jbo::BridiFrame;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VizLojbanOptions {
    pub show_selmaho: bool,
    pub show_bripau: bool,
    pub show_elided: bool,
}

impl Default for VizLojbanOptions {
    fn default() -> Self {
        Self {
            show_selmaho: false,
            show_bripau: false,
            show_elided: true,
        }
    }
}

/// Render Lojban syntax tree in Zantufa `gau melbi` nested-bracket notation.
pub fn format_gau_melbi(ir: &DocumentIr, opts: VizLojbanOptions) -> String {
    let mut out = String::new();
    let roots: Vec<&SyntaxNode> = ir
        .syntax_nodes
        .iter()
        .filter(|n| n.parent.is_none())
        .collect();
    for root in roots {
        if !out.is_empty() {
            out.push('\n');
        }
        render_node_brackets(&ir.syntax_nodes, root, 0, opts, &mut out);
    }
    collapse_spaces(&out)
}

fn render_node_brackets(
    all: &[SyntaxNode],
    node: &SyntaxNode,
    depth: usize,
    opts: VizLojbanOptions,
    out: &mut String,
) {
    if node.elided && !opts.show_elided {
        return;
    }

    if node.children.is_empty() {
        if let Some(surf) = &node.surface {
            if opts.show_selmaho {
                if let Some(sm) = &node.selmaho {
                    out.push_str(sm);
                    out.push(':');
                }
            }
            out.push_str(surf);
            out.push(' ');
        }
        return;
    }

    let visible_children: Vec<&SyntaxNode> = node
        .children
        .iter()
        .filter_map(|cid| all.iter().find(|n| n.id == *cid))
        .filter(|c| opts.show_elided || !c.elided)
        .collect();

    if visible_children.is_empty() {
        return;
    }

    // Drop redundant wrapper brackets around a single child node (Zantufa `delete_superfluous_brackets`).
    let single_leaf = visible_children.len() == 1 && visible_children[0].children.is_empty();
    let wrap =
        visible_children.len() > 1 && !single_leaf || (opts.show_bripau && node.bripau.is_some());

    if wrap {
        if opts.show_bripau {
            if let Some(bp) = &node.bripau {
                out.push_str(bp);
            }
        }
        let (open, close) = bracket_pair(depth);
        out.push_str(&open);
        for child in &visible_children {
            render_node_brackets(all, child, depth + 1, opts, out);
        }
        while out.ends_with(' ') {
            out.pop();
        }
        out.push_str(&close);
        out.push(' ');
    } else {
        for child in &visible_children {
            render_node_brackets(all, child, depth, opts, out);
        }
    }
}

fn bracket_pair(depth: usize) -> (String, String) {
    const OPEN: [&str; 4] = ["(", "[", "{", "<"];
    const CLOSE: [&str; 4] = [")", "]", "}", ">"];
    const SUP: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];

    let slot = depth % 4;
    let tier = depth / 4;
    if tier == 0 {
        (OPEN[slot].to_string(), CLOSE[slot].to_string())
    } else {
        let mut sup = String::new();
        let mut t = tier;
        let mut digits = Vec::new();
        while t > 0 {
            digits.push(SUP[t % 10]);
            t /= 10;
        }
        for d in digits.into_iter().rev() {
            sup.push(d);
        }
        (
            format!("{}{}", OPEN[slot], sup),
            format!("{}{}", sup, CLOSE[slot]),
        )
    }
}

fn collapse_spaces(s: &str) -> String {
    let mut out = String::new();
    let mut prev_ws = false;
    for ch in s.trim().chars() {
        if ch == ' ' {
            if !prev_ws {
                out.push(' ');
            }
            prev_ws = true;
        } else {
            out.push(ch);
            prev_ws = false;
        }
    }
    out
}

pub fn format_bridi_table(frames: &[BridiFrame]) -> String {
    let mut out = String::new();
    for (idx, f) in frames.iter().enumerate() {
        out.push_str(&format!(
            "bridi#{}: selbri={} (期待項数 max=x{})\n",
            idx + 1,
            f.selbri,
            f.expected_arity
        ));
        for (slot, val) in &f.places {
            let mark = if *slot > f.expected_arity {
                " [超過]"
            } else {
                ""
            };
            out.push_str(&format!("  x{}: {}{}\n", slot, val, mark));
        }
    }
    out
}

/// Visualize document spans, speakers, authorship, and non-literal placeholder anchors.
pub fn format_spans_tree(ir: &DocumentIr) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "DOCUMENT {} (lang={}, writing={:?})\n",
        ir.header.path,
        ir.header.default_lang.as_str(),
        ir.header.writing_mode
    ));
    for span in &ir.spans {
        let speaker = span
            .speaker
            .as_deref()
            .map(|s| format!(" speaker={}", s))
            .unwrap_or_default();
        let reg = span
            .register
            .as_deref()
            .filter(|_| span.kind == SpanKind::RubyReading)
            .map(|r| format!(" reading={}", r))
            .unwrap_or_default();
        let snippet = preview_span(ir, span.projected_range.start, span.projected_range.end);
        out.push_str(&format!(
            "├─ #{} [{}] {}..{} lang={} auth={}{}{}\n",
            span.id,
            span.kind.as_str(),
            span.source_range.start,
            span.source_range.end,
            span.lang.as_str(),
            span.authorship.as_str(),
            speaker,
            reg
        ));
        if !snippet.is_empty() {
            out.push_str(&format!("│    \"{}\"\n", snippet));
        }
    }
    if !ir.projection.placeholders.is_empty() {
        out.push_str("└─ Placeholders (7-class POS anchors)\n");
        for ph in &ir.projection.placeholders {
            out.push_str(&format!(
                "     #{} {:?} src=[{}, {}) num={} particle={} en={:?} ko_batchim={:?}\n",
                ph.id,
                ph.kind,
                ph.source_range.start,
                ph.source_range.end,
                ph.numeric_context,
                ph.followed_by_case_particle,
                ph.en_hint,
                ph.ko_batchim
            ));
        }
    }
    out
}

fn preview_span(ir: &DocumentIr, s: u32, e: u32) -> String {
    let start = s as usize;
    let end = (e as usize).min(ir.projection.projected.len());
    if start >= end {
        return String::new();
    }
    let slice = &ir.projection.projected[start..end];
    let trimmed = slice.trim();
    let mut out = String::new();
    for (idx, ch) in trimmed.chars().enumerate() {
        if idx >= 48 {
            out.push_str("...");
            break;
        }
        out.push(if ch == '\n' { ' ' } else { ch });
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DepTreeNode {
    pub token_idx: u32,
    pub id: u32,
    pub surface: String,
    pub lemma: String,
    pub pos: String,
    pub range: (u32, u32),
    pub relation: Option<&'static str>,
    pub distance: u32,
    pub children: Vec<DepTreeNode>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DepFilter {
    pub sentence_ids: Vec<u32>,
    pub span_ids: Vec<u32>,
    pub range_groups: Vec<Vec<(u32, u32)>>,
    pub text_queries: Vec<String>,
}

impl DepFilter {
    pub fn is_empty(&self) -> bool {
        self.sentence_ids.is_empty()
            && self.span_ids.is_empty()
            && self.range_groups.is_empty()
            && self.text_queries.is_empty()
    }

    pub fn matches_sentence(
        &self,
        sentence_id: u32,
        span_id: u32,
        range: (u32, u32),
        text: &str,
    ) -> bool {
        if !self.sentence_ids.is_empty() && !self.sentence_ids.contains(&sentence_id) {
            return false;
        }
        if !self.span_ids.is_empty() && !self.span_ids.contains(&span_id) {
            return false;
        }
        for group in &self.range_groups {
            let hit = group.iter().any(|&(s, e)| range.0 < e && range.1 > s);
            if !hit {
                return false;
            }
        }
        if !self.text_queries.is_empty()
            && !self.text_queries.iter().any(|q| text.contains(q.as_str()))
        {
            return false;
        }
        true
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentenceDepTree {
    pub sentence_id: u32,
    pub span_id: u32,
    pub range: (u32, u32),
    pub text: String,
    pub roots: Vec<DepTreeNode>,
}

pub fn build_dep_trees(ir: &DocumentIr) -> Vec<SentenceDepTree> {
    build_dep_trees_filtered(ir, &DepFilter::default())
}

pub fn build_dep_trees_filtered(ir: &DocumentIr, filter: &DepFilter) -> Vec<SentenceDepTree> {
    let mut trees = Vec::with_capacity(ir.sentences.len());
    for sent in &ir.sentences {
        let mut sent_text = String::new();
        for tok in ir.tokens.iter().filter(|t| t.sentence_id == sent.id) {
            sent_text.push_str(&tok.surface);
        }
        let sent_range = (sent.source_range.start, sent.source_range.end);
        if !filter.matches_sentence(sent.id, sent.span_id, sent_range, &sent_text) {
            continue;
        }

        let mut sent_deps: Vec<&DepEdge> = ir
            .deps
            .iter()
            .filter(|d| d.sentence_id == sent.id)
            .collect();
        sent_deps.sort_by_key(|d| (d.head_token_idx, d.dep_token_idx));

        let mut participating: Vec<u32> = Vec::new();
        let mut has_head: Vec<u32> = Vec::new();
        for d in &sent_deps {
            if !participating.contains(&d.dep_token_idx) {
                participating.push(d.dep_token_idx);
            }
            if !participating.contains(&d.head_token_idx) {
                participating.push(d.head_token_idx);
            }
            if !has_head.contains(&d.dep_token_idx) {
                has_head.push(d.dep_token_idx);
            }
        }
        participating.sort_unstable();

        let mut root_ids: Vec<u32> = participating
            .iter()
            .copied()
            .filter(|id| !has_head.contains(id))
            .collect();
        if root_ids.is_empty() && !participating.is_empty() {
            root_ids.push(participating[0]);
        }

        let mut visited: Vec<u32> = Vec::new();
        let mut roots = Vec::with_capacity(root_ids.len());
        for root_idx in root_ids {
            if !visited.contains(&root_idx) {
                roots.push(build_dep_node(
                    ir,
                    &sent_deps,
                    root_idx,
                    None,
                    0,
                    &mut visited,
                ));
            }
        }
        for &idx in &participating {
            if !visited.contains(&idx) {
                roots.push(build_dep_node(ir, &sent_deps, idx, None, 0, &mut visited));
            }
        }

        trees.push(SentenceDepTree {
            sentence_id: sent.id,
            span_id: sent.span_id,
            range: sent_range,
            text: sent_text,
            roots,
        });
    }
    trees
}

fn build_dep_node(
    ir: &DocumentIr,
    sent_deps: &[&DepEdge],
    token_idx: u32,
    relation: Option<&'static str>,
    distance: u32,
    visited: &mut Vec<u32>,
) -> DepTreeNode {
    visited.push(token_idx);
    let tok = ir.tokens.get(token_idx as usize);
    let mut children_edges: Vec<&DepEdge> = sent_deps
        .iter()
        .copied()
        .filter(|d| d.head_token_idx == token_idx && !visited.contains(&d.dep_token_idx))
        .collect();
    children_edges.sort_by_key(|d| d.dep_token_idx);

    let mut children = Vec::with_capacity(children_edges.len());
    for edge in children_edges {
        if !visited.contains(&edge.dep_token_idx) {
            children.push(build_dep_node(
                ir,
                sent_deps,
                edge.dep_token_idx,
                Some(edge.relation),
                edge.distance,
                visited,
            ));
        }
    }

    DepTreeNode {
        token_idx,
        id: tok.map(|t| t.id).unwrap_or(token_idx),
        surface: tok
            .map(|t| t.surface.clone())
            .unwrap_or_else(|| "?".to_string()),
        lemma: tok
            .map(|t| t.lemma.clone())
            .unwrap_or_else(|| "?".to_string()),
        pos: tok
            .map(|t| t.pos_detail.clone())
            .unwrap_or_else(|| "?".to_string()),
        range: tok
            .map(|t| (t.source_range.start, t.source_range.end))
            .unwrap_or((0, 0)),
        relation,
        distance,
        children,
    }
}

pub fn format_deps_tree(ir: &DocumentIr) -> String {
    format_deps_tree_filtered(ir, &DepFilter::default())
}

pub fn format_deps_tree_filtered(ir: &DocumentIr, filter: &DepFilter) -> String {
    let trees = build_dep_trees_filtered(ir, filter);
    let mut out = String::new();
    if trees.is_empty() {
        out.push_str("(no matching sentences)\n");
        return out;
    }
    for sent in &trees {
        out.push_str(&format!(
            "Sentence #{} (span={}, [{}, {})): {}\n",
            sent.sentence_id, sent.span_id, sent.range.0, sent.range.1, sent.text
        ));
        if sent.roots.is_empty() {
            out.push_str("  (no dependencies)\n");
            continue;
        }
        for root in &sent.roots {
            out.push_str(&format!(
                "  [{}] {} ({})\n",
                root.id, root.surface, root.pos
            ));
            let len = root.children.len();
            for (idx, child) in root.children.iter().enumerate() {
                render_dep_text_node(child, "  ", idx + 1 == len, &mut out);
            }
        }
    }
    out
}

fn render_dep_text_node(node: &DepTreeNode, prefix: &str, is_last: bool, out: &mut String) {
    let branch = if is_last { "└─ " } else { "├─ " };
    let rel = node.relation.unwrap_or("dep");
    out.push_str(&format!(
        "{}{}{} (dist={}): [{}] {} ({})\n",
        prefix, branch, rel, node.distance, node.id, node.surface, node.pos
    ));
    let mut child_prefix = String::from(prefix);
    child_prefix.push_str(if is_last { "   " } else { "│  " });
    let len = node.children.len();
    for (idx, child) in node.children.iter().enumerate() {
        render_dep_text_node(child, &child_prefix, idx + 1 == len, out);
    }
}

fn escape_mermaid_label(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("#quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\n' | '\r' => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

pub fn format_deps_mermaid(ir: &DocumentIr) -> String {
    format_deps_mermaid_filtered(ir, &DepFilter::default())
}

pub fn format_deps_mermaid_filtered(ir: &DocumentIr, filter: &DepFilter) -> String {
    let trees = build_dep_trees_filtered(ir, filter);
    let mut out = String::from("flowchart TD\n");
    if trees.is_empty() {
        out.push_str("  %% no matching sentences\n");
        return out;
    }
    let mut any_edge = false;
    for sent in &trees {
        if sent.roots.is_empty() {
            out.push_str(&format!(
                "  %% Sentence #{} [{}, {}): no dependencies\n",
                sent.sentence_id, sent.range.0, sent.range.1
            ));
            continue;
        }
        any_edge = true;
        out.push_str(&format!(
            "  subgraph S{}[\"Sentence #{} [{}, {})\"]\n",
            sent.sentence_id, sent.sentence_id, sent.range.0, sent.range.1
        ));
        for root in &sent.roots {
            render_dep_mermaid_node(root, &mut out);
        }
        out.push_str("  end\n");
    }
    if !any_edge && trees.is_empty() {
        out.push_str("  %% no dependencies\n");
    }
    out
}

fn render_dep_mermaid_node(node: &DepTreeNode, out: &mut String) {
    let label = escape_mermaid_label(&format!("[{}] {} ({})", node.id, node.surface, node.pos));
    out.push_str(&format!("    T{}[\"{}\"]\n", node.token_idx, label));
    for child in &node.children {
        render_dep_mermaid_node(child, out);
        let rel = child.relation.unwrap_or("dep");
        out.push_str(&format!(
            "    T{} -- \"{} (dist={})\" --> T{}\n",
            node.token_idx, rel, child.distance, child.token_idx
        ));
    }
}

pub fn format_deps_json(ir: &DocumentIr) -> String {
    format_deps_json_filtered(ir, &DepFilter::default())
}

pub fn format_deps_json_filtered(ir: &DocumentIr, filter: &DepFilter) -> String {
    let trees = build_dep_trees_filtered(ir, filter);
    let mut out = String::from("{\n  \"path\": \"");
    push_json_escaped(&mut out, &ir.header.path);
    out.push_str("\",\n  \"lang\": \"");
    out.push_str(ir.header.default_lang.as_str());
    out.push_str("\",\n  \"sentences\": [");
    for (s_idx, sent) in trees.iter().enumerate() {
        if s_idx > 0 {
            out.push(',');
        }
        out.push_str("\n    {\n      \"sentence_id\": ");
        push_u32(&mut out, sent.sentence_id);
        out.push_str(",\n      \"span_id\": ");
        push_u32(&mut out, sent.span_id);
        out.push_str(",\n      \"range\": [");
        push_u32(&mut out, sent.range.0);
        out.push_str(", ");
        push_u32(&mut out, sent.range.1);
        out.push_str("],\n      \"text\": \"");
        push_json_escaped(&mut out, &sent.text);
        out.push_str("\",\n      \"roots\": [");
        for (r_idx, root) in sent.roots.iter().enumerate() {
            if r_idx > 0 {
                out.push(',');
            }
            out.push('\n');
            render_dep_json_node(root, 4, &mut out);
        }
        if !sent.roots.is_empty() {
            out.push_str("\n      ");
        }
        out.push_str("]\n    }");
    }
    if !trees.is_empty() {
        out.push_str("\n  ");
    }
    out.push_str("]\n}\n");
    out
}

fn render_dep_json_node(node: &DepTreeNode, indent_level: usize, out: &mut String) {
    let pad = "  ".repeat(indent_level);
    let inner = "  ".repeat(indent_level + 1);
    out.push_str(&pad);
    out.push_str("{\n");
    out.push_str(&inner);
    out.push_str("\"token_idx\": ");
    push_u32(out, node.token_idx);
    out.push_str(",\n");
    out.push_str(&inner);
    out.push_str("\"id\": ");
    push_u32(out, node.id);
    out.push_str(",\n");
    out.push_str(&inner);
    out.push_str("\"surface\": \"");
    push_json_escaped(out, &node.surface);
    out.push_str("\",\n");
    out.push_str(&inner);
    out.push_str("\"lemma\": \"");
    push_json_escaped(out, &node.lemma);
    out.push_str("\",\n");
    out.push_str(&inner);
    out.push_str("\"pos\": \"");
    push_json_escaped(out, &node.pos);
    out.push_str("\",\n");
    out.push_str(&inner);
    out.push_str("\"range\": [");
    push_u32(out, node.range.0);
    out.push_str(", ");
    push_u32(out, node.range.1);
    out.push_str("],\n");
    out.push_str(&inner);
    out.push_str("\"relation\": ");
    match node.relation {
        Some(rel) => {
            out.push('"');
            push_json_escaped(out, rel);
            out.push('"');
        }
        None => out.push_str("null"),
    }
    out.push_str(",\n");
    out.push_str(&inner);
    out.push_str("\"distance\": ");
    push_u32(out, node.distance);
    out.push_str(",\n");
    out.push_str(&inner);
    out.push_str("\"children\": [");
    for (c_idx, child) in node.children.iter().enumerate() {
        if c_idx > 0 {
            out.push(',');
        }
        out.push('\n');
        render_dep_json_node(child, indent_level + 2, out);
    }
    if !node.children.is_empty() {
        out.push('\n');
        out.push_str(&inner);
    }
    out.push_str("]\n");
    out.push_str(&pad);
    out.push('}');
}

pub fn format_mermaid(ir: &DocumentIr) -> String {
    let mut out = String::from("flowchart TD\n");
    out.push_str("  DOC[\"Document\"]\n");
    for span in &ir.spans {
        let label = preview_span(ir, span.projected_range.start, span.projected_range.end)
            .replace('"', "'");
        out.push_str(&format!(
            "  S{}[\"{}: {}\"]\n  DOC --> S{}\n",
            span.id,
            span.kind.as_str(),
            label,
            span.id
        ));
    }
    for edge in &ir.deps {
        let dep_s = ir
            .tokens
            .get(edge.dep_token_idx as usize)
            .map(|t| t.surface.as_str())
            .unwrap_or("?");
        let head_s = ir
            .tokens
            .get(edge.head_token_idx as usize)
            .map(|t| t.surface.as_str())
            .unwrap_or("?");
        out.push_str(&format!(
            "  T{}[\"{}\"] -- \"{} ({})\" --> T{}[\"{}\"]\n",
            edge.dep_token_idx, dep_s, edge.relation, edge.distance, edge.head_token_idx, head_s
        ));
    }
    for node in &ir.syntax_nodes {
        for &child in &node.children {
            let lbl = node
                .surface
                .as_deref()
                .unwrap_or(&node.label)
                .replace('"', "'");
            out.push_str(&format!("  N{}[\"{}\"] --> N{}\n", node.id, lbl, child));
        }
    }
    out
}

pub fn format_mirror_report(stats: &JaMirrorStats) -> String {
    let kanji_permille = if stats.prose_chars == 0 {
        0
    } else {
        (stats.kanji_chars * 1000) / stats.prose_chars
    };
    format!(
        "=== 言語分布の鏡 (Japanese Mirror) ===\n文数: {}, トークン数: {}\n常体 (だ/である): {}, 敬体 (です/ます): {}\n漢字率: {}.{}%\nら抜き観測数: {}, さ入れ観測数: {}\n低頻度遷移: {}\n未知語候補: {:?}",
        stats.sentence_count,
        stats.token_count,
        stats.da_dearu_count,
        stats.desu_masu_count,
        kanji_permille / 10,
        kanji_permille % 10,
        stats.ra_nuki_count,
        stats.sa_ire_count,
        stats.low_prob_transitions,
        stats.unknown_words
    )
}

#[cfg(test)]
mod tests {
    use poc_core::ir::LangCode;
    use poc_jbo::{LojbanGrammarProfile, analyze_lojban};
    use poc_markup::{InputFormat, parse_document};

    use super::*;

    #[test]
    fn gau_melbi_toggles_elided_terminators_and_selmaho() {
        let text = "mi viska lo mlatu";
        let mut parsed = parse_document("x.txt", text, InputFormat::PlainText, LangCode::Jbo, "m");
        let _ = analyze_lojban(&mut parsed.ir, LojbanGrammarProfile::ZantufaCompat);

        let with_elided = format_gau_melbi(&parsed.ir, VizLojbanOptions::default());
        assert!(with_elided.contains("CU"));
        assert!(with_elided.contains("VAU"));

        let no_elided = format_gau_melbi(
            &parsed.ir,
            VizLojbanOptions {
                show_selmaho: true,
                show_bripau: true,
                show_elided: false,
            },
        );
        assert!(!no_elided.contains("VAU"));
        assert!(no_elided.contains("BH"));
        assert!(no_elided.contains("BT"));
        assert!(no_elided.contains("KOhA:mi"));
    }

    #[test]
    fn dep_tree_formats_nested_text_mermaid_and_json() {
        use poc_ja::{JaDictionaryStack, JaModelWeights, analyze_japanese};

        let text = "曖昧な声を漏らした。";
        let mut parsed = parse_document("dep.md", text, InputFormat::Markdown, LangCode::Ja, "m");
        let dict = JaDictionaryStack::standard_minimal();
        let model = JaModelWeights::neutral_base();
        let _ = analyze_japanese(&mut parsed.ir, &dict, &model);

        let text_out = format_deps_tree(&parsed.ir);
        assert!(text_out.contains("漏らし (動詞-一般)"));
        assert!(text_out.contains("└─ obj (dist=1): [2] 声"));
        assert!(text_out.contains("└─ amod (dist=1): [0] 曖昧"));

        let mermaid_out = format_deps_mermaid(&parsed.ir);
        assert!(mermaid_out.starts_with("flowchart TD\n"));
        assert!(mermaid_out.contains("subgraph S0["));
        assert!(mermaid_out.contains("-- \"obj (dist=1)\" -->"));
        assert!(mermaid_out.contains("-- \"amod (dist=1)\" -->"));

        let json_out = format_deps_json(&parsed.ir);
        assert!(json_out.contains("\"path\": \"dep.md\""));
        assert!(json_out.contains("\"relation\": \"obj\""));
        assert!(json_out.contains("\"relation\": \"amod\""));
        assert!(json_out.contains("\"surface\": \"曖昧\""));
    }

    #[test]
    fn dep_filter_selects_sentences_spans_ranges_and_text() {
        use alloc::vec;
        use poc_ja::{JaDictionaryStack, JaModelWeights, analyze_japanese};

        let text = "私は鏡を見る。あなたは猫を見る。\n\n別の段落で漢字を書く。";
        let mut parsed = parse_document("sel.md", text, InputFormat::Markdown, LangCode::Ja, "m");
        let dict = JaDictionaryStack::standard_minimal();
        let model = JaModelWeights::neutral_base();
        let _ = analyze_japanese(&mut parsed.ir, &dict, &model);

        let by_sent = DepFilter {
            sentence_ids: vec![1],
            ..DepFilter::default()
        };
        let t1 = format_deps_tree_filtered(&parsed.ir, &by_sent);
        assert!(t1.contains("Sentence #1"));
        assert!(!t1.contains("Sentence #0"));
        assert!(!t1.contains("Sentence #2"));

        let by_query = DepFilter {
            text_queries: vec!["漢字".to_string()],
            ..DepFilter::default()
        };
        let tq = format_deps_json_filtered(&parsed.ir, &by_query);
        assert!(tq.contains("\"sentence_id\": 2"));
        assert!(!tq.contains("\"sentence_id\": 0"));

        let empty_group = DepFilter {
            range_groups: vec![Vec::new()],
            ..DepFilter::default()
        };
        let tm = format_deps_mermaid_filtered(&parsed.ir, &empty_group);
        assert!(tm.contains("no matching sentences"));
    }
}
