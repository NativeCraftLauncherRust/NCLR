//! Small backtracking regular expression engine for the guest JDK surface.
//! It covers the constructs commonly used by mods without external crates.

#[derive(Clone, Debug)]
pub struct Match {
    pub start: usize,
    pub end: usize,
    pub groups: Vec<Option<(usize, usize)>>,
}

#[derive(Clone, Debug)]
enum ClassItem {
    Char(char),
    Range(char, char),
    Digit(bool),
    Word(bool),
    Space(bool),
}

#[derive(Clone, Debug)]
enum Node {
    Empty,
    Char(char),
    Any,
    Class { negated: bool, items: Vec<ClassItem> },
    Start,
    End,
    WordBoundary(bool),
    Seq(Vec<Node>),
    Alt(Vec<Node>),
    Repeat { node: Box<Node>, min: usize, max: Option<usize>, lazy: bool },
    Group { index: Option<usize>, node: Box<Node> },
    Backref(usize),
    Lookahead { positive: bool, node: Box<Node> },
    Lookbehind { positive: bool, node: Box<Node> },
}

#[derive(Clone, Debug)]
enum Inst {
    Char(char),
    Any,
    Class { negated: bool, items: Vec<ClassItem> },
    Start,
    End,
    WordBoundary(bool),
    Split(usize, usize),
    Jump(usize),
    Save(usize),
    Match,
    Backref(usize),
    Lookahead { positive: bool, program: Vec<Inst>, groups: usize },
    Lookbehind { positive: bool, program: Vec<Inst>, groups: usize },
}

pub struct Regex {
    program: Vec<Inst>,
    groups: usize,
    flags: u32,
}

const FLAG_CASE_INSENSITIVE: u32 = 2;
const FLAG_MULTILINE: u32 = 8;
const FLAG_DOTALL: u32 = 32;
const FLAG_LITERAL: u32 = 16;

struct Parser {
    chars: Vec<char>,
    pos: usize,
    groups: usize,
    flags: u32,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn parse_alt(&mut self) -> Result<Node, String> {
        let mut branches = vec![self.parse_seq()?];
        while self.eat('|') {
            branches.push(self.parse_seq()?);
        }
        Ok(if branches.len() == 1 {
            branches.pop().unwrap()
        } else {
            Node::Alt(branches)
        })
    }

    fn parse_seq(&mut self) -> Result<Node, String> {
        let mut nodes = Vec::new();
        while let Some(c) = self.peek() {
            if c == ')' || c == '|' {
                break;
            }
            let atom = self.parse_atom()?;
            let atom = self.parse_quantifier(atom)?;
            nodes.push(atom);
        }
        Ok(match nodes.len() {
            0 => Node::Empty,
            1 => nodes.pop().unwrap(),
            _ => Node::Seq(nodes),
        })
    }

