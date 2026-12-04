//! Owned, recovering XCSS syntax. No generated text enters this parser.
use std::sync::Arc;
use xcss_source::{Diagnostic, SourceFile, TextRange};
pub mod ast;
mod selector_analysis;
mod selector_expansion;
pub use selector_expansion::{SelectorExpansion, SelectorExpansionSpan, expand_selectors};
mod selectors;
mod states;
pub use selector_analysis::{
    SelectorAnalysis, SelectorKind, SelectorPart, Specificity, analyze_selectors,
};
pub use selectors::{
    local_class_names, selector_classes, selector_needs_content, subject_class_selectors,
    targets_root,
};
pub use states::{StateSelector, mask_states, state_attaches, state_selector_css, state_selectors};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TokenKind {
    Word,
    String,
    Whitespace,
    Comment,
    Punctuation,
    Invalid,
    Raw,
}
#[derive(Clone, Debug)]
pub struct Token {
    pub kind: TokenKind,
    pub range: TextRange,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NodeKind {
    Stylesheet,
    Rule,
    Declaration,
    Vars,
    Variants,
    NotImplemented,
    Variable,
    Constant,
    Injection,
    Function,
    Util,
    Call,
    Import,
    Content,
    AtRule,
    Raw,
    Error,
}
#[derive(Clone, Debug)]
pub struct Node {
    pub kind: NodeKind,
    pub range: TextRange,
    pub header: TextRange,
    pub children: Vec<Node>,
    pub missing: Vec<char>,
    pub block: Option<TextRange>,
}
impl Node {
    pub fn raw_body(&self) -> Option<TextRange> {
        if self.kind != NodeKind::Raw {
            return None;
        }
        let block = self.block?;
        Some(TextRange::new(
            block.start + 1,
            block.end - usize::from(!self.missing.contains(&'}')),
        ))
    }
    pub fn text<'a>(&self, source: &'a SourceFile) -> &'a str {
        &source.text()[self.range.start..self.range.end]
    }
    pub fn header_text<'a>(&self, source: &'a SourceFile) -> &'a str {
        &source.text()[self.header.start..self.header.end]
    }
    pub fn descendants(&self) -> impl Iterator<Item = &Node> {
        let mut nodes = Vec::new();
        fn visit<'a>(node: &'a Node, nodes: &mut Vec<&'a Node>) {
            nodes.push(node);
            for child in &node.children {
                visit(child, nodes);
            }
        }
        visit(self, &mut nodes);
        nodes.into_iter()
    }
}
#[derive(Clone, Debug)]
pub struct ParseResult {
    pub source: Arc<SourceFile>,
    pub tokens: Arc<[Token]>,
    pub tree: Arc<Node>,
    pub diagnostics: Arc<[Diagnostic]>,
}

pub fn parse(source: Arc<SourceFile>) -> ParseResult {
    let (tokens, mut diagnostics) = lex(&source);
    let significant: Vec<_> = tokens
        .iter()
        .filter(|t| !matches!(t.kind, TokenKind::Whitespace | TokenKind::Comment))
        .cloned()
        .collect();
    let mut parser = Parser {
        source: &source,
        tokens: &significant,
        cursor: 0,
        diagnostics: &mut diagnostics,
    };
    let children = parser.block(NodeKind::Stylesheet, 0);
    let tree = Node {
        kind: NodeKind::Stylesheet,
        range: TextRange::new(0, source.text().len()),
        header: TextRange::default(),
        children,
        missing: Vec::new(),
        block: None,
    };
    let mut result = ParseResult {
        source,
        tokens: tokens.into(),
        tree: Arc::new(tree),
        diagnostics: diagnostics.into(),
    };
    validate_fragments(&mut result);
    result
}

