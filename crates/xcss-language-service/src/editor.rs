use std::collections::BTreeSet;

use xcss_source::{FileId, Location, Position, TextRange};
use xcss_syntax::{NodeKind, TokenKind, ast::decode_identifier};
use xcss_typescript::{EditorIndex, NavigationTarget};

use super::{
    EditorLocation, Range, ReferenceRole, SemanticToken, ServiceSnapshot, SymbolKind, TOKEN_TYPES,
};

pub use xcss_typescript::Symbol as ExportedSymbol;

pub struct Completion {
    pub label: String,
    pub kind: &'static str,
    pub range: Range,
    pub new_text: String,
}

pub struct DefinitionDetails {
    pub origin: Range,
    pub targets: Vec<EditorLocation>,
}

pub struct RenameEdit {
    pub location: EditorLocation,
    pub new_text: String,
}

impl ServiceSnapshot {
    /// Rename a constant across XCSS bindings and its camel-cased TS properties.
    pub fn rename_constant(
        &self,
        file: &FileId,
        position: Position,
        new_name: &str,
    ) -> Option<Vec<RenameEdit>> {
        let name = new_name.strip_prefix('$').unwrap_or(new_name);
        if name.is_empty()
            || !name
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
            || name.starts_with(|c: char| c.is_ascii_digit())
        {
            return None;
        }
        let name = format!("${name}");
        let offset = self.offset(file, position)?;
        let exported = self.exported_symbols_at(file, offset);
        let symbol = if let Some(ExportedSymbol::Constant(module, key)) = exported.first() {
            self.0
                .symbol(*self.0.module_interface(module)?.constants.get(key)?)?
        } else {
            self.0
                .symbol_at(file, offset)
                .filter(|s| s.kind == SymbolKind::Constant)?
        };
        if self.0.symbols().iter().any(|s| {
            s.id != symbol.id
                && s.location.file == symbol.location.file
                && s.name == name
                && matches!(s.kind, SymbolKind::Constant | SymbolKind::Parameter)
        }) {
            return None;
        }
        let key = xcss_analysis::constant_key(&name);
        if key.is_empty() || !key.starts_with(|c: char| c.is_alphabetic() || c == '_') {
            return None;
        }
        if self
            .0
            .module_interface(&symbol.location.file)?
            .constants
            .iter()
            .any(|(k, id)| k == &key && *id != symbol.id)
        {
            return None;
        }
        let mut edits = Vec::new();
        let mut locations = vec![symbol.location.clone()];
        locations.extend(self.0.references_to(symbol.id).map(|r| r.location.clone()));
        locations.sort_by_key(|l| (l.file.clone(), l.range.start, l.range.end));
        locations.dedup();
        for location in locations {
            let parse = self.0.syntax(&location.file)?;
            let old = parse.slice(location.range);
            let text = if let Some((namespace, _)) = old.split_once(".$") {
                format!("{namespace}.{name}")
            } else {
                name.clone()
            };
            edits.push(RenameEdit {
                location: self.location(&location)?,
                new_text: text,
            });
        }
        let old_key = self
            .0
            .module_interface(&symbol.location.file)?
            .constants
            .iter()
            .find(|(_, id)| **id == symbol.id)
            .map(|(key, _)| key);
        if let Some(old_key) = old_key {
            let identity = ExportedSymbol::Constant(symbol.location.file.clone(), old_key.clone());
            for occurrence in &self.editor_index().occurrences {
                if occurrence.symbols.contains(&identity) {
                    let text = if let Some(binding) = &occurrence.local_binding {
                        format!("{key}: {binding}")
                    } else {
                        key.clone()
                    };
                    edits.push(RenameEdit {
                        location: self.location(&occurrence.location)?,
                        new_text: text,
                    });
                }
            }
        }
        Some(edits)
    }

