//! Bounded CSS grammar matching with a typed hole at the variable's value position.
use super::*;
#[path = "variable_grammar.rs"]
mod data;
pub(super) enum Rule {
    Group(&'static [usize], &'static str),
    Repeat(usize, usize, usize, bool),
    Type(&'static str),
    Property(&'static str),
    Token(&'static str),
    Unsupported,
}
struct Input {
    text: String,
    kind: Option<String>,
}
struct Matcher<'a> {
    input: &'a [Input],
    budget: usize,
}
fn lookup(table: &[(&str, usize)], name: &str) -> Option<usize> {
    table
        .binary_search_by_key(&name, |&(name, _)| name)
        .ok()
        .map(|i| table[i].1)
}

/// Completion deliberately does not narrow unordered property values. Stop at
/// primitive types: their internal grammar does not describe property ordering.
pub(super) fn unordered(property: &str) -> bool {
    fn visit(rule: usize, seen: &mut BTreeSet<usize>, depth: usize) -> bool {
        if depth > 64 {
            return true;
        }
        if !seen.insert(rule) {
            return false;
        }
        match &data::RULES[rule] {
            Rule::Group(_, "&&" | "||") => true,
            Rule::Group(terms, " ")
                if terms.first().is_some_and(
                    |&id| matches!(data::RULES[id], Rule::Token(token) if token.ends_with('(')),
                ) =>
            {
                false
            }
            Rule::Group(terms, _) => terms.iter().any(|&id| visit(id, seen, depth + 1)),
            Rule::Repeat(id, ..) => visit(*id, seen, depth + 1),
            Rule::Property(name) => {
                lookup(data::PROPERTIES, name).is_some_and(|id| visit(id, seen, depth + 1))
            }
            Rule::Type(name) if !VALUE_KINDS.contains(name) && !name.ends_with("()") => {
                lookup(data::TYPES, name).is_some_and(|id| visit(id, seen, depth + 1))
            }
            _ => false,
        }
    }
    lookup(data::PROPERTIES, &property.to_ascii_lowercase())
        .is_some_and(|id| visit(id, &mut BTreeSet::new(), 0))
}
impl Matcher<'_> {
    fn run(&mut self, rule: usize, pos: usize, depth: usize) -> Vec<usize> {
        if depth > 64 || self.budget == 0 {
            return vec![];
        }
        self.budget -= 1;
        let mut result = match &data::RULES[rule] {
            Rule::Token(token) => self
                .input
                .get(pos)
                .filter(|i| i.kind.is_none() && i.text.eq_ignore_ascii_case(token))
                .map(|_| vec![pos + 1])
                .unwrap_or_default(),
            Rule::Type(name) => {
                let mut result = vec![];
                if let Some(input) = self.input.get(pos) {
                    let primitive = VALUE_KINDS.contains(name);
                    if primitive {
                        let expected = ValueType::named(name);
                        if let Some(kind) = &input.kind {
                            if kind == "*" || expected.accepts(&ValueType::named(kind)) {
                                result.push(pos + 1);
                            }
                        } else {
                            let mut end = pos + 1;
                            if input.text.ends_with('(') {
                                let mut nesting = 1;
                                while end < self.input.len() && nesting > 0 {
                                    if self.input[end].text.ends_with('(') {
                                        nesting += 1;
                                    }
                                    if self.input[end].text == ")" {
                                        nesting -= 1;
                                    }
                                    end += 1;
                                }
                            }
                            let text = self.input[pos..end]
                                .iter()
                                .map(|i| i.text.as_str())
                                .collect::<String>();
                            let actual = if self.input[pos..end].iter().any(|i| i.kind.is_some()) {
                                ValueType::Unknown
                            } else {
                                infer_type(&text)
                            };
                            if actual != ValueType::Unknown && expected.accepts(&actual)
                                || types::numeric_zero(&expected, &text)
                            {
                                result.push(end);
                            }
                        }
                    } else if input.kind.is_none()
                        && matches!(*name, "custom-ident" | "dashed-ident" | "ident" | "string")
                    {
                        let text = &input.text;
                        let valid = if *name == "string" {
                            text.starts_with(['\'', '"'])
                        } else if *name == "dashed-ident" {
                            text.starts_with("--")
                        } else {
                            text.starts_with(|c: char| c.is_alphabetic() || c == '_' || c == '-')
                                && !text.ends_with('(')
                        };
                        if valid {
                            result.push(pos + 1);
                        }
                    }
                }
                if let Some(id) = lookup(data::TYPES, name) {
                    result.extend(self.run(id, pos, depth + 1));
                }
                result
            }
            Rule::Property(name) => lookup(data::PROPERTIES, name)
                .map(|id| self.run(id, pos, depth + 1))
                .unwrap_or_default(),
            Rule::Group(terms, "|") => terms
                .iter()
                .flat_map(|&id| self.run(id, pos, depth + 1))
                .collect(),
            Rule::Group(terms, " ") => {
                let mut positions = vec![pos];
                for &id in *terms {
                    positions = positions
                        .into_iter()
                        .flat_map(|p| self.run(id, p, depth + 1))
                        .collect();
                    positions.sort_unstable();
                    positions.dedup();
                    if positions.is_empty() {
                        break;
                    }
                }
                positions
            }
            Rule::Group(terms, mode) => {
                if terms.len() > 12 {
                    return vec![];
                }
                let all = *mode == "&&";
                let mut states = vec![(pos, 0u16)];
                let mut result = vec![];
                for _ in 0..terms.len() {
                    let mut next = vec![];
                    for (p, used) in states {
                        for (i, &id) in terms.iter().enumerate() {
                            if used & (1 << i) != 0 {
                                continue;
                            }
                            for end in self.run(id, p, depth + 1) {
                                let mask = used | (1 << i);
                                if !all || mask.count_ones() as usize == terms.len() {
                                    result.push(end);
                                }
                                next.push((end, mask));
                            }
                        }
                    }
                    next.sort_unstable();
                    next.dedup();
                    states = next;
                    if states.is_empty() || self.budget == 0 {
                        break;
                    }
                }
                result
            }
            Rule::Repeat(id, min, max, comma) => {
                let mut result = if *min == 0 { vec![pos] } else { vec![] };
                let mut positions = vec![pos];
                for n in 1..=(*max).min(self.input.len() + 1) {
                    let mut next = vec![];
                    for mut p in positions {
                        if *comma && n > 1 {
                            if !self.input.get(p).is_some_and(|i| i.text == ",") {
                                continue;
                            }
                            p += 1;
                        }
                        next.extend(
                            self.run(*id, p, depth + 1)
                                .into_iter()
                                .filter(|&end| end > p),
                        );
                    }
                    next.sort_unstable();
                    next.dedup();
                    if n >= *min {
                        result.extend(&next);
                    }
                    positions = next;
                    if positions.is_empty() || self.budget == 0 {
                        break;
                    }
                }
                result
            }
            Rule::Unsupported => vec![],
        };
        result.sort_unstable();
        result.dedup();
        result
    }
}
pub(super) fn contextual(
    parse: &ParseResult,
    property: &str,
    value: &Value,
    hole: TextRange,
) -> ValueType {
    let Some(rule) = lookup(data::PROPERTIES, &property.to_ascii_lowercase()) else {
        return ValueType::Unknown;
    };
    let mut tokens: Vec<_> = parse
        .tokens
        .iter()
        .filter(|t| {
            t.range.start >= value.range.start
                && t.range.end <= value.range.end
                && !matches!(t.kind, TokenKind::Whitespace | TokenKind::Comment)
        })
        .collect();
    if tokens.len() >= 2
        && parse.slice(tokens[tokens.len() - 2].range) == "!"
        && parse
            .slice(tokens[tokens.len() - 1].range)
            .eq_ignore_ascii_case("important")
    {
        tokens.truncate(tokens.len() - 2);
    }
    let arithmetic = arithmetic_tree(value);
    let mut kinds = vec![];
    for &kind in VALUE_KINDS.iter().filter(|&&k| k != "length-percentage") {
        let mut input = vec![];
        let mut i = 0;
        while i < tokens.len() {
            let token = tokens[i];
            if token.range.start >= hole.start && token.range.start < hole.end {
                input.push(Input {
                    text: String::new(),
                    kind: Some(kind.into()),
                });
                while i < tokens.len() && tokens[i].range.start < hole.end {
                    i += 1;
                }
                continue;
            }
            let text = parse.slice(token.range);
            if text.starts_with("--") {
                input.push(Input {
                    text: String::new(),
                    kind: Some("*".into()),
                });
            } else if tokens.get(i + 1).is_some_and(|next| {
                parse.slice(next.range) == "(" && next.range.start == token.range.end
            }) {
                input.push(Input {
                    text: format!("{text}("),
                    kind: None,
                });
                i += 1;
            } else {
                input.push(Input {
                    text: text.into(),
                    kind: None,
                });
            }
            i += 1;
        }
        if let Some(tree) = &arithmetic {
            let ty = arithmetic_type(parse, tree, hole, kind);
            let ValueType::Named(result) = ty else {
                continue;
            };
            input = vec![Input {
                text: String::new(),
                kind: Some(result),
            }];
        }
        let mut matcher = Matcher {
            input: &input,
            budget: 20_000,
        };
        let matched = matcher.run(rule, 0, 0).contains(&input.len());
        if matcher.budget == 0 {
            return ValueType::Unknown;
        }
        if matched {
            kinds.push(ValueType::named(kind));
        }
    }
    // Numeric subtype alternatives add no information to a union.
    if kinds.contains(&ValueType::named("number")) {
        kinds.retain(|k| *k != ValueType::named("integer"));
    }
    if kinds.is_empty() {
        ValueType::Unknown
    } else {
        ValueType::union(kinds)
    }
}

fn arithmetic_tree(value: &Value) -> Option<xcss_syntax::ast::ArithmeticExpression> {
    use xcss_syntax::ast::ArithmeticKind;
    if let ValueKind::Sequence(parts) = &value.kind
        && parts.len() == 1
    {
        return arithmetic_tree(&parts[0]);
    }
    if let ValueKind::Function { name, arguments } = &value.kind
        && name.eq_ignore_ascii_case("calc")
    {
        return Value {
            range: value.range,
            kind: ValueKind::Sequence(arguments.clone()),
        }
        .arithmetic();
    }
    value
        .arithmetic()
        .filter(|tree| !matches!(tree.kind, ArithmeticKind::Operand(_)))
}
fn arithmetic_type(
    parse: &ParseResult,
    tree: &xcss_syntax::ast::ArithmeticExpression,
    hole: TextRange,
    kind: &str,
) -> ValueType {
    use xcss_syntax::ast::ArithmeticKind;
    match &tree.kind {
        ArithmeticKind::Operand(value) => {
            if value.range.start <= hole.start && value.range.end >= hole.end {
                ValueType::named(kind)
            } else {
                infer_type(parse.slice(value.range))
            }
        }
        ArithmeticKind::Unary { operand, .. } => arithmetic_type(parse, operand, hole, kind),
        ArithmeticKind::Binary {
            operator,
            left,
            right,
        } => types::binary_type(
            *operator,
            &arithmetic_type(parse, left, hole, kind),
            &arithmetic_type(parse, right, hole, kind),
        ),
    }
}