fn lex(source: &SourceFile) -> (Vec<Token>, Vec<Diagnostic>) {
    let text = source.text();
    let mut out = Vec::new();
    let mut diagnostics = Vec::new();
    let mut i = 0;
    let mut in_url = false;
    while i < text.len() {
        let start = i;
        let c = text[i..].chars().next().unwrap();
        let kind;
        if c == '{' && raw_header(&out, text) {
            kind = TokenKind::Raw;
            i = raw_end(text, start).0;
        } else if !in_url && text[i..].starts_with("//") {
            kind = TokenKind::Comment;
            i += text[i..].find(['\r', '\n']).unwrap_or(text.len() - i);
        } else if !in_url && text[i..].starts_with("/*") {
            kind = TokenKind::Comment;
            if let Some(end) = text[i + 2..].find("*/") {
                i += end + 4;
            } else {
                i = text.len();
                diagnostics.push(Diagnostic::error(
                    "syntax.unclosed-comment",
                    &source.id,
                    TextRange::new(start, i),
                    "Unclosed comment",
                ));
            }
        } else if c == '\'' || c == '"' {
            kind = TokenKind::String;
            i += 1;
            let mut closed = false;
            while i < text.len() {
                let next = text[i..].chars().next().unwrap();
                if next == '\n' || next == '\r' {
                    break;
                }
                i += next.len_utf8();
                if next == '\\' {
                    if i < text.len() {
                        i += text[i..].chars().next().unwrap().len_utf8();
                    }
                } else if next == c {
                    closed = true;
                    break;
                }
            }
            if !closed {
                diagnostics.push(Diagnostic::error(
                    "syntax.unclosed-string",
                    &source.id,
                    TextRange::new(start, i),
                    "Unclosed string",
                ));
            }
        } else if c.is_whitespace() {
            kind = TokenKind::Whitespace;
            i += c.len_utf8();
            while i < text.len() && text[i..].chars().next().unwrap().is_whitespace() {
                i += text[i..].chars().next().unwrap().len_utf8();
            }
        } else if c.is_ascii_digit()
            || c == '.' && text[i + 1..].starts_with(|c: char| c.is_ascii_digit())
            || matches!(c, '+' | '-')
                && text[i + 1..].starts_with(|c: char| c.is_ascii_digit() || c == '.')
        {
            kind = TokenKind::Word;
            if matches!(c, '+' | '-') {
                i += 1;
            }
            while i < text.len() && text.as_bytes()[i].is_ascii_digit() {
                i += 1;
            }
            if i < text.len() && text.as_bytes()[i] == b'.' {
                i += 1;
                while i < text.len() && text.as_bytes()[i].is_ascii_digit() {
                    i += 1;
                }
            }
            if i < text.len() && matches!(text.as_bytes()[i], b'e' | b'E') {
                let exponent = i;
                i += 1;
                if i < text.len() && matches!(text.as_bytes()[i], b'+' | b'-') {
                    i += 1;
                }
                let digits = i;
                while i < text.len() && text.as_bytes()[i].is_ascii_digit() {
                    i += 1;
                }
                if digits == i {
                    i = exponent;
                }
            }
            while i < text.len()
                && (text[i..].starts_with(|c: char| c.is_alphabetic())
                    || text.as_bytes()[i] == b'%')
            {
                i += text[i..].chars().next().unwrap().len_utf8();
            }
        } else if c.is_alphanumeric() || matches!(c, '_' | '-' | '\\') || !c.is_ascii() {
            kind = TokenKind::Word;
            while i < text.len() {
                let next = text[i..].chars().next().unwrap();
                if next == '\\' {
                    i += 1;
                    let mut digits = 0;
                    while i < text.len() && digits < 6 && text.as_bytes()[i].is_ascii_hexdigit() {
                        i += 1;
                        digits += 1;
                    }
                    if digits > 0 {
                        if i < text.len() && text[i..].starts_with(char::is_whitespace) {
                            let c = text[i..].chars().next().unwrap();
                            i += c.len_utf8();
                            if c == '\r' && text[i..].starts_with('\n') {
                                i += 1;
                            }
                        }
                    } else if i < text.len() {
                        i += text[i..].chars().next().unwrap().len_utf8();
                    }
                } else if next.is_alphanumeric() || matches!(next, '_' | '-') || !next.is_ascii() {
                    i += next.len_utf8();
                } else {
                    break;
                }
            }
        } else {
            kind = TokenKind::Punctuation;
            i += c.len_utf8();
        }
        if kind == TokenKind::Punctuation {
            if c == '('
                && out.last().is_some_and(|t| {
                    t.kind == TokenKind::Word
                        && text[t.range.start..t.range.end].eq_ignore_ascii_case("url")
                })
            {
                in_url = true;
            } else if c == ')' {
                in_url = false;
            }
        }
        out.push(Token {
            kind,
            range: TextRange::new(start, i),
        });
    }
    (out, diagnostics)
}

