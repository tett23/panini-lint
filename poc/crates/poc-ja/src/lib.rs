#![no_std]

extern crate alloc;

pub mod ja_usage;
pub mod sys_dict;

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

use crate::sys_dict::{CompiledSystemDict, SysDictHit};

use poc_core::diag::{Diagnostic, DiagnosticCode, Severity};
use poc_core::hash::{Sha256, hex_digest};
use poc_core::ir::{Authorship, DepEdge, DocumentIr, LangCode, PosCategory, SpanKind, Token};
use poc_core::placeholder::PlaceholderKind;
use poc_core::span::ByteRange;
use poc_core::trace::{self, NoTrace, TraceDecision, TraceSink};
use poc_core::vm::{
    PrhRule, ScopePolicy, TokenMatcher, TokenPairGuard, TokenSequenceRule, UnifiedMatchVm,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DictEntry {
    pub entry_id: u32,
    pub surface: String,
    pub pos: PosCategory,
    pub pos_detail: String,
    pub lemma: String,
    pub conj_form: String,
    /// Fixed-point score in milli-units (higher = preferred).
    pub unigram_milli: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JaDictionaryStack {
    pub system: Vec<DictEntry>,
    pub compiled_system: Option<Arc<CompiledSystemDict>>,
    pub user: Vec<DictEntry>,
    pub vocab_lock: Vec<String>,
}

impl Default for JaDictionaryStack {
    fn default() -> Self {
        Self::standard_minimal()
    }
}

impl JaDictionaryStack {
    /// Attach a compiled `PANDICT1` (`SudachiDict-small` etc.) binary system dictionary.
    pub fn with_compiled_system(mut self, sys: Arc<CompiledSystemDict>) -> Self {
        self.compiled_system = Some(sys);
        self
    }

    /// Representative built-in Japanese lexical entries (fallback when no `.dict` file is loaded).
    /// Scores use negative log-cost milli-units matching `SudachiDict` (`-cost`).
    pub fn standard_minimal() -> Self {
        let mut id = 1u32;
        let mut add = |s: &str, p: PosCategory, pd: &str, l: &str, cf: &str, u: i32| {
            let e = DictEntry {
                entry_id: id,
                surface: s.to_string(),
                pos: p,
                pos_detail: pd.to_string(),
                lemma: l.to_string(),
                conj_form: cf.to_string(),
                unigram_milli: u,
            };
            id += 1;
            e
        };
        let system = vec![
            // Case & topic particles
            add("が", PosCategory::Particle, "助詞-格助詞", "が", "*", -4785),
            add("を", PosCategory::Particle, "助詞-格助詞", "を", "*", -4500),
            add("に", PosCategory::Particle, "助詞-格助詞", "に", "*", -4481),
            add("で", PosCategory::Particle, "助詞-格助詞", "で", "*", -4934),
            add("と", PosCategory::Particle, "助詞-格助詞", "と", "*", -4284),
            add("へ", PosCategory::Particle, "助詞-格助詞", "へ", "*", -5200),
            add("は", PosCategory::Particle, "助詞-係助詞", "は", "*", -4200),
            add("も", PosCategory::Particle, "助詞-係助詞", "も", "*", -4800),
            add("の", PosCategory::Particle, "助詞-連体化", "の", "*", -3360),
            // Auxiliaries & copula
            add(
                "だ",
                PosCategory::AuxiliaryVerb,
                "助動詞",
                "だ",
                "終止形",
                -5733,
            ),
            add(
                "である",
                PosCategory::AuxiliaryVerb,
                "助動詞",
                "である",
                "終止形",
                -5800,
            ),
            add(
                "です",
                PosCategory::AuxiliaryVerb,
                "助動詞",
                "です",
                "終止形",
                -5620,
            ),
            add(
                "ます",
                PosCategory::AuxiliaryVerb,
                "助動詞",
                "ます",
                "終止形",
                -5620,
            ),
            add(
                "れ",
                PosCategory::AuxiliaryVerb,
                "助動詞",
                "れる",
                "連用形",
                -6200,
            ),
            add(
                "させ",
                PosCategory::AuxiliaryVerb,
                "助動詞",
                "させる",
                "連用形",
                -6200,
            ),
            add(
                "ませ",
                PosCategory::AuxiliaryVerb,
                "助動詞",
                "ます",
                "未然形",
                -6200,
            ),
            add(
                "まし",
                PosCategory::AuxiliaryVerb,
                "助動詞",
                "ます",
                "連用形",
                -6200,
            ),
            add(
                "でし",
                PosCategory::AuxiliaryVerb,
                "助動詞",
                "です",
                "連用形",
                -6200,
            ),
            add(
                "ん",
                PosCategory::AuxiliaryVerb,
                "助動詞",
                "ぬ",
                "終止形",
                -6800,
            ),
            add(
                "られる",
                PosCategory::AuxiliaryVerb,
                "助動詞",
                "られる",
                "終止形",
                -6000,
            ),
            add(
                "れる",
                PosCategory::AuxiliaryVerb,
                "助動詞",
                "れる",
                "終止形",
                -6100,
            ),
            add(
                "させる",
                PosCategory::AuxiliaryVerb,
                "助動詞",
                "させる",
                "終止形",
                -6200,
            ),
            // Verbs & nouns
            add(
                "胸",
                PosCategory::NounGeneral,
                "名詞-普通名詞-一般",
                "胸",
                "*",
                -3764,
            ),
            add(
                "同時",
                PosCategory::NounGeneral,
                "名詞-普通名詞-一般",
                "同時",
                "*",
                -4612,
            ),
            add(
                "日和",
                PosCategory::NounGeneral,
                "名詞-普通名詞-一般",
                "日和",
                "*",
                -5822,
            ),
            add(
                "ただ",
                PosCategory::NounGeneral,
                "名詞-普通名詞-一般",
                "只",
                "*",
                -5631,
            ),
            add(
                "楽しま",
                PosCategory::Verb,
                "動詞-一般",
                "楽しむ",
                "未然形",
                -9263,
            ),
            add(
                "せる",
                PosCategory::AuxiliaryVerb,
                "助動詞",
                "せる",
                "連体形",
                -9641,
            ),
            add(
                "こんな",
                PosCategory::NounGeneral,
                "連体詞",
                "こんな",
                "*",
                -6364,
            ),
            add(
                "思え",
                PosCategory::Verb,
                "動詞-一般",
                "思える",
                "未然形",
                -8199,
            ),
            add(
                "なかっ",
                PosCategory::Adjective,
                "形容詞-非自立可能",
                "ない",
                "連用形",
                -6923,
            ),
            add(
                "顔",
                PosCategory::NounGeneral,
                "名詞-普通名詞-一般",
                "顔",
                "*",
                -6366,
            ),
            add(
                "うずめ",
                PosCategory::Verb,
                "動詞-一般",
                "うずめる",
                "連用形",
                -11413,
            ),
            add(
                "撫でる",
                PosCategory::Verb,
                "動詞-一般",
                "撫でる",
                "連体形",
                -9620,
            ),
            add(
                "たび",
                PosCategory::NounGeneral,
                "名詞-普通名詞-助数詞可能",
                "度",
                "*",
                -5632,
            ),
            add(
                "肩",
                PosCategory::NounGeneral,
                "名詞-普通名詞-一般",
                "肩",
                "*",
                -7913,
            ),
            add(
                "震わせ",
                PosCategory::Verb,
                "動詞-一般",
                "震わせる",
                "連用形",
                -8839,
            ),
            add(
                "曖昧",
                PosCategory::Adjective,
                "形状詞-一般",
                "曖昧",
                "*",
                -7793,
            ),
            add(
                "な",
                PosCategory::AuxiliaryVerb,
                "助動詞",
                "だ",
                "連体形",
                -6908,
            ),
            add(
                "声",
                PosCategory::NounGeneral,
                "名詞-普通名詞-一般",
                "声",
                "*",
                -5450,
            ),
            add(
                "漏らし",
                PosCategory::Verb,
                "動詞-一般",
                "漏らす",
                "連用形",
                -8963,
            ),
            add(
                "先輩",
                PosCategory::NounGeneral,
                "名詞-普通名詞-一般",
                "先輩",
                "*",
                -6739,
            ),
            add(
                "急",
                PosCategory::NounGeneral,
                "名詞-普通名詞-形状詞可能",
                "急",
                "*",
                -6652,
            ),
            add(
                "冷静",
                PosCategory::NounGeneral,
                "名詞-普通名詞-形状詞可能",
                "冷静",
                "*",
                -7249,
            ),
            add(
                "になっ",
                PosCategory::Verb,
                "動詞-一般",
                "になう",
                "連用形",
                -12628,
            ),
            add(
                "た",
                PosCategory::AuxiliaryVerb,
                "助動詞",
                "た",
                "連体形",
                -7738,
            ),
            add(
                "みたい",
                PosCategory::Adjective,
                "形状詞-助動詞語幹",
                "みたい",
                "*",
                -6882,
            ),
            add(
                "て",
                PosCategory::Particle,
                "助詞-接続助詞",
                "て",
                "*",
                -6139,
            ),
            add(
                "けど",
                PosCategory::Particle,
                "助詞-接続助詞",
                "けれど",
                "*",
                -6902,
            ),
            add(
                "する",
                PosCategory::Verb,
                "動詞-サ変",
                "する",
                "終止形",
                -5200,
            ),
            add(
                "いう",
                PosCategory::Verb,
                "動詞-一般",
                "いう",
                "連体形",
                -5928,
            ),
            add("そう", PosCategory::NounGeneral, "副詞", "そう", "*", -4066),
            add(
                "そんな",
                PosCategory::NounGeneral,
                "連体詞",
                "そんな",
                "*",
                -6523,
            ),
            add(
                "真似",
                PosCategory::NounGeneral,
                "名詞-普通名詞-サ変可能",
                "真似",
                "*",
                -6435,
            ),
            add(
                "真似事",
                PosCategory::NounGeneral,
                "名詞-普通名詞-一般",
                "真似事",
                "*",
                -7861,
            ),
            add(
                "東京",
                PosCategory::NounProper,
                "名詞-固有名詞-地名",
                "東京",
                "*",
                -2816,
            ),
            add(
                "述べる",
                PosCategory::Verb,
                "動詞-一段",
                "述べる",
                "終止形",
                -6800,
            ),
            add(
                "食べ",
                PosCategory::Verb,
                "動詞-一段",
                "食べる",
                "連用形",
                -7100,
            ),
            add(
                "食べれ",
                PosCategory::Verb,
                "動詞-一段-ら抜き候補",
                "食べれる",
                "連用形",
                -9100,
            ),
            add(
                "来",
                PosCategory::Verb,
                "動詞-カ変",
                "来る",
                "未然形",
                -7300,
            ),
            add(
                "見",
                PosCategory::Verb,
                "動詞-一段",
                "見る",
                "連用形",
                -7600,
            ),
            add(
                "見る",
                PosCategory::Verb,
                "動詞-一段",
                "見る",
                "終止形",
                -6200,
            ),
            add(
                "見れる",
                PosCategory::Verb,
                "動詞-一段-ら抜き候補",
                "見れる",
                "終止形",
                -9108,
            ),
            add(
                "食べれる",
                PosCategory::Verb,
                "動詞-一段-ら抜き候補",
                "食べれる",
                "終止形",
                -9200,
            ),
            add(
                "食べられる",
                PosCategory::Verb,
                "動詞-一段",
                "食べる",
                "可能終止",
                -6800,
            ),
            add(
                "書く",
                PosCategory::Verb,
                "動詞-五段",
                "書く",
                "終止形",
                -6800,
            ),
            add(
                "書か",
                PosCategory::Verb,
                "動詞-五段",
                "書く",
                "未然形",
                -7200,
            ),
            add(
                "書かさ",
                PosCategory::Verb,
                "動詞-五段-さ入れ候補",
                "書かす",
                "未然形",
                -11128,
            ),
            add(
                "読ま",
                PosCategory::Verb,
                "動詞-五段",
                "読む",
                "未然形",
                -7200,
            ),
            add(
                "読む",
                PosCategory::Verb,
                "動詞-五段",
                "読む",
                "終止形",
                -6600,
            ),
            add(
                "漢字",
                PosCategory::NounGeneral,
                "名詞-一般",
                "漢字",
                "*",
                -6000,
            ),
            add(
                "語",
                PosCategory::NounGeneral,
                "名詞-一般",
                "語",
                "*",
                -6200,
            ),
            add(
                "言葉",
                PosCategory::NounGeneral,
                "名詞-一般",
                "言葉",
                "*",
                -6000,
            ),
            add(
                "第",
                PosCategory::NounNumeral,
                "接頭詞-数接続",
                "第",
                "*",
                -5800,
            ),
            add(
                "版",
                PosCategory::Counter,
                "名詞-接尾-助数詞",
                "版",
                "*",
                -5900,
            ),
            add(
                "年",
                PosCategory::Counter,
                "名詞-接尾-助数詞",
                "年",
                "*",
                -5800,
            ),
            add(
                "章",
                PosCategory::Counter,
                "名詞-接尾-助数詞",
                "章",
                "*",
                -5900,
            ),
            add(
                "今日",
                PosCategory::NounGeneral,
                "名詞-副詞可能",
                "今日",
                "*",
                -6000,
            ),
            add(
                "私",
                PosCategory::NounGeneral,
                "名詞-代名詞",
                "私",
                "*",
                -5900,
            ),
            add(
                "わたし",
                PosCategory::NounGeneral,
                "名詞-代名詞",
                "わたし",
                "*",
                -8155,
            ),
            add(
                "わたしたち",
                PosCategory::NounGeneral,
                "名詞-代名詞",
                "わたしたち",
                "*",
                -6500,
            ),
            add(
                "たち",
                PosCategory::NounGeneral,
                "名詞-接尾-人名",
                "たち",
                "*",
                -6200,
            ),
            add(
                "こと",
                PosCategory::NounGeneral,
                "名詞-非自立-一般",
                "こと",
                "*",
                -3493,
            ),
            add(
                "もの",
                PosCategory::NounGeneral,
                "名詞-非自立-一般",
                "もの",
                "*",
                -5199,
            ),
            add(
                "とき",
                PosCategory::NounGeneral,
                "名詞-非自立-副詞可能",
                "とき",
                "*",
                -5600,
            ),
            add(
                "ところ",
                PosCategory::NounGeneral,
                "名詞-非自立-一般",
                "ところ",
                "*",
                -5600,
            ),
            add(
                "ため",
                PosCategory::NounGeneral,
                "名詞-非自立-副詞可能",
                "ため",
                "*",
                -5600,
            ),
            add(
                "だけ",
                PosCategory::Particle,
                "助詞-副助詞",
                "だけ",
                "*",
                -5947,
            ),
            add(
                "ない",
                PosCategory::AuxiliaryVerb,
                "助動詞",
                "ない",
                "終止形",
                -5855,
            ),
            add(
                "いる",
                PosCategory::Verb,
                "動詞-非自立",
                "いる",
                "終止形",
                -6000,
            ),
            add(
                "ある",
                PosCategory::Verb,
                "動詞-自立",
                "ある",
                "終止形",
                -6000,
            ),
            add(
                "なる",
                PosCategory::Verb,
                "動詞-自立",
                "なる",
                "終止形",
                -6000,
            ),
            add(
                "できる",
                PosCategory::Verb,
                "動詞-自立",
                "できる",
                "終止形",
                -5900,
            ),
            add(
                "映る",
                PosCategory::Verb,
                "動詞-五段",
                "映る",
                "終止形",
                -9786,
            ),
            add(
                "鏡",
                PosCategory::NounGeneral,
                "名詞-一般",
                "鏡",
                "*",
                -7000,
            ),
            add(
                "猫",
                PosCategory::NounGeneral,
                "名詞-一般",
                "猫",
                "*",
                -6000,
            ),
            add(
                "青い",
                PosCategory::Adjective,
                "形容詞-自立",
                "青い",
                "終止形",
                -7200,
            ),
            add(
                "高い",
                PosCategory::Adjective,
                "形容詞-自立",
                "高い",
                "終止形",
                -7200,
            ),
            add(
                "可愛い",
                PosCategory::Adjective,
                "形容詞-自立",
                "可愛い",
                "連体形",
                -7207,
            ),
            add(
                "かわいい",
                PosCategory::Adjective,
                "形容詞-自立",
                "かわいい",
                "連体形",
                -9055,
            ),
            add(
                "小さい",
                PosCategory::Adjective,
                "形容詞-自立",
                "小さい",
                "連体形",
                -8677,
            ),
            add(
                "大きい",
                PosCategory::Adjective,
                "形容詞-自立",
                "大きい",
                "連体形",
                -7200,
            ),
            add(
                "好き",
                PosCategory::Adjective,
                "名詞-形容動詞語幹",
                "好き",
                "*",
                -6503,
            ),
            add(
                "女の子",
                PosCategory::NounGeneral,
                "名詞-一般",
                "女の子",
                "*",
                -5731,
            ),
            add(
                "男の子",
                PosCategory::NounGeneral,
                "名詞-一般",
                "男の子",
                "*",
                -6200,
            ),
            add(
                "空",
                PosCategory::NounGeneral,
                "名詞-一般",
                "空",
                "*",
                -6800,
            ),
            add(
                "非常",
                PosCategory::NounGeneral,
                "名詞-形容動詞語幹",
                "非常",
                "*",
                -7200,
            ),
            add("に", PosCategory::Particle, "助詞-副詞化", "に", "*", -5800),
            add(
                "非常に",
                PosCategory::NounGeneral,
                "副詞-一般",
                "非常に",
                "*",
                -6200,
            ),
            add(
                "大きな",
                PosCategory::NounGeneral,
                "連体詞",
                "大きな",
                "*",
                -6500,
            ),
            add(
                "きれいな",
                PosCategory::NounGeneral,
                "連体詞",
                "きれいな",
                "*",
                -6500,
            ),
            // Punctuation
            add("。", PosCategory::Symbol, "記号-句点", "。", "*", -1000),
            add("、", PosCategory::Symbol, "記号-読点", "、", "*", -1000),
            add("「", PosCategory::Symbol, "記号-括弧開", "「", "*", -1000),
            add("」", PosCategory::Symbol, "記号-括弧閉", "」", "*", -1000),
        ];
        Self {
            system,
            compiled_system: None,
            user: Vec::new(),
            vocab_lock: Vec::new(),
        }
    }

    /// Whether fused potentials come from the `ら抜き候補` marks of a `PANDAT04` dictionary
    /// alone, without guessing from the verb forms in the dictionary (ADR 0007).
    pub fn marks_fused_potentials(&self) -> bool {
        self.compiled_system
            .as_ref()
            .is_some_and(|sys| sys.format() == sys_dict::DictFormat::Pandat04)
    }

    fn best_verb_form<'a>(
        &'a self,
        surface: &'a str,
        accepts: impl Fn(&str) -> bool,
    ) -> Option<&'a str> {
        if let Some(compiled) = &self.compiled_system {
            let mut hits = Vec::new();
            compiled.lookup_prefixes(surface, &mut hits);
            return hits
                .into_iter()
                .filter(|e| {
                    e.surface == surface && e.pos == PosCategory::Verb && accepts(e.conj_form)
                })
                .max_by_key(|e| e.score_milli)
                .map(|e| e.lemma);
        }
        self.system
            .iter()
            .filter(|e| e.surface == surface && e.pos == PosCategory::Verb && accepts(&e.conj_form))
            .max_by_key(|e| e.unigram_milli)
            .map(|e| e.lemma.as_str())
    }

    pub fn add_vocab_lock(&mut self, word: &str) {
        if !self.vocab_lock.iter().any(|w| w == word) {
            self.vocab_lock.push(word.to_string());
        }
    }

    pub fn add_user_word(&mut self, surface: &str, pos: PosCategory, lemma: &str) {
        let next_id = 10_000 + self.user.len() as u32;
        self.user.push(DictEntry {
            entry_id: next_id,
            surface: surface.to_string(),
            pos,
            pos_detail: pos.as_str().to_string(),
            lemma: lemma.to_string(),
            conj_form: "*".to_string(),
            unigram_milli: -1000,
        });
    }
}

