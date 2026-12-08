//! Protocol-independent editor queries. No filesystem, generation, or editor SDK dependencies.
use xcss_analysis::{AnalysisHost, AnalysisSnapshot, ReferenceRole, SymbolKind, ValueType};
use xcss_source::{Diagnostic, FileId, Location, Position, TextRange};
use xcss_syntax::{NodeKind, TokenKind};

pub use xcss_analysis::UpdateError;
pub const API_VERSION: u32 = 10;
use std::{
    collections::BTreeMap,
    sync::{Arc, OnceLock},
};
pub use xcss_source::{NamingConvention, NamingConventions};

#[derive(Clone, Default)]
struct TypescriptState {
    generation: u64,
    config: Option<String>,
    files: BTreeMap<FileId, Arc<xcss_source::SourceFile>>,
    revisions: BTreeMap<FileId, u64>,
}
mod selectors;
mod states;
pub use selectors::{Selector, SelectorPart, Selectors};
pub use xcss_syntax::Specificity;
pub use xcss_typescript::{Project as TypeScriptProject, class_usage, resolve_variants};
mod css;
mod warnings;
pub use warnings::Warning;
mod suppression;
pub use suppression::Suppression;
mod diagnostic_catalog;
mod diagnostics;
pub use diagnostics::DiagnosticPart;
pub use xcss_source::DiagnosticType;
mod hover;
pub use hover::{Hover, HoverParameter, HoverSignature, HoverSymbolKind, HoverType, HoverVariable};
mod editor;
pub use editor::{Completion, DefinitionDetails, ExportedSymbol, RenameEdit};
mod values;
pub use css::{CssDeclaration, CssDeclarations, CssValuePart};
pub use values::{CssFunction, CssValue, CssValues};
/// Stable order shared by adapters; append new entries rather than reordering.
pub const TOKEN_TYPES: &[&str] = &[
    "function",
    "parameter",
    "variable",
    "namespace",
    "type",
    "class",
    "enumMember",
    "property",
    "selectorId",
    "selectorTag",
    "selectorAttribute",
    "pseudoClass",
    "pseudoElement",
    "selectorUniversal",
    "selectorNesting",
    "selectorCombinator",
    "selectorNamespace",
    "cssFunction",
    "cssKeyword",
    "cssColor",
    "xcssClassMember",
    "xcssProvidedVariable",
    "xcssImport",
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Range {
    pub start: Position,
    pub end: Position,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EditorLocation {
    pub file: FileId,
    pub range: Range,
}
#[derive(Clone, Debug)]
pub struct EditorDiagnostic {
    pub code: &'static str,
    pub severity: xcss_source::Severity,
    pub message_parts: Vec<DiagnosticPart>,
    pub label: &'static str,
    pub legacy_code: Option<&'static str>,
    pub location: EditorLocation,
    pub related: Vec<EditorLocation>,
}
/// Diagnostics for text-based hosts, rendered from the same source parts.
#[derive(Clone, Debug)]
pub struct PlainDiagnostic {
    pub diagnostic: Diagnostic,
    pub label: &'static str,
    pub legacy_code: Option<&'static str>,
    pub location: EditorLocation,
    pub related: Vec<EditorLocation>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SemanticToken {
    pub line: usize,
    pub character: usize,
    pub length: usize,
    pub token_type: usize,
    pub declaration: bool,
}
#[derive(Default)]
pub struct LanguageService {
    host: AnalysisHost,
    typescript: TypescriptState,
    cached: Option<ServiceSnapshot>,
}
impl LanguageService {
    /// Enable TS checking using a project-relative tsconfig path; None disables it.
    pub fn set_typescript_project(&mut self, config: Option<String>) {
        self.typescript.config = config;
        self.typescript.generation += 1;
    }
    /// Supply TS sources, configs, package metadata, and dependency declarations.
    pub fn set_typescript_file(
        &mut self,
        file: FileId,
        revision: u64,
        text: String,
    ) -> Result<(), UpdateError> {
        if file.0.is_empty()
            || file.0.starts_with('/')
            || file.0.contains('\\')
            || file.0.split('/').any(|part| part == "..")
        {
            return Err(UpdateError::InvalidModuleId);
        }
        if self
            .typescript
            .revisions
            .get(&file)
            .is_some_and(|&old| revision <= old)
        {
            return Err(UpdateError::StaleRevision);
        }
        self.typescript.revisions.insert(file.clone(), revision);
        self.typescript.files.insert(
            file.clone(),
            Arc::new(xcss_source::SourceFile::new(file, revision, text)),
        );
        self.typescript.generation += 1;
        Ok(())
    }
    pub fn remove_typescript_file(
        &mut self,
        file: &FileId,
        revision: u64,
    ) -> Result<(), UpdateError> {
        if self
            .typescript
            .revisions
            .get(file)
            .is_some_and(|&old| revision <= old)
        {
            return Err(UpdateError::StaleRevision);
        }
        self.typescript.revisions.insert(file.clone(), revision);
        self.typescript.files.remove(file);
        self.typescript.generation += 1;
        Ok(())
    }
    pub fn new() -> Self {
        Self::default()
    }
    pub fn set_file(
        &mut self,
        file: FileId,
        revision: u64,
        text: String,
    ) -> Result<(), UpdateError> {
        self.host.set_file(file, revision, text)
    }
    pub fn remove_file(&mut self, file: &FileId, revision: u64) -> Result<(), UpdateError> {
        self.host.remove_file(file, revision)
    }
    pub fn set_resolution(&mut self, file: FileId, specifier: String, target: Option<FileId>) {
        self.host.set_resolution(file, specifier, target);
    }
    pub fn set_naming_conventions(&mut self, conventions: NamingConventions) {
        self.host.set_naming_conventions(conventions);
    }
    pub fn set_suffix_length(&mut self, length: usize) -> Result<(), String> {
        self.host.set_suffix_length(length)
    }
    pub fn snapshot(&mut self) -> ServiceSnapshot {
        let analysis = self.host.snapshot();
        let revision = analysis.revision() + self.typescript.generation;
        if let Some(cached) = &self.cached
            && cached.revision() == revision
        {
            return cached.clone();
        }
        let resolutions = xcss_typescript::resolve_variants(
            &TypeScriptProject {
                config: self.typescript.config.clone().unwrap_or_default(),
                files: self.typescript.files.clone(),
            },
            &analysis,
        );
        self.host.set_variant_resolutions(resolutions);
        let analysis = self.host.snapshot();
        let snapshot = ServiceSnapshot(
            analysis,
            Arc::new(self.typescript.clone()),
            Arc::new(OnceLock::new()),
            Arc::new(OnceLock::new()),
            Arc::new(OnceLock::new()),
        );
        self.cached = Some(snapshot.clone());
        snapshot
    }
}
#[derive(Clone)]
pub struct ServiceSnapshot(
    AnalysisSnapshot,
    Arc<TypescriptState>,
    Arc<OnceLock<Result<Vec<Diagnostic>, String>>>,
    Arc<OnceLock<xcss_typescript::EditorIndex>>,
    Arc<OnceLock<Result<xcss_typescript::ClassUsagePlan, String>>>,
);

pub fn typescript_warning(reason: &str) -> String {
    let reason = reason.lines().map(str::trim).collect::<Vec<_>>().join(" ");
    format!("Couldn't analyze XCSS TypeScript integration: {reason}")
}

impl ServiceSnapshot {
    pub fn revision(&self) -> u64 {
        self.0.revision() + self.1.generation
    }
    fn location(&self, location: &Location) -> Option<EditorLocation> {
        let source = self
            .0
            .syntax(&location.file)
            .map(|p| p.source.as_ref())
            .or_else(|| self.1.files.get(&location.file).map(Arc::as_ref))?;
        Some(EditorLocation {
            file: location.file.clone(),
            range: Range {
                start: source.byte_to_utf16(location.range.start)?,
                end: source.byte_to_utf16(location.range.end)?,
            },
        })
    }
    fn offset(&self, file: &FileId, position: Position) -> Option<usize> {
        self.0
            .syntax(file)
            .map(|p| p.source.as_ref())
            .or_else(|| self.1.files.get(file).map(Arc::as_ref))?
            .utf16_to_byte(position)
    }

    fn typescript_check(&self) -> &Result<Vec<Diagnostic>, String> {
        self.2.get_or_init(|| {
            let Some(config) = &self.1.config else {
                return Ok(Vec::new());
            };
            xcss_typescript::check(
                &xcss_typescript::Project {
                    config: config.clone(),
                    files: self.1.files.clone(),
                },
                &self.0,
            )
        })
    }

    pub fn typescript_project_warning(&self) -> Option<String> {
        self.typescript_check()
            .as_ref()
            .err()
            .map(|reason| typescript_warning(reason))
    }

    pub fn diagnostics(&self, file: &FileId) -> Vec<EditorDiagnostic> {
        self.plain_diagnostics(file)
            .into_iter()
            .map(|d| EditorDiagnostic {
                code: d.diagnostic.code,
                severity: d.diagnostic.severity,
                message_parts: d
                    .diagnostic
                    .message
                    .parts
                    .into_iter()
                    .map(Into::into)
                    .collect(),
                label: d.label,
                legacy_code: d.legacy_code,
                location: d.location,
                related: d.related,
            })
            .collect()
    }
    pub fn plain_diagnostics(&self, file: &FileId) -> Vec<PlainDiagnostic> {
        let suppressions = self.suppressions(file);
        let typescript = if self.1.config.is_some() {
            self.typescript_check().as_deref().unwrap_or_default()
        } else {
            &[]
        };
        let availability = if self.1.config.is_none() || self.typescript_check().is_err() {
            self.0.variable_diagnostics(&Default::default())
        } else {
            vec![]
        };
        self.0
            .diagnostics()
            .iter()
            .chain(typescript)
            .chain(&availability)
            .filter(|d| &d.location.file == file)
            .filter_map(|d| {
                let (code, label, legacy_code) = diagnostic_catalog::metadata(d.code);
                let location = self.location(&d.location)?;
                if suppression::suppresses(&suppressions, location.range.start.line, code) {
                    return None;
                }
                let mut diagnostic = d.clone();
                diagnostic.code = code;
                Some(PlainDiagnostic {
                    diagnostic,
                    label,
                    legacy_code,
                    location,
                    related: d.related.iter().filter_map(|l| self.location(l)).collect(),
                })
            })
            .collect()
    }
    pub fn definition(&self, file: &FileId, position: Position) -> Vec<EditorLocation> {
        if let Some(offset) = self.offset(file, position)
            && let Some(targets) = self.state_definitions(file, offset)
        {
            return targets;
        }
        if self.0.syntax(file).is_none() {
            return self
                .definition_details(file, position)
                .map_or_else(Vec::new, |details| details.targets);
        }
        let Some(offset) = self.offset(file, position) else {
            return vec![];
        };
        for request in self
            .0
            .variant_requests()
            .iter()
            .filter(|r| r.location.file == *file && r.location.range.contains(offset))
        {
            if let Some(definition) = self
                .0
                .variant_resolution(request)
                .and_then(|r| r.definition.as_ref())
            {
                return self.location(definition).into_iter().collect();
            }
        }
        if let Some((variable, _)) = self.0.variable_at(file, offset).filter(|(v, _)| !v.scoped) {
            return variable
                .declarations
                .iter()
                .chain(if variable.declarations.is_empty() {
                    std::slice::from_ref(&variable.location)
                } else {
                    &[]
                })
                .filter_map(|l| self.location(l))
                .collect();
        }
        if let Some(symbol) = self.0.symbol_at(file, offset) {
            return self.location(&symbol.location).into_iter().collect();
        }
        let mut symbols = self.exported_symbols_at(file, offset);
        if self.0.syntax(file).is_some() {
            for symbol in &mut symbols {
                if let ExportedSymbol::Member(module, _, member) = symbol {
                    *symbol = ExportedSymbol::Class(module.clone(), member.clone());
                }
            }
        }
        self.exported_definitions(&symbols)
    }
    pub fn references(
        &self,
        file: &FileId,
        position: Position,
        include_declaration: bool,
    ) -> Vec<EditorLocation> {
        let Some(offset) = self.offset(file, position) else {
            return vec![];
        };
        if let Some(locations) = self.state_references(file, offset, include_declaration) {
            return locations;
        }
        if let Some((variable, _)) = self.0.variable_at(file, offset).filter(|(v, _)| !v.scoped) {
            return variable
                .uses
                .iter()
                .chain(if include_declaration {
                    variable.declarations.as_slice()
                } else {
                    &[]
                })
                .filter_map(|l| self.location(l))
                .collect();
        }
        let symbols = self.exported_symbols_at(file, offset);
        if !symbols.is_empty() {
            return self.exported_references(&symbols, include_declaration);
        }
        let Some(symbol) = self.0.symbol_at(file, offset) else {
            return vec![];
        };
        let mut locations: Vec<_> = self
            .0
            .references_to(symbol.id)
            .filter(|r| include_declaration || r.role != ReferenceRole::Declaration)
            .filter_map(|r| self.location(&r.location))
            .collect();
        if include_declaration && let Some(location) = self.location(&symbol.location) {
            locations.push(location);
        }
        locations.sort_by_key(|l| (l.file.clone(), l.range.start.line, l.range.start.character));
        locations.dedup();
        locations
    }
    pub fn semantic_tokens(&self, file: &FileId) -> Vec<SemanticToken> {
        let Some(parse) = self.0.syntax(file) else {
            return self.typescript_tokens(file);
        };
        // Priority resolves broad contextual candidates against resolved identifiers.
        let mut candidates: Vec<(TextRange, usize, bool, u8)> = Vec::new();
        let kind = |kind| match kind {
            SymbolKind::Injection | SymbolKind::Util | SymbolKind::Function => 0,
            SymbolKind::Parameter => 1,
            SymbolKind::Variable | SymbolKind::Constant => 2,
            SymbolKind::Namespace => 3,
            SymbolKind::Class => 5,
            SymbolKind::Keyframe => 6,
        };
        for symbol in self.0.symbols().iter().filter(|s| s.location.file == *file) {
            candidates.push((symbol.location.range, kind(symbol.kind), true, 3));
        }
        for reference in self
            .0
            .references()
            .iter()
            .filter(|r| r.location.file == *file)
        {
            let ty = reference
                .target
                .and_then(|id| self.0.symbol(id))
                .map(|s| kind(s.kind))
                .unwrap_or_else(|| {
                    if parse.tree.descendants().any(|n| {
                        parse
                            .call(n)
                            .is_some_and(|c| c.name_range == reference.location.range)
                    }) {
                        0
                    } else if reference.name.starts_with('$') {
                        1
                    } else {
                        2
                    }
                });
            let mut range = reference.location.range;
            if ty == 0
                && let Some(dot) = parse.slice(range).find('.')
            {
                range.start += dot + 1;
            }
            candidates.push((range, ty, reference.role == ReferenceRole::Declaration, 3));
        }
        for node in parse.tree.descendants() {
            if let Some(variants) = parse.variants(node) {
                candidates.push((variants.name_range, 4, true, 2));
                if let Some(import) = variants.import {
                    candidates.push((import.name_range, 4, false, 2));
                }
            }
            if let Some(declaration) = parse.declaration(node) {
                let ty = if declaration.property.starts_with("--") {
                    2
                } else {
                    7
                };
                candidates.push((declaration.property_range, ty, true, 1));
            }
            if let Some(call) = parse.call(node) {
                let mut range = call.name_range;
                if let Some(dot) = call.name.find('.') {
                    candidates.push((TextRange::new(range.start, range.start + dot), 3, false, 2));
                    range.start += dot + 1;
                }
                candidates.push((range, 0, false, 2));
            }
            let annotation = parse
                .variable(node)
                .and_then(|v| v.annotation)
                .into_iter()
                .chain(parse.constant(node).and_then(|c| c.annotation))
                .chain(parse.function(node).and_then(|f| f.return_annotation))
                .chain(
                    parse
                        .injection(node)
                        .into_iter()
                        .flat_map(|v| v.parameters.into_iter().filter_map(|p| p.annotation)),
                );
            for name in annotation {
                let start = name.as_ptr() as usize - parse.source.text().as_ptr() as usize;
                for token in parse.tokens.iter().filter(|token| {
                    token.kind == xcss_syntax::TokenKind::Word
                        && token.range.start >= start
                        && token.range.end <= start + name.len()
                }) {
                    candidates.push((token.range, 4, false, 2));
                }
            }
        }
        for selector in selectors::raw_selectors(parse) {
            for part in selector.parts {
                let ty = TOKEN_TYPES
                    .iter()
                    .position(|name| *name == part.kind.token_type())
                    .unwrap();
                candidates.push((part.range, ty, false, 4));
            }
        }
        candidates.sort_by_key(|(r, _, _, priority)| {
            (std::cmp::Reverse(*priority), r.end - r.start, r.start)
        });
        let mut accepted: Vec<(TextRange, usize, bool)> = Vec::new();
        for (range, ty, declaration, _) in candidates {
            if range.start >= range.end
                || accepted
                    .iter()
                    .any(|(r, _, _)| range.start < r.end && r.start < range.end)
            {
                continue;
            }
            // Identifier candidates may never recolor comments or string literals.
            if parse.tokens.iter().any(|t| {
                matches!(t.kind, TokenKind::Comment | TokenKind::String)
                    && range.start < t.range.end
                    && t.range.start < range.end
            }) {
                continue;
            }
            accepted.push((range, ty, declaration));
        }
        accepted.sort_by_key(|(r, _, _)| r.start);
        let mut result = Vec::new();
        for (range, token_type, declaration) in accepted {
            let mut start = range.start;
            for line in parse.slice(range).split_inclusive('\n') {
                let content = line.trim_end_matches(['\n', '\r']);
                if !content.is_empty()
                    && let Some(position) = parse.source.byte_to_utf16(start)
                {
                    result.push(SemanticToken {
                        line: position.line,
                        character: position.character,
                        length: content.encode_utf16().count(),
                        token_type,
                        declaration,
                    });
                }
                start += line.len();
            }
        }
        result
    }
}