/// Mask comments without changing byte offsets or line endings.
pub(crate) fn mask_line_comments(text: &str) -> String {
    if !text.contains("//") {
        return text.to_owned();
    }
    let source = SourceFile::new(
        xcss_source::FileId("comment-fragment".into()),
        0,
        text.to_owned(),
    );
    let (tokens, _) = lex(&source);
    let mut bytes = text.as_bytes().to_vec();
    for token in tokens {
        if token.kind == TokenKind::Comment && text[token.range.start..].starts_with("//") {
            for byte in &mut bytes[token.range.start..token.range.end] {
                if !matches!(*byte, b'\r' | b'\n') {
                    *byte = b' ';
                }
            }
        }
    }
    String::from_utf8(bytes).unwrap()
}

fn raw_header(tokens: &[Token], text: &str) -> bool {
    let header: Vec<_> = tokens
        .iter()
        .rev()
        .take_while(|t| {
            t.kind != TokenKind::Raw
                && !matches!(&text[t.range.start..t.range.end], "{" | "}" | ";")
        })
        .filter(|t| !matches!(t.kind, TokenKind::Whitespace | TokenKind::Comment))
        .collect();
    header.len() >= 2
        && &text[header[header.len() - 1].range.start..header[header.len() - 1].range.end] == "@"
        && &text[header[header.len() - 2].range.start..header[header.len() - 2].range.end] == "raw"
}

/// Find only the structural boundary; raw contents never enter CSS/XCSS parsers.
fn raw_end(text: &str, start: usize) -> (usize, bool) {
    let bytes = text.as_bytes();
    let mut i = start + 1;
    let mut depth = 1;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"/*") {
            i = text[i + 2..]
                .find("*/")
                .map_or(bytes.len(), |end| i + end + 4);
            continue;
        }
        match bytes[i] {
            b'\\' => {
                i += 1;
                if i < bytes.len() {
                    i += text[i..].chars().next().unwrap().len_utf8();
                }
                continue;
            }
            b'\'' | b'"' => {
                let quote = bytes[i];
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\\' {
                        i += 1;
                        if i < bytes.len() {
                            i += text[i..].chars().next().unwrap().len_utf8();
                        }
                    } else if bytes[i] == quote {
                        i += 1;
                        break;
                    } else {
                        i += text[i..].chars().next().unwrap().len_utf8();
                    }
                }
                continue;
            }
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return (i + 1, true);
                }
            }
            _ => {}
        }
        i += text[i..].chars().next().unwrap().len_utf8();
    }
    (i, false)
}