/// Deterministic frozen bigram + unigram statistical model using fixed-point `i32`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JaModelWeights {
    pub profile_id: String,
    pub seed: u64,
    pub vocab_bonus_milli: BTreeMap<String, i32>,
    pub bigram_bonus_milli: BTreeMap<String, i32>,
    pub training_token_count: u32,
}

impl JaModelWeights {
    pub fn neutral_base() -> Self {
        Self {
            profile_id: "neutral".to_string(),
            seed: 42,
            vocab_bonus_milli: BTreeMap::new(),
            bigram_bonus_milli: BTreeMap::new(),
            training_token_count: 0,
        }
    }

    /// Deterministically train weights from IR documents, excluding quote and `author=other`.
    pub fn train_from_irs(profile_id: &str, seed: u64, docs: &[DocumentIr]) -> Self {
        let mut unigram_counts: BTreeMap<String, u32> = BTreeMap::new();
        let mut bigram_counts: BTreeMap<String, u32> = BTreeMap::new();
        let mut total = 0u32;

        // Deterministic file ordering by path.
        let mut indices: Vec<usize> = (0..docs.len()).collect();
        indices.sort_by(|&a, &b| docs[a].header.path.cmp(&docs[b].header.path));

        for idx in indices {
            let doc = &docs[idx];
            // Group tokens by sentence_id in O(T) + span flags in O(spans).
            let max_span_id = doc.spans.iter().map(|s| s.id as usize).max().unwrap_or(0);
            let mut train_span = vec![false; max_span_id + 1];
            for s in &doc.spans {
                train_span[s.id as usize] = !s.exclude_from_training
                    && s.authorship != Authorship::Other
                    && s.lang == LangCode::Ja;
            }
            let excluded_inline = |t: &Token| -> bool {
                if doc.inline_registers.is_empty() {
                    return false;
                }
                let src_r = doc.projection.to_source_range(t.projected_range);
                doc.inline_registers.iter().any(|r| {
                    r.exclude_from_training
                        && src_r.start < r.source_range.end
                        && src_r.end > r.source_range.start
                })
            };
            let num_sents = doc.sentences.len();
            let mut by_sent: Vec<Vec<&Token>> = (0..num_sents).map(|_| Vec::new()).collect();
            for t in &doc.tokens {
                if t.placeholder_id.is_none() {
                    if let Some(bucket) = by_sent.get_mut(t.sentence_id as usize) {
                        bucket.push(t);
                    }
                }
            }
            for sent in &doc.sentences {
                if !train_span
                    .get(sent.span_id as usize)
                    .copied()
                    .unwrap_or(false)
                {
                    continue;
                }
                let Some(sent_tokens) = by_sent.get(sent.id as usize) else {
                    continue;
                };
                for (i, tok) in sent_tokens.iter().enumerate() {
                    if tok.pos == PosCategory::Symbol || excluded_inline(tok) {
                        continue;
                    }
                    *unigram_counts.entry(tok.surface.clone()).or_insert(0) += 1;
                    total += 1;
                    if i > 0
                        && sent_tokens[i - 1].pos != PosCategory::Symbol
                        && !excluded_inline(sent_tokens[i - 1])
                    {
                        let key = format!("{}\t{}", sent_tokens[i - 1].surface, tok.surface);
                        *bigram_counts.entry(key).or_insert(0) += 1;
                    }
                }
            }
        }

        let mut vocab_bonus_milli = BTreeMap::new();
        for (word, count) in unigram_counts {
            // Fixed-point integer log bonus: 150 * ilog2(count + 1), capped deterministically.
            let bonus = (int_log2(count + 1) as i32 * 180).min(1200);
            vocab_bonus_milli.insert(word, bonus);
        }

        let mut bigram_bonus_milli = BTreeMap::new();
        for (pair, count) in bigram_counts {
            let bonus = (int_log2(count + 1) as i32 * 160).min(900);
            bigram_bonus_milli.insert(pair, bonus);
        }

        Self {
            profile_id: profile_id.to_string(),
            seed,
            vocab_bonus_milli,
            bigram_bonus_milli,
            training_token_count: total,
        }
    }