    pub fn definition_details(
        &self,
        file: &FileId,
        position: Position,
    ) -> Option<DefinitionDetails> {
        let offset = self.offset(file, position)?;
        if self.0.syntax(file).is_some() {
            let targets = self.definition(file, position);
            let origin = self
                .hover(file, position)
                .map(|hover| hover.range)
                .unwrap_or(Range {
                    start: position,
                    end: position,
                });
            return (!targets.is_empty()).then_some(DefinitionDetails { origin, targets });
        }
        if let Some(targets) = self.state_definitions(file, offset) {
            let (_, _, location, _) = self.state_at(file, offset)?;
            return Some(DefinitionDetails {
                origin: self.location(&location)?.range,
                targets,
            });
        }
        let index = self.editor_index();
        let mut candidates = index
            .navigation
            .get(file)
            .into_iter()
            .flatten()
            .filter(|item| item.range.contains(offset))
            .map(|item| (item.range, self.navigation_targets(&item.target)))
            .chain(
                index
                    .occurrences
                    .iter()
                    .filter(|item| {
                        item.location.file == *file && item.location.range.contains(offset)
                    })
                    .map(|item| {
                        (
                            item.location.range,
                            self.exported_definitions(&item.symbols),
                        )
                    }),
            );
        let (range, targets) = candidates
            .by_ref()
            .min_by_key(|(range, _)| range.end - range.start)?;
        let origin = self
            .location(&Location {
                file: file.clone(),
                range,
            })?
            .range;
        (!targets.is_empty()).then_some(DefinitionDetails { origin, targets })
    }

    fn navigation_targets(&self, target: &NavigationTarget) -> Vec<EditorLocation> {
        let (file, kind, keyword) = match target {
            NavigationTarget::Constants(file) => {
                return self
                    .0
                    .module_interface(file)
                    .into_iter()
                    .flat_map(|i| i.constants.values())
                    .filter_map(|id| self.0.symbol(*id))
                    .filter_map(|s| self.location(&s.location))
                    .collect();
            }
            NavigationTarget::Module(file) => {
                return self
                    .location(&Location {
                        file: file.clone(),
                        range: TextRange::default(),
                    })
                    .into_iter()
                    .collect();
            }
            NavigationTarget::Variable(file, key) => {
                return self
                    .0
                    .module_interface(file)
                    .and_then(|interface| interface.variables.get(key))
                    .into_iter()
                    .flat_map(|variable| {
                        if variable.declarations.is_empty() {
                            std::slice::from_ref(&variable.location)
                        } else {
                            variable.declarations.as_slice()
                        }
                    })
                    .filter_map(|location| self.location(location))
                    .collect();
            }
            NavigationTarget::Vars(file) => {
                return self
                    .0
                    .module_interface(file)
                    .into_iter()
                    .flat_map(|i| i.variables.values())
                    .flat_map(|v| {
                        if v.declarations.is_empty() {
                            std::slice::from_ref(&v.location)
                        } else {
                            v.declarations.as_slice()
                        }
                    })
                    .filter_map(|l| self.location(l))
                    .collect();
            }
            NavigationTarget::Variants(file) => (file, NodeKind::Variants, "@variants"),
        };
        self.0
            .syntax(file)
            .into_iter()
            .flat_map(|parse| &parse.tree.children)
            .filter(|node| node.kind == kind)
            .filter_map(|node| {
                self.location(&Location {
                    file: file.clone(),
                    range: TextRange::new(node.header.start, node.header.start + keyword.len()),
                })
            })
            .collect()
    }

