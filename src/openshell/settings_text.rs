//! Port of Src/Lib/SettingsParser.cpp and GetToken in StringUtils.cpp.
//! Classic Shell (c) 2009-2017 Ivo Beltchev; Open-Shell (c) 2017-2018
//! The Open-Shell Team. MIT; see reference/open-shell/LICENSE.
use std::string::FromUtf16Error;

pub const MAX_TREE_DEPTH: usize = 10;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SettingsText {
    lines: Vec<String>,
}

#[derive(Debug)]
pub enum DecodeError {
    OddUtf16Length,
    Utf16(FromUtf16Error),
    Utf8(std::str::Utf8Error),
}

impl SettingsText {
    pub fn parse(text: &str) -> Self {
        let lines = text
            .split(['\r', '\n'])
            .map(|line| line.trim_matches([' ', '\t']))
            .filter(|line| !line.is_empty() && !line.starts_with(';'))
            .map(str::to_owned)
            .collect();
        Self { lines }
    }

    /// Unicode settings input (UTF-8, UTF-8 BOM, UTF-16LE BOM).
    /// Legacy ACP decoding belongs in the Windows adapter, not this parser.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, DecodeError> {
        if let Some(bytes) = bytes.strip_prefix(&[0xff, 0xfe]) {
            if bytes.len() % 2 != 0 {
                return Err(DecodeError::OddUtf16Length);
            }
            let units = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>();
            return String::from_utf16(&units).map(|s| Self::parse(&s)).map_err(DecodeError::Utf16);
        }
        let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
        std::str::from_utf8(bytes).map(Self::parse).map_err(DecodeError::Utf8)
    }

    /// Direct lookup includes explicitly blank values. Later lines override earlier ones.
    pub fn find_direct(&self, key: &str) -> Option<&str> {
        self.lines.iter().rev().filter_map(|line| line.split_once('=')).find_map(|(name, value)| {
            eq_key(name.trim_end_matches([' ', '\t']), key).then(|| value.trim_start_matches([' ', '\t']))
        })
    }

    pub fn find(&self, key: &str) -> Option<&str> {
        self.find_direct(key).filter(|v| !v.is_empty())
    }

    pub fn append(&mut self, text: &str) {
        self.lines.extend(Self::parse(text).lines);
    }

    pub fn set(&mut self, key: &str, value: &str) {
        self.lines.push(format!("{key}={value}"));
    }

    /// Match upstream FilterLanguages: first listed language has priority.
    /// It reverses the collected blocks before the reverse lookup.
    pub fn filter_languages(&self, languages: &[&str]) -> Self {
        let mut lines = Vec::new();
        for language in languages {
            if let Some(index) = self.lines.iter().position(|line| {
                line.strip_prefix('[').and_then(|s| s.strip_suffix(']')).is_some_and(|s| eq_key(s, language))
            }) {
                lines.extend(self.lines[index + 1..].iter().take_while(|line| !line.starts_with('[')).cloned());
            }
        }
        lines.reverse();
        Self { lines }
    }

    pub fn filter_conditions(&self, enabled: &[&str]) -> Self {
        let mut accepting = true;
        let mut lines = Vec::new();
        for line in &self.lines {
            if let Some(rest) = line.strip_prefix('[') {
                accepting = rest.split_once(']').is_some_and(|(condition, _)| eval_condition(condition, enabled) == Ok(true));
            } else if accepting {
                lines.push(line.clone());
            }
        }
        Self { lines }
    }

    pub fn apply_macros(&mut self, macros: &[(&str, &str)]) {
        for line in &mut self.lines {
            if line.contains('@') {
                for (name, value) in macros {
                    *line = line.replace(&format!("@{name}@"), value);
                }
            }
        }
    }

    pub fn tree(&self, root: &str) -> Vec<TreeNode> {
        fn descend(doc: &SettingsText, key: &str, parents: &mut Vec<String>) -> Vec<TreeNode> {
            let Some(value) = doc.find(key) else { return Vec::new(); };
            tokens(value, ", \t").into_iter().filter(|name| !name.is_empty()).filter_map(|name| {
                if parents.iter().any(|p| eq_key(p, &name)) {
                    return None;
                }
                parents.push(name.clone());
                let children = if parents.len() < MAX_TREE_DEPTH {
                    descend(doc, &format!("{name}.Items"), parents)
                } else { Vec::new() };
                parents.pop();
                Some(TreeNode { name, children })
            }).collect()
        }
        descend(self, root, &mut Vec::new())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeNode {
    pub name: String,
    pub children: Vec<TreeNode>,
}

pub(crate) fn eq_key(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || a.to_lowercase() == b.to_lowercase()
}

/// GetToken semantics: skip separators; quoted token may contain separators.
/// The quote is removed, and an unterminated quote consumes the rest.
pub(crate) fn tokens(mut text: &str, separators: &str) -> Vec<String> {
    let mut out = Vec::new();
    while !text.is_empty() {
        text = text.trim_start_matches(|c| separators.contains(c));
        if text.is_empty() { break; }
        if let Some(rest) = text.strip_prefix('"') {
            if let Some((token, after)) = rest.split_once('"') {
                out.push(token.to_owned());
                text = after;
            } else {
                out.push(rest.to_owned());
                break;
            }
        } else {
            let end = text.find(|c| separators.contains(c)).unwrap_or(text.len());
            out.push(text[..end].to_owned());
            text = &text[end..];
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConditionError { InvalidExpression, TooDeep }

#[derive(Clone, Copy, PartialEq, Eq)]
enum Op { And, Or, Not, Paren }

fn apply(op: Op, values: &mut Vec<bool>) -> Result<(), ConditionError> {
    let rhs = values.pop().ok_or(ConditionError::InvalidExpression)?;
    let result = match op {
        Op::Not => !rhs,
        Op::And => values.pop().ok_or(ConditionError::InvalidExpression)? && rhs,
        Op::Or => values.pop().ok_or(ConditionError::InvalidExpression)? || rhs,
        Op::Paren => return Err(ConditionError::InvalidExpression),
    };
    values.push(result);
    Ok(())
}

/// Unlike Rust's &&/||, AND and OR have the same precedence in Open-Shell.
/// The 16-slot stacks intentionally retain the upstream nesting limit.
pub fn eval_condition(expression: &str, enabled: &[&str]) -> Result<bool, ConditionError> {
    let mut ops = Vec::<Op>::new();
    let mut values = Vec::<bool>::new();
    let separated = expression.replace('(', " ( ").replace(')', " ) ");
    for token in separated.split_whitespace() {
        match token.to_ascii_lowercase().as_str() {
            "(" => ops.push(Op::Paren),
            ")" => {
                loop {
                    let op = ops.pop().ok_or(ConditionError::InvalidExpression)?;
                    if op == Op::Paren { break; }
                    apply(op, &mut values)?;
                }
            }
            "and" | "or" => {
                while ops.last().is_some_and(|op| *op != Op::Paren) {
                    apply(ops.pop().unwrap(), &mut values)?;
                }
                ops.push(if token.eq_ignore_ascii_case("and") { Op::And } else { Op::Or });
            }
            "not" => {
                while ops.last() == Some(&Op::Not) { apply(ops.pop().unwrap(), &mut values)?; }
                ops.push(Op::Not);
            }
            _ => values.push(eq_key(token, "true") || enabled.iter().any(|value| eq_key(token, value))),
        }
        if ops.len() > 16 || values.len() > 16 { return Err(ConditionError::TooDeep); }
    }
    while let Some(op) = ops.pop() { apply(op, &mut values)?; }
    if values.len() == 1 { Ok(values[0]) } else { Err(ConditionError::InvalidExpression) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn last_value_and_explicit_empty() {
        let d = SettingsText::parse("  Item.X = Old\r\n;Ignore=1\nITEM.X= \n Item.Y = 好  ");
        assert_eq!(d.find_direct("item.x"), Some(""));
        assert_eq!(d.find("item.x"), None);
        assert_eq!(d.find("ITEM.Y"), Some("好"));
        assert_eq!(d.find("Ignore"), None);
    }
    #[test]
    fn utf16_and_utf8_bom() {
        let bytes = [vec![0xff, 0xfe], "Name=中文".encode_utf16().flat_map(u16::to_le_bytes).collect()].concat();
        assert_eq!(SettingsText::from_bytes(&bytes).unwrap().find("Name"), Some("中文"));
        assert_eq!(SettingsText::from_bytes(b"\xef\xbb\xbfName=Value").unwrap().find("Name"), Some("Value"));
    }
    #[test]
    fn tree_quotes_and_cycles() {
        let d = SettingsText::parse("Items=A, B, \"with spaces\"\nA.Items=A, C\nC.Items=a, D");
        let tree = d.tree("Items");
        assert_eq!(tree[2].name, "with spaces");
        assert_eq!(tree[0].children[0].name, "C");
        assert_eq!(tree[0].children[0].children[0].name, "D");
    }
    #[test]
    fn language_priority_and_conditions() {
        let d = SettingsText::parse("[en-US]\nName=Hello\nOther=Fallback\n[zh-CN]\nName=你好");
        let d = d.filter_languages(&["zh-CN","en-US"]);
        assert_eq!(d.find("Name"), Some("你好"));
        assert_eq!(d.find("Other"), Some("Fallback"));
        assert_eq!(eval_condition("TRUE or X and Y", &[]), Ok(false));
        assert_eq!(eval_condition("TRUE or (X and Y)", &[]), Ok(true));
        assert_eq!(eval_condition("not X and Y", &["Y"]), Ok(true));
        assert!(eval_condition("(TRUE", &[]).is_err());
        let d = SettingsText::parse("Name=One\n[Dark and not HighContrast]\nName=@color@\n[FALSE]\nName=No");
        let mut d = d.filter_conditions(&["Dark"]);
        d.apply_macros(&[("color","Blue")]);
        assert_eq!(d.find("Name"), Some("Blue"));
    }
}