    pub fn model_hash(&self) -> String {
        let mut h = Sha256::new();
        h.update(self.profile_id.as_bytes());
        h.update(&self.seed.to_le_bytes());
        h.update(&self.training_token_count.to_le_bytes());
        for (k, v) in &self.vocab_bonus_milli {
            h.update(k.as_bytes());
            h.update(&v.to_le_bytes());
        }
        for (k, v) in &self.bigram_bonus_milli {
            h.update(k.as_bytes());
            h.update(&v.to_le_bytes());
        }
        hex_digest(&h.finalize())
    }
}

fn int_log2(n: u32) -> u32 {
    if n <= 1 { 0 } else { 31 - n.leading_zeros() }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JaMirrorStats {
    pub sentence_count: u32,
    pub token_count: u32,
    pub da_dearu_count: u32,
    pub desu_masu_count: u32,
    pub kanji_chars: u32,
    pub prose_chars: u32,
    pub ra_nuki_count: u32,
    pub sa_ire_count: u32,
    pub low_prob_transitions: u32,
    pub unknown_words: Vec<String>,
}

/// Analyze Japanese sentences in IR using fixed-point Viterbi 1-best decoding & dep tracking.
pub fn analyze_japanese(
    ir: &mut DocumentIr,
    dict: &JaDictionaryStack,
    model: &JaModelWeights,
) -> (JaMirrorStats, Vec<Diagnostic>) {
    analyze_japanese_traced(ir, dict, model, &mut NoTrace)
}

/// Like [`analyze_japanese`], recording `P02006` decisions in `sink`.
pub fn analyze_japanese_traced<S: TraceSink>(
    ir: &mut DocumentIr,
    dict: &JaDictionaryStack,
    model: &JaModelWeights,
    sink: &mut S,
) -> (JaMirrorStats, Vec<Diagnostic>) {
    ir.header.model_hash = model.model_hash();
    let mut stats = JaMirrorStats {
        sentence_count: 0,
        token_count: 0,
        da_dearu_count: 0,
        desu_masu_count: 0,
        kanji_chars: 0,
        prose_chars: 0,
        ra_nuki_count: 0,
        sa_ire_count: 0,
        low_prob_transitions: 0,
        unknown_words: Vec::new(),
    };
    let mut extra_diags = Vec::new();
    let mut next_tok_id = ir.tokens.len() as u32;

    // Preallocate IR vectors proportionally on large documents (`1M`-char CI workloads).
    let est_tokens = ir.projection.projected.len() / 5;
    if ir.tokens.capacity() < est_tokens {
        ir.tokens
            .reserve(est_tokens.saturating_sub(ir.tokens.len()));
    }

    // O(spans) lookup map from span_id -> (lang, kind)
    let max_span_id = ir.spans.iter().map(|s| s.id as usize).max().unwrap_or(0);
    let mut span_info = vec![(LangCode::Ja, SpanKind::Paragraph); max_span_id + 1];
    for s in &ir.spans {
        span_info[s.id as usize] = (s.lang, s.kind);
    }

    // Reusable buffers across sentences for zero-churn 1M-char decoding.
    let mut scratch_sys_hits: Vec<SysDictHit<'_>> = Vec::with_capacity(32);
    let mut dep_content_buf: Vec<usize> = Vec::with_capacity(64);
    let num_sentences = ir.sentences.len();

    for sent_idx in 0..num_sentences {
        let sent_id = ir.sentences[sent_idx].id;
        let sent_span_id = ir.sentences[sent_idx].span_id;
        let sent_proj_range = ir.sentences[sent_idx].projected_range;

        let (lang, kind) = span_info
            .get(sent_span_id as usize)
            .copied()
            .unwrap_or((LangCode::Ja, SpanKind::Paragraph));
        if lang != LangCode::Ja || matches!(kind, SpanKind::CodeBlock | SpanKind::Frontmatter) {
            continue;
        }
        stats.sentence_count += 1;

        let p_start = sent_proj_range.start as usize;
        let p_end = (sent_proj_range.end as usize).min(ir.projection.projected.len());
        let sent_text = &ir.projection.projected[p_start..p_end];

        for ch in sent_text.chars() {
            if !ch.is_whitespace() {
                stats.prose_chars += 1;
                if is_kanji(ch) {
                    stats.kanji_chars += 1;
                }
            }
        }

        // Binary-search placeholders overlapping `[p_start, p_end)` once per sentence.
        let sent_phs = placeholders_for_range(&ir.projection.placeholders, sent_proj_range);
        let decoded = viterbi_decode_sentence(
            sent_text,
            sent_proj_range.start,
            sent_phs,
            dict,
            model,
            &mut scratch_sys_hits,
        );

        let sent_token_start = ir.tokens.len();
        for cand in decoded {
            let src_range = ir.projection.to_source_range(cand.projected_range);
            if cand.pos_detail.contains("ら抜き") {
                stats.ra_nuki_count += 1;
            }
            if cand.pos_detail.contains("さ入れ") {
                stats.sa_ire_count += 1;
            }
            if cand.lemma == "だ" || cand.lemma == "である" {
                stats.da_dearu_count += 1;
            }
            if cand.lemma == "です" || cand.lemma == "ます" {
                stats.desu_masu_count += 1;
            }
            if cand.pos == PosCategory::Unknown && !stats.unknown_words.contains(&cand.surface) {
                stats.unknown_words.push(cand.surface.clone());
            }
            ir.tokens.push(Token {
                id: next_tok_id,
                sentence_id: sent_id,
                source_range: src_range,
                projected_range: cand.projected_range,
                surface: cand.surface,
                lemma: cand.lemma,
                pos: cand.pos,
                pos_detail: cand.pos_detail,
                conj_form: cand.conj_form,
                score_milli: cand.score_milli,
                hard_boundary: cand.hard_boundary,
                placeholder_id: cand.placeholder_id,
                norm: cand.norm,
                reading: cand.reading,
            });
            next_tok_id += 1;
            stats.token_count += 1;
        }

        // Compute deterministic transition weirdness relative to active profile model (`P02006`).
        let sent_end = ir.tokens.len();
        if sent_end > sent_token_start + 1 && !model.vocab_bonus_milli.is_empty() {
            for idx in (sent_token_start + 1)..sent_end {
                let prev = &ir.tokens[idx - 1];
                let curr = &ir.tokens[idx];
                if curr.pos == PosCategory::Symbol || prev.pos == PosCategory::Symbol {
                    continue;
                }
                let pair_key = format!("{}\t{}", prev.surface, curr.surface);
                let known_pair = model.bigram_bonus_milli.contains_key(&pair_key);
                let known_word = model.vocab_bonus_milli.contains_key(&curr.surface);
                let rare_curr = curr.score_milli < -11_500 && !known_word;
                if curr.score_milli < -11_500 && kind != SpanKind::Quote {
                    sink.decision(|| TraceDecision {
                        rule: "P02006".into(),
                        range: curr.source_range,
                        sentence_id: Some(sent_id),
                        outcome: if known_pair || known_word {
                            "known"
                        } else {
                            "match"
                        }
                        .into(),
                        evidence: trace::object([
                            ("previous", prev.surface.as_str().into()),
                            ("previous_range", prev.source_range.into()),
                            ("current", curr.surface.as_str().into()),
                            ("score_milli", i64::from(curr.score_milli).into()),
                            ("pair_known", known_pair.into()),
                            ("word_known", known_word.into()),
                        ]),
                    });
                }
                if !known_pair && rare_curr && kind != SpanKind::Quote {
                    stats.low_prob_transitions += 1;
                    extra_diags.push(Diagnostic {
                        path: ir.header.path.clone(),
                        range: curr.source_range,
                        severity: Severity::Info,
                        code: DiagnosticCode::builtin("P02006").unwrap(),
                        message: format!(
                            "プロファイル `{}` 上で低頻度の語結合です: {} -> {}",
                            model.profile_id, prev.surface, curr.surface
                        ),
                        suggestion: None,
                    });
                }
            }
        }

        // Extract simple Japanese bunsetsu dependencies toward clause predicates.
        build_simple_deps(
            sent_id,
            sent_token_start,
            sent_end,
            &ir.tokens,
            &mut ir.deps,
            &mut dep_content_buf,
        );
    }

    (stats, extra_diags)
}

#[derive(Debug, Clone)]
struct LatticeEdge<'a> {
    start: usize,
    end: usize,
    entry_id: u32,
    is_dict: bool,
    /// The edge comes from the compiled system dictionary (`entry_id` indexes it).
    from_compiled: bool,
    surface: &'a str,
    lemma: &'a str,
    pos: PosCategory,
    pos_detail: &'a str,
    conj_form: &'a str,
    projected_range: ByteRange,
    score_milli: i32,
    left_cls: u16,
    right_cls: u16,
    hard_boundary: bool,
    placeholder_id: Option<u32>,
    next_same_end: u32,
    best_score: i64,
    best_prev: u32,
}

struct OwnedDecodedEdge {
    norm: Option<String>,
    reading: Option<String>,
    surface: String,
    lemma: String,
    pos: PosCategory,
    pos_detail: String,
    conj_form: String,
    projected_range: ByteRange,
    score_milli: i32,
    hard_boundary: bool,
    placeholder_id: Option<u32>,
}

fn placeholders_for_range(
    placeholders: &[poc_core::placeholder::PlaceholderEntry],
    range: ByteRange,
) -> &[poc_core::placeholder::PlaceholderEntry] {
    if placeholders.is_empty() {
        return &[];
    }
    let lo = placeholders.partition_point(|p| p.projected_range.end <= range.start);
    let hi = lo + placeholders[lo..].partition_point(|p| p.projected_range.start < range.end);
    &placeholders[lo..hi]
}

fn push_arena_edge<'a>(
    arena: &mut Vec<LatticeEdge<'a>>,
    head_ending_at: &mut [u32],
    mut edge: LatticeEdge<'a>,
) {
    let end = edge.end;
    edge.next_same_end = head_ending_at[end];
    let idx = arena.len() as u32;
    arena.push(edge);
    head_ending_at[end] = idx;
}