    pub(super) fn typescript_tokens(&self, file: &FileId) -> Vec<SemanticToken> {
        if !self.1.files.contains_key(file) {
            return Vec::new();
        }
        let index = self.editor_index();
        let members = index
            .occurrences
            .iter()
            .filter(|item| {
                item.location.file == *file
                    && matches!(
                        item.symbols.first(),
                        Some(ExportedSymbol::Class(..) | ExportedSymbol::Constant(..))
                    )
            })
            .map(|item| {
                (
                    item.location.range,
                    if matches!(item.symbols.first(), Some(ExportedSymbol::Constant(..))) {
                        "variable"
                    } else {
                        "xcssClassMember"
                    },
                )
            });
        let extras = index
            .navigation
            .get(file)
            .into_iter()
            .flatten()
            .filter_map(|item| Some((item.range, item.token?)));
        let mut tokens: Vec<_> = members
            .chain(extras)
            .filter_map(|(range, kind)| {
                let range = self
                    .location(&Location {
                        file: file.clone(),
                        range,
                    })?
                    .range;
                if range.start.line != range.end.line
                    || range.start.character >= range.end.character
                {
                    return None;
                }
                Some(SemanticToken {
                    line: range.start.line,
                    character: range.start.character,
                    length: range.end.character - range.start.character,
                    token_type: TOKEN_TYPES.iter().position(|&token| token == kind)?,
                    declaration: kind == "xcssImport",
                })
            })
            .collect();
        tokens.sort_by_key(|token| (token.line, token.character, token.length, token.token_type));
        tokens.dedup();
        tokens
    }
    pub(super) fn editor_index(&self) -> &EditorIndex {
        self.3.get_or_init(|| {
            let Some(config) = &self.1.config else {
                return EditorIndex::default();
            };
            xcss_typescript::editor_index(
                &xcss_typescript::Project {
                    config: config.clone(),
                    files: self.1.files.clone(),
                },
                &self.0,
            )
            .unwrap_or_default()
        })
    }

    pub fn symbols_at(&self, file: &FileId, position: Position) -> Vec<ExportedSymbol> {
        self.offset(file, position)
            .map_or_else(Vec::new, |offset| self.exported_symbols_at(file, offset))
    }

    pub(super) fn exported_symbols_at(&self, file: &FileId, offset: usize) -> Vec<ExportedSymbol> {
        if self.0.syntax(file).is_none() {
            return self
                .editor_index()
                .occurrences
                .iter()
                .find(|occurrence| {
                    occurrence.location.file == *file && occurrence.location.range.contains(offset)
                })
                .map_or_else(Vec::new, |occurrence| occurrence.symbols.clone());
        }
        if let Some(interface) = self.0.module_interface(file) {
            for (group, locations) in &interface.variant_locations {
                if locations.group.file == *file && locations.group.range.contains(offset) {
                    return vec![ExportedSymbol::Group(file.clone(), group.clone())];
                }
                for (name, member) in &locations.members {
                    if member.file == *file && member.range.contains(offset) {
                        return vec![ExportedSymbol::Member(
                            file.clone(),
                            group.clone(),
                            name.clone(),
                        )];
                    }
                }
            }
        }
        if let Some(symbol) = self
            .0
            .symbol_at(file, offset)
            .filter(|s| s.kind == SymbolKind::Constant)
            && let Some((key, _)) = self
                .0
                .module_interface(&symbol.location.file)
                .and_then(|i| i.constants.iter().find(|(_, id)| **id == symbol.id))
        {
            return vec![ExportedSymbol::Constant(
                symbol.location.file.clone(),
                key.clone(),
            )];
        }
        let Some(class) = self
            .0
            .symbol_at(file, offset)
            .filter(|symbol| symbol.kind == SymbolKind::Class && !symbol.global)
        else {
            return Vec::new();
        };
        self.0
            .files()
            .filter_map(|module| {
                let locations = self
                    .0
                    .module_interface(module)?
                    .class_locations
                    .get(&class.name)?;
                locations
                    .iter()
                    .any(|location| {
                        self.0
                            .symbol_at(&location.file, location.range.start)
                            .is_some_and(|origin| origin.id == class.id)
                    })
                    .then(|| ExportedSymbol::Class(module.clone(), class.name.clone()))
            })
            .collect()
    }

