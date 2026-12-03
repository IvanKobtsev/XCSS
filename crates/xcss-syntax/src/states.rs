//! Custom-state atoms. Strings, comments and attribute contents are opaque.
use crate::{TokenKind, selector_expansion::tokens};
use xcss_source::TextRange;

impl crate::ParseResult {
    pub fn states(&self, node: &crate::Node) -> Vec<StateSelector> {
        if node.kind != crate::NodeKind::Rule {
            return Vec::new();
        }
        state_selectors(self.slice(node.header))
            .into_iter()
            .map(|mut state| {
                state.range.start += node.header.start;
                state.range.end += node.header.start;
                state
            })
            .collect()
    }
}

#[derive(Clone, Debug)]
pub struct StateSelector {
    pub name: String,
    pub range: TextRange,
}

pub fn state_selectors(text: &str) -> Vec<StateSelector> {
    let tokens = tokens(text);
    let mut result = Vec::new();
    let mut brackets = 0usize;
    for (i, token) in tokens.iter().enumerate() {
        match &text[token.range.start..token.range.end] {
            "[" => brackets += 1,
            "]" => brackets = brackets.saturating_sub(1),
            "$" if brackets == 0 => {
                if let Some(colon) = tokens.get(i + 1)
                    && let Some(name) = tokens.get(i + 2)
                    && &text[colon.range.start..colon.range.end] == ":"
                    && token.range.end == colon.range.start
                    && colon.range.end == name.range.start
                    && name.kind == TokenKind::Word
                {
                    result.push(StateSelector {
                        name: crate::ast::decode_identifier(
                            &text[name.range.start..name.range.end],
                        ),
                        range: TextRange::new(token.range.start, name.range.end),
                    });
                }
            }
            _ => {}
        }
    }
    result
}

/// Same-byte-length valid CSS for parser queries, preserving original offsets.
pub fn mask_states(text: &str) -> String {
    let mut masked = text.to_owned();
    for state in state_selectors(text).into_iter().rev() {
        let name = &text[state.range.start + 2..state.range.end];
        masked.replace_range(state.range.start..state.range.end, &format!("[{name}]"));
    }
    masked
}

/// A state at the beginning of a nested list member selects the parent itself.
pub fn state_attaches(text: &str, at: usize) -> bool {
    let tokens = tokens(text);
    let mut depth = 0usize;
    let mut start = 0;
    for token in tokens.iter().take_while(|t| t.range.end <= at) {
        if token.kind != TokenKind::Punctuation {
            continue;
        }
        match &text[token.range.start..token.range.end] {
            "(" | "[" => depth += 1,
            ")" | "]" => depth = depth.saturating_sub(1),
            "," if depth == 0 => start = token.range.end,
            _ => {}
        }
    }
    depth == 0
        && tokens
            .iter()
            .filter(|t| t.range.start >= start && t.range.end <= at)
            .all(|t| matches!(t.kind, TokenKind::Whitespace | TokenKind::Comment))
}

pub fn state_selector_css(text: &str, nested: bool) -> String {
    let mut result = mask_states(text);
    if nested {
        for state in state_selectors(text).into_iter().rev() {
            if state_attaches(text, state.range.start) {
                result.insert(state.range.start, '&');
            }
        }
    }
    result
}