fn viterbi_decode_sentence<'a>(
    sent: &'a str,
    base_proj_offset: u32,
    sent_phs: &[poc_core::placeholder::PlaceholderEntry],
    dict: &'a JaDictionaryStack,
    model: &JaModelWeights,
    sys_hits: &mut Vec<SysDictHit<'a>>,
) -> Vec<OwnedDecodedEdge> {
    let n = sent.len();
    if n == 0 {
        return Vec::new();
    }

    let mut head_ending_at: Vec<u32> = vec![u32::MAX; n + 1];
    let mut arena: Vec<LatticeEdge<'a>> = Vec::with_capacity(n.saturating_mul(2).max(16));
    let has_vocab_bonus = !model.vocab_bonus_milli.is_empty();
    let has_bigram_bonus = !model.bigram_bonus_milli.is_empty();
    let sys_mat = dict
        .compiled_system
        .as_deref()
        .filter(|s| s.has_connection_matrix());
    let default_noun_cls = sys_mat.map(|s| s.default_noun_cls()).unwrap_or(0);

    // Virtual BOS edge at index 0 ending at byte 0.
    push_arena_edge(
        &mut arena,
        &mut head_ending_at,
        LatticeEdge {
            start: 0,
            end: 0,
            entry_id: 0,
            is_dict: true,
            from_compiled: false,
            surface: "",
            lemma: "",
            pos: PosCategory::Symbol,
            pos_detail: "",
            conj_form: "",
            projected_range: ByteRange::new(0, 0),
            score_milli: 0,
            left_cls: 0,
            right_cls: 0,
            hard_boundary: false,
            placeholder_id: None,
            next_same_end: u32::MAX,
            best_score: 0,
            best_prev: u32::MAX,
        },
    );

    let mut ph_cursor = 0usize;
    let mut i = 0usize;
    while i < n {
        let abs_proj = base_proj_offset + i as u32;
        while ph_cursor < sent_phs.len() && sent_phs[ph_cursor].projected_range.end <= abs_proj {
            ph_cursor += 1;
        }
        if let Some(ph) = sent_phs.get(ph_cursor) {
            if ph.projected_range.start == abs_proj && !ph.projected_range.is_empty() {
                let len = ph.projected_range.len() as usize;
                let end = (i + len).min(n);
                let (pos, detail) = match ph.kind {
                    PlaceholderKind::NumberPlaceholder => {
                        (PosCategory::NounNumeral, "名詞-数-プレースホルダ")
                    }
                    PlaceholderKind::ExprOrMath if ph.numeric_context => {
                        (PosCategory::NounNumeral, "名詞-数互換式")
                    }
                    PlaceholderKind::InlineCode | PlaceholderKind::BareUrlOrLinkTarget => {
                        (PosCategory::NounProper, "名詞-固有名詞-一般")
                    }
                    PlaceholderKind::RefOrCitation if !ph.followed_by_case_particle => {
                        (PosCategory::Placeholder, "透過注釈-引用")
                    }
                    _ => (PosCategory::NounGeneral, "名詞-一般-プレースホルダ"),
                };
                push_arena_edge(
                    &mut arena,
                    &mut head_ending_at,
                    LatticeEdge {
                        start: i,
                        end,
                        entry_id: 0,
                        is_dict: true,
                        from_compiled: false,
                        surface: &sent[i..end],
                        lemma: ph.kind.pseudo_symbol(),
                        pos,
                        pos_detail: detail,
                        conj_form: "*",
                        projected_range: ByteRange::new(abs_proj, abs_proj + (end - i) as u32),
                        score_milli: -500,
                        left_cls: default_noun_cls,
                        right_cls: default_noun_cls,
                        hard_boundary: true,
                        placeholder_id: Some(ph.id),
                        next_same_end: u32::MAX,
                        best_score: i64::MIN,
                        best_prev: u32::MAX,
                    },
                );
                i = end;
                continue;
            }
        }

        let rest = &sent[i..];

        // 1. VocabLock entries (highest user priority).
        for (idx, word) in dict.vocab_lock.iter().enumerate() {
            if !word.is_empty() && rest.starts_with(word.as_str()) {
                let end = i + word.len();
                if !crosses_placeholder(base_proj_offset, i, end, sent_phs) {
                    push_arena_edge(
                        &mut arena,
                        &mut head_ending_at,
                        LatticeEdge {
                            start: i,
                            end,
                            entry_id: 50_000 + idx as u32,
                            is_dict: true,
                            from_compiled: false,
                            surface: word.as_str(),
                            lemma: word.as_str(),
                            pos: PosCategory::NounProper,
                            pos_detail: "名詞-語彙ロック",
                            conj_form: "*",
                            projected_range: ByteRange::new(
                                base_proj_offset + i as u32,
                                base_proj_offset + end as u32,
                            ),
                            score_milli: -500,
                            left_cls: default_noun_cls,
                            right_cls: default_noun_cls,
                            hard_boundary: false,
                            placeholder_id: None,
                            next_same_end: u32::MAX,
                            best_score: i64::MIN,
                            best_prev: u32::MAX,
                        },
                    );
                }
            }
        }

        // 2a. Compiled Double-Array Trie system dictionary (`SudachiDict-small` etc.) if loaded,
        // or built-in minimal table fallback.
        if let Some(sys) = &dict.compiled_system {
            sys.lookup_prefixes(rest, sys_hits);
            for hit in sys_hits.iter() {
                let end = i + hit.surface.len();
                if !crosses_placeholder(base_proj_offset, i, end, sent_phs)
                    && !entry_splits_ascii_word(sent, i, end)
                {
                    let bonus = if has_vocab_bonus {
                        model
                            .vocab_bonus_milli
                            .get(hit.surface)
                            .copied()
                            .unwrap_or(0)
                    } else {
                        0
                    };
                    push_arena_edge(
                        &mut arena,
                        &mut head_ending_at,
                        LatticeEdge {
                            start: i,
                            end,
                            entry_id: hit.entry_id,
                            is_dict: true,
                            from_compiled: true,
                            surface: hit.surface,
                            lemma: hit.lemma,
                            pos: hit.pos,
                            pos_detail: hit.pos_detail,
                            conj_form: hit.conj_form,
                            projected_range: ByteRange::new(
                                base_proj_offset + i as u32,
                                base_proj_offset + end as u32,
                            ),
                            score_milli: hit.score_milli + bonus,
                            left_cls: hit.left_cls,
                            right_cls: hit.right_cls,
                            hard_boundary: false,
                            placeholder_id: None,
                            next_same_end: u32::MAX,
                            best_score: i64::MIN,
                            best_prev: u32::MAX,
                        },
                    );
                }
            }
        } else {
            for entry in &dict.system {
                if !entry.surface.is_empty() && rest.starts_with(entry.surface.as_str()) {
                    let end = i + entry.surface.len();
                    if !crosses_placeholder(base_proj_offset, i, end, sent_phs)
                        && !entry_splits_ascii_word(sent, i, end)
                    {
                        let bonus = if has_vocab_bonus {
                            model
                                .vocab_bonus_milli
                                .get(&entry.surface)
                                .copied()
                                .unwrap_or(0)
                        } else {
                            0
                        };
                        push_arena_edge(
                            &mut arena,
                            &mut head_ending_at,
                            LatticeEdge {
                                start: i,
                                end,
                                entry_id: entry.entry_id,
                                is_dict: true,
                                from_compiled: false,
                                surface: &entry.surface,
                                lemma: &entry.lemma,
                                pos: entry.pos,
                                pos_detail: &entry.pos_detail,
                                conj_form: &entry.conj_form,
                                projected_range: ByteRange::new(
                                    base_proj_offset + i as u32,
                                    base_proj_offset + end as u32,
                                ),
                                score_milli: entry.unigram_milli + bonus,
                                left_cls: 0,
                                right_cls: 0,
                                hard_boundary: false,
                                placeholder_id: None,
                                next_same_end: u32::MAX,
                                best_score: i64::MIN,
                                best_prev: u32::MAX,
                            },
                        );
                    }
                }
            }
        }

        // 2b. User dictionary overrides.
        for entry in &dict.user {
            if !entry.surface.is_empty() && rest.starts_with(entry.surface.as_str()) {
                let end = i + entry.surface.len();
                if !crosses_placeholder(base_proj_offset, i, end, sent_phs)
                    && !entry_splits_ascii_word(sent, i, end)
                {
                    let bonus = if has_vocab_bonus {
                        model
                            .vocab_bonus_milli
                            .get(&entry.surface)
                            .copied()
                            .unwrap_or(0)
                    } else {
                        0
                    };
                    push_arena_edge(
                        &mut arena,
                        &mut head_ending_at,
                        LatticeEdge {
                            start: i,
                            end,
                            entry_id: entry.entry_id,
                            is_dict: true,
                            from_compiled: false,
                            surface: &entry.surface,
                            lemma: &entry.lemma,
                            pos: entry.pos,
                            pos_detail: &entry.pos_detail,
                            conj_form: &entry.conj_form,
                            projected_range: ByteRange::new(
                                base_proj_offset + i as u32,
                                base_proj_offset + end as u32,
                            ),
                            score_milli: entry.unigram_milli + bonus,
                            left_cls: default_noun_cls,
                            right_cls: default_noun_cls,
                            hard_boundary: false,
                            placeholder_id: None,
                            next_same_end: u32::MAX,
                            best_score: i64::MIN,
                            best_prev: u32::MAX,
                        },
                    );
                }
            }
        }

        // 3. Fallback unknown runs by script class (never crossing a placeholder boundary).
        let ch = rest.chars().next().unwrap();
        let ch_len = ch.len_utf8();
        let single_end = i + ch_len;
        let single_pos = if ch.is_whitespace()
            || matches!(
                ch,
                '。' | '、'
                    | '！'
                    | '？'
                    | '「'
                    | '」'
                    | '『'
                    | '』'
                    | '（'
                    | '）'
                    | '・'
                    | '：'
                    | '；'
                    | '('
                    | ')'
                    | '['
                    | ']'
                    | '［'
                    | '］'
                    | '【'
                    | '】'
                    | '〈'
                    | '〉'
                    | '《'
                    | '》'
                    | '｛'
                    | '｝'
                    | '{'
                    | '}'
                    | '='
                    | '+'
                    | '-'
                    | '/'
                    | '\\'
                    | '<'
                    | '>'
                    | '~'
                    | '^'
                    | '_'
                    | '#'
                    | '*'
                    | '&'
                    | '@'
                    | '%'
                    | '$'
                    | '|'
            ) {
            PosCategory::Symbol
        } else {
            PosCategory::Unknown
        };
        let unk_cls = if single_pos == PosCategory::Symbol {
            0
        } else {
            default_noun_cls
        };
        push_arena_edge(
            &mut arena,
            &mut head_ending_at,
            LatticeEdge {
                start: i,
                end: single_end,
                entry_id: u32::MAX,
                is_dict: false,
                from_compiled: false,
                surface: &rest[..ch_len],
                lemma: &rest[..ch_len],
                pos: single_pos,
                pos_detail: single_pos.as_str(),
                conj_form: "*",
                projected_range: ByteRange::new(
                    base_proj_offset + i as u32,
                    base_proj_offset + single_end as u32,
                ),
                score_milli: if single_pos == PosCategory::Symbol {
                    -1000
                } else {
                    -14_000
                },
                left_cls: unk_cls,
                right_cls: unk_cls,
                hard_boundary: false,
                placeholder_id: None,
                next_same_end: u32::MAX,
                best_score: i64::MIN,
                best_prev: u32::MAX,
            },
        );

        // Multi-char contiguous kanji/katakana/ascii unknown chunk fallback.
        if !ch.is_whitespace() && (is_kanji(ch) || is_katakana(ch) || ch.is_ascii_alphanumeric()) {
            let mut end = single_end;
            while end < n {
                if crosses_placeholder(base_proj_offset, i, end + 1, sent_phs) {
                    break;
                }
                let next_ch = sent[end..].chars().next().unwrap();
                let same_script = (is_kanji(ch) && is_kanji(next_ch))
                    || (is_katakana(ch) && is_katakana(next_ch))
                    || (ch.is_ascii_alphanumeric() && next_ch.is_ascii_alphanumeric());
                if !same_script {
                    break;
                }
                end += next_ch.len_utf8();
            }
            if end > single_end {
                let surf = &sent[i..end];
                let bonus = if has_vocab_bonus {
                    model.vocab_bonus_milli.get(surf).copied().unwrap_or(0)
                } else {
                    0
                };
                push_arena_edge(
                    &mut arena,
                    &mut head_ending_at,
                    LatticeEdge {
                        start: i,
                        end,
                        entry_id: u32::MAX - 1,
                        is_dict: false,
                        from_compiled: false,
                        surface: surf,
                        lemma: surf,
                        pos: PosCategory::Unknown,
                        pos_detail: "名詞-未知語",
                        conj_form: "*",
                        projected_range: ByteRange::new(
                            base_proj_offset + i as u32,
                            base_proj_offset + end as u32,
                        ),
                        score_milli: -12_500 + bonus,
                        left_cls: default_noun_cls,
                        right_cls: default_noun_cls,
                        hard_boundary: false,
                        placeholder_id: None,
                        next_same_end: u32::MAX,
                        best_score: i64::MIN,
                        best_prev: u32::MAX,
                    },
                );
            }
        }

        i += ch_len;
    }

    // Edge-lattice Viterbi forward pass in topological `edge.start` order with deterministic tie-break.
    for edge_idx in 1..arena.len() {
        let edge_start = arena[edge_idx].start;
        let edge_score = arena[edge_idx].score_milli as i64;
        let edge_pos = arena[edge_idx].pos;
        let edge_surf = arena[edge_idx].surface;
        let edge_left = arena[edge_idx].left_cls;

        let mut chosen_score = i64::MIN;
        let mut chosen_prev = u32::MAX;
        let mut prev_idx = head_ending_at[edge_start];
        while prev_idx != u32::MAX {
            let prev = &arena[prev_idx as usize];
            let next_prev = prev.next_same_end;
            if prev.best_score != i64::MIN {
                let bigram = if !has_bigram_bonus || prev.surface.is_empty() {
                    0
                } else {
                    let key = format!("{}\t{}", prev.surface, edge_surf);
                    model.bigram_bonus_milli.get(&key).copied().unwrap_or(0)
                };
                let trans = if let Some(sys) = sys_mat {
                    sys.connection_score_milli(prev.right_cls, edge_left) as i64 + bigram as i64
                } else {
                    transition_bonus(prev.pos, edge_pos) + bigram as i64
                };
                let cand = prev.best_score + edge_score + trans;
                if chosen_prev == u32::MAX
                    || cand > chosen_score
                    || (cand == chosen_score && tie_break_lt(prev, &arena[chosen_prev as usize]))
                {
                    chosen_score = cand;
                    chosen_prev = prev_idx;
                }
            }
            prev_idx = next_prev;
        }
        arena[edge_idx].best_score = chosen_score;
        arena[edge_idx].best_prev = chosen_prev;
    }

    // Pick best path ending at `n` (including EOS transition score when matrix is active).
    let mut best_end_idx = u32::MAX;
    let mut best_end_score = i64::MIN;
    let mut cand_idx = head_ending_at[n];
    while cand_idx != u32::MAX {
        let e = &arena[cand_idx as usize];
        let next_cand = e.next_same_end;
        if e.best_score != i64::MIN {
            let eos = sys_mat
                .map(|sys| sys.connection_score_milli(e.right_cls, 0) as i64)
                .unwrap_or(0);
            let tot = e.best_score + eos;
            if best_end_idx == u32::MAX
                || tot > best_end_score
                || (tot == best_end_score && tie_break_lt(e, &arena[best_end_idx as usize]))
            {
                best_end_score = tot;
                best_end_idx = cand_idx;
            }
        }
        cand_idx = next_cand;
    }

    // Backtrack and allocate `String` only for the winning 1-best path.
    let mut path = Vec::new();
    let mut cur = best_end_idx;
    while cur != u32::MAX && cur != 0 {
        let e = &arena[cur as usize];
        let (norm, reading) = match dict.compiled_system.as_deref() {
            Some(sys) if e.from_compiled => sys.norm_reading(e.entry_id, e.surface),
            _ => (None, None),
        };
        path.push(OwnedDecodedEdge {
            norm: norm.map(str::to_string),
            reading: reading.map(str::to_string),
            surface: e.surface.to_string(),
            lemma: e.lemma.to_string(),
            pos: e.pos,
            pos_detail: e.pos_detail.to_string(),
            conj_form: e.conj_form.to_string(),
            projected_range: e.projected_range,
            score_milli: e.score_milli,
            hard_boundary: e.hard_boundary,
            placeholder_id: e.placeholder_id,
        });
        cur = e.best_prev;
    }
    path.reverse();
    path
}