    fn declarations<'a>(&'a self, symbol: &ExportedSymbol) -> &'a [Location] {
        match symbol {
            ExportedSymbol::Constant(file, key) => self
                .0
                .module_interface(file)
                .and_then(|i| i.constants.get(key))
                .and_then(|id| self.0.symbol(*id))
                .map_or(&[], |s| std::slice::from_ref(&s.location)),
            ExportedSymbol::Class(file, name) => self
                .0
                .module_interface(file)
                .and_then(|interface| interface.class_locations.get(name))
                .map_or(&[], Vec::as_slice),
            ExportedSymbol::Group(file, name) => self
                .0
                .module_interface(file)
                .and_then(|interface| interface.variant_locations.get(name))
                .map_or(&[], |variant| std::slice::from_ref(&variant.group)),
            ExportedSymbol::Member(file, group, name) => self
                .0
                .module_interface(file)
                .and_then(|interface| interface.variant_locations.get(group))
                .and_then(|variant| variant.members.get(name))
                .map_or(&[], std::slice::from_ref),
        }
    }

    pub(super) fn exported_definitions(&self, symbols: &[ExportedSymbol]) -> Vec<EditorLocation> {
        self.editor_locations(symbols.iter().flat_map(|symbol| self.declarations(symbol)))
    }

    /// References by exported identity allow hosts to query multiple TS project snapshots.
    pub fn exported_references(
        &self,
        symbols: &[ExportedSymbol],
        include_declaration: bool,
    ) -> Vec<EditorLocation> {
        if symbols.is_empty() {
            return Vec::new();
        }
        let mut locations = Vec::new();
        for symbol in symbols {
            if let ExportedSymbol::Constant(file, key) = symbol
                && let Some(id) = self
                    .0
                    .module_interface(file)
                    .and_then(|i| i.constants.get(key))
            {
                locations.extend(
                    self.0
                        .references_to(*id)
                        .filter(|r| r.role != ReferenceRole::Declaration)
                        .map(|r| &r.location),
                );
            }
            let declarations = self.declarations(symbol);
            if include_declaration {
                locations.extend(declarations);
            }
            if let ExportedSymbol::Class(file, name) = symbol
                && let Some(interface) = self.0.module_interface(file)
            {
                locations.extend(
                    interface
                        .variant_locations
                        .values()
                        .filter_map(|variant| variant.members.get(name)),
                );
                let origins: BTreeSet<_> = declarations
                    .iter()
                    .filter_map(|location| {
                        self.0
                            .symbol_at(&location.file, location.range.start)
                            .map(|class| class.id)
                    })
                    .collect();
                for origin in origins {
                    locations.extend(
                        self.0
                            .references_to(origin)
                            .filter(|reference| {
                                include_declaration || reference.role != ReferenceRole::Declaration
                            })
                            .map(|reference| &reference.location),
                    );
                }
            }
        }
        locations.extend(
            self.editor_index()
                .occurrences
                .iter()
                .filter(|occurrence| {
                    occurrence
                        .symbols
                        .iter()
                        .any(|symbol| symbols.contains(symbol))
                })
                .map(|occurrence| &occurrence.location),
        );
        self.editor_locations(locations)
    }

    fn editor_locations<'a>(
        &self,
        locations: impl IntoIterator<Item = &'a Location>,
    ) -> Vec<EditorLocation> {
        let mut locations: Vec<_> = locations
            .into_iter()
            .filter_map(|location| self.location(location))
            .collect();
        locations.sort_by(|a, b| {
            (
                &a.file,
                a.range.start.line,
                a.range.start.character,
                a.range.end.line,
                a.range.end.character,
            )
                .cmp(&(
                    &b.file,
                    b.range.start.line,
                    b.range.start.character,
                    b.range.end.line,
                    b.range.end.character,
                ))
        });
        locations.dedup();
        locations
    }

    /// Complete context-specific candidates. Callable lists deliberately ignore the
    /// typed name: clients can fuzzy-filter a complete list without per-key queries.
    pub fn completion(&self, file: &FileId, position: Position) -> Vec<Completion> {
        let Some(offset) = self.offset(file, position) else {
            return Vec::new();
        };
        if let Some(items) = self.state_completion(file, offset) {
            return items;
        }
        let items = if self.0.syntax(file).is_some() {
            self.stylesheet_completion(file, offset).unwrap_or_default()
        } else {
            self.editor_index().completion(&self.0, file, offset)
        };
        items
            .into_iter()
            .filter_map(|item| {
                let range = self
                    .location(&Location {
                        file: file.clone(),
                        range: item.range,
                    })?
                    .range;
                Some(Completion {
                    label: item.label,
                    kind: item.kind,
                    range,
                    new_text: item.new_text,
                })
            })
            .collect()
    }

    fn stylesheet_completion(
        &self,
        file: &FileId,
        offset: usize,
    ) -> Option<Vec<xcss_typescript::Completion>> {
        let parse = self.0.syntax(file)?;
        match value_completion(parse, offset) {
            Some(ValueCompletion::Lexical(range)) => {
                let expected = self.0.expected_property_type(file, range);
                let namespace = parse.slice(range).split_once(".$").map(|(ns, _)| ns);
                return Some(
                    self.0
                        .visible_lexical_symbols(file, range)
                        .into_iter()
                        .filter_map(|(name, id)| {
                            if namespace.is_some_and(|ns| !name.starts_with(&format!("{ns}.$")))
                                || namespace.is_none() && name.contains(".$")
                            {
                                return None;
                            }
                            let symbol = self.0.symbol(id)?;
                            if symbol.kind == SymbolKind::Constant
                                && !expected.accepts(&symbol.value_type)
                            {
                                return None;
                            }
                            Some(xcss_typescript::Completion {
                                new_text: if let Some((ns, member)) = name.split_once(".$") {
                                    format!("{}.${}", css_identifier(ns), css_identifier(member))
                                } else {
                                    format!("${}", css_identifier(name.strip_prefix('$')?))
                                },
                                label: name,
                                kind: if symbol.kind == SymbolKind::Constant {
                                    "constant"
                                } else {
                                    "parameter"
                                },
                                range,
                            })
                        })
                        .collect(),
                );
            }
            Some(ValueCompletion::Variable(range)) => {
                let expected = self.0.expected_property_type(file, range);
                return Some(
                    self.0
                        .visible_variables_with_types(file, range)
                        .into_iter()
                        .filter(|(_, ty)| expected.accepts(ty))
                        .map(|(name, _)| xcss_typescript::Completion {
                            new_text: css_identifier(&name),
                            label: name,
                            kind: "variable",
                            range,
                        })
                        .collect(),
                );
            }
            None => {}
        }
        if let Some(start) = parse.source.text().get(..offset)?.rfind("@:") {
            let prefix = &parse.source.text()[start + 2..offset];
            let opaque = parse.tokens.iter().any(|t| {
                matches!(
                    t.kind,
                    TokenKind::String | TokenKind::Comment | TokenKind::Raw
                ) && t.range.contains(start)
            });
            let in_value = parse.tree.descendants().flat_map(|n| parse.values(n)).any(|v| v.range.start <= start && offset <= v.range.end && !v.descendants().iter().any(|v| matches!(&v.kind, xcss_syntax::ast::ValueKind::Function { name, .. } if name.eq_ignore_ascii_case("url")) && v.range.contains(start)));
            let statement = parse.tree.descendants().any(|n| {
                n.kind == NodeKind::Call && n.header.start == start && offset <= n.header.end
            });
            if !opaque
                && (in_value || statement)
                && prefix
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
            {
                let end = offset
                    + parse.source.text()[offset..]
                        .chars()
                        .take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
                        .map(char::len_utf8)
                        .sum::<usize>();
                return Some(
                    self.0
                        .visible_callables(file)
                        .into_iter()
                        .filter_map(|(name, id)| {
                            let symbol = self.0.symbol(id)?;
                            if (symbol.kind == SymbolKind::Function) != in_value {
                                return None;
                            }
                            Some(xcss_typescript::Completion {
                                label: name.clone(),
                                kind: match symbol.kind {
                                    SymbolKind::Function => "function",
                                    SymbolKind::Util => "util",
                                    _ => "injection",
                                },
                                range: TextRange::new(start + 2, end),
                                new_text: name,
                            })
                        })
                        .collect(),
                );
            }
        }
        let node = parse
            .tree
            .descendants()
            .filter(|node| {
                node.header.start <= offset
                    && offset <= node.header.end
                    && node.kind == NodeKind::Variants
            })
            .min_by_key(|node| node.header.end - node.header.start)?;
        if parse
            .tokens
            .iter()
            .any(|token| token.kind == TokenKind::Comment && token.range.contains(offset))
        {
            return None;
        }
        let tokens: Vec<_> = parse
            .tokens
            .iter()
            .filter(|token| {
                token.range.start >= node.header.start
                    && token.range.end <= node.header.end
                    && !matches!(token.kind, TokenKind::Whitespace | TokenKind::Comment)
            })
            .collect();
        let text = |index: usize| tokens.get(index).map(|token| parse.slice(token.range));
        if !parse
            .tree
            .children
            .iter()
            .any(|child| std::ptr::eq(child, node))
            || text(3) != Some(":")
        {
            return None;
        }
        let start = 4;
        let end = tokens.len();
        let left = tokens.get(start - 1)?.range.end;
        let right = tokens
            .get(end)
            .map_or(node.header.end, |token| token.range.start);
        if offset < left || offset > right {
            return None;
        }
        let names = &tokens[start..end];
        let current = names.iter().position(|token| {
            token.kind == TokenKind::Word
                && token.range.start <= offset
                && offset <= token.range.end
        });
        let range = current.map_or(TextRange::new(offset, offset), |i| names[i].range);
        let previous = names
            .iter()
            .rev()
            .find(|token| token.range.end <= range.start);
        let previous_text = previous.map(|token| parse.slice(token.range));
        let has_dot = previous_text == Some(".")
            && previous.is_some_and(|token| token.range.end == range.start);
        if !has_dot && !matches!(previous_text, None | Some(",")) {
            return None;
        }
        let used: BTreeSet<_> = names
            .iter()
            .enumerate()
            .filter(|(i, token)| Some(*i) != current && token.kind == TokenKind::Word)
            .map(|(_, token)| decode_identifier(parse.slice(token.range)))
            .collect();
        let interface = self.0.module_interface(file)?;
        Some(
            interface
                .classes
                .iter()
                .filter(|name| !used.contains(*name))
                .map(|name| xcss_typescript::Completion {
                    label: name.clone(),
                    kind: "class",
                    range,
                    new_text: format!(
                        "{}{}",
                        if !has_dot { "." } else { "" },
                        css_identifier(name)
                    ),
                })
                .collect(),
        )
    }
}