struct Parser<'a> {
    source: &'a SourceFile,
    tokens: &'a [Token],
    cursor: usize,
    diagnostics: &'a mut Vec<Diagnostic>,
}
impl Parser<'_> {
    fn token(&self, i: usize) -> &str {
        if self.tokens[i].kind == TokenKind::Raw {
            return "{";
        }
        let r = self.tokens[i].range;
        &self.source.text()[r.start..r.end]
    }
    fn block(&mut self, parent: NodeKind, depth: usize) -> Vec<Node> {
        let nested = depth != 0;
        let vars = matches!(parent, NodeKind::Vars);
        let mut nodes = Vec::new();
        if depth > 128 {
            self.diagnostics.push(Diagnostic::error(
                "syntax.depth",
                &self.source.id,
                self.tokens
                    .get(self.cursor)
                    .map(|t| t.range)
                    .unwrap_or_default(),
                "Maximum nesting depth exceeded",
            ));
            self.cursor = self.tokens.len();
            return nodes;
        }
        while self.cursor < self.tokens.len() {
            if self.token(self.cursor) == "}" {
                if nested {
                    break;
                }
                self.diagnostics.push(Diagnostic::error(
                    "syntax.unexpected-close",
                    &self.source.id,
                    self.tokens[self.cursor].range,
                    "Unexpected closing brace",
                ));
                self.cursor += 1;
                continue;
            }
            let first = self.cursor;
            let start = self.tokens[first].range.start;
            let mut parens = 0usize;
            let mut brackets = 0usize;
            let named_import = self.source.text()[start..].starts_with("@import");
            let mut import_braces = 0usize;
            let custom_value = self.token(first).starts_with("--")
                && first + 1 < self.tokens.len()
                && self.token(first + 1) == ":";
            let mut value_braces = 0usize;
            while self.cursor < self.tokens.len() {
                let value = self.token(self.cursor);
                if custom_value && value == "{" {
                    value_braces += 1;
                    self.cursor += 1;
                    continue;
                }
                if custom_value && value == "}" && value_braces > 0 {
                    value_braces -= 1;
                    self.cursor += 1;
                    continue;
                }
                if custom_value && value_braces > 0 {
                    self.cursor += 1;
                    continue;
                }
                if named_import && value == "{" {
                    import_braces += 1;
                    self.cursor += 1;
                    continue;
                }
                if named_import && value == "}" && import_braces > 0 {
                    import_braces -= 1;
                    self.cursor += 1;
                    continue;
                }
                if matches!(value, ";" | "}") || value == "{" && brackets == 0 {
                    break;
                }
                // Recover a missing semicolon at the next declaration on another line.
                if self.cursor > first
                    && parens == 0
                    && brackets == 0
                    && value == "$"
                    && self
                        .tokens
                        .get(self.cursor + 2)
                        .is_some_and(|_| matches!(self.token(self.cursor + 2), ":" | "="))
                {
                    let gap = &self.source.text()[self.tokens[self.cursor - 1].range.end
                        ..self.tokens[self.cursor].range.start];
                    if gap.contains('\n') {
                        break;
                    }
                }
                if self.cursor > first
                    && self.tokens[self.cursor].kind == TokenKind::Word
                    && self.tokens.get(self.cursor + 1).is_some()
                    && self.token(self.cursor + 1) == ":"
                {
                    let gap = &self.source.text()[self.tokens[self.cursor - 1].range.end
                        ..self.tokens[self.cursor].range.start];
                    if gap.contains('\n') {
                        break;
                    }
                }
                match value {
                    "(" => parens += 1,
                    "[" => brackets += 1,
                    ")" | "]" if value == ")" && parens == 0 || value == "]" && brackets == 0 => {
                        self.diagnostics.push(Diagnostic::error(
                            "syntax.unexpected-close",
                            &self.source.id,
                            self.tokens[self.cursor].range,
                            xcss_source::diagnostic_message![
                                "Unexpected closing ",
                                xcss_source::DiagnosticPart::code(value)
                            ],
                        ));
                    }
                    ")" => parens -= 1,
                    "]" => brackets -= 1,
                    _ => {}
                }
                self.cursor += 1;
            }
            let end = self
                .tokens
                .get(self.cursor)
                .map(|t| t.range.start)
                .unwrap_or(self.source.text().len());
            let header = TextRange::new(start, end);
            let raw = self.source.text()[start..end].trim();
            let has_block = self.cursor < self.tokens.len() && self.token(self.cursor) == "{";
            let at_name = if self.token(first) == "@" && first + 1 < self.cursor {
                self.token(first + 1)
            } else {
                ""
            };
            let kind = match at_name {
                "raw" => NodeKind::Raw,
                "vars" => NodeKind::Vars,
                "variants" => NodeKind::Variants,
                "not-implemented" => NodeKind::NotImplemented,
                "injection" => NodeKind::Injection,
                "function" => NodeKind::Function,
                "util" => NodeKind::Util,
                ":" => NodeKind::Call,
                "import" => NodeKind::Import,
                "content" => NodeKind::Content,
                "export" => NodeKind::Constant,
                _ if raw.starts_with('@') => NodeKind::AtRule,
                _ if raw.starts_with('$') && !raw.starts_with("$:") => NodeKind::Constant,
                _ if vars => NodeKind::Variable,
                _ if has_block => NodeKind::Rule,
                _ if raw.contains(':') => NodeKind::Declaration,
                _ => NodeKind::Error,
            };
            let removed_provided = at_name == "provided";
            if removed_provided {
                self.diagnostics.push(Diagnostic::error("syntax.removed-provided", &self.source.id, header,
                    "@provided has been removed; declare variables directly in @vars. All module variables are exported automatically."));
            }
            let forbidden = [
                "@mixin", "@include", "@use", "@forward", "@if", "@else", "@for", "@each",
                "@while", "@return", "@extend", "@debug", "@warn", "@error", "@at-root",
            ];
            if forbidden.iter().any(|s| {
                raw.strip_prefix(s).is_some_and(|tail| {
                    tail.is_empty() || tail.starts_with(|c: char| !c.is_alphanumeric() && c != '-')
                })
            }) || raw.contains("#{")
            {
                self.diagnostics.push(Diagnostic::error(
                    "syntax.sass",
                    &self.source.id,
                    header,
                    "Sass syntax is not part of XCSS",
                ));
            }
            if raw.contains("#{") {
                self.diagnostics.push(Diagnostic::error(
                    "syntax.interpolation",
                    &self.source.id,
                    header,
                    "Sass interpolation is not supported",
                ));
            }
            let mut missing = Vec::new();
            if parens > 0 {
                missing.push(')');
            }
            if brackets > 0 {
                missing.push(']');
            }
            let mut children = Vec::new();
            let mut node_end = end;
            let block_start = has_block.then_some(end);
            if has_block && kind == NodeKind::Raw && self.tokens[self.cursor].kind == TokenKind::Raw
            {
                node_end = self.tokens[self.cursor].range.end;
                if !raw_end(self.source.text(), end).1 {
                    missing.push('}');
                }
                self.cursor += 1;
            } else if has_block {
                self.cursor += 1;
                children = self.block(kind, depth + 1);
                if self.cursor < self.tokens.len() && self.token(self.cursor) == "}" {
                    node_end = self.tokens[self.cursor].range.end;
                    self.cursor += 1;
                } else {
                    missing.push('}');
                    node_end = self.source.text().len();
                }
            } else if self.cursor < self.tokens.len() && self.token(self.cursor) == ";" {
                node_end = self.tokens[self.cursor].range.end;
                self.cursor += 1;
            } else if kind != NodeKind::Error
                && (removed_provided
                    || self.cursor < self.tokens.len() && self.token(self.cursor) != "}"
                    || matches!(
                        kind,
                        NodeKind::Injection
                            | NodeKind::Function
                            | NodeKind::Util
                            | NodeKind::Vars
                            | NodeKind::Rule
                    ))
            {
                missing.push(';');
            }
            if !missing.is_empty() {
                self.diagnostics.push(Diagnostic::error(
                    "syntax.missing-token",
                    &self.source.id,
                    TextRange::new(end, end),
                    xcss_source::diagnostic_message![
                        "Missing ",
                        xcss_source::DiagnosticPart::code(missing.iter().collect::<String>())
                    ],
                ));
            }
            if kind == NodeKind::Error {
                self.diagnostics.push(Diagnostic::error(
                    "syntax.invalid-statement",
                    &self.source.id,
                    header,
                    "Expected a declaration or rule",
                ));
            }
            nodes.push(Node {
                kind,
                range: TextRange::new(start, node_end),
                header,
                children,
                missing,
                block: block_start.map(|start| TextRange::new(start, node_end)),
            });
            if self.cursor == first {
                self.cursor += 1;
            }
        }
        nodes
    }
}