/// Fixed total-order tie-breaker: `start ASC`, `is_dict DESC`, `len DESC`, `entry_id ASC`.
fn tie_break_lt(a: &LatticeEdge<'_>, b: &LatticeEdge<'_>) -> bool {
    (
        a.start,
        !a.is_dict,
        core::cmp::Reverse(a.end - a.start),
        a.entry_id,
    ) < (
        b.start,
        !b.is_dict,
        core::cmp::Reverse(b.end - b.start),
        b.entry_id,
    )
}

fn crosses_placeholder(
    base_proj: u32,
    start: usize,
    end: usize,
    phs: &[poc_core::placeholder::PlaceholderEntry],
) -> bool {
    if phs.is_empty() {
        return false;
    }
    let s = base_proj + start as u32;
    let e = base_proj + end as u32;
    phs.iter().any(|p| {
        !p.projected_range.is_empty()
            && ((p.projected_range.start < s && s < p.projected_range.end)
                || (p.projected_range.start < e && e < p.projected_range.end)
                || (s < p.projected_range.start && p.projected_range.end <= e))
    })
}

fn transition_bonus(prev: PosCategory, curr: PosCategory) -> i64 {
    match (prev, curr) {
        (
            PosCategory::NounGeneral
            | PosCategory::NounProper
            | PosCategory::NounNumeral
            | PosCategory::Unknown,
            PosCategory::Particle,
        ) => 800,
        (PosCategory::NounNumeral, PosCategory::Counter) => 1200,
        (PosCategory::Verb | PosCategory::Adjective, PosCategory::AuxiliaryVerb) => 900,
        (PosCategory::Particle, PosCategory::Verb | PosCategory::Adjective) => 400,
        (PosCategory::Particle, PosCategory::Particle) => -400,
        _ => 0,
    }
}

fn is_non_head_verb(tokens: &[Token], k: usize) -> bool {
    let tk = &tokens[k];
    if tk.pos != PosCategory::Verb {
        return false;
    }
    // Compound postposition `と + し + て` (`関数として`): not a lexical predicate head.
    if tk.surface == "し"
        && tokens
            .get(k.wrapping_sub(1))
            .is_some_and(|p| p.surface == "と")
        && tokens.get(k + 1).is_some_and(|n| n.surface == "て")
    {
        return true;
    }
    // Aspectual auxiliary `ている` / `ていく` / `てくる` after `て`/`で`.
    if tk.pos_detail == "動詞-非自立可能"
        && matches!(
            tk.lemma.as_str(),
            "いる" | "居る" | "おる" | "いく" | "行く" | "くる" | "来る"
        )
        && tokens
            .get(k.wrapping_sub(1))
            .is_some_and(|p| p.surface == "て" || p.surface == "で")
    {
        return true;
    }
    false
}

fn is_open_paren(surface: &str) -> bool {
    matches!(
        surface,
        "（" | "(" | "［" | "[" | "【" | "〈" | "《" | "｛" | "{"
    )
}

fn is_close_paren(surface: &str) -> bool {
    matches!(
        surface,
        "）" | ")" | "］" | "]" | "】" | "〉" | "》" | "｝" | "}"
    )
}

fn compute_paren_depths(tokens: &[Token], start_idx: usize, end_idx: usize) -> Vec<u32> {
    let n = end_idx.saturating_sub(start_idx);
    let mut depths = vec![0u32; n];
    let mut stack: Vec<usize> = Vec::new();
    for rel in 0..n {
        let s = tokens[start_idx + rel].surface.as_str();
        if is_open_paren(s) {
            stack.push(rel);
        } else if is_close_paren(s) {
            if let Some(open_rel) = stack.pop() {
                for d in &mut depths[open_rel..=rel] {
                    *d += 1;
                }
            }
        }
    }
    depths
}

fn find_adnominal_verb_noun_head(
    idx: usize,
    content_indices: &[usize],
    tokens: &[Token],
    start_idx: usize,
    paren_depths: &[u32],
) -> Option<usize> {
    if is_non_head_verb(tokens, idx) {
        return None;
    }
    let idx_depth = paren_depths[idx - start_idx];
    let start_pos = content_indices.iter().position(|&i| i == idx)? + 1;
    let mut pos = start_pos;
    // Consume verbal/aspectual suffix chain (`れ`/`られ`/`せ`/`させ`/`て`/`で`/`い`/`き`/`た`/`ない`/`なかっ`)
    while let Some(&k) = content_indices.get(pos) {
        if paren_depths[k - start_idx] > idx_depth {
            return None;
        }
        let tk = &tokens[k];
        if tk.pos == PosCategory::AuxiliaryVerb
            || tk.pos_detail == "形容詞-非自立可能"
            || is_non_head_verb(tokens, k)
        {
            pos += 1;
            continue;
        }
        if (tk.surface == "て" || tk.surface == "で")
            && content_indices
                .get(pos + 1)
                .is_some_and(|&nk| is_non_head_verb(tokens, nk) || tokens[nk].lemma == "くる")
        {
            pos += 1;
            continue;
        }
        break;
    }
    let &k = content_indices.get(pos)?;
    if paren_depths[k - start_idx] > idx_depth {
        return None;
    }
    // Must follow immediately with no skipped non-suffix tokens (adjacent content token, allowing spaces in `content_indices`).
    let tk = &tokens[k];
    if matches!(
        tk.pos,
        PosCategory::NounGeneral
            | PosCategory::NounProper
            | PosCategory::NounNumeral
            | PosCategory::Counter
            | PosCategory::Placeholder
            | PosCategory::Unknown
    ) && !tk.pos_detail.starts_with("副詞")
        && tk.pos_detail != "連体詞"
    {
        return Some(k);
    }
    None
}

fn find_attributive_noun_head(
    idx: usize,
    content_indices: &[usize],
    tokens: &[Token],
    start_idx: usize,
    paren_depths: &[u32],
) -> Option<usize> {
    let idx_depth = paren_depths[idx - start_idx];
    let start_pos = content_indices.iter().position(|&i| i == idx)? + 1;
    let mut best_noun: Option<usize> = None;
    for &k in &content_indices[start_pos..] {
        let kd = paren_depths[k - start_idx];
        if kd < idx_depth {
            return best_noun;
        }
        if kd > idx_depth {
            continue;
        }
        let tk = &tokens[k];
        if tk.pos == PosCategory::Particle {
            return best_noun;
        }
        if tk.pos == PosCategory::Verb {
            // Allow an intervening short adnominal `〜した` / `〜ている` before a Noun+Particle (e.g. `茶色いふわふわした髪は`),
            // unless we hit a finite/main clause verb without a pre-particle noun.
            if best_noun.is_some() {
                return best_noun;
            }
            continue;
        }
        if tk.pos == PosCategory::AuxiliaryVerb {
            if tk.surface == "な" || tk.surface == "た" {
                continue;
            }
            return best_noun;
        }
        if tk.pos == PosCategory::Adjective
            || tk.pos_detail == "連体詞"
            || tk.pos_detail.starts_with("副詞")
        {
            continue;
        }
        if matches!(
            tk.pos,
            PosCategory::NounGeneral
                | PosCategory::NounProper
                | PosCategory::NounNumeral
                | PosCategory::Counter
                | PosCategory::Placeholder
                | PosCategory::Unknown
        ) {
            best_noun = Some(k);
            // If immediately followed by non-compound Noun/Particle/Symbol, keep scanning up to Particle or return.
            continue;
        }
        return best_noun;
    }
    best_noun
}

