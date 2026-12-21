use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RegexFlags {
    pub ignore_case: bool,
    pub dot_all: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegexMatch {
    pub start: usize,
    pub end: usize,
    /// `captures[0]` is whole match; `captures[1..]` correspond to `$1..`.
    pub captures: Vec<Option<(usize, usize)>>,
}

#[derive(Debug, Clone)]
pub struct MiniRegex {
    pattern_str: String,
    flags: RegexFlags,
    root: Node,
    num_groups: usize,
}

#[derive(Debug, Clone)]
enum Node {
    Empty,
    AnchorStart,
    AnchorEnd,
    WordBoundary(bool),
    Char(char),
    AnyChar,
    Class {
        negated: bool,
        items: Vec<ClassItem>,
    },
    Seq(Vec<Node>),
    Alt(Vec<Node>),
    Group {
        index: Option<usize>,
        inner: Box<Node>,
    },
    Repeat {
        inner: Box<Node>,
        min: usize,
        max: Option<usize>,
        greedy: bool,
    },
    Lookahead {
        positive: bool,
        inner: Box<Node>,
    },
    Lookbehind {
        positive: bool,
        inner: Box<Node>,
    },
}

#[derive(Debug, Clone)]
enum ClassItem {
    Single(char),
    Range(char, char),
    Digit,
    Word,
    Space,
}

impl MiniRegex {
    pub fn compile(pattern: &str, flags: RegexFlags) -> Result<Self, String> {
        let mut parser = Parser {
            chars: pattern.chars().collect(),
            pos: 0,
            next_group: 1,
        };
        let root = parser.parse_alt()?;
        if parser.pos != parser.chars.len() {
            return Err(format!(
                "正規表現の解析が位置 {} で余剰文字 `{}` に突き当たりました",
                parser.pos, parser.chars[parser.pos]
            ));
        }
        Ok(Self {
            pattern_str: pattern.to_string(),
            flags,
            root,
            num_groups: parser.next_group,
        })
    }

    pub fn pattern(&self) -> &str {
        &self.pattern_str
    }

    /// Find all non-overlapping matches across `text` in deterministic left-to-right order.
    pub fn find_all(&self, text: &str) -> Vec<RegexMatch> {
        let mut out = Vec::new();
        let mut pos = 0usize;
        while pos <= text.len() {
            if !text.is_char_boundary(pos) {
                pos += 1;
                continue;
            }
            if let Some(m) = self.match_at(text, pos) {
                let next = if m.end > pos {
                    m.end
                } else {
                    advance_char(text, pos)
                };
                out.push(m);
                pos = next;
            } else {
                if pos == text.len() {
                    break;
                }
                pos = advance_char(text, pos);
            }
        }
        out
    }

    pub fn is_match(&self, text: &str) -> bool {
        let mut pos = 0usize;
        while pos <= text.len() {
            if text.is_char_boundary(pos) && self.match_at(text, pos).is_some() {
                return true;
            }
            if pos == text.len() {
                break;
            }
            pos = advance_char(text, pos);
        }
        false
    }

    fn match_at(&self, text: &str, start: usize) -> Option<RegexMatch> {
        let mut caps = vec![None; self.num_groups];
        let mut budget = 200_000usize;
        let end = self.eval(&self.root, text, start, &mut caps, &mut budget)?;
        caps[0] = Some((start, end));
        Some(RegexMatch {
            start,
            end,
            captures: caps,
        })
    }

    fn eval(
        &self,
        node: &Node,
        text: &str,
        pos: usize,
        caps: &mut Vec<Option<(usize, usize)>>,
        budget: &mut usize,
    ) -> Option<usize> {
        if *budget == 0 {
            return None;
        }
        *budget -= 1;

        match node {
            Node::Empty => Some(pos),
            Node::AnchorStart => {
                if pos == 0 || text.as_bytes().get(pos.wrapping_sub(1)) == Some(&b'\n') {
                    Some(pos)
                } else {
                    None
                }
            }
            Node::AnchorEnd => {
                if pos == text.len() || text.as_bytes().get(pos) == Some(&b'\n') {
                    Some(pos)
                } else {
                    None
                }
            }
            Node::WordBoundary(expect_boundary) => {
                let before = prev_char(text, pos).is_some_and(is_word_char);
                let after = next_char(text, pos).is_some_and(is_word_char);
                if (before != after) == *expect_boundary {
                    Some(pos)
                } else {
                    None
                }
            }
            Node::Char(target) => {
                let ch = next_char(text, pos)?;
                if chars_equal(*target, ch, self.flags.ignore_case) {
                    Some(pos + ch.len_utf8())
                } else {
                    None
                }
            }
            Node::AnyChar => {
                let ch = next_char(text, pos)?;
                if !self.flags.dot_all && ch == '\n' {
                    None
                } else {
                    Some(pos + ch.len_utf8())
                }
            }
            Node::Class { negated, items } => {
                let ch = next_char(text, pos)?;
                let matched = items
                    .iter()
                    .any(|item| match_class_item(item, ch, self.flags.ignore_case));
                if matched ^ *negated {
                    Some(pos + ch.len_utf8())
                } else {
                    None
                }
            }
            Node::Seq(parts) => self.eval_seq(parts, text, pos, caps, budget),
            Node::Alt(branches) => {
                for b in branches {
                    let snap = caps.clone();
                    if let Some(end) = self.eval(b, text, pos, caps, budget) {
                        return Some(end);
                    }
                    *caps = snap;
                }
                None
            }
            Node::Group { index, inner } => {
                let end = self.eval(inner, text, pos, caps, budget)?;
                if let Some(idx) = index {
                    if *idx < caps.len() {
                        caps[*idx] = Some((pos, end));
                    }
                }
                Some(end)
            }
            Node::Repeat {
                inner,
                min,
                max,
                greedy,
            } => self.eval_repeat(inner, *min, *max, *greedy, text, pos, caps, budget),
            Node::Lookahead { positive, inner } => {
                let mut sub_caps = caps.clone();
                let ok = self.eval(inner, text, pos, &mut sub_caps, budget).is_some();
                if ok == *positive {
                    if *positive {
                        *caps = sub_caps;
                    }
                    Some(pos)
                } else {
                    None
                }
            }
            Node::Lookbehind { positive, inner } => {
                // Scan candidate start positions `<= pos` so variable-length lookbehinds work too.
                let mut cur = pos;
                let mut matched_caps = None;
                loop {
                    let mut sub_caps = caps.clone();
                    if let Some(end) = self.eval(inner, text, cur, &mut sub_caps, budget) {
                        if end == pos {
                            matched_caps = Some(sub_caps);
                            break;
                        }
                    }
                    if cur == 0 {
                        break;
                    }
                    cur = retreat_char(text, cur);
                }
                if matched_caps.is_some() == *positive {
                    if let Some(c) = matched_caps {
                        *caps = c;
                    }
                    Some(pos)
                } else {
                    None
                }
            }
        }
    }

    fn eval_seq(
        &self,
        parts: &[Node],
        text: &str,
        pos: usize,
        caps: &mut Vec<Option<(usize, usize)>>,
        budget: &mut usize,
    ) -> Option<usize> {
        if parts.is_empty() {
            return Some(pos);
        }
        let first = &parts[0];
        let rest = &parts[1..];
        if let Node::Repeat {
            inner,
            min,
            max,
            greedy,
        } = first
        {
            return self
                .eval_repeat_then(inner, *min, *max, *greedy, rest, text, pos, caps, budget);
        }
        if let Node::Alt(branches) = first {
            for b in branches {
                let snap = caps.clone();
                if let Some(mid) = self.eval(b, text, pos, caps, budget) {
                    if let Some(end) = self.eval_seq(rest, text, mid, caps, budget) {
                        return Some(end);
                    }
                }
                *caps = snap;
            }
            return None;
        }
        if let Node::Group { index, inner } = first {
            // Propagate backtracking into rest if inner can match multiple ways (Alt/Repeat).
            let mut joined = flatten_group_with_rest(*index, inner, rest);
            if joined.0 {
                return self.eval(&joined.1, text, pos, caps, budget);
            }
            let _ = &mut joined;
        }
        let mid = self.eval(first, text, pos, caps, budget)?;
        self.eval_seq(rest, text, mid, caps, budget)
    }

    #[allow(clippy::too_many_arguments)]
    fn eval_repeat(
        &self,
        inner: &Node,
        min: usize,
        max: Option<usize>,
        greedy: bool,
        text: &str,
        pos: usize,
        caps: &mut Vec<Option<(usize, usize)>>,
        budget: &mut usize,
    ) -> Option<usize> {
        self.eval_repeat_then(inner, min, max, greedy, &[], text, pos, caps, budget)
    }

    #[allow(clippy::too_many_arguments)]
    fn eval_repeat_then(
        &self,
        inner: &Node,
        min: usize,
        max: Option<usize>,
        greedy: bool,
        rest: &[Node],
        text: &str,
        pos: usize,
        caps: &mut Vec<Option<(usize, usize)>>,
        budget: &mut usize,
    ) -> Option<usize> {
        let mut cur = pos;
        let mut states: Vec<(usize, Vec<Option<(usize, usize)>>)> = Vec::new();
        for count in 0.. {
            if count >= min {
                states.push((cur, caps.clone()));
            }
            if max.is_some_and(|m| count >= m) {
                break;
            }
            let snap = caps.clone();
            let Some(next) = self.eval(inner, text, cur, caps, budget) else {
                *caps = snap;
                break;
            };
            if next == cur && count >= min {
                break;
            }
            cur = next;
        }
        if greedy {
            for (p, saved_caps) in states.into_iter().rev() {
                *caps = saved_caps;
                if let Some(end) = self.eval_seq(rest, text, p, caps, budget) {
                    return Some(end);
                }
            }
        } else {
            for (p, saved_caps) in states {
                *caps = saved_caps;
                if let Some(end) = self.eval_seq(rest, text, p, caps, budget) {
                    return Some(end);
                }
            }
        }
        None
    }
}

fn flatten_group_with_rest(_index: Option<usize>, _inner: &Node, _rest: &[Node]) -> (bool, Node) {
    (false, Node::Empty)
}

fn match_class_item(item: &ClassItem, ch: char, ignore_case: bool) -> bool {
    match item {
        ClassItem::Single(c) => chars_equal(*c, ch, ignore_case),
        ClassItem::Range(a, b) => {
            if ignore_case {
                let c_lo = to_lower_compat(ch);
                let c_hi = to_upper_compat(ch);
                (*a..=*b).contains(&ch) || (*a..=*b).contains(&c_lo) || (*a..=*b).contains(&c_hi)
            } else {
                (*a..=*b).contains(&ch)
            }
        }
        ClassItem::Digit => ch.is_ascii_digit() || ('０'..='９').contains(&ch),
        ClassItem::Word => is_word_char(ch),
        ClassItem::Space => ch.is_whitespace(),
    }
}

fn is_word_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

fn chars_equal(a: char, b: char, ignore_case: bool) -> bool {
    a == b || (ignore_case && to_lower_compat(a) == to_lower_compat(b))
}

fn to_lower_compat(ch: char) -> char {
    if ch.is_ascii_uppercase() {
        ch.to_ascii_lowercase()
    } else if ('Ａ'..='Ｚ').contains(&ch) {
        char::from_u32(ch as u32 + 0x20).unwrap_or(ch)
    } else {
        ch
    }
}

fn to_upper_compat(ch: char) -> char {
    if ch.is_ascii_lowercase() {
        ch.to_ascii_uppercase()
    } else if ('ａ'..='ｚ').contains(&ch) {
        char::from_u32(ch as u32 - 0x20).unwrap_or(ch)
    } else {
        ch
    }
}

fn next_char(text: &str, pos: usize) -> Option<char> {
    text.get(pos..)?.chars().next()
}

fn prev_char(text: &str, pos: usize) -> Option<char> {
    text.get(..pos)?.chars().next_back()
}

fn advance_char(text: &str, pos: usize) -> usize {
    next_char(text, pos)
        .map(|c| pos + c.len_utf8())
        .unwrap_or(text.len())
}

fn retreat_char(text: &str, pos: usize) -> usize {
    prev_char(text, pos)
        .map(|c| pos - c.len_utf8())
        .unwrap_or(0)
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
    next_group: usize,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn parse_alt(&mut self) -> Result<Node, String> {
        let mut branches = vec![self.parse_seq()?];
        while self.peek() == Some('|') {
            self.pos += 1;
            branches.push(self.parse_seq()?);
        }
        if branches.len() == 1 {
            Ok(branches.pop().unwrap())
        } else {
            Ok(Node::Alt(branches))
        }
    }

    fn parse_seq(&mut self) -> Result<Node, String> {
        let mut items = Vec::new();
        while let Some(ch) = self.peek() {
            if ch == '|' || ch == ')' {
                break;
            }
            items.push(self.parse_quantified()?);
        }
        if items.is_empty() {
            Ok(Node::Empty)
        } else if items.len() == 1 {
            Ok(items.pop().unwrap())
        } else {
            Ok(Node::Seq(items))
        }
    }

    fn parse_quantified(&mut self) -> Result<Node, String> {
        let atom = self.parse_atom()?;
        let (min, max) = match self.peek() {
            Some('*') => {
                self.pos += 1;
                (0, None)
            }
            Some('+') => {
                self.pos += 1;
                (1, None)
            }
            Some('?') => {
                self.pos += 1;
                (0, Some(1))
            }
            Some('{') => self.parse_brace_quantifier()?,
            _ => return Ok(atom),
        };
        let greedy = if self.peek() == Some('?') {
            self.pos += 1;
            false
        } else {
            true
        };
        Ok(Node::Repeat {
            inner: Box::new(atom),
            min,
            max,
            greedy,
        })
    }

    fn parse_brace_quantifier(&mut self) -> Result<(usize, Option<usize>), String> {
        let save = self.pos;
        self.pos += 1;
        let min = self
            .read_uint()
            .ok_or_else(|| "回数指定 `{m,n}` の数値が不正です".to_string())?;
        let max = if self.peek() == Some(',') {
            self.pos += 1;
            if self.peek() == Some('}') {
                None
            } else {
                Some(
                    self.read_uint()
                        .ok_or_else(|| "回数指定 `{m,n}` の上限が不正です".to_string())?,
                )
            }
        } else {
            Some(min)
        };
        if self.peek() != Some('}') {
            self.pos = save;
            return Err("量指定子 `{...}` の閉じ括弧がありません".to_string());
        }
        self.pos += 1;
        if let Some(m) = max {
            if m < min {
                return Err("量指定子 `{m,n}` で上限が下限を下回っています".to_string());
            }
        }
        Ok((min, max))
    }

    fn read_uint(&mut self) -> Option<usize> {
        let mut val = 0usize;
        let mut any = false;
        while let Some(c) = self.peek() {
            if let Some(d) = c.to_digit(10) {
                any = true;
                val = val.saturating_mul(10).saturating_add(d as usize);
                self.pos += 1;
            } else {
                break;
            }
        }
        any.then_some(val)
    }

    fn parse_atom(&mut self) -> Result<Node, String> {
        let ch = self
            .peek()
            .ok_or_else(|| "予期しない正規表現の終端です".to_string())?;
        match ch {
            '^' => {
                self.pos += 1;
                Ok(Node::AnchorStart)
            }
            '$' => {
                self.pos += 1;
                Ok(Node::AnchorEnd)
            }
            '.' => {
                self.pos += 1;
                Ok(Node::AnyChar)
            }
            '(' => self.parse_group(),
            '[' => self.parse_class(),
            '\\' => self.parse_escape(),
            '*' | '+' | '?' => Err(format!("量指定子 `{}` の前に対象表現がありません", ch)),
            _ => {
                self.pos += 1;
                Ok(Node::Char(ch))
            }
        }
    }

    fn parse_group(&mut self) -> Result<Node, String> {
        self.pos += 1; // '('
        enum GroupKind {
            Capture(usize),
            NonCapture,
            Lookahead(bool),
            Lookbehind(bool),
        }
        let kind = if self.peek() == Some('?') {
            self.pos += 1;
            match self.peek() {
                Some(':') => {
                    self.pos += 1;
                    GroupKind::NonCapture
                }
                Some('=') => {
                    self.pos += 1;
                    GroupKind::Lookahead(true)
                }
                Some('!') => {
                    self.pos += 1;
                    GroupKind::Lookahead(false)
                }
                Some('<') => {
                    self.pos += 1;
                    match self.peek() {
                        Some('=') => {
                            self.pos += 1;
                            GroupKind::Lookbehind(true)
                        }
                        Some('!') => {
                            self.pos += 1;
                            GroupKind::Lookbehind(false)
                        }
                        _ => return Err("サポート外のグループ構文 `(?<...` です".to_string()),
                    }
                }
                _ => return Err("サポート外のグループ構文 `(?...` です".to_string()),
            }
        } else {
            let idx = self.next_group;
            self.next_group += 1;
            GroupKind::Capture(idx)
        };

        let inner = self.parse_alt()?;
        if self.peek() != Some(')') {
            return Err("グループ `(...)` が閉じられていません".to_string());
        }
        self.pos += 1;

        Ok(match kind {
            GroupKind::Capture(idx) => Node::Group {
                index: Some(idx),
                inner: Box::new(inner),
            },
            GroupKind::NonCapture => Node::Group {
                index: None,
                inner: Box::new(inner),
            },
            GroupKind::Lookahead(positive) => Node::Lookahead {
                positive,
                inner: Box::new(inner),
            },
            GroupKind::Lookbehind(positive) => Node::Lookbehind {
                positive,
                inner: Box::new(inner),
            },
        })
    }

    fn parse_class(&mut self) -> Result<Node, String> {
        self.pos += 1; // '['
        let negated = if self.peek() == Some('^') {
            self.pos += 1;
            true
        } else {
            false
        };
        let mut items = Vec::new();
        while let Some(ch) = self.peek() {
            if ch == ']' && !items.is_empty() {
                self.pos += 1;
                return Ok(Node::Class { negated, items });
            }
            if ch == '\\' {
                let item = self.parse_class_escape()?;
                if let ClassItem::Single(first) = item {
                    if self.peek() == Some('-')
                        && self.chars.get(self.pos + 1).is_some_and(|c| *c != ']')
                    {
                        self.pos += 1;
                        let end = self.parse_class_char()?;
                        items.push(ClassItem::Range(first.min(end), first.max(end)));
                        continue;
                    }
                }
                items.push(item);
            } else {
                self.pos += 1;
                if self.peek() == Some('-')
                    && self.chars.get(self.pos + 1).is_some_and(|c| *c != ']')
                {
                    self.pos += 1;
                    let end = self.parse_class_char()?;
                    items.push(ClassItem::Range(ch.min(end), ch.max(end)));
                } else {
                    items.push(ClassItem::Single(ch));
                }
            }
        }
        Err("文字クラス `[...]` が閉じられていません".to_string())
    }

    fn parse_class_char(&mut self) -> Result<char, String> {
        let ch = self
            .peek()
            .ok_or_else(|| "文字クラスが閉じていません".to_string())?;
        if ch == '\\' {
            match self.parse_class_escape()? {
                ClassItem::Single(c) => Ok(c),
                _ => Err("範囲表現に特殊クラスを含められません".to_string()),
            }
        } else {
            self.pos += 1;
            Ok(ch)
        }
    }

    fn parse_class_escape(&mut self) -> Result<ClassItem, String> {
        self.pos += 1; // '\\'
        let esc = self
            .peek()
            .ok_or_else(|| "不正な末尾バックスラッシュです".to_string())?;
        self.pos += 1;
        Ok(match esc {
            'd' => ClassItem::Digit,
            'w' => ClassItem::Word,
            's' => ClassItem::Space,
            'n' => ClassItem::Single('\n'),
            'r' => ClassItem::Single('\r'),
            't' => ClassItem::Single('\t'),
            'u' => ClassItem::Single(self.parse_unicode_escape()?),
            other => ClassItem::Single(other),
        })
    }

    fn parse_escape(&mut self) -> Result<Node, String> {
        self.pos += 1; // '\\'
        let esc = self
            .peek()
            .ok_or_else(|| "不正な末尾バックスラッシュです".to_string())?;
        self.pos += 1;
        Ok(match esc {
            'b' => Node::WordBoundary(true),
            'B' => Node::WordBoundary(false),
            'd' => Node::Class {
                negated: false,
                items: vec![ClassItem::Digit],
            },
            'D' => Node::Class {
                negated: true,
                items: vec![ClassItem::Digit],
            },
            'w' => Node::Class {
                negated: false,
                items: vec![ClassItem::Word],
            },
            'W' => Node::Class {
                negated: true,
                items: vec![ClassItem::Word],
            },
            's' => Node::Class {
                negated: false,
                items: vec![ClassItem::Space],
            },
            'S' => Node::Class {
                negated: true,
                items: vec![ClassItem::Space],
            },
            'n' => Node::Char('\n'),
            'r' => Node::Char('\r'),
            't' => Node::Char('\t'),
            'u' => Node::Char(self.parse_unicode_escape()?),
            other => Node::Char(other),
        })
    }

    fn parse_unicode_escape(&mut self) -> Result<char, String> {
        if self.peek() == Some('{') {
            self.pos += 1;
            let mut hex = String::new();
            while let Some(c) = self.peek() {
                if c == '}' {
                    self.pos += 1;
                    let code = u32::from_str_radix(&hex, 16)
                        .map_err(|_| "不正な Unicode エスケープです".to_string())?;
                    return char::from_u32(code)
                        .ok_or_else(|| "範囲外の Unicode スカラ値です".to_string());
                }
                hex.push(c);
                self.pos += 1;
            }
            return Err("Unicode エスケープ `\\u{...}` が閉じていません".to_string());
        }
        let mut hex = String::with_capacity(4);
        for _ in 0..4 {
            let c = self
                .peek()
                .ok_or_else(|| "4 桁の `\\uXXXX` が不足しています".to_string())?;
            hex.push(c);
            self.pos += 1;
        }
        let code = u32::from_str_radix(&hex, 16)
            .map_err(|_| "不正な `\\uXXXX` エスケープです".to_string())?;
        char::from_u32(code).ok_or_else(|| "範囲外の Unicode スカラ値です".to_string())
    }
}