/// Parse a bounded standard CSS value with Raffia, without exposing its AST.
pub fn valid_css_value(value: &str) -> bool {
    let cleaned = mask_line_comments(value);
    let value = cleaned.as_str();
    let mut parser = raffia::ParserBuilder::new(value)
        .syntax(raffia::Syntax::Css)
        .build();
    parser.parse::<raffia::ast::ComponentValues>().is_ok() && parser.recoverable_errors().is_empty()
}

fn validate_fragments(result: &mut ParseResult) {
    let mut diagnostics = result.diagnostics.to_vec();
    fn unlayered(
        result: &ParseResult,
        node: &Node,
        active: bool,
        selector: bool,
        deferred: bool,
        diagnostics: &mut Vec<Diagnostic>,
    ) {
        let keyword = result.at_rule_name(node).unwrap_or("");
        let opt_out = node.kind == NodeKind::AtRule && keyword == "unlayered";
        if opt_out && (node.block.is_none() || result.significant(node.header).len() != 2) {
            diagnostics.push(Diagnostic::error(
                "syntax.unlayered",
                &result.source.id,
                node.header,
                "@unlayered requires a block and accepts no prelude",
            ));
        }
        if active
            && match node.kind {
                NodeKind::Rule | NodeKind::Constant | NodeKind::Call | NodeKind::Content => false,
                NodeKind::Declaration => !selector && !deferred,
                NodeKind::AtRule => {
                    !(opt_out
                        || matches!(
                            keyword.to_ascii_lowercase().as_str(),
                            "media"
                                | "supports"
                                | "container"
                                | "scope"
                                | "starting-style"
                                | "document"
                                | "-moz-document"
                        ))
                        || node.block.is_none()
                }
                _ => true,
            }
        {
            diagnostics.push(Diagnostic::error("syntax.unlayered", &result.source.id, node.header, "@unlayered permits only selector rules, declarations within selectors, and conditional groups"));
        }
        for child in &node.children {
            unlayered(
                result,
                child,
                active || opt_out,
                selector || node.kind == NodeKind::Rule,
                deferred || matches!(node.kind, NodeKind::Injection | NodeKind::Util),
                diagnostics,
            );
        }
    }
    unlayered(result, &result.tree, false, false, false, &mut diagnostics);
    for node in result.tree.descendants() {
        if !node.missing.is_empty() {
            continue;
        }
        let raw = node.header_text(&result.source);
        let invalid_shape = match node.kind {
            NodeKind::Function => result.function(node).is_none(),
            NodeKind::Variants => node.block.is_some() || result.variants(node).is_none(),
            NodeKind::NotImplemented => {
                let tokens: Vec<_> = result
                    .tokens
                    .iter()
                    .filter(|t| {
                        node.header.contains(t.range.start)
                            && !matches!(t.kind, TokenKind::Whitespace | TokenKind::Comment)
                    })
                    .collect();
                node.block.is_some()
                    || tokens.len() != 2
                    || !result.tree.descendants().any(|parent| {
                        parent.kind == NodeKind::Rule
                            && parent
                                .children
                                .iter()
                                .any(|child| child.range == node.range)
                    })
            }
            NodeKind::Constant => node.block.is_some() || result.constant(node).is_none(),
            NodeKind::Injection | NodeKind::Util => {
                node.block.is_none()
                    || result.injection(node).is_none_or(|i| {
                        i.name.is_empty()
                            || !i.name.starts_with(|c: char| {
                                c.is_alphabetic() || matches!(c, '_' | '-' | '\\')
                            })
                    })
            }
            NodeKind::Vars => node.block.is_none(),
            NodeKind::Variable => node.block.is_some() || result.variable(node).is_none(),
            NodeKind::Raw => {
                let header: Vec<_> = result
                    .tokens
                    .iter()
                    .filter(|t| {
                        node.header.contains(t.range.start)
                            && !matches!(t.kind, TokenKind::Whitespace | TokenKind::Comment)
                    })
                    .collect();
                node.block.is_none()
                    || header.len() != 2
                    || header[0].range.end != header[1].range.start
            }
            NodeKind::Call => result.call(node).is_none_or(|c| c.name.is_empty()),
            _ => false,
        };
        if invalid_shape {
            diagnostics.push(Diagnostic::error(
                "syntax.invalid-construct",
                &result.source.id,
                node.header,
                "Incomplete XCSS construct",
            ));
            continue;
        }
        for root in result.values(node) {
            let parts = root.descendants();
            for token in result.significant(root.range).windows(2) {
                if result.token_text(token[0]) == "@" && result.token_text(token[1]) == ":"
                    && !parts.iter().any(|v| v.range.start == token[0].range.start && matches!(v.kind, ast::ValueKind::Call { .. }))
                    && !parts.iter().any(|v| matches!(&v.kind, ast::ValueKind::Function { name, .. } if name.eq_ignore_ascii_case("url")) && v.range.contains(token[0].range.start))
                {
                    diagnostics.push(Diagnostic::error("syntax.invalid-construct", &result.source.id, token[0].range, "Expected a function call with parentheses"));
                }
            }
            for part in parts {
                if let ast::ValueKind::Call { name, .. } = &part.kind {
                    let valid_name = name.split('.').all(|name| {
                        raffia::ParserBuilder::new(name)
                            .syntax(raffia::Syntax::Css)
                            .build()
                            .parse::<raffia::ast::Ident>()
                            .is_ok()
                    });
                    let text = result.slice(part.range);
                    let open = text.find('(').unwrap();
                    let inside = TextRange::new(
                        part.range.start + open + 1,
                        part.range
                            .end
                            .saturating_sub(1)
                            .max(part.range.start + open + 1),
                    );
                    let empty_argument = !result.significant(inside).is_empty()
                        && result
                            .split_ranges(inside, ",")
                            .iter()
                            .any(|r| result.significant(*r).is_empty());
                    if !valid_name || !text.ends_with(')') || empty_argument {
                        diagnostics.push(Diagnostic::error(
                            "syntax.invalid-construct",
                            &result.source.id,
                            part.range,
                            "Invalid function call",
                        ));
                    }
                }
            }
        }
        let cleaned = mask_line_comments(raw);
        let cleaned = if node.kind == NodeKind::Rule {
            mask_states(&cleaned)
        } else {
            cleaned
        };
        let mut parser = raffia::ParserBuilder::new(&cleaned)
            .syntax(raffia::Syntax::Css)
            .build();
        let error = match node.kind {
            NodeKind::Rule if !raw.trim_start().starts_with(|c: char| c.is_ascii_digit()) => {
                parser.parse::<raffia::ast::SelectorList>().err()
            }
            NodeKind::Declaration
                if !raw.contains('$')
                    && !raw.contains("@:")
                    && result.declaration(node).is_some_and(|d| {
                        !d.value.descendants().iter().any(|v| {
                            matches!(
                                v.kind,
                                ast::ValueKind::Operator(_) | ast::ValueKind::Group(_)
                            )
                        })
                    }) =>
            {
                parser.parse::<raffia::ast::Declaration>().err()
            }
            _ => None,
        };
        if let Some(error) = error {
            // Fragment offsets are relative to the original header, never transformed text.
            let range = TextRange::new(
                node.header.start + error.span.start.min(raw.len()),
                node.header.start + error.span.end.min(raw.len()),
            );
            diagnostics.push(Diagnostic::error(
                "syntax.css",
                &result.source.id,
                range,
                format!("Invalid CSS fragment: {:?}", error.kind),
            ));
        }
    }
    result.diagnostics = diagnostics.into();
}

#[cfg(test)]
mod tests {
    use super::*;
    use xcss_source::FileId;
    #[test]
    fn preserves_tokens_and_recovers() {
        let source = Arc::new(SourceFile::new(
            FileId("a".into()),
            1,
            "/*é*/ .a { color: 'bad\n; width: 2px; } .b { @:missing(; height: 1px; }",
        ));
        let parsed = parse(source.clone());
        assert_eq!(
            parsed
                .tokens
                .iter()
                .map(|t| &source.text()[t.range.start..t.range.end])
                .collect::<String>(),
            source.text()
        );
        assert!(
            parsed
                .tree
                .descendants()
                .any(|n| n.header_text(&source).starts_with("height:"))
        );
        assert!(!parsed.diagnostics.is_empty());
    }
}