fn has_intervening_wo_for_predicate(
    idx_pos: usize,
    cand_pos: usize,
    idx_depth: u32,
    content_indices: &[usize],
    tokens: &[Token],
    start_idx: usize,
    paren_depths: &[u32],
) -> bool {
    let mut last_wo_pos: Option<usize> = None;
    for pos in (idx_pos + 1)..cand_pos {
        let k = content_indices[pos];
        if paren_depths[k - start_idx] != idx_depth {
            continue;
        }
        let tk = &tokens[k];
        if tk.pos == PosCategory::Verb && !is_non_head_verb(tokens, k) {
            last_wo_pos = None;
        } else if tk.pos != PosCategory::Particle
            && tokens.get(k + 1).is_some_and(|n| n.surface == "を")
        {
            last_wo_pos = Some(pos);
        }
    }
    last_wo_pos.is_some()
}

fn find_nearest_predicate(
    idx: usize,
    content_indices: &[usize],
    tokens: &[Token],
    allow_pred_adj: bool,
    avoid_saturated_wo: bool,
    start_idx: usize,
    paren_depths: &[u32],
) -> Option<usize> {
    let idx_depth = paren_depths[idx - start_idx];
    let idx_pos = content_indices.iter().position(|&i| i == idx)?;
    let start_pos = idx_pos + 1;
    let mut skipped_wo_candidate: Option<usize> = None;
    for (offset, &k) in content_indices[start_pos..].iter().enumerate() {
        let kd = paren_depths[k - start_idx];
        if kd < idx_depth {
            return skipped_wo_candidate;
        }
        if kd > idx_depth {
            continue;
        }
        let tk = &tokens[k];
        if tk.pos == PosCategory::Verb && !is_non_head_verb(tokens, k) {
            if avoid_saturated_wo
                && has_intervening_wo_for_predicate(
                    idx_pos,
                    start_pos + offset,
                    idx_depth,
                    content_indices,
                    tokens,
                    start_idx,
                    paren_depths,
                )
            {
                if skipped_wo_candidate.is_none() {
                    skipped_wo_candidate = Some(k);
                }
                continue;
            }
            return Some(k);
        }
        if allow_pred_adj
            && tk.pos == PosCategory::Adjective
            && find_attributive_noun_head(k, content_indices, tokens, start_idx, paren_depths)
                .is_none()
        {
            return Some(k);
        }
    }
    skipped_wo_candidate
}

fn select_clause_head(
    content_indices: &[usize],
    tokens: &[Token],
    start_idx: usize,
    paren_depths: &[u32],
) -> Option<usize> {
    let at_depth0 = |i: usize| paren_depths[i - start_idx] == 0;
    content_indices
        .iter()
        .copied()
        .rev()
        .find(|&i| {
            at_depth0(i) && tokens[i].pos == PosCategory::Verb && !is_non_head_verb(tokens, i)
        })
        .or_else(|| {
            content_indices
                .iter()
                .copied()
                .rev()
                .find(|&i| at_depth0(i) && tokens[i].pos == PosCategory::Verb)
        })
        .or_else(|| {
            content_indices.iter().copied().rev().find(|&i| {
                at_depth0(i)
                    && tokens[i].pos == PosCategory::Adjective
                    && !tokens[i].pos_detail.contains("非自立")
                    && find_attributive_noun_head(
                        i,
                        content_indices,
                        tokens,
                        start_idx,
                        paren_depths,
                    )
                    .is_none()
            })
        })
        .or_else(|| {
            content_indices.iter().copied().rev().find(|&i| {
                at_depth0(i)
                    && tokens[i].pos == PosCategory::Adjective
                    && find_attributive_noun_head(
                        i,
                        content_indices,
                        tokens,
                        start_idx,
                        paren_depths,
                    )
                    .is_none()
            })
        })
        .or_else(|| {
            content_indices
                .iter()
                .copied()
                .rev()
                .find(|&i| at_depth0(i) && tokens[i].pos == PosCategory::AuxiliaryVerb)
        })
}

fn entry_splits_ascii_word(sent: &str, start: usize, end: usize) -> bool {
    let bytes = sent.as_bytes();
    let slice = &bytes[start..end];
    let starts_ascii = slice.first().is_some_and(u8::is_ascii_alphanumeric);
    let ends_ascii = slice.last().is_some_and(u8::is_ascii_alphanumeric);
    if starts_ascii && start > 0 && bytes[start - 1].is_ascii_alphanumeric() {
        return true;
    }
    if ends_ascii && end < bytes.len() && bytes[end].is_ascii_alphanumeric() {
        return true;
    }
    false
}

