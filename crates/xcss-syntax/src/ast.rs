//! Typed views and owned value components, all using original-source ranges.
use crate::{Node, NodeKind, ParseResult, Token, TokenKind};
use xcss_source::TextRange;

#[derive(Clone, Debug)]
pub struct Variants<'a> {
    pub name: &'a str,
    pub name_range: TextRange,
    pub members: Vec<(&'a str, TextRange)>,
    pub import: Option<VariantImport<'a>>,
}

#[derive(Clone, Debug)]
pub struct VariantImport<'a> {
    pub name: &'a str,
    pub name_range: TextRange,
    /// Quoted source text, retained for lossless formatting.
    pub source: &'a str,
    pub source_range: TextRange,
}

impl ParseResult {
    /// The authored at-rule name, excluding comments and whitespace in its header.
    pub fn at_rule_name(&self, node: &Node) -> Option<&str> {
        if !self.slice(node.header).trim_start().starts_with('@') {
            return None;
        }
        let start = self
            .tokens
            .partition_point(|t| t.range.start < node.header.start);
        let mut tokens = self.tokens[start..]
            .iter()
            .take_while(|t| t.range.end <= node.header.end)
            .filter(|t| !matches!(t.kind, TokenKind::Whitespace | TokenKind::Comment));
        let at = tokens.next()?;
        let name = tokens.next()?;
        (self.token_text(at) == "@" && at.range.end == name.range.start)
            .then(|| self.token_text(name))
    }