    fn parse_quantifier(&mut self, atom: Node) -> Result<Node, String> {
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
            Some('{') => {
                let save = self.pos;
                self.pos += 1;
                let mut first = String::new();
                while let Some(c) = self.peek() {
                    if c.is_ascii_digit() {
                        first.push(c);
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                if first.is_empty() {
                    self.pos = save;
                    return Ok(atom);
                }
                let min: usize = first.parse().map_err(|_| "invalid quantifier")?;
                let max = if self.eat(',') {
                    let mut second = String::new();
                    while let Some(c) = self.peek() {
                        if c.is_ascii_digit() {
                            second.push(c);
                            self.pos += 1;
                        } else {
                            break;
                        }
                    }
                    if second.is_empty() {
                        None
                    } else {
                        Some(second.parse().map_err(|_| "invalid quantifier")?)
                    }
                } else {
                    Some(min)
                };
                if !self.eat('}') {
                    self.pos = save;
                    return Ok(atom);
                }
                (min, max)
            }
            _ => return Ok(atom),
        };
        let mut lazy = false;
        if self.eat('?') {
            lazy = true;
        } else {
            self.eat('+');
        }
        Ok(Node::Repeat {
            node: Box::new(atom),
            min,
            max,
            lazy,
        })
    }

    fn parse_atom(&mut self) -> Result<Node, String> {
        let c = self.next().ok_or("unexpected end of pattern")?;
        Ok(match c {
            '(' => {
                if self.eat('?') {
                    if self.eat(':') {
                        let node = self.parse_alt()?;
                        if !self.eat(')') {
                            return Err("unclosed group".into());
                        }
                        node
                    } else if self.eat('=') {
                        let node = self.parse_alt()?;
                        if !self.eat(')') {
                            return Err("unclosed lookahead".into());
                        }
                        Node::Lookahead { positive: true, node: Box::new(node) }
                    } else if self.eat('!') {
                        let node = self.parse_alt()?;
                        if !self.eat(')') {
                            return Err("unclosed lookahead".into());
                        }
                        Node::Lookahead { positive: false, node: Box::new(node) }
                    } else if self.eat('<') {
                        if self.eat('=') {
                            let node = self.parse_alt()?;
                            if !self.eat(')') {
                                return Err("unclosed lookbehind".into());
                            }
                            Node::Lookbehind { positive: true, node: Box::new(node) }
                        } else if self.eat('!') {
                            let node = self.parse_alt()?;
                            if !self.eat(')') {
                                return Err("unclosed lookbehind".into());
                            }
                            Node::Lookbehind { positive: false, node: Box::new(node) }
                        } else {
                            while let Some(ch) = self.next() {
                                if ch == '>' {
                                    break;
                                }
                            }
                            let index = self.groups;
                            self.groups += 1;
                            let node = self.parse_alt()?;
                            if !self.eat(')') {
                                return Err("unclosed group".into());
                            }
                            Node::Group { index: Some(index), node: Box::new(node) }
                        }
                    } else {
                        let mut flags = String::new();
                        while let Some(ch) = self.peek() {
                            if ch == ')' {
                                break;
                            }
                            flags.push(ch);
                            self.pos += 1;
                        }
                        if !self.eat(')') {
                            return Err("unclosed flags".into());
                        }
                        for flag in flags.chars() {
                            match flag {
                                'i' => self.flags |= FLAG_CASE_INSENSITIVE,
                                'm' => self.flags |= FLAG_MULTILINE,
                                's' => self.flags |= FLAG_DOTALL,
                                _ => {}
                            }
                        }
                        Node::Empty
                    }
                } else {
                    let index = self.groups;
                    self.groups += 1;
                    let node = self.parse_alt()?;
                    if !self.eat(')') {
                        return Err("unclosed group".into());
                    }
                    Node::Group { index: Some(index), node: Box::new(node) }
                }
            }
            '[' => self.parse_class()?,
            '.' => Node::Any,
            '^' => Node::Start,
            '$' => Node::End,
            '\\' => self.parse_escape()?,
            other => Node::Char(other),
        })
    }

    fn parse_escape(&mut self) -> Result<Node, String> {
        let c = self.next().ok_or("trailing backslash")?;
        Ok(match c {
            'd' => Node::Class { negated: false, items: vec![ClassItem::Digit(false)] },
            'D' => Node::Class { negated: false, items: vec![ClassItem::Digit(true)] },
            'w' => Node::Class { negated: false, items: vec![ClassItem::Word(false)] },
            'W' => Node::Class { negated: false, items: vec![ClassItem::Word(true)] },
            's' => Node::Class { negated: false, items: vec![ClassItem::Space(false)] },
            'S' => Node::Class { negated: false, items: vec![ClassItem::Space(true)] },
            'b' => Node::WordBoundary(true),
            'B' => Node::WordBoundary(false),
            'n' => Node::Char('\n'),
            'r' => Node::Char('\r'),
            't' => Node::Char('\t'),
            'f' => Node::Char('\x0c'),
            'a' => Node::Char('\x07'),
            'e' => Node::Char('\x1b'),
            '0' => Node::Char('\0'),
            'Q' => {
                let mut nodes = Vec::new();
                while let Some(ch) = self.next() {
                    if ch == '\\' && self.peek() == Some('E') {
                        self.pos += 1;
                        break;
                    }
                    nodes.push(Node::Char(ch));
                }
                Node::Seq(nodes)
            }
            'x' => {
                let mut hex = String::new();
                for _ in 0..2 {
                    if let Some(ch) = self.next() {
                        hex.push(ch);
                    }
                }
                let value = u32::from_str_radix(&hex, 16).map_err(|_| "invalid hex escape")?;
                Node::Char(char::from_u32(value).ok_or("invalid hex escape")?)
            }
            'u' => {
                let mut hex = String::new();
                for _ in 0..4 {
                    if let Some(ch) = self.next() {
                        hex.push(ch);
                    }
                }
                let value = u32::from_str_radix(&hex, 16).map_err(|_| "invalid unicode escape")?;
                Node::Char(char::from_u32(value).ok_or("invalid unicode escape")?)
            }
            '1'..='9' => {
                let mut digits = String::new();
                digits.push(c);
                while let Some(ch) = self.peek() {
                    if ch.is_ascii_digit() {
                        digits.push(ch);
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                let index: usize = digits.parse().map_err(|_| "invalid backreference")?;
                Node::Backref(index)
            }
            other => Node::Char(other),
        })
    }

    fn parse_class(&mut self) -> Result<Node, String> {
        let negated = self.eat('^');
        let mut items = Vec::new();
        let mut first = true;
        while let Some(c) = self.peek() {
            if c == ']' && !first {
                self.pos += 1;
                return Ok(Node::Class { negated, items });
            }
            first = false;
            let item = self.parse_class_item()?;
            if let ClassItem::Char(start) = item {
                if self.peek() == Some('-') && self.chars.get(self.pos + 1).copied() != Some(']') {
                    self.pos += 1;
                    if let ClassItem::Char(end) = self.parse_class_item()? {
                        items.push(ClassItem::Range(start, end));
                        continue;
                    }
                }
                items.push(ClassItem::Char(start));
            } else {
                items.push(item);
            }
        }
        Err("unclosed character class".into())
    }

    fn parse_class_item(&mut self) -> Result<ClassItem, String> {
        let c = self.next().ok_or("unclosed character class")?;
        if c != '\\' {
            return Ok(ClassItem::Char(c));
        }
        let escaped = self.next().ok_or("trailing backslash in class")?;
        Ok(match escaped {
            'd' => ClassItem::Digit(false),
            'D' => ClassItem::Digit(true),
            'w' => ClassItem::Word(false),
            'W' => ClassItem::Word(true),
            's' => ClassItem::Space(false),
            'S' => ClassItem::Space(true),
            'n' => ClassItem::Char('\n'),
            'r' => ClassItem::Char('\r'),
            't' => ClassItem::Char('\t'),
            'f' => ClassItem::Char('\x0c'),
            'x' => {
                let mut hex = String::new();
                for _ in 0..2 {
                    if let Some(ch) = self.next() {
                        hex.push(ch);
                    }
                }
                let value = u32::from_str_radix(&hex, 16).map_err(|_| "invalid hex escape")?;
                ClassItem::Char(char::from_u32(value).ok_or("invalid hex escape")?)
            }
            'u' => {
                let mut hex = String::new();
                for _ in 0..4 {
                    if let Some(ch) = self.next() {
                        hex.push(ch);
                    }
                }
                let value = u32::from_str_radix(&hex, 16).map_err(|_| "invalid unicode escape")?;
                ClassItem::Char(char::from_u32(value).ok_or("invalid unicode escape")?)
            }
            other => ClassItem::Char(other),
        })
    }
}

struct Compiler {
    program: Vec<Inst>,
    groups: usize,
}

impl Compiler {
    fn emit(&mut self, inst: Inst) -> usize {
        let index = self.program.len();
        self.program.push(inst);
        index
    }

    fn compile(&mut self, node: &Node) {
        match node {
            Node::Empty => {}
            Node::Char(c) => {
                self.emit(Inst::Char(*c));
            }
            Node::Any => {
                self.emit(Inst::Any);
            }
            Node::Class { negated, items } => {
                self.emit(Inst::Class { negated: *negated, items: items.clone() });
            }
            Node::Start => {
                self.emit(Inst::Start);
            }
            Node::End => {
                self.emit(Inst::End);
            }
            Node::WordBoundary(positive) => {
                self.emit(Inst::WordBoundary(*positive));
            }
            Node::Seq(nodes) => {
                for node in nodes {
                    self.compile(node);
                }
            }
            Node::Alt(branches) => {
                self.compile_alt(branches);
            }
            Node::Repeat { node, min, max, lazy } => {
                for _ in 0..*min {
                    self.compile(node);
                }
                match max {
                    None => {
                        let split = self.emit(Inst::Split(0, 0));
                        let body = self.program.len();
                        self.compile(node);
                        self.emit(Inst::Jump(split));
                        let after = self.program.len();
                        self.program[split] = if *lazy {
                            Inst::Split(after, body)
                        } else {
                            Inst::Split(body, after)
                        };
                    }
                    Some(max) => {
                        for _ in *min..*max {
                            let split = self.emit(Inst::Split(0, 0));
                            let body = self.program.len();
                            self.compile(node);
                            let after = self.program.len();
                            self.program[split] = if *lazy {
                                Inst::Split(after, body)
                            } else {
                                Inst::Split(body, after)
                            };
                        }
                    }
                }
            }
            Node::Group { index, node } => {
                if let Some(index) = index {
                    self.emit(Inst::Save(2 * index));
                    self.compile(node);
                    self.emit(Inst::Save(2 * index + 1));
                } else {
                    self.compile(node);
                }
            }
            Node::Backref(index) => {
                self.emit(Inst::Backref(*index));
            }
            Node::Lookahead { positive, node } => {
                let mut sub = Compiler { program: Vec::new(), groups: self.groups };
                sub.compile(node);
                sub.emit(Inst::Match);
                self.emit(Inst::Lookahead {
                    positive: *positive,
                    program: sub.program,
                    groups: sub.groups,
                });
            }
            Node::Lookbehind { positive, node } => {
                let mut sub = Compiler { program: Vec::new(), groups: self.groups };
                sub.compile(node);
                sub.emit(Inst::Match);
                self.emit(Inst::Lookbehind {
                    positive: *positive,
                    program: sub.program,
                    groups: sub.groups,
                });
            }
        }
    }

    fn compile_alt(&mut self, branches: &[Node]) {
        if branches.len() == 1 {
            self.compile(&branches[0]);
            return;
        }
        let split = self.emit(Inst::Split(0, 0));
        let left = self.program.len();
        self.compile(&branches[0]);
        let jump = self.emit(Inst::Jump(0));
        let right = self.program.len();
        self.program[split] = Inst::Split(left, right);
        self.compile_alt(&branches[1..]);
        let end = self.program.len();
        self.program[jump] = Inst::Jump(end);
    }
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn class_matches(item: &ClassItem, c: char, case_insensitive: bool) -> bool {
    match item {
        ClassItem::Char(expected) => {
            if case_insensitive {
                c.to_lowercase().eq(expected.to_lowercase())
            } else {
                c == *expected
            }
        }
        ClassItem::Range(start, end) => {
            if case_insensitive {
                let lower = c.to_ascii_lowercase();
                lower >= start.to_ascii_lowercase() && lower <= end.to_ascii_lowercase()
            } else {
                c >= *start && c <= *end
            }
        }
        ClassItem::Digit(negated) => c.is_ascii_digit() != *negated,
        ClassItem::Word(negated) => is_word(c) != *negated,
        ClassItem::Space(negated) => c.is_ascii_whitespace() != *negated,
    }
}

struct Matcher<'a> {
    chars: &'a [char],
    flags: u32,
    steps: usize,
}

impl<'a> Matcher<'a> {
    fn run(
        &mut self,
        program: &[Inst],
        pc: usize,
        pos: usize,
        groups: &mut Vec<Option<(usize, usize)>>,
    ) -> Option<usize> {
        self.steps += 1;
        if self.steps > 2_000_000 {
            return None;
        }
        let inst = program.get(pc)?;
        match inst {
            Inst::Char(expected) => {
                let c = *self.chars.get(pos)?;
                let equal = if self.flags & FLAG_CASE_INSENSITIVE != 0 {
                    c.to_lowercase().eq(expected.to_lowercase())
                } else {
                    c == *expected
                };
                if equal {
                    self.run(program, pc + 1, pos + 1, groups)
                } else {
                    None
                }
            }
            Inst::Any => {
                let c = *self.chars.get(pos)?;
                if self.flags & FLAG_DOTALL == 0 && (c == '\n' || c == '\r') {
                    None
                } else {
                    self.run(program, pc + 1, pos + 1, groups)
                }
            }
            Inst::Class { negated, items } => {
                let c = *self.chars.get(pos)?;
                let case_insensitive = self.flags & FLAG_CASE_INSENSITIVE != 0;
                let matched = items.iter().any(|item| class_matches(item, c, case_insensitive));
                if matched != *negated {
                    self.run(program, pc + 1, pos + 1, groups)
                } else {
                    None
                }
            }
            Inst::Start => {
                let ok = pos == 0
                    || (self.flags & FLAG_MULTILINE != 0
                        && pos > 0
                        && matches!(self.chars.get(pos - 1), Some('\n' | '\r')));
                if ok {
                    self.run(program, pc + 1, pos, groups)
                } else {
                    None
                }
            }
            Inst::End => {
                let ok = pos == self.chars.len()
                    || (self.flags & FLAG_MULTILINE != 0
                        && matches!(self.chars.get(pos), Some('\n' | '\r')));
                if ok {
                    self.run(program, pc + 1, pos, groups)
                } else {
                    None
                }
            }
            Inst::WordBoundary(positive) => {
                let before = pos > 0 && is_word(self.chars[pos - 1]);
                let after = pos < self.chars.len() && is_word(self.chars[pos]);
                if (before != after) == *positive {
                    self.run(program, pc + 1, pos, groups)
                } else {
                    None
                }
            }
            Inst::Split(first, second) => {
                let saved = groups.clone();
                if let Some(end) = self.run(program, *first, pos, groups) {
                    return Some(end);
                }
                *groups = saved;
                self.run(program, *second, pos, groups)
            }
            Inst::Jump(target) => self.run(program, *target, pos, groups),
            Inst::Save(slot) => {
                let old = groups.get(*slot).copied().flatten();
                if *slot % 2 == 0 {
                    groups[*slot] = Some((pos, pos));
                } else {
                    let start = groups
                        .get(*slot - 1)
                        .and_then(|v| *v)
                        .map(|(start, _)| start)
                        .unwrap_or(pos);
                    groups[*slot] = Some((start, pos));
                }
                if let Some(end) = self.run(program, pc + 1, pos, groups) {
                    return Some(end);
                }
                groups[*slot] = old;
                None
            }
            Inst::Match => Some(pos),
            Inst::Backref(index) => {
                let Some(Some((start, end))) = groups.get(*index).copied() else {
                    return None;
                };
                let length = end - start;
                if pos + length > self.chars.len() {
                    return None;
                }
                for offset in 0..length {
                    let a = self.chars[start + offset];
                    let b = self.chars[pos + offset];
                    let equal = if self.flags & FLAG_CASE_INSENSITIVE != 0 {
                        a.to_lowercase().eq(b.to_lowercase())
                    } else {
                        a == b
                    };
                    if !equal {
                        return None;
                    }
                }
                self.run(program, pc + 1, pos + length, groups)
            }
            Inst::Lookahead { positive, program: sub, groups: count } => {
                let mut sub_groups = vec![None; 2 * (*count + 1)];
                let matched = self.run(sub, 0, pos, &mut sub_groups).is_some();
                if matched == *positive {
                    self.run(program, pc + 1, pos, groups)
                } else {
                    None
                }
            }
            Inst::Lookbehind { positive, program: sub, groups: count } => {
                let mut found = false;
                for start in (0..=pos).rev() {
                    let mut sub_groups = vec![None; 2 * (*count + 1)];
                    if self.run(sub, 0, start, &mut sub_groups) == Some(pos) {
                        found = true;
                        break;
                    }
                }
                if found == *positive {
                    self.run(program, pc + 1, pos, groups)
                } else {
                    None
                }
            }
        }
    }
}

impl Regex {
    pub fn compile(pattern: &str, flags: u32) -> Result<Self, String> {
        let mut parser = Parser {
            chars: pattern.chars().collect(),
            pos: 0,
            groups: 1,
            flags,
        };
        let node = if flags & FLAG_LITERAL != 0 {
            Node::Seq(parser.chars.clone().into_iter().map(Node::Char).collect())
        } else {
            parser.parse_alt()?
        };
        if parser.pos < parser.chars.len() {
            return Err("unexpected trailing pattern characters".into());
        }
        let group_count = parser.groups - 1;
        let mut compiler = Compiler { program: Vec::new(), groups: parser.groups };
        compiler.emit(Inst::Save(0));
        compiler.compile(&node);
        compiler.emit(Inst::Save(1));
        compiler.emit(Inst::Match);
        Ok(Self {
            program: compiler.program,
            groups: group_count,
            flags: parser.flags,
        })
    }

    pub fn group_count(&self) -> usize {
        self.groups
    }

    pub fn flags(&self) -> u32 {
        self.flags
    }

    fn execute(&self, chars: &[char], start: usize) -> Option<Match> {
        let mut matcher = Matcher { chars, flags: self.flags, steps: 0 };
        let mut groups = vec![None; 2 * (self.groups + 1)];
        let end = matcher.run(&self.program, 0, start, &mut groups)?;
        let mut result = Vec::with_capacity(self.groups + 1);
        for index in 0..=self.groups {
            let start = groups.get(2 * index).and_then(|v| *v).map(|(s, _)| s);
            let end = groups.get(2 * index + 1).and_then(|v| *v).map(|(_, e)| e);
            result.push(match (start, end) {
                (Some(s), Some(e)) if s <= e => Some((s, e)),
                _ => None,
            });
        }
        Some(Match { start, end, groups: result })
    }

    pub fn find(&self, input: &str, start: usize) -> Option<Match> {
        let chars: Vec<char> = input.chars().collect();
        if start > chars.len() {
            return None;
        }
        for position in start..=chars.len() {
            if let Some(found) = self.execute(&chars, position) {
                return Some(found);
            }
        }
        None
    }

    pub fn matches(&self, input: &str) -> Option<Match> {
        let chars: Vec<char> = input.chars().collect();
        let found = self.execute(&chars, 0)?;
        if found.end == chars.len() {
            Some(found)
        } else {
            None
        }
    }

    pub fn looking_at(&self, input: &str) -> Option<Match> {
        let chars: Vec<char> = input.chars().collect();
        self.execute(&chars, 0)
    }
}
