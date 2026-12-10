use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct RuleId(pub u16);

/// 128-bit ASCII bitset replacing `HashSet` character classes (`O(1)` lookup).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AsciiSet([u64; 2]);

impl AsciiSet {
    pub const fn empty() -> Self {
        Self([0, 0])
    }

    pub const fn insert(&mut self, b: u8) {
        if b < 64 {
            self.0[0] |= 1u64 << b;
        } else if b < 128 {
            self.0[1] |= 1u64 << (b - 64);
        }
    }

    pub const fn contains(self, b: u8) -> bool {
        if b < 64 {
            (self.0[0] & (1u64 << b)) != 0
        } else if b < 128 {
            (self.0[1] & (1u64 << (b - 64))) != 0
        } else {
            false
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PegExpr {
    Literal(String),
    Class(AsciiSet),
    Any,
    Seq(Vec<PegExpr>),
    Choice(Vec<PegExpr>),
    Star(Box<PegExpr>),
    Opt(Box<PegExpr>),
    Not(Box<PegExpr>),
    And(Box<PegExpr>),
    Call(RuleId),
    DelimPush(Box<PegExpr>),
    DelimDiff(Box<PegExpr>),
    DelimPopEq(Box<PegExpr>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PegRule {
    pub id: RuleId,
    pub name: String,
    pub expr: PegExpr,
    pub capture_node: bool,
    pub memoize: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PegCstNode {
    pub rule: String,
    pub start: u32,
    pub end: u32,
    pub children: Vec<PegCstNode>,
}

/// Dynamic PEG VM with ASCII bitsets, `RecognizeOnly` predicates, and `zoi` delimiter stack.
#[derive(Debug, Clone, Default)]
pub struct PegGrammar {
    pub rules: Vec<PegRule>,
    pub name_to_id: BTreeMap<String, RuleId>,
}

impl PegGrammar {
    /// Compile a runtime `.peg` / simplified `.hpeg` grammar (`Rule <- A / B` or `Rule = A / B`).
    pub fn compile_peg(src: &str) -> Result<Self, String> {
        let mut raw_defs: Vec<(String, String)> = Vec::new();
        for raw_line in src.lines() {
            let line = raw_line.split(';').next().unwrap_or("").trim();
            if line.is_empty() || line.starts_with('%') || line.starts_with("//") {
                continue;
            }
            if let Some((name, body)) = line.split_once("<-").or_else(|| line.split_once('=')) {
                let n = name.trim().to_string();
                let b = body.trim().to_string();
                if !n.is_empty() && !b.is_empty() {
                    raw_defs.push((n, b));
                }
            }
        }
        if raw_defs.is_empty() {
            return Err("PEG 文法規則が見つかりません".to_string());
        }

        let mut name_to_id = BTreeMap::new();
        for (idx, (name, _)) in raw_defs.iter().enumerate() {
            name_to_id.insert(name.clone(), RuleId(idx as u16));
        }

        let mut rules = Vec::with_capacity(raw_defs.len());
        for (idx, (name, body)) in raw_defs.into_iter().enumerate() {
            let mut p = ExprParser {
                src: body.as_bytes(),
                pos: 0,
                name_to_id: &name_to_id,
            };
            let expr = p.parse_choice()?;
            rules.push(PegRule {
                id: RuleId(idx as u16),
                name,
                expr,
                capture_node: true,
                memoize: true,
            });
        }

        Ok(Self { rules, name_to_id })
    }

    pub fn parse(&self, start: RuleId, input: &str) -> Result<PegCstNode, u32> {
        let mut vm = VmState {
            grammar: self,
            input: input.as_bytes(),
            delim_stack: Vec::new(),
            memo: BTreeMap::new(),
            furthest_fail: 0,
        };
        let (end, children) = vm.eval_rule(start, 0, false).ok_or(vm.furthest_fail)?;
        Ok(PegCstNode {
            rule: self.rules[start.0 as usize].name.clone(),
            start: 0,
            end,
            children,
        })
    }
}

struct VmState<'a> {
    grammar: &'a PegGrammar,
    input: &'a [u8],
    delim_stack: Vec<String>,
    memo: BTreeMap<(u16, u32), Option<(u32, Vec<PegCstNode>)>>,
    furthest_fail: u32,
}

impl<'a> VmState<'a> {
    fn eval_rule(
        &mut self,
        id: RuleId,
        pos: u32,
        recognize_only: bool,
    ) -> Option<(u32, Vec<PegCstNode>)> {
        let rule = self.grammar.rules.get(id.0 as usize)?;
        if rule.memoize && !recognize_only && self.delim_stack.is_empty() {
            if let Some(cached) = self.memo.get(&(id.0, pos)) {
                return cached.clone();
            }
        }
        let res = self.eval_expr(&rule.expr, pos, recognize_only);
        let mapped = res.map(|(end, children)| {
            if recognize_only || !rule.capture_node {
                (end, Vec::new())
            } else {
                (
                    end,
                    alloc::vec![PegCstNode {
                        rule: rule.name.clone(),
                        start: pos,
                        end,
                        children,
                    }],
                )
            }
        });
        if rule.memoize && !recognize_only && self.delim_stack.is_empty() {
            self.memo.insert((id.0, pos), mapped.clone());
        }
        mapped
    }

    fn eval_expr(
        &mut self,
        expr: &PegExpr,
        pos: u32,
        recognize_only: bool,
    ) -> Option<(u32, Vec<PegCstNode>)> {
        match expr {
            PegExpr::Literal(lit) => {
                let p = pos as usize;
                let lb = lit.as_bytes();
                if self.input.get(p..p + lb.len()) == Some(lb) {
                    Some(((p + lb.len()) as u32, Vec::new()))
                } else {
                    self.furthest_fail = self.furthest_fail.max(pos);
                    None
                }
            }
            PegExpr::Class(set) => {
                let b = *self.input.get(pos as usize)?;
                if set.contains(b) {
                    Some((pos + 1, Vec::new()))
                } else {
                    self.furthest_fail = self.furthest_fail.max(pos);
                    None
                }
            }
            PegExpr::Any => {
                let rest = core::str::from_utf8(self.input.get(pos as usize..)?).ok()?;
                let ch = rest.chars().next()?;
                Some((pos + ch.len_utf8() as u32, Vec::new()))
            }
            PegExpr::Seq(items) => {
                let mut cur = pos;
                let mut nodes = Vec::new();
                let stack_snap = self.delim_stack.len();
                for item in items {
                    let Some((next_pos, sub)) = self.eval_expr(item, cur, recognize_only) else {
                        self.delim_stack.truncate(stack_snap);
                        return None;
                    };
                    cur = next_pos;
                    if !recognize_only {
                        nodes.extend(sub);
                    }
                }
                Some((cur, nodes))
            }
            PegExpr::Choice(branches) => {
                for b in branches {
                    let stack_snap = self.delim_stack.len();
                    if let Some(ok) = self.eval_expr(b, pos, recognize_only) {
                        return Some(ok);
                    }
                    self.delim_stack.truncate(stack_snap);
                }
                None
            }
            PegExpr::Star(inner) => {
                let mut cur = pos;
                let mut nodes = Vec::new();
                while let Some((next_pos, sub)) = self.eval_expr(inner, cur, recognize_only) {
                    if next_pos == cur {
                        break;
                    }
                    cur = next_pos;
                    if !recognize_only {
                        nodes.extend(sub);
                    }
                }
                Some((cur, nodes))
            }
            PegExpr::Opt(inner) => {
                let stack_snap = self.delim_stack.len();
                if let Some(ok) = self.eval_expr(inner, pos, recognize_only) {
                    Some(ok)
                } else {
                    self.delim_stack.truncate(stack_snap);
                    Some((pos, Vec::new()))
                }
            }
            PegExpr::Not(inner) => {
                let saved = self.delim_stack.clone();
                let ok = self.eval_expr(inner, pos, true).is_some();
                self.delim_stack = saved;
                if ok {
                    self.furthest_fail = self.furthest_fail.max(pos);
                    None
                } else {
                    Some((pos, Vec::new()))
                }
            }
            PegExpr::And(inner) => {
                let saved = self.delim_stack.clone();
                let ok = self.eval_expr(inner, pos, true).is_some();
                self.delim_stack = saved;
                if ok {
                    Some((pos, Vec::new()))
                } else {
                    self.furthest_fail = self.furthest_fail.max(pos);
                    None
                }
            }
            PegExpr::Call(id) => self.eval_rule(*id, pos, recognize_only),
            PegExpr::DelimPush(inner) => {
                let (end, nodes) = self.eval_expr(inner, pos, recognize_only)?;
                let cap = core::str::from_utf8(&self.input[pos as usize..end as usize])
                    .unwrap_or("")
                    .trim()
                    .to_string();
                self.delim_stack.push(cap);
                Some((end, nodes))
            }
            PegExpr::DelimDiff(inner) => {
                let (end, nodes) = self.eval_expr(inner, pos, recognize_only)?;
                let cap = core::str::from_utf8(&self.input[pos as usize..end as usize])
                    .unwrap_or("")
                    .trim();
                if self.delim_stack.last().is_some_and(|top| top == cap) {
                    None
                } else {
                    Some((end, nodes))
                }
            }
            PegExpr::DelimPopEq(inner) => {
                let (end, nodes) = self.eval_expr(inner, pos, recognize_only)?;
                let cap = core::str::from_utf8(&self.input[pos as usize..end as usize])
                    .unwrap_or("")
                    .trim();
                if self.delim_stack.last().is_some_and(|top| top == cap) {
                    self.delim_stack.pop();
                    Some((end, nodes))
                } else {
                    None
                }
            }
        }
    }
}

struct ExprParser<'a> {
    src: &'a [u8],
    pos: usize,
    name_to_id: &'a BTreeMap<String, RuleId>,
}

impl<'a> ExprParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.src.len() && self.src[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn parse_choice(&mut self) -> Result<PegExpr, String> {
        let mut items = alloc::vec![self.parse_seq()?];
        loop {
            self.skip_ws();
            if self.src.get(self.pos) == Some(&b'/') {
                self.pos += 1;
                items.push(self.parse_seq()?);
            } else {
                break;
            }
        }
        if items.len() == 1 {
            Ok(items.pop().unwrap())
        } else {
            Ok(PegExpr::Choice(items))
        }
    }

    fn parse_seq(&mut self) -> Result<PegExpr, String> {
        let mut items = Vec::new();
        loop {
            self.skip_ws();
            match self.src.get(self.pos) {
                None | Some(b'/') | Some(b')') => break,
                _ => items.push(self.parse_prefix()?),
            }
        }
        if items.len() == 1 {
            Ok(items.pop().unwrap())
        } else {
            Ok(PegExpr::Seq(items))
        }
    }

    fn parse_prefix(&mut self) -> Result<PegExpr, String> {
        self.skip_ws();
        match self.src.get(self.pos) {
            Some(b'&') => {
                self.pos += 1;
                Ok(PegExpr::And(Box::new(self.parse_suffix()?)))
            }
            Some(b'!') => {
                self.pos += 1;
                Ok(PegExpr::Not(Box::new(self.parse_suffix()?)))
            }
            _ => self.parse_suffix(),
        }
    }

    fn parse_suffix(&mut self) -> Result<PegExpr, String> {
        let mut base = self.parse_atom()?;
        loop {
            self.skip_ws();
            match self.src.get(self.pos) {
                Some(b'*') => {
                    self.pos += 1;
                    base = PegExpr::Star(Box::new(base));
                }
                Some(b'+') => {
                    self.pos += 1;
                    base = PegExpr::Seq(alloc::vec![base.clone(), PegExpr::Star(Box::new(base))]);
                }
                Some(b'?') => {
                    self.pos += 1;
                    base = PegExpr::Opt(Box::new(base));
                }
                _ => break,
            }
        }
        Ok(base)
    }

    fn parse_atom(&mut self) -> Result<PegExpr, String> {
        self.skip_ws();
        match self.src.get(self.pos) {
            Some(b'(') => {
                self.pos += 1;
                let inner = self.parse_choice()?;
                self.skip_ws();
                if self.src.get(self.pos) != Some(&b')') {
                    return Err("括弧 `)` が不足しています".to_string());
                }
                self.pos += 1;
                Ok(inner)
            }
            Some(b'"') | Some(b'\'') => {
                let q = self.src[self.pos];
                self.pos += 1;
                let s = self.pos;
                while self.pos < self.src.len() && self.src[self.pos] != q {
                    self.pos += 1;
                }
                let lit = core::str::from_utf8(&self.src[s..self.pos])
                    .map_err(|_| "UTF-8 エラー".to_string())?
                    .to_string();
                if self.pos < self.src.len() {
                    self.pos += 1;
                }
                Ok(PegExpr::Literal(lit))
            }
            Some(b'[') => {
                self.pos += 1;
                let mut set = AsciiSet::empty();
                while self.pos < self.src.len() && self.src[self.pos] != b']' {
                    let a = self.src[self.pos];
                    self.pos += 1;
                    if self.src.get(self.pos) == Some(&b'-')
                        && self.src.get(self.pos + 1).is_some_and(|b| *b != b']')
                    {
                        self.pos += 1;
                        let b = self.src[self.pos];
                        self.pos += 1;
                        for c in a..=b {
                            set.insert(c);
                        }
                    } else {
                        set.insert(a);
                    }
                }
                if self.pos < self.src.len() {
                    self.pos += 1;
                }
                Ok(PegExpr::Class(set))
            }
            Some(b'.') => {
                self.pos += 1;
                Ok(PegExpr::Any)
            }
            _ => {
                let s = self.pos;
                while self.pos < self.src.len()
                    && (self.src[self.pos].is_ascii_alphanumeric() || self.src[self.pos] == b'_')
                {
                    self.pos += 1;
                }
                if self.pos == s {
                    return Err("予期しないトークンです".to_string());
                }
                let ident = core::str::from_utf8(&self.src[s..self.pos]).unwrap();
                let id = self
                    .name_to_id
                    .get(ident)
                    .copied()
                    .ok_or_else(|| alloc::format!("未定義規則 `{}`", ident))?;
                Ok(PegExpr::Call(id))
            }
        }
    }
}