    pub fn variants(&self, node: &Node) -> Option<Variants<'_>> {
        if node.kind != NodeKind::Variants || node.block.is_some() {
            return None;
        }
        let tokens: Vec<_> = self
            .tokens
            .iter()
            .filter(|t| {
                t.range.start >= node.header.start
                    && t.range.end <= node.header.end
                    && !matches!(t.kind, TokenKind::Whitespace | TokenKind::Comment)
            })
            .collect();
        let text = |i: usize| tokens.get(i).map(|t| self.slice(t.range));
        let identifier = |raw: &str| {
            raffia::ParserBuilder::new(raw)
                .syntax(raffia::Syntax::Css)
                .build()
                .parse::<raffia::ast::Ident>()
                .is_ok()
        };
        if text(0)? != "@"
            || text(1)? != "variants"
            || tokens.get(2)?.kind != TokenKind::Word
            || !identifier(text(2)?)
        {
            return None;
        }
        if text(3)? == "from" {
            if tokens.get(4)?.kind != TokenKind::String {
                return None;
            }
            let alias = match tokens.len() {
                5 => 2,
                7 if text(5)? == "as" && identifier(text(6)?) => 6,
                _ => return None,
            };
            return Some(Variants {
                name: text(alias)?,
                name_range: tokens[alias].range,
                members: Vec::new(),
                import: Some(VariantImport {
                    name: text(2)?,
                    name_range: tokens[2].range,
                    source: text(4)?,
                    source_range: tokens[4].range,
                }),
            });
        }
        if text(3)? != ":" {
            return None;
        }
        let mut members = Vec::new();
        let mut i = 4;
        loop {
            if text(i)? != "." || tokens.get(i + 1)?.kind != TokenKind::Word {
                return None;
            }
            if tokens[i].range.end != tokens[i + 1].range.start {
                return None;
            }
            if !identifier(text(i + 1)?) {
                return None;
            }
            members.push((text(i + 1)?, tokens[i + 1].range));
            i += 2;
            if i == tokens.len() {
                break;
            }
            if text(i)? != "," {
                return None;
            }
            i += 1;
        }
        Some(Variants {
            name: text(2)?,
            name_range: tokens[2].range,
            members,
            import: None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Value {
    pub range: TextRange,
    pub kind: ValueKind,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ValueKind {
    Literal,
    Call {
        name: String,
        name_range: TextRange,
        arguments: Vec<Value>,
    },
    CustomProperty(String),
    Annotation {
        value: Box<Value>,
        annotation: String,
    },
    Parameter(String),
    Operator(char),
    Function {
        name: String,
        arguments: Vec<Value>,
    },
    Group(Vec<Value>),
    Sequence(Vec<Value>),
}
/// Arithmetic precedence is explicit without evaluating CSS runtime expressions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArithmeticExpression {
    pub range: TextRange,
    pub kind: ArithmeticKind,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArithmeticKind {
    Operand(Value),
    Unary {
        operator: char,
        operand: Box<ArithmeticExpression>,
    },
    Binary {
        operator: char,
        left: Box<ArithmeticExpression>,
        right: Box<ArithmeticExpression>,
    },
}
impl Value {
    pub fn arithmetic(&self) -> Option<ArithmeticExpression> {
        let (ValueKind::Sequence(parts) | ValueKind::Group(parts)) = &self.kind else {
            return Some(ArithmeticExpression {
                range: self.range,
                kind: ArithmeticKind::Operand(self.clone()),
            });
        };
        fn expression(
            parts: &[Value],
            cursor: &mut usize,
            minimum: u8,
        ) -> Option<ArithmeticExpression> {
            let head = parts.get(*cursor)?;
            *cursor += 1;
            let mut left = if let ValueKind::Operator(operator @ ('+' | '-')) = head.kind {
                let operand = expression(parts, cursor, 3)?;
                ArithmeticExpression {
                    range: TextRange::new(head.range.start, operand.range.end),
                    kind: ArithmeticKind::Unary {
                        operator,
                        operand: Box::new(operand),
                    },
                }
            } else if matches!(head.kind, ValueKind::Operator(_)) {
                return None;
            } else {
                head.arithmetic()?
            };
            while let Some(Value {
                kind: ValueKind::Operator(operator),
                ..
            }) = parts.get(*cursor)
            {
                let precedence = if matches!(operator, '*' | '/') { 2 } else { 1 };
                if precedence < minimum {
                    break;
                }
                let operator = *operator;
                *cursor += 1;
                let right = expression(parts, cursor, precedence + 1)?;
                left = ArithmeticExpression {
                    range: TextRange::new(left.range.start, right.range.end),
                    kind: ArithmeticKind::Binary {
                        operator,
                        left: Box::new(left),
                        right: Box::new(right),
                    },
                };
            }
            Some(left)
        }
        let mut cursor = 0;
        let tree = expression(parts, &mut cursor, 0)?;
        (cursor == parts.len()).then_some(tree)
    }
    pub fn descendants(&self) -> Vec<&Value> {
        let mut values = vec![self];
        if matches!(&self.kind, ValueKind::Function { name, .. } if name.eq_ignore_ascii_case("url"))
        {
            return values;
        }
        match &self.kind {
            ValueKind::Annotation { value, .. } => values.extend(value.descendants()),
            ValueKind::Function { arguments, .. }
            | ValueKind::Call { arguments, .. }
            | ValueKind::Group(arguments)
            | ValueKind::Sequence(arguments) => {
                for value in arguments {
                    values.extend(value.descendants());
                }
            }
            _ => {}
        }
        values
    }
}
#[derive(Clone, Debug)]
pub struct Declaration<'a> {
    pub property: &'a str,
    pub property_range: TextRange,
    pub value: Value,
}
#[derive(Clone, Debug)]
pub struct Function<'a> {
    pub signature: Injection<'a>,
    pub return_annotation: Option<&'a str>,
    pub body: Value,
}
#[derive(Clone, Debug)]
pub struct Injection<'a> {
    pub name: &'a str,
    pub name_range: TextRange,
    pub parameters: Vec<Parameter<'a>>,
}
#[derive(Clone, Debug)]
pub struct Parameter<'a> {
    pub name: &'a str,
    pub range: TextRange,
    pub annotation: Option<&'a str>,
    pub default: Option<&'a str>,
}
#[derive(Clone, Debug)]
pub struct Variable<'a> {
    pub name: &'a str,
    pub range: TextRange,
    pub inherits: bool,
    pub annotation: Option<&'a str>,
    pub initial: Option<&'a str>,
}
#[derive(Clone, Debug)]
pub struct Constant<'a> {
    pub exported: bool,
    pub name: &'a str,
    pub range: TextRange,
    pub annotation: Option<&'a str>,
    pub initial: Value,
}
#[derive(Clone, Debug)]
pub struct Call<'a> {
    pub as_injection: bool,
    pub name: &'a str,
    pub name_range: TextRange,
    pub arguments: Vec<Value>,
}
#[derive(Clone, Debug)]
pub struct Import<'a> {
    pub namespace: Option<&'a str>,
    pub names: Vec<(&'a str, TextRange)>,
    pub specifier: &'a str,
}
#[derive(Clone, Debug)]
pub struct Keyframes<'a> {
    pub keyword: &'a str,
    pub name: &'a str,
    pub literal: &'a str,
    pub name_range: TextRange,
    pub global: bool,
    pub scope_switch: bool,
}