enum ValueCompletion {
    Variable(TextRange),
    Lexical(TextRange),
}

/// Inspect tokens inside a parsed value root so partial references and unfinished
/// var() calls work without treating declarations or selectors as values.
fn value_completion(parse: &xcss_syntax::ParseResult, offset: usize) -> Option<ValueCompletion> {
    use xcss_syntax::ast::ValueKind;

    if parse.tokens.iter().any(|token| {
        matches!(
            token.kind,
            TokenKind::String | TokenKind::Comment | TokenKind::Raw
        ) && token.range.start <= offset
            && offset < token.range.end
    }) {
        return None;
    }
    for value in parse.tree.descendants().flat_map(|node| parse.values(node)) {
        if offset < value.range.start || offset > value.range.end {
            continue;
        }
        if value.descendants().iter().any(|part| {
            matches!(&part.kind, ValueKind::Annotation { value, .. }
                if value.range.end < offset && offset <= part.range.end)
                || matches!(&part.kind, ValueKind::Call { name_range, .. }
                    if name_range.start <= offset && offset <= name_range.end)
        }) {
            continue;
        }
        let tokens: Vec<_> = parse
            .tokens
            .iter()
            .filter(|token| {
                value.range.start <= token.range.start
                    && token.range.end <= value.range.end
                    && !matches!(token.kind, TokenKind::Whitespace | TokenKind::Comment)
            })
            .collect();
        let current = tokens.iter().find(|token| {
            token.kind == TokenKind::Word
                && token.range.start <= offset
                && offset <= token.range.end
        });
        let lexical = tokens.iter().enumerate().find_map(|(index, token)| {
            if parse.slice(token.range) != "$" || offset < token.range.end {
                return None;
            }
            if index
                .checked_sub(1)
                .and_then(|prior| tokens.get(prior))
                .is_some_and(|prior| {
                    prior.range.end == token.range.start
                        && (prior.kind == TokenKind::Word || parse.slice(prior.range) == "$")
                })
            {
                return None;
            }
            let end = tokens
                .get(index + 1)
                .filter(|next| next.kind == TokenKind::Word && next.range.start == token.range.end)
                .map_or(token.range.end, |next| next.range.end);
            let start = if index >= 2
                && parse.slice(tokens[index - 1].range) == "."
                && tokens[index - 2].kind == TokenKind::Word
            {
                tokens[index - 2].range.start
            } else {
                token.range.start
            };
            (offset <= end).then_some(TextRange::new(start, end))
        });
        let range = lexical
            .unwrap_or_else(|| current.map_or(TextRange::new(offset, offset), |token| token.range));
        if tokens
            .iter()
            .find(|token| token.range.start >= range.end)
            .is_some_and(|token| parse.slice(token.range) == ":")
        {
            continue;
        }
        // (function name, argument index, tokens already in this argument)
        let mut stack: Vec<(String, usize, usize)> = Vec::new();
        let mut previous: Option<&xcss_syntax::Token> = None;
        for &token in tokens
            .iter()
            .take_while(|token| token.range.start < range.start)
        {
            match parse.slice(token.range) {
                "(" | "[" => {
                    let name = previous
                        .filter(|prior| {
                            prior.kind == TokenKind::Word && prior.range.end == token.range.start
                        })
                        .map_or_else(String::new, |prior| {
                            decode_identifier(parse.slice(prior.range))
                        });
                    if let Some(frame) = stack.last_mut() {
                        frame.2 += 1;
                    }
                    stack.push((name, 0, 0));
                }
                ")" | "]" => {
                    stack.pop();
                }
                "," => {
                    if let Some(frame) = stack.last_mut() {
                        frame.1 += 1;
                        frame.2 = 0;
                    }
                }
                _ => {
                    if let Some(frame) = stack.last_mut() {
                        frame.2 += 1;
                    }
                }
            }
            previous = Some(token);
        }
        if stack.iter().any(|frame| {
            frame.0.eq_ignore_ascii_case("url") || frame.0.eq_ignore_ascii_case("selector")
        }) {
            continue;
        }
        if lexical.is_some() {
            return Some(ValueCompletion::Lexical(range));
        }
        let bare = current.is_some_and(|token| {
            parse.slice(token.range).starts_with("--") && offset >= token.range.start + 2
        });
        let first_var_argument = stack.last().is_some_and(|frame| {
            frame.0.eq_ignore_ascii_case("var") && frame.1 == 0 && frame.2 == 0
        });
        let empty_slot = current.is_some()
            || tokens
                .iter()
                .find(|token| token.range.start >= offset)
                .is_none_or(|token| matches!(parse.slice(token.range), "," | ")"));
        if bare || first_var_argument && empty_slot {
            return Some(ValueCompletion::Variable(range));
        }
    }
    None
}

fn css_identifier(name: &str) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for (index, character) in name.chars().enumerate() {
        if character.is_ascii_alphabetic()
            || character == '_'
            || !character.is_ascii()
            || character == '-' && name.len() > 1
            || character.is_ascii_digit() && index > usize::from(name.starts_with('-'))
        {
            out.push(character);
        } else {
            write!(&mut out, "\\{:x} ", character as u32).unwrap();
        }
    }
    out
}