fn is_ascii_identifier_token(tok: &Token) -> bool {
    !tok.surface.is_empty()
        && tok
            .surface
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn is_joined_ascii_identifier(tokens: &[Token], k: usize, prev_content_idx: usize) -> bool {
    if !is_ascii_identifier_token(&tokens[k])
        || !is_ascii_identifier_token(&tokens[prev_content_idx])
    {
        return false;
    }
    tokens[prev_content_idx + 1..k]
        .iter()
        .all(|t| matches!(t.surface.as_str(), "-" | "_" | "/"))
}

fn is_conjunctive_adverb(tok: &Token) -> bool {
    matches!(
        tok.lemma.as_str(),
        "例えば"
            | "たとえば"
            | "即ち"
            | "すなわち"
            | "詰り"
            | "つまり"
            | "因みに"
            | "ちなみに"
            | "尚"
            | "なお"
            | "但し"
            | "ただし"
            | "従って"
            | "したがって"
            | "因って"
            | "よって"
            | "故に"
            | "ゆえに"
            | "尤も"
            | "もっとも"
            | "然も"
            | "しかも"
            | "ところで"
            | "すると"
            | "それで"
            | "それでは"
            | "或いは"
            | "あるいは"
            | "若しくは"
            | "もしくは"
            | "且つ"
            | "かつ"
            | "及び"
            | "および"
            | "並びに"
            | "ならびに"
            | "更に"
            | "さらに"
            | "要するに"
            | "言わば"
            | "いわば"
            | "そもそも"
            | "何故なら"
            | "なぜなら"
            | "とにかく"
    ) || matches!(
        tok.surface.as_str(),
        "たとえば"
            | "例えば"
            | "すなわち"
            | "つまり"
            | "ちなみに"
            | "なお"
            | "ただし"
            | "したがって"
            | "よって"
            | "ゆえに"
            | "もっとも"
            | "しかも"
            | "ところで"
            | "すると"
            | "あるいは"
            | "もしくは"
            | "さらに"
            | "いわば"
            | "そもそも"
            | "とにかく"
    )
}

fn is_bunsetsu_dependent_token(tok: &Token) -> bool {
    matches!(tok.pos, PosCategory::Particle | PosCategory::AuxiliaryVerb)
        || tok.pos_detail.starts_with("接尾辞")
        || tok.pos_detail == "形容詞-非自立可能"
        || tok.pos_detail == "透過注釈-引用"
}

fn bunsetsu_distance(
    content_indices: &[usize],
    tokens: &[Token],
    idx: usize,
    head_idx: usize,
    start_idx: usize,
    paren_depths: &[u32],
) -> u32 {
    let base_depth = paren_depths[idx - start_idx];
    let mut dist = 0u32;
    let mut prev_unknown = false;
    let mut prev_content_tok: Option<usize> = None;
    let mut in_deeper_paren = false;
    for &k in content_indices
        .iter()
        .filter(|&&k| k > idx && k <= head_idx)
    {
        if paren_depths[k - start_idx] > base_depth {
            if !in_deeper_paren {
                dist += 1;
                in_deeper_paren = true;
            }
            prev_unknown = false;
            prev_content_tok = Some(k);
            continue;
        }
        in_deeper_paren = false;
        let tok = &tokens[k];
        if k != head_idx && is_bunsetsu_dependent_token(tok) {
            prev_unknown = false;
            continue;
        }
        let is_unk = tok.pos == PosCategory::Unknown;
        let merged_ident =
            prev_content_tok.is_some_and(|pk| is_joined_ascii_identifier(tokens, k, pk));
        if !merged_ident && !(is_unk && prev_unknown) {
            dist += 1;
        }
        prev_unknown = is_unk;
        prev_content_tok = Some(k);
    }
    dist.max(1)
}

fn build_simple_deps(
    sent_id: u32,
    start_idx: usize,
    end_idx: usize,
    tokens: &[Token],
    deps: &mut Vec<DepEdge>,
    content_indices: &mut Vec<usize>,
) {
    let paren_depths = compute_paren_depths(tokens, start_idx, end_idx);
    // Split sentence into clauses at top-level commas (`、`) so modifiers bind within their own clause.
    let mut clause_start = start_idx;
    for pos in start_idx..=end_idx {
        let is_split =
            pos == end_idx || (tokens[pos].surface == "、" && paren_depths[pos - start_idx] == 0);
        if !is_split {
            continue;
        }
        content_indices.clear();
        for i in clause_start..pos {
            if tokens[i].pos != PosCategory::Symbol && !tokens[i].surface.trim().is_empty() {
                content_indices.push(i);
            }
        }
        let clause_head = select_clause_head(content_indices, tokens, start_idx, &paren_depths);
        for &idx in content_indices.iter() {
            let tok = &tokens[idx];
            let next_tok = tokens.get(idx + 1);
            let idx_depth = paren_depths[idx - start_idx];
            let (rel, head_idx) = if let Some(particle) =
                next_tok.filter(|n| n.surface == "が" || n.surface == "は")
            {
                if !matches!(
                    tok.pos,
                    PosCategory::NounGeneral | PosCategory::NounProper | PosCategory::Unknown
                ) {
                    continue;
                }
                if particle.surface == "は" {
                    let Some(target) = find_nearest_predicate(
                        idx,
                        content_indices,
                        tokens,
                        true,
                        false,
                        start_idx,
                        &paren_depths,
                    )
                    .filter(|_| idx_depth > 0)
                    .or_else(|| clause_head.filter(|_| idx_depth == 0)) else {
                        continue;
                    };
                    if idx >= target {
                        continue;
                    }
                    ("topic", target)
                } else {
                    let Some(target) = find_nearest_predicate(
                        idx,
                        content_indices,
                        tokens,
                        true,
                        false,
                        start_idx,
                        &paren_depths,
                    )
                    .or_else(|| clause_head.filter(|_| idx_depth == 0)) else {
                        continue;
                    };
                    if idx >= target {
                        continue;
                    }
                    ("nsubj", target)
                }
            } else if next_tok.is_some_and(|n| n.surface == "を" || n.surface == "に")
                && tok.pos != PosCategory::Particle
            {
                let allow_pred_adj = next_tok.is_some_and(|n| n.surface == "に");
                let avoid_sat_wo = next_tok.is_some_and(|n| n.surface == "を");
                let Some(target) = find_nearest_predicate(
                    idx,
                    content_indices,
                    tokens,
                    allow_pred_adj,
                    avoid_sat_wo,
                    start_idx,
                    &paren_depths,
                )
                .or_else(|| clause_head.filter(|_| idx_depth == 0)) else {
                    continue;
                };
                if idx >= target || tokens[target].pos == PosCategory::Particle {
                    continue;
                }
                ("obj", target)
            } else if tok.pos_detail.starts_with("副詞")
                || (tok.pos == PosCategory::Adjective && tok.conj_form.contains("連用"))
            {
                if tok.pos_detail.starts_with("副詞")
                    && content_indices.first() == Some(&idx)
                    && is_conjunctive_adverb(tok)
                {
                    continue;
                }
                let adj_direct = tokens
                    .get(idx + 1)
                    .filter(|n| {
                        n.pos == PosCategory::Adjective
                            && paren_depths[(idx + 1) - start_idx] == idx_depth
                    })
                    .map(|_| idx + 1);
                let Some(target) = adj_direct
                    .or_else(|| {
                        find_nearest_predicate(
                            idx,
                            content_indices,
                            tokens,
                            true,
                            false,
                            start_idx,
                            &paren_depths,
                        )
                    })
                    .or_else(|| clause_head.filter(|_| idx_depth == 0))
                else {
                    continue;
                };
                if idx >= target {
                    continue;
                }
                ("amod", target)
            } else if tok.pos == PosCategory::Adjective || tok.pos_detail == "連体詞" {
                if let Some(noun_head) = find_attributive_noun_head(
                    idx,
                    content_indices,
                    tokens,
                    start_idx,
                    &paren_depths,
                ) {
                    ("amod", noun_head)
                } else if tok.pos == PosCategory::Adjective {
                    let Some(target) = find_nearest_predicate(
                        idx,
                        content_indices,
                        tokens,
                        true,
                        false,
                        start_idx,
                        &paren_depths,
                    )
                    .or_else(|| clause_head.filter(|_| idx_depth == 0)) else {
                        continue;
                    };
                    if idx >= target {
                        continue;
                    }
                    ("amod", target)
                } else {
                    continue;
                }
            } else if tok.pos == PosCategory::Verb {
                if let Some(noun_head) = find_adnominal_verb_noun_head(
                    idx,
                    content_indices,
                    tokens,
                    start_idx,
                    &paren_depths,
                ) {
                    ("acl", noun_head)
                } else {
                    continue;
                }
            } else {
                continue;
            };
            let dist = bunsetsu_distance(
                content_indices,
                tokens,
                idx,
                head_idx,
                start_idx,
                &paren_depths,
            );
            deps.push(DepEdge {
                sentence_id: sent_id,
                dep_token_idx: idx as u32,
                head_token_idx: head_idx as u32,
                relation: rel,
                distance: dist,
            });
        }
        clause_start = pos + 1;
    }
}

/// Build default UnifiedMatchVm populated with Japanese practical rules.
pub fn build_default_japanese_vm(suppress_dialogue_normative: bool) -> UnifiedMatchVm {
    let prose_only = ScopePolicy::default();
    let prose_and_dialogue = ScopePolicy {
        allowed_span_mask: SpanKind::Heading.scope_bit()
            | SpanKind::Paragraph.scope_bit()
            | SpanKind::Dialogue.scope_bit()
            | SpanKind::Note.scope_bit(),
        skip_in_vertical: false,
    };

    let prh_rules = vec![
        PrhRule {
            code: DiagnosticCode::builtin("P02004").unwrap(),
            severity: Severity::Warning,
            pattern: "窓".to_string(),
            expected: "ウィンドウ".to_string(),
            scope: prose_only,
            message: "「窓」を「ウィンドウ」へ統一してください (`prh` 見本規則)".to_string(),
        },
        PrhRule {
            code: DiagnosticCode::builtin("P02004").unwrap(),
            severity: Severity::Notice,
            pattern: "することができる".to_string(),
            expected: "できる".to_string(),
            scope: prose_only,
            message: "冗長表現「することができる」が検出されました".to_string(),
        },
    ];

    let token_rules = vec![
        // Genuine consecutive double-particle errors (`が が` / `を を` / `が を` / `に を` etc.)
        TokenSequenceRule {
            code: DiagnosticCode::builtin("P02001").unwrap(),
            severity: Severity::Error,
            sequence: vec![
                TokenMatcher::Pos(PosCategory::Particle),
                TokenMatcher::Pos(PosCategory::Particle),
            ],
            guard: TokenPairGuard::DoubleParticle,
            target_index: 1,
            respect_hard_boundary: true,
            scope: prose_and_dialogue,
            replacement: None,
            message: "助詞が連続しています (二重助詞候補)",
        },
        // ra-nuki: e.g. 見れる / 食べれる
        TokenSequenceRule {
            code: DiagnosticCode::builtin("P02002").unwrap(),
            severity: Severity::Notice,
            sequence: vec![TokenMatcher::ExactSurface("見れる")],
            guard: TokenPairGuard::None,
            target_index: 0,
            respect_hard_boundary: true,
            scope: prose_only,
            replacement: Some("見られる"),
            message: "ら抜き言葉の候補「見れる」が検出されました (会話文では尊重して除外設定可)",
        },
        TokenSequenceRule {
            code: DiagnosticCode::builtin("P02002").unwrap(),
            severity: Severity::Notice,
            sequence: vec![TokenMatcher::ExactSurface("食べれる")],
            guard: TokenPairGuard::None,
            target_index: 0,
            respect_hard_boundary: true,
            scope: prose_only,
            replacement: Some("食べられる"),
            message: "ら抜き言葉の候補「食べれる」が検出されました",
        },
        // sa-ire: e.g. 書かさ + せる
        TokenSequenceRule {
            code: DiagnosticCode::builtin("P02003").unwrap(),
            severity: Severity::Warning,
            sequence: vec![
                TokenMatcher::ExactSurface("書かさ"),
                TokenMatcher::ExactSurface("せる"),
            ],
            guard: TokenPairGuard::None,
            target_index: 0,
            respect_hard_boundary: true,
            scope: prose_only,
            replacement: Some("書か"),
            message: "さ入れ表現の候補が検出されました",
        },
    ];

    UnifiedMatchVm {
        prh_rules,
        token_rules,
        max_dep_distance: Some(8),
        suppress_dialogue_normative,
    }
}

fn is_kanji(ch: char) -> bool {
    ('\u{4E00}'..='\u{9FFF}').contains(&ch) || ('\u{3400}'..='\u{4DBF}').contains(&ch)
}

fn is_katakana(ch: char) -> bool {
    ('\u{30A0}'..='\u{30FF}').contains(&ch)
}

#[cfg(test)]
mod tests {
    use poc_markup::{InputFormat, parse_document};

    use super::*;

    #[test]
    fn hard_boundary_and_transparent_anchor_work_end_to_end() {
        let text = "`build`する。\n第[= version]版を読む。\n語[index a]を見る。\n";
        let mut parsed = parse_document("doc.gm", text, InputFormat::GolemGm, LangCode::Ja, "base");
        let dict = JaDictionaryStack::standard_minimal();
        let model = JaModelWeights::neutral_base();
        let (_stats, _) = analyze_japanese(&mut parsed.ir, &dict, &model);

        let surfaces: Vec<&str> = parsed
            .ir
            .tokens
            .iter()
            .filter(|t| t.pos != PosCategory::Symbol)
            .map(|t| t.surface.as_str())
            .collect();
        // `build` is isolated as <CODE> token; `する` is split cleanly; `語[index a]を` becomes `語` + `を`.
        assert!(surfaces.contains(&"<CODE>"));
        assert!(surfaces.contains(&"する"));
        assert!(surfaces.contains(&"語"));
        assert!(surfaces.contains(&"を"));
        assert!(surfaces.contains(&"第"));
        assert!(surfaces.contains(&"版"));
    }

    #[test]
    fn dialogue_suppresses_ranuki_while_prose_flags_it() {
        let text = "地の文で見れる。\n太郎: 「会話では見れる。」\n";
        let mut parsed = parse_document(
            "story.md",
            text,
            InputFormat::Markdown,
            LangCode::Ja,
            "base",
        );
        let dict = JaDictionaryStack::standard_minimal();
        let model = JaModelWeights::neutral_base();
        let (stats, _) = analyze_japanese(&mut parsed.ir, &dict, &model);
        assert_eq!(stats.ra_nuki_count, 2);

        let vm = build_default_japanese_vm(true);
        let diags = vm.evaluate(&parsed.ir);
        let ranuki: Vec<&Diagnostic> = diags
            .iter()
            .filter(|d| d.code.as_str() == "P02002")
            .collect();
        assert_eq!(ranuki.len(), 1);
    }

    #[test]
    fn valid_compound_particles_and_clause_boundaries_produce_no_false_positives() {
        let valid = "鏡に映るのはわたしたちだけではない。\n可愛いものと小さい女の子が好きで、わたしのことが好き。\nそういうのの真似事をしてみたときはあるけど。\n大きいのの名前を教えて。そんなのの真似をするな。\n胸に顔をうずめて、撫でるたびに肩を震わせ曖昧な声を漏らしていた先輩が急に冷静になったみたいにいう。\nそれと同時に、日和はただわたしを楽しませるためだけにこんなことをするとは思えていなかった。\n";
        let mut parsed = parse_document(
            "valid.md",
            valid,
            InputFormat::Markdown,
            LangCode::Ja,
            "base",
        );
        let dict = JaDictionaryStack::standard_minimal();
        let model = JaModelWeights::neutral_base();
        let (_stats, extra) = analyze_japanese(&mut parsed.ir, &dict, &model);
        let vm = build_default_japanese_vm(true);
        let mut diags = extra;
        diags.extend(vm.evaluate(&parsed.ir));

        assert!(
            !diags
                .iter()
                .any(|d| d.code.as_str() == "P02001" || d.code.as_str() == "P02005"),
            "unexpected diagnostics: {:?}",
            diags
        );

        let broken = "私は本をを読む。鏡に学校にを映す。東京のの鏡。そういうののが好き。";
        let mut parsed_bad = parse_document(
            "bad.md",
            broken,
            InputFormat::Markdown,
            LangCode::Ja,
            "base",
        );
        let _ = analyze_japanese(&mut parsed_bad.ir, &dict, &model);
        let bad_diags = vm.evaluate(&parsed_bad.ir);
        let p02001_count = bad_diags
            .iter()
            .filter(|d| d.code.as_str() == "P02001")
            .count();
        assert_eq!(p02001_count, 4);

        let long_dep =
            "私が可愛い小さい大きな青い高い漢字と漢字と漢字と漢字と漢字と漢字と漢字と語を読む。";
        let mut parsed_long = parse_document(
            "long.md",
            long_dep,
            InputFormat::Markdown,
            LangCode::Ja,
            "base",
        );
        let _ = analyze_japanese(&mut parsed_long.ir, &dict, &model);
        let long_diags = vm.evaluate(&parsed_long.ir);
        assert!(
            long_diags.iter().any(|d| d.code.as_str() == "P02005"),
            "expected P02005 on genuine long-distance subject/predicate: {:?}",
            long_diags
        );
    }

    #[test]
    fn no_comma_novel_clauses_and_matrix_viterbi_prevent_false_p02005() {
        let mut dict = JaDictionaryStack::standard_minimal();
        let csv = concat!(
            "広く,5170,5170,7117,,形容詞,一般,*,*,形容詞,連用形-一般,ヒロク,,\n",
            "使わ,1408,1408,8241,,動詞,一般,*,*,五段-ワア行,未然形-一般,ツカワ,,\n",
            "れ,100,100,8651,,助動詞,*,*,*,助動詞-レル,連用形-一般,レ,,\n",
            "て,750,750,6139,,助詞,接続助詞,*,*,*,*,テ,,\n",
            "い,1895,1895,10178,,動詞,非自立可能,*,*,上一段-ア行,連用形-一般,イ,いる,いる\n",
            "た,230,230,7738,,助動詞,*,*,*,助動詞-タ,連体形-一般,タ,,\n",
            "いた,5142,5142,10445,,名詞,普通名詞,一般,*,*,*,イタ,,\n",
            "し,1853,1853,6783,,動詞,非自立可能,*,*,サ行変格,連用形-一般,シ,,\n",
            "して,5930,5930,9827,,接続詞,*,*,*,*,*,シテ,,\n",
            "読ま,1408,1408,8412,,動詞,一般,*,*,五段-マ行,未然形-一般,ヨマ,,\n",
            "せる,200,200,9641,,助動詞,*,*,*,助動詞-セル,終止形-一般,セル,,\n",
            "で,750,750,4934,,助詞,格助詞,*,*,*,*,デ,,\n",
            "に,750,750,4481,,助詞,格助詞,*,*,*,*,ニ,,\n",
            "を,750,750,4464,,助詞,格助詞,*,*,*,*,ヲ,,\n",
            "ファイル,5142,5142,2168,,名詞,普通名詞,一般,*,*,*,ファイル,,\n",
            "で,5142,5142,9000,,名詞,普通名詞,一般,*,*,*,デ,,\n",
            "暴力の,5142,5142,99999,,名詞,普通名詞,一般,*,*,*,ボウリョクノ,,\n",
        );
        let matrix = concat!(
            "6000 6000\n",
            "5170 1408 -4000\n",
            "1408 100 -5000\n",
            "100 750 -4000\n",
            "750 1895 -5796\n",
            "750 5142 2182\n",
            "1895 230 -9843\n",
            "5142 5142 3000\n",
            "5142 750 -2000\n",
            "750 1408 -1000\n",
            "5142 1853 -4051\n",
            "1853 750 -7782\n",
            "5142 5930 753\n",
        );
        let bin = sys_dict::compile_sudachi_csv_with_matrix(csv, Some(matrix)).unwrap();
        let sys = alloc::sync::Arc::new(sys_dict::CompiledSystemDict::from_bytes(bin).unwrap());
        dict = dict.with_compiled_system(sys);

        let text = "広く使われていた Shift_JIS でファイルを読ませる。\n";
        let mut parsed =
            parse_document("sjis.md", text, InputFormat::Markdown, LangCode::Ja, "base");
        let model = JaModelWeights::neutral_base();
        let _ = analyze_japanese(&mut parsed.ir, &dict, &model);
        let vm = build_default_japanese_vm(true);
        let diags = vm.evaluate(&parsed.ir);
        assert!(
            !diags.iter().any(|d| d.code.as_str() == "P02005"),
            "unexpected P02005: {:?}",
            diags
        );
        // 広く modifies 使わ (`amod`), 使わ modifies Shift (`acl`).
        assert!(parsed.ir.deps.iter().any(|d| {
            d.relation == "amod"
                && parsed.ir.tokens[d.dep_token_idx as usize].surface == "広く"
                && parsed.ir.tokens[d.head_token_idx as usize].surface == "使わ"
        }));
        assert!(parsed.ir.deps.iter().any(|d| {
            d.relation == "acl"
                && parsed.ir.tokens[d.dep_token_idx as usize].surface == "使わ"
                && parsed.ir.tokens[d.head_token_idx as usize].surface == "Shift"
        }));
    }

    #[test]
    fn parenthetical_annotations_and_double_wo_do_not_misattach_or_inflate_p02005() {
        let mut dict = JaDictionaryStack::standard_minimal();
        let csv = concat!(
            "書い,1408,1408,8241,,動詞,一般,*,*,五段-カ行,連用形-一般,カイ,,\n",
            "た,230,230,7738,,助動詞,*,*,*,助動詞-タ,連体形-一般,タ,,\n",
            "もの,5142,5142,3000,,名詞,普通名詞,サ変可能,*,*,*,モノ,,\n",
            "を,750,750,4464,,助詞,格助詞,*,*,*,*,ヲ,,\n",
            "配布,5142,5142,3000,,名詞,普通名詞,サ変可能,*,*,*,ハイフ,,\n",
            "元,5142,5142,3000,,名詞,普通名詞,一般,*,*,*,モト,,\n",
            "リポジトリ,5142,5142,3000,,名詞,普通名詞,一般,*,*,*,リポジトリ,,\n",
            "の,750,750,3360,,助詞,連体化,*,*,*,*,ノ,,\n",
            "に,750,750,4481,,助詞,格助詞,*,*,*,*,ニ,,\n",
            "送れ,1408,1408,8241,,動詞,一般,*,*,五段-ラ行,仮定形-一般,オクレ,,\n",
            "ば,750,750,4000,,助詞,接続助詞,*,*,*,*,バ,,\n",
            "欧文,5142,5142,3000,,名詞,普通名詞,一般,*,*,*,オウブン,,\n",
            "と,750,750,4284,,助詞,格助詞,*,*,*,*,ト,,\n",
            "和文,5142,5142,3000,,名詞,普通名詞,一般,*,*,*,ワブン,,\n",
            "段落,5142,5142,3000,,名詞,普通名詞,一般,*,*,*,ダンラク,,\n",
            "同じ,5170,5170,7117,,形状詞,一般,*,*,*,*,オナジ,,\n",
            "方式,5142,5142,3000,,名詞,普通名詞,一般,*,*,*,ホウシキ,,\n",
            "全体,5142,5142,3000,,名詞,普通名詞,一般,*,*,*,ゼンタイ,,\n",
            "で,750,750,4934,,助詞,格助詞,*,*,*,*,デ,,\n",
            "改行,5142,5142,3000,,名詞,普通名詞,サ変可能,*,*,*,カイギョウ,,\n",
            "位置,5142,5142,3000,,名詞,普通名詞,一般,*,*,*,イチ,,\n",
            "選ぶ,1408,1408,8241,,動詞,一般,*,*,五段-バ行,連体形-一般,エラブ,,\n",
            "行,5142,5142,3000,,名詞,普通名詞,一般,*,*,*,ギョウ,,\n",
            "分け,1408,1408,8241,,動詞,一般,*,*,下一段-カ行,連用形-一般,ワケ,,\n",
        );
        let bin = sys_dict::compile_sudachi_csv_with_matrix(csv, None).unwrap();
        let sys = alloc::sync::Arc::new(sys_dict::CompiledSystemDict::from_bytes(bin).unwrap());
        dict = dict.with_compiled_system(sys);
        let model = JaModelWeights::neutral_base();
        let vm = build_default_japanese_vm(true);

        // Case 1: parenthetical gloss inside object -> predicate must not inflate distance to > 8.
        let s1 = "書いたものを upstream（Golem の配布元のリポジトリ）に送れば、正しい。\n";
        let mut ir1 = parse_document("p1.gm", s1, InputFormat::GolemGm, LangCode::Ja, "base").ir;
        let _ = analyze_japanese(&mut ir1, &dict, &model);
        let d1 = vm.evaluate(&ir1);
        assert!(
            !d1.iter().any(|d| d.code.as_str() == "P02005"),
            "unexpected P02005 on parenthetical gloss: {:?}",
            d1
        );

        // Case 2: outer `段落を` must attach to outer `分け`, NOT inner parenthetical `選ぶ`.
        let s2 = "欧文と和文の段落を TeX と同じ Knuth-Plass の方式（段落の全体で改行の位置を選ぶ方式）[cite knuth-plass] で行に分け。\n";
        let mut ir2 = parse_document("p2.gm", s2, InputFormat::GolemGm, LangCode::Ja, "base").ir;
        let _ = analyze_japanese(&mut ir2, &dict, &model);
        let d2 = vm.evaluate(&ir2);
        assert!(
            ir2.deps.iter().any(|dep| {
                dep.relation == "obj"
                    && ir2.tokens[dep.dep_token_idx as usize].surface == "段落"
                    && ir2.tokens[dep.head_token_idx as usize].surface == "分け"
            }),
            "expected outer 段落 to attach to 分け, deps={:?}",
            ir2.deps
                .iter()
                .map(|d| (
                    &ir2.tokens[d.dep_token_idx as usize].surface,
                    d.relation,
                    &ir2.tokens[d.head_token_idx as usize].surface,
                    d.distance
                ))
                .collect::<Vec<_>>()
        );
        assert!(
            !ir2.deps.iter().any(|dep| {
                ir2.tokens[dep.dep_token_idx as usize].surface == "段落"
                    && ir2.tokens[dep.head_token_idx as usize].surface == "選ぶ"
            }),
            "outer 段落 must not attach to parenthetical 選ぶ"
        );
        assert!(
            !d2.iter().any(|d| d.code.as_str() == "P02005"),
            "unexpected P02005 on parenthetical spec sentence: {:?}",
            d2
        );
    }

    #[test]
    fn train_from_irs_excludes_inline_register_tokens() {
        let dict = JaDictionaryStack::standard_minimal();
        let src = "[style igen: あらららら]を聞き、通常の小説を書く。\n";
        let mut out = parse_document("train.gm", src, InputFormat::GolemGm, LangCode::Ja, "base");
        let _ = analyze_japanese(&mut out.ir, &dict, &JaModelWeights::neutral_base());
        let weights = JaModelWeights::train_from_irs("p", 42, &[out.ir]);
        assert!(!weights.vocab_bonus_milli.contains_key("あらららら"));
        assert!(weights.vocab_bonus_milli.contains_key("小説"));
    }

    #[test]
    fn clause_initial_conjunctive_adverb_and_hyphenated_ascii_ident_prevent_false_p02005() {
        let mut dict = JaDictionaryStack::standard_minimal();
        let csv = concat!(
            "たとえば,5930,5930,8311,,副詞,*,*,*,*,*,タトエバ,例えば,\n",
            "gol,5142,5142,2809,,名詞,普通名詞,一般,*,*,*,ゴル,,\n",
            "em,5142,5142,2570,,名詞,普通名詞,一般,*,*,*,em,,\n",
            "cl,5142,5142,2880,,名詞,普通名詞,一般,*,*,*,cl,,\n",
            "i,5142,5142,5534,,名詞,普通名詞,一般,*,*,*,i,,\n",
            "は,750,750,3846,,助詞,係助詞,*,*,*,*,ハ,,\n",
            "に,750,750,4481,,助詞,格助詞,*,*,*,*,ニ,,\n",
            "も,750,750,5090,,助詞,係助詞,*,*,*,*,モ,,\n",
            "直接,5930,5930,6950,,副詞,*,*,*,*,*,チョクセツ,,\n",
            "依存,5142,5142,4718,,名詞,普通名詞,サ変可能,*,*,*,イゾン,,\n",
            "し,1853,1853,6783,,動詞,非自立可能,*,*,サ行変格,連用形-一般,シ,,\n",
        );
        let bin = sys_dict::compile_sudachi_csv_with_matrix(csv, None).unwrap();
        let sys = alloc::sync::Arc::new(sys_dict::CompiledSystemDict::from_bytes(bin).unwrap());
        dict = dict.with_compiled_system(sys);
        let model = JaModelWeights::neutral_base();
        let vm = build_default_japanese_vm(true);

        let s = "たとえば golem-cli は golem-evaluate にも直接依存し。\n";
        let mut parsed = parse_document("conj.md", s, InputFormat::Markdown, LangCode::Ja, "base");
        let _ = analyze_japanese(&mut parsed.ir, &dict, &model);
        let surfaces: Vec<&str> = parsed
            .ir
            .tokens
            .iter()
            .map(|t| t.surface.as_str())
            .collect();
        assert!(
            surfaces.contains(&"golem"),
            "expected intact `golem`, got {:?}",
            surfaces
        );
        assert!(
            surfaces.contains(&"cli"),
            "expected intact `cli`, got {:?}",
            surfaces
        );
        assert!(
            !surfaces.contains(&"gol"),
            "must not split ASCII word: {:?}",
            surfaces
        );

        let diags = vm.evaluate(&parsed.ir);
        assert!(
            !diags.iter().any(|d| d.code.as_str() == "P02005"),
            "conjunctive adverb `たとえば` must not fire P02005: {:?}",
            diags
        );
    }
}