impl ParseResult {
    pub fn constant<'a>(&'a self, node: &Node) -> Option<Constant<'a>> {
        if node.kind != NodeKind::Constant {
            return None;
        }
        let all_tokens = self.significant(node.header);
        let exported = all_tokens
            .first()
            .is_some_and(|t| self.token_text(t) == "@")
            && all_tokens
                .get(1)
                .is_some_and(|t| self.token_text(t) == "export");
        let tokens = if exported {
            &all_tokens[2..]
        } else {
            &all_tokens[..]
        };
        if self.token_text(tokens.first()?) != "$"
            || tokens.get(1)?.kind != TokenKind::Word
            || tokens[0].range.end != tokens[1].range.start
        {
            return None;
        }
        let range = TextRange::new(tokens[0].range.start, tokens[1].range.end);
        let mut cursor = 2;
        let annotation = if self.token_text(tokens.get(cursor)?) == ":" {
            cursor += 1;
            let token = tokens.get(cursor)?;
            if token.kind != TokenKind::Word {
                return None;
            }
            cursor += 1;
            Some(self.token_text(token))
        } else {
            None
        };
        if self.token_text(tokens.get(cursor)?) != "=" || tokens.len() <= cursor + 1 {
            return None;
        }
        Some(Constant {
            exported,
            name: self.slice(range),
            range,
            annotation,
            initial: self.value(TextRange::new(tokens[cursor].range.end, node.header.end)),
        })
    }
    pub fn keyframes<'a>(&'a self, node: &Node) -> Option<Keyframes<'a>> {
        if node.kind != NodeKind::AtRule {
            return None;
        }
        let tokens = self.significant(node.header);
        let keyword = self.token_text(tokens.get(1)?);
        if !keyword.eq_ignore_ascii_case("keyframes")
            && !keyword.eq_ignore_ascii_case("-webkit-keyframes")
        {
            return None;
        }
        let switched = self.token_text(tokens.get(2)?) == ":";
        let global = switched
            && self
                .token_text(tokens.get(3)?)
                .eq_ignore_ascii_case("global");
        let token = *tokens.get(if switched { 5 } else { 2 })?;
        let literal = self.token_text(token);
        Some(Keyframes {
            keyword,
            name: literal.trim_matches(['\'', '"']),
            literal,
            name_range: token.range,
            global,
            scope_switch: switched,
        })
    }
    pub(super) fn significant(&self, range: TextRange) -> Vec<&Token> {
        self.tokens
            .iter()
            .filter(|t| {
                t.range.start >= range.start
                    && t.range.end <= range.end
                    && !matches!(t.kind, TokenKind::Whitespace | TokenKind::Comment)
            })
            .collect()
    }
    pub fn declaration<'a>(&'a self, node: &Node) -> Option<Declaration<'a>> {
        if node.kind != NodeKind::Declaration {
            return None;
        }
        let tokens = self.significant(node.header);
        let colon = tokens.iter().position(|t| self.token_text(t) == ":")?;
        let range = TextRange::new(
            tokens.first()?.range.start,
            tokens.get(colon.checked_sub(1)?)?.range.end,
        );
        let value_range = TextRange::new(tokens[colon].range.end, node.header.end);
        Some(Declaration {
            property: self.slice(range),
            property_range: range,
            value: self.value(value_range),
        })
    }
    pub fn injection<'a>(&'a self, node: &Node) -> Option<Injection<'a>> {
        if node.kind == NodeKind::Function {
            return self.function(node).map(|f| f.signature);
        }
        if !matches!(node.kind, NodeKind::Injection | NodeKind::Util) {
            return None;
        }
        let tokens = self.significant(node.header);
        let name = *tokens.get(2)?;
        let mut parameters = Vec::new();
        if let Some(open) = tokens.iter().position(|t| self.token_text(t) == "(") {
            let end = tokens
                .iter()
                .enumerate()
                .rfind(|(i, t)| *i > open && self.token_text(t) == ")")
                .map(|(_, t)| t.range.start)
                .unwrap_or(node.header.end);
            for range in self.split_ranges(TextRange::new(tokens[open].range.end, end), ",") {
                let parts = self.significant(range);
                let Some(first) = parts.first() else {
                    continue;
                };
                let end = if self.token_text(first) == "$" {
                    parts.get(1).map(|t| t.range.end).unwrap_or(first.range.end)
                } else {
                    first.range.end
                };
                let name_range = TextRange::new(first.range.start, end);
                let name = self.slice(name_range);
                let (annotation, default) = self.annotation_initial(TextRange::new(end, range.end));
                parameters.push(Parameter {
                    name,
                    range: name_range,
                    annotation,
                    default,
                });
            }
        }
        Some(Injection {
            name: self.token_text(name),
            name_range: name.range,
            parameters,
        })
    }
    pub fn function<'a>(&'a self, node: &Node) -> Option<Function<'a>> {
        if node.kind != NodeKind::Function || node.block.is_some() {
            return None;
        }
        let tokens = self.significant(node.header);
        let text = |i: usize| tokens.get(i).map(|t| self.token_text(t));
        if tokens.get(2)?.kind != TokenKind::Word || text(3)? != "(" {
            return None;
        }
        if raffia::ParserBuilder::new(self.token_text(tokens[2]))
            .syntax(raffia::Syntax::Css)
            .build()
            .parse::<raffia::ast::Ident>()
            .is_err()
        {
            return None;
        }
        let mut depth = 0usize;
        let close = (3..tokens.len()).find(|&i| {
            match text(i).unwrap() {
                "(" => depth += 1,
                ")" => depth = depth.saturating_sub(1),
                _ => {}
            }
            depth == 0
        })?;
        let mut signature_node = node.clone();
        signature_node.kind = NodeKind::Injection;
        signature_node.header.end = tokens[close].range.end;
        let signature = self.injection(&signature_node)?;
        let arrow = (close + 1..tokens.len())
            .find(|&i| text(i) == Some("=") && text(i + 1) == Some(">"))?;
        if tokens[arrow].range.end != tokens[arrow + 1].range.start {
            return None;
        }
        let return_annotation = if arrow == close + 1 {
            None
        } else {
            if text(close + 1)? != ":" || arrow <= close + 2 {
                return None;
            }
            Some(self.slice(TextRange::new(
                tokens[close + 2].range.start,
                tokens[arrow - 1].range.end,
            )))
        };
        let body_start = tokens.get(arrow + 2)?.range.start;
        Some(Function {
            signature,
            return_annotation,
            body: self.value(TextRange::new(body_start, node.header.end)),
        })
    }
    /// Original-source value roots in each supported expression context.
    pub fn values(&self, node: &Node) -> Vec<Value> {
        let mut out = Vec::new();
        if let Some(f) = self.function(node) {
            out.push(f.body);
        }
        if let Some(c) = self.constant(node) {
            out.push(c.initial);
        }
        if let Some(d) = self.declaration(node) {
            out.push(d.value);
        }
        if let Some(v) = self.variable(node)
            && let Some(initial) = v.initial
        {
            let start = initial.as_ptr() as usize - self.source.text().as_ptr() as usize;
            out.push(self.value(TextRange::new(start, start + initial.len())));
        }
        if let Some(c) = self.call(node) {
            out.extend(c.arguments);
        }
        if let Some(i) = self.injection(node) {
            for p in i.parameters {
                if let Some(default) = p.default {
                    let start = default.as_ptr() as usize - self.source.text().as_ptr() as usize;
                    out.push(self.value(TextRange::new(start, start + default.len())));
                }
            }
        }
        if node.kind == NodeKind::AtRule
            && matches!(
                self.significant(node.header)
                    .get(1)
                    .map(|t| self.token_text(t).to_ascii_lowercase())
                    .as_deref(),
                Some("media" | "supports" | "container")
            )
        {
            out.push(self.value(node.header));
        }
        out
    }
    pub fn variable<'a>(&'a self, node: &Node) -> Option<Variable<'a>> {
        if node.kind != NodeKind::Variable {
            return None;
        }
        let tokens = self.significant(node.header);

        let inherits = self.token_text(tokens.first()?) != "local";
        let name = *tokens.get(usize::from(!inherits))?;
        let (annotation, initial) =
            self.annotation_initial(TextRange::new(name.range.end, node.header.end));
        Some(Variable {
            name: self.token_text(name),
            range: name.range,
            inherits,
            annotation,
            initial,
        })
    }
    pub fn call<'a>(&'a self, node: &Node) -> Option<Call<'a>> {
        if node.kind != NodeKind::Call {
            return None;
        }
        let mut tokens = self.significant(node.header);
        let as_injection = tokens.len() >= 2
            && self.token_text(tokens[tokens.len() - 2]) == "as"
            && self.token_text(tokens[tokens.len() - 1]) == "injection";
        let call_end = if as_injection {
            let end = tokens[tokens.len() - 2].range.start;
            tokens.truncate(tokens.len() - 2);
            end
        } else {
            node.header.end
        };
        let start = tokens.get(2)?.range.start;
        let open = tokens.iter().position(|t| self.token_text(t) == "(");
        if open.is_some()
            && node.missing.is_empty()
            && tokens.last().is_none_or(|t| self.token_text(t) != ")")
        {
            return None;
        }
        let end = open.map(|i| tokens[i].range.start).unwrap_or(call_end);
        let name = self.source.text()[start..end].trim();
        let arguments = if let Some(open) = open {
            let end = tokens
                .iter()
                .enumerate()
                .rfind(|(i, t)| *i > open && self.token_text(t) == ")")
                .map(|(_, t)| t.range.start)
                .unwrap_or(node.header.end);
            self.split_ranges(TextRange::new(tokens[open].range.end, end), ",")
                .into_iter()
                .filter(|r| !self.significant(*r).is_empty())
                .map(|r| self.value(r))
                .collect()
        } else {
            Vec::new()
        };
        Some(Call {
            as_injection,
            name,
            name_range: TextRange::new(start, start + name.len()),
            arguments,
        })
    }
    pub fn injection_import<'a>(&'a self, node: &Node) -> Option<Import<'a>> {
        if node.kind != NodeKind::Import {
            return None;
        }
        let tokens = self.significant(node.header);
        let from = tokens
            .iter()
            .position(|t| t.kind == TokenKind::Word && self.token_text(t) == "from")?;
        let specifier = self
            .token_text(tokens.get(from + 1)?)
            .trim_matches(['\'', '"']);
        let binding = *tokens.get(2)?;
        let named = self.token_text(binding) == "{";
        let names = if named {
            tokens[3..from]
                .iter()
                .enumerate()
                .filter(|(_, t)| t.kind == TokenKind::Word)
                .map(|(i, t)| {
                    let start = if i > 0 && self.token_text(tokens[3 + i - 1]) == "$" {
                        tokens[3 + i - 1].range.start
                    } else {
                        t.range.start
                    };
                    let range = TextRange::new(start, t.range.end);
                    (self.slice(range), range)
                })
                .collect()
        } else {
            Vec::new()
        };
        Some(Import {
            namespace: (!named).then(|| self.token_text(binding)),
            names,
            specifier,
        })
    }
    pub fn value(&self, range: TextRange) -> Value {
        let tokens = self.significant(range);
        let mut cursor = 0;
        let children = self.components(&tokens, &mut cursor, 0);
        Value {
            range,
            kind: ValueKind::Sequence(children),
        }
    }
    fn components(&self, tokens: &[&Token], cursor: &mut usize, depth: usize) -> Vec<Value> {
        let mut values = Vec::new();
        if depth > 128 {
            *cursor = tokens.len();
            return values;
        }
        while let Some(token) = tokens.get(*cursor) {
            let text = self.token_text(token);
            if text == ")" || text == "]" {
                break;
            }
            let start = token.range.start;
            let mut end = token.range.end;
            let kind = if text == "@"
                && tokens
                    .get(*cursor + 1)
                    .is_some_and(|t| self.token_text(t) == ":")
            {
                let first = *cursor + 2;
                let open = (first..tokens.len()).find(|&i| self.token_text(tokens[i]) == "(");
                if let Some(open) = open.filter(|&i| {
                    i == first + 1 || i == first + 3 && self.token_text(tokens[first + 1]) == "."
                }) {
                    let name_range =
                        TextRange::new(tokens[first].range.start, tokens[open - 1].range.end);
                    let name = decode_identifier(self.slice(name_range));
                    *cursor = open + 1;
                    let children = self.components(tokens, cursor, depth + 1);
                    let close_start = tokens
                        .get(*cursor)
                        .map(|t| t.range.start)
                        .unwrap_or_else(|| tokens.last().unwrap().range.end);
                    end = close_start;
                    if let Some(close) = tokens.get(*cursor) {
                        end = close.range.end;
                        *cursor += 1;
                    }
                    let arguments = self
                        .split_ranges(TextRange::new(tokens[open].range.end, close_start), ",")
                        .into_iter()
                        .filter(|r| !self.slice(*r).trim().is_empty())
                        .map(|range| Value {
                            range,
                            kind: ValueKind::Sequence(
                                children
                                    .iter()
                                    .filter(|v| {
                                        v.range.start >= range.start && v.range.end <= range.end
                                    })
                                    .cloned()
                                    .collect(),
                            ),
                        })
                        .collect();
                    ValueKind::Call {
                        name,
                        name_range,
                        arguments,
                    }
                } else {
                    *cursor += 1;
                    ValueKind::Literal
                }
            } else if text == "(" || text == "[" {
                *cursor += 1;
                let children = self.components(tokens, cursor, depth + 1);
                if let Some(close) = tokens.get(*cursor) {
                    end = close.range.end;
                    *cursor += 1;
                }
                if text == "("
                    && children.len() >= 3
                    && matches!(children[0].kind, ValueKind::CustomProperty(_))
                    && self.slice(children[1].range) == "as"
                {
                    ValueKind::Annotation {
                        value: Box::new(children[0].clone()),
                        annotation: self
                            .slice(TextRange::new(
                                children[2].range.start,
                                children.last().unwrap().range.end,
                            ))
                            .to_owned(),
                    }
                } else {
                    ValueKind::Group(children)
                }
            } else if text != "-"
                && token.kind == TokenKind::Word
                && tokens.get(*cursor + 1).is_some_and(|next| {
                    self.token_text(next) == "(" && next.range.start == token.range.end
                })
            {
                *cursor += 2;
                let mut arguments = self.components(tokens, cursor, depth + 1);
                let name = decode_identifier(text);
                // In param(--name type(...): value), --name declares the CSS
                // link parameter. Only the value can read an XCSS variable.
                if name.eq_ignore_ascii_case("param")
                    && let Some(first) = arguments.first_mut()
                    && matches!(first.kind, ValueKind::CustomProperty(_))
                {
                    first.kind = ValueKind::Literal;
                }
                if let Some(close) = tokens.get(*cursor) {
                    end = close.range.end;
                    *cursor += 1;
                }
                ValueKind::Function { name, arguments }
            } else if token.kind == TokenKind::Word
                && tokens
                    .get(*cursor + 1)
                    .is_some_and(|t| self.token_text(t) == ".")
                && tokens
                    .get(*cursor + 2)
                    .is_some_and(|t| self.token_text(t) == "$")
                && tokens
                    .get(*cursor + 3)
                    .is_some_and(|t| t.kind == TokenKind::Word)
            {
                end = tokens[*cursor + 3].range.end;
                let name = format!(
                    "{}.${}",
                    decode_identifier(text),
                    decode_identifier(self.token_text(tokens[*cursor + 3]))
                );
                *cursor += 4;
                ValueKind::Parameter(name)
            } else if text == "$"
                && tokens
                    .get(*cursor + 1)
                    .is_some_and(|next| next.kind == TokenKind::Word)
            {
                *cursor += 1;
                end = tokens[*cursor].range.end;
                let name = format!("${}", decode_identifier(self.token_text(tokens[*cursor])));
                *cursor += 1;
                ValueKind::Parameter(name)
            } else {
                *cursor += 1;
                if text.starts_with("--") {
                    ValueKind::CustomProperty(decode_identifier(text))
                } else if matches!(text, "+" | "-" | "*" | "/") {
                    ValueKind::Operator(text.chars().next().unwrap())
                } else {
                    ValueKind::Literal
                }
            };
            values.push(Value {
                range: TextRange::new(start, end),
                kind,
            });
        }
        values
    }
    pub fn split_ranges(&self, range: TextRange, delimiter: &str) -> Vec<TextRange> {
        let mut ranges = Vec::new();
        let mut start = range.start;
        let mut depth = 0usize;
        for token in self.significant(range) {
            match self.token_text(token) {
                "(" | "[" => depth += 1,
                ")" | "]" => depth = depth.saturating_sub(1),
                value if value == delimiter && depth == 0 => {
                    ranges.push(TextRange::new(start, token.range.start));
                    start = token.range.end;
                }
                _ => {}
            }
        }
        ranges.push(TextRange::new(start, range.end));
        ranges
    }
    pub fn slice(&self, range: TextRange) -> &str {
        &self.source.text()[range.start..range.end]
    }
    pub fn token_text(&self, token: &Token) -> &str {
        self.slice(token.range)
    }
    fn annotation_initial(&self, range: TextRange) -> (Option<&str>, Option<&str>) {
        let tokens = self.significant(range);
        let annotation = if tokens.first().is_some_and(|t| self.token_text(t) == ":") {
            let end = tokens
                .iter()
                .position(|t| self.token_text(t) == "=")
                .unwrap_or(tokens.len());
            Some(if end > 1 {
                self.slice(TextRange::new(
                    tokens[1].range.start,
                    tokens[end - 1].range.end,
                ))
            } else {
                self.slice(TextRange::new(tokens[0].range.end, tokens[0].range.end))
            })
        } else {
            None
        };
        let initial = tokens
            .iter()
            .position(|t| self.token_text(t) == "=")
            .map(|i| self.source.text()[tokens[i].range.end..range.end].trim());
        (annotation, initial)
    }
}

/// CSS escapes are normalized only for symbol identity; source ranges stay raw.
pub fn decode_identifier(raw: &str) -> String {
    let mut result = String::new();
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            result.push(c);
            continue;
        }
        let mut hex = String::new();
        while hex.len() < 6 && chars.peek().is_some_and(|c| c.is_ascii_hexdigit()) {
            hex.push(chars.next().unwrap());
        }
        if !hex.is_empty() {
            let value = u32::from_str_radix(&hex, 16).unwrap_or(0);
            result.push(
                char::from_u32(value)
                    .filter(|c| *c != '\0')
                    .unwrap_or('\u{fffd}'),
            );
            if chars.peek().is_some_and(|c| c.is_whitespace()) {
                chars.next();
            }
        } else if let Some(next) = chars.next() {
            result.push(next);
        }
    }
    result
}
