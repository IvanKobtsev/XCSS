use std::collections::{BTreeMap, BTreeSet};

use tsrs_ast::{self as ast, Kind, Node, SourceFile, SymbolFlags};
use tsrs_checker::{Checker, ContextFlags};
use tsrs_compiler::{Context, Program};
use tsrs_core::{LanguageVariant, P};
use xcss_analysis::AnalysisSnapshot;
use xcss_source::{FileId, Location, TextRange};

use crate::{
    Project,
    diagnostics::{
        contextual_groups, node_range, project_file, styles_module, stylesheet, variants_module,
    },
    with_program,
};

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Symbol {
    Constant(FileId, String),
    Class(FileId, String),
    Group(FileId, String),
    Member(FileId, String, String),
}

pub struct Occurrence {
    pub location: Location,
    pub symbols: Vec<Symbol>,
    /// Shorthand destructuring keeps this local binding when its exported key changes.
    pub local_binding: Option<String>,
}

pub struct Completion {
    pub label: String,
    pub kind: &'static str,
    pub range: TextRange,
    pub new_text: String,
}

#[derive(Default)]
pub struct EditorIndex {
    pub used_constants: BTreeSet<(FileId, String)>,
    pub occurrences: Vec<Occurrence>,
    pub navigation: BTreeMap<FileId, Vec<Navigation>>,
    sites: BTreeMap<FileId, Vec<Site>>,
}

pub enum NavigationTarget {
    Constants(FileId),
    Module(FileId),
    Vars(FileId),
    Variants(FileId),
    Variable(FileId, String),
}

pub struct Navigation {
    pub range: TextRange,
    pub target: NavigationTarget,
    pub token: Option<&'static str>,
}

struct Site {
    range: TextRange,
    scope: Scope,
    insertion: Insertion,
}

enum Scope {
    Constants(FileId),
    Classes(FileId),
    Variables(FileId),
    Groups(FileId),
    Members(BTreeSet<(FileId, String)>),
}

#[derive(Clone, Copy)]
enum Insertion {
    Identifier,
    ObjectKey,
    EmptyObjectKey,
    Quoted,
    String(char, bool),
}

impl Insertion {
    fn text(self, name: &str) -> Option<String> {
        match self {
            Self::ObjectKey | Self::EmptyObjectKey => Some(
                if tsrs_scanner::is_identifier_text(name, LanguageVariant::Standard) {
                    name.to_owned()
                } else {
                    serde_json::to_string(name).ok()?
                },
            ),
            Self::Identifier => tsrs_scanner::is_identifier_text(name, LanguageVariant::Standard)
                .then(|| name.to_owned()),
            Self::Quoted => serde_json::to_string(name).ok(),
            Self::String(quote, true) => {
                let escaped = name.replace('&', "&amp;").replace('<', "&lt;");
                Some(if quote == '"' {
                    escaped.replace('"', "&quot;")
                } else {
                    escaped.replace('\'', "&apos;")
                })
            }
            Self::String(quote, false) => {
                let quoted = serde_json::to_string(name).ok()?;
                let body = &quoted[1..quoted.len() - 1];
                Some(match quote {
                    '\'' => body.replace('\'', "\\'"),
                    '\u{60}' => body.replace('\u{60}', "\\\u{60}").replace("${", "\\${"),
                    _ => body.to_owned(),
                })
            }
        }
    }
}

impl Scope {
    fn resolve(&self, snapshot: &AnalysisSnapshot, name: &str) -> Vec<Symbol> {
        match self {
            Self::Constants(file)
                if snapshot
                    .module_interface(file)
                    .is_some_and(|i| i.constants.contains_key(name)) =>
            {
                vec![Symbol::Constant(file.clone(), name.into())]
            }
            Self::Classes(file)
                if snapshot
                    .module_interface(file)
                    .is_some_and(|i| i.classes.contains(name)) =>
            {
                vec![Symbol::Class(file.clone(), name.into())]
            }
            Self::Groups(file)
                if snapshot
                    .module_interface(file)
                    .is_some_and(|i| i.variants.contains_key(name)) =>
            {
                vec![Symbol::Group(file.clone(), name.into())]
            }
            Self::Members(groups) => groups
                .iter()
                .filter_map(|(file, group)| {
                    let interface = snapshot.module_interface(file)?;
                    (interface
                        .variants
                        .get(group)?
                        .iter()
                        .any(|member| member == name))
                    .then(|| Symbol::Member(file.clone(), group.clone(), name.into()))
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    fn candidates(&self, snapshot: &AnalysisSnapshot) -> BTreeMap<String, &'static str> {
        if let Self::Constants(file) = self {
            return snapshot
                .module_interface(file)
                .into_iter()
                .flat_map(|i| i.constants.keys())
                .map(|name| (name.clone(), "constant"))
                .collect();
        }
        if let Self::Variables(file) = self {
            return snapshot
                .module_interface(file)
                .into_iter()
                .flat_map(|interface| interface.variables.keys())
                .map(|name| (name.clone(), "variable"))
                .collect();
        }
        let symbols: BTreeSet<Symbol> = match self {
            Self::Classes(file) => snapshot
                .module_interface(file)
                .into_iter()
                .flat_map(|interface| &interface.classes)
                .map(|name| Symbol::Class(file.clone(), name.clone()))
                .collect(),
            Self::Groups(file) => snapshot
                .module_interface(file)
                .into_iter()
                .flat_map(|interface| interface.variants.keys())
                .map(|name| Symbol::Group(file.clone(), name.clone()))
                .collect(),
            Self::Members(groups) => groups
                .iter()
                .flat_map(|(file, group)| {
                    snapshot
                        .module_interface(file)
                        .and_then(|interface| interface.variants.get(group))
                        .into_iter()
                        .flatten()
                        .map(|name| Symbol::Member(file.clone(), group.clone(), name.clone()))
                })
                .collect(),
            Self::Variables(_) | Self::Constants(_) => unreachable!(),
        };
        symbols
            .into_iter()
            .map(|symbol| (symbol.label().to_owned(), symbol.kind()))
            .collect()
    }
}

impl Symbol {
    fn label(&self) -> &str {
        match self {
            Self::Class(_, name)
            | Self::Constant(_, name)
            | Self::Group(_, name)
            | Self::Member(_, _, name) => name,
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Self::Constant(..) => "constant",
            Self::Class(..) => "class",
            Self::Group(..) => "variantGroup",
            Self::Member(..) => "variantMember",
        }
    }
}

impl EditorIndex {
    pub fn completion(
        &self,
        snapshot: &AnalysisSnapshot,
        file: &FileId,
        offset: usize,
    ) -> Vec<Completion> {
        let Some(site) = self
            .sites
            .get(file)
            .into_iter()
            .flatten()
            .filter(|site| site.range.start <= offset && offset <= site.range.end)
            .min_by_key(|site| site.range.end - site.range.start)
        else {
            return Vec::new();
        };
        let candidates: BTreeMap<_, _> = site
            .scope
            .candidates(snapshot)
            .into_iter()
            .filter_map(|(label, kind)| {
                let new_text = site.insertion.text(&label)?;
                Some((label, (kind, new_text)))
            })
            .collect();
        candidates
            .into_iter()
            .map(|(label, (kind, new_text))| Completion {
                label,
                kind,
                range: if matches!(site.insertion, Insertion::EmptyObjectKey) {
                    TextRange::new(offset, offset)
                } else {
                    site.range
                },
                new_text,
            })
            .collect()
    }
}

pub fn editor_index(project: &Project, snapshot: &AnalysisSnapshot) -> Result<EditorIndex, String> {
    with_program(project, snapshot, false, |program| {
        collect(program, project, snapshot)
    })
}

pub(crate) fn collect(
    program: &Program,
    project: &Project,
    snapshot: &AnalysisSnapshot,
) -> EditorIndex {
    let mut index = EditorIndex::default();
    let context = Context::default();
    for &file in program.source_files() {
        let Some(id) = project_file(project, file) else {
            continue;
        };
        if id.0.split('/').any(|part| part == "node_modules")
            || ![".ts", ".tsx", ".mts", ".cts"]
                .iter()
                .any(|ext| id.0.ends_with(ext))
        {
            continue;
        }
        let mut checker = program.get_type_checker_for_file_exclusive(&context, file);
        let (owner, _) = crate::connection::resolve(&mut checker, snapshot, file, &id);
        let mut collector = Collector {
            type_depth: 0,
            owner,
            snapshot,
            id: &id,
            file,
            checker: &mut checker,
            index: &mut index,
        };
        collector.visit(file.as_node());
    }
    index
}

struct Collector<'a> {
    type_depth: usize,
    owner: Option<FileId>,
    snapshot: &'a AnalysisSnapshot,
    id: &'a FileId,
    file: P<SourceFile>,
    checker: &'a mut Checker,
    index: &'a mut EditorIndex,
}

impl Collector<'_> {
    fn visit(&mut self, node: P<Node>) {
        let type_node = matches!(
            node.kind(),
            Kind::TypeQuery
                | Kind::TypeAliasDeclaration
                | Kind::TypeReference
                | Kind::InterfaceDeclaration
                | Kind::TypeLiteral
        );
        self.type_depth += usize::from(type_node);
        if node.kind() == Kind::Identifier
            && let Some(module) = crate::diagnostics::dictionary_module(
                self.checker,
                self.snapshot,
                node,
                "xConstants",
            )
        {
            let mut parent = node.parent();
            let mut ignore = false;
            while let Some(p) = parent {
                if matches!(p.kind(), Kind::ImportDeclaration | Kind::ExportDeclaration) {
                    ignore = true;
                    break;
                }
                if matches!(
                    p.kind(),
                    Kind::PropertyAccessExpression | Kind::ElementAccessExpression
                ) {
                    ignore = true;
                    break;
                }
                if p.kind() == Kind::VariableDeclaration {
                    ignore = true;
                    break;
                }
                if !matches!(
                    p.kind(),
                    Kind::ImportSpecifier
                        | Kind::NamedImports
                        | Kind::ImportClause
                        | Kind::ParenthesizedExpression
                        | Kind::AsExpression
                        | Kind::SatisfiesExpression
                ) {
                    break;
                }
                parent = p.parent();
            }
            if !ignore {
                self.use_constants(&module, None);
            }
        }
        match node.kind() {
            Kind::VariableDeclaration => {
                let declaration = node.as_variable_declaration();
                if let Some(value) = declaration.initializer()
                    && let Some(module) = crate::diagnostics::dictionary_module(
                        self.checker,
                        self.snapshot,
                        value,
                        "xConstants",
                    )
                    && declaration.name().kind() == Kind::ObjectBindingPattern
                {
                    let name = declaration.name();
                    for &element in name.as_binding_pattern().elements().nodes() {
                        if element.kind() != Kind::BindingElement {
                            continue;
                        }
                        let binding = element.as_binding_element();
                        if binding.dot_dot_dot_token().is_some() {
                            self.use_constants(&module, None);
                            continue;
                        }
                        if let Some(key) = binding.property_name().or(binding.name()) {
                            if key.kind() == Kind::ComputedPropertyName {
                                self.use_constants(&module, None);
                            } else {
                                self.use_constants(&module, Some(key.text()));
                                self.site(
                                    node_range(self.file, key),
                                    Scope::Constants(module.clone()),
                                    Insertion::Identifier,
                                    Some(key.text()),
                                );
                                if binding.property_name().is_none()
                                    && let Some(occurrence) = self.index.occurrences.last_mut()
                                    && occurrence.location.file == *self.id
                                    && occurrence.location.range == node_range(self.file, key)
                                {
                                    occurrence.local_binding = Some(key.text().into());
                                }
                            }
                        }
                    }
                }
            }
            Kind::ImportSpecifier => self.import(node),
            Kind::ImportClause => {
                if let Some(name) = node.as_import_clause().name()
                    && let Some(module) = styles_module(self.checker, self.snapshot, name)
                {
                    self.navigation(
                        node_range(self.file, name),
                        NavigationTarget::Module(module),
                        Some("xcssImport"),
                    );
                }
            }
            Kind::ObjectLiteralExpression => self.variables(node),
            Kind::PropertyAccessExpression => {
                let access = node.as_property_access_expression();
                self.access(access.expression(), access.name(), false);
            }
            Kind::ElementAccessExpression => {
                let access = node.as_element_access_expression();
                self.access(access.expression(), access.argument_expression(), true);
            }
            Kind::TypeReference => {
                let reference = node.as_type_reference_node();
                if let Some(module) =
                    variants_module(self.checker, self.snapshot, reference.type_name())
                {
                    self.navigation(
                        node_range(self.file, reference.type_name()),
                        NavigationTarget::Variants(module.clone()),
                        None,
                    );
                    if let Some(args) = reference.type_arguments() {
                        for &argument in args.nodes() {
                            self.group_argument(argument, &module);
                        }
                        if args.nodes().is_empty() {
                            self.empty_group_argument(node, reference.type_name(), module);
                        }
                    } else {
                        self.empty_group_argument(node, reference.type_name(), module);
                    }
                }
            }
            Kind::StringLiteral | Kind::NoSubstitutionTemplateLiteral => {
                self.contextual_string(node);
            }
            _ => {}
        }
        node.for_each_child(&mut |child| {
            self.visit(child);
            false
        });
        self.type_depth -= usize::from(type_node);
    }

    fn navigation(
        &mut self,
        range: TextRange,
        target: NavigationTarget,
        token: Option<&'static str>,
    ) {
        if range.start < range.end {
            self.index
                .navigation
                .entry(self.id.clone())
                .or_default()
                .push(Navigation {
                    range,
                    target,
                    token,
                });
        }
    }

    fn import(&mut self, node: P<Node>) {
        let specifier = node.as_import_specifier();
        let name = specifier.name();
        let mut nodes = vec![name];
        nodes.extend(specifier.property_name());
        let Some(mut symbol) = self.checker.get_symbol_at_location_exported(name) else {
            return;
        };
        if symbol.flags().intersects(SymbolFlags::Alias) {
            symbol = self.checker.get_aliased_symbol(symbol);
        }
        let Some((module, export)) = symbol.declarations().iter().find_map(|&decl| {
            let module = stylesheet(self.snapshot, decl)?;
            let export = match decl.kind() {
                Kind::VariableDeclaration => decl.as_variable_declaration().name().text(),
                Kind::TypeAliasDeclaration => decl.as_type_alias_declaration().name().text(),
                _ => return None,
            };
            Some((module, export))
        }) else {
            return;
        };
        for node in nodes {
            let target = match export {
                "styles" => NavigationTarget::Module(module.clone()),
                "Variants" => NavigationTarget::Variants(module.clone()),
                "xConstants" => NavigationTarget::Constants(module.clone()),
                _ => return,
            };
            self.navigation(node_range(self.file, node), target, Some("xcssImport"));
        }
    }

    fn access(&mut self, receiver: P<Node>, key: P<Node>, bracket: bool) {
        let receiver_range = node_range(self.file, receiver);
        if let Some(module) = crate::diagnostics::dictionary_module(
            self.checker,
            self.snapshot,
            receiver,
            "xConstants",
        ) {
            self.navigation(
                receiver_range,
                NavigationTarget::Constants(module.clone()),
                None,
            );
            if bracket && !ast::is_string_literal_like(key) {
                self.use_constants(&module, None);
                self.site(
                    node_range(self.file, key),
                    Scope::Constants(module),
                    Insertion::Quoted,
                    None,
                );
            } else {
                self.use_constants(&module, Some(key.text()));
                if bracket {
                    self.string(key, Scope::Constants(module), false);
                } else {
                    self.site(
                        node_range(self.file, key),
                        Scope::Constants(module),
                        Insertion::Identifier,
                        Some(key.text()),
                    );
                }
            }
            return;
        }
        if let Some(module) = styles_module(self.checker, self.snapshot, receiver) {
            self.navigation(
                receiver_range,
                NavigationTarget::Module(module.clone()),
                None,
            );
            if !bracket {
                self.site(
                    node_range(self.file, key),
                    Scope::Classes(module),
                    Insertion::Identifier,
                    Some(key.text()),
                );
            } else if ast::is_string_literal_like(key) {
                self.string(key, Scope::Classes(module), false);
            } else {
                let range = node_range(self.file, key);
                if range.start == range.end {
                    self.site(range, Scope::Classes(module), Insertion::Quoted, None);
                }
            }
        }
    }

    fn use_constants(&mut self, module: &FileId, key: Option<&str>) {
        if self.type_depth > 0 {
            return;
        }
        if let Some(interface) = self.snapshot.module_interface(module) {
            for name in interface
                .constants
                .keys()
                .filter(|name| key.is_none_or(|key| key == name.as_str()))
            {
                self.index
                    .used_constants
                    .insert((module.clone(), name.clone()));
            }
        }
    }

    fn variables(&mut self, node: P<Node>) {
        let Some(module) = self.owner.clone() else {
            return;
        };
        let mut parent = node.parent();
        let mut in_vars = false;
        while let Some(p) = parent {
            match p.kind() {
                Kind::JsxAttribute => {
                    in_vars = p.as_jsx_attribute().name().text() == "xVars";
                    break;
                }
                Kind::PropertyAssignment if p.as_property_assignment().name().text() == "xVars" => {
                    // A map inside a JSX props spread.
                    let mut ancestor = p.parent();
                    while let Some(a) = ancestor {
                        if a.kind() == Kind::JsxSpreadAttribute {
                            in_vars = true;
                            break;
                        }
                        if matches!(a.kind(), Kind::SourceFile | Kind::VariableDeclaration) {
                            break;
                        }
                        ancestor = a.parent();
                    }
                    break;
                }
                Kind::PropertyAssignment
                | Kind::ShorthandPropertyAssignment
                | Kind::VariableDeclaration
                | Kind::SourceFile => break,
                _ => parent = p.parent(),
            }
        }
        if !in_vars {
            return;
        }
        // Component attributes belong to the component's own props contract.
        let mut ancestor = node.parent();
        while let Some(a) = ancestor {
            if matches!(
                a.kind(),
                Kind::JsxOpeningElement | Kind::JsxSelfClosingElement
            ) {
                let tag = if a.kind() == Kind::JsxOpeningElement {
                    a.as_jsx_opening_element().tag_name()
                } else {
                    a.as_jsx_self_closing_element().tag_name()
                };
                if tag.kind() != Kind::Identifier
                    || !tag.text().starts_with(|c: char| c.is_ascii_lowercase())
                {
                    return;
                }
                break;
            }
            ancestor = a.parent();
        }
        let range = node_range(self.file, node);
        let properties = node.as_object_literal_expression().properties().nodes();
        let mut previous = range.start + 1;
        for property in properties
            .iter()
            .copied()
            .map(Some)
            .chain(std::iter::once(None))
        {
            let end = property.map_or(range.end.saturating_sub(1), |p| {
                node_range(self.file, p).start
            });
            let gap = self.file.text().get(previous..end).unwrap_or("");
            let start = if previous == range.start + 1 {
                Some(previous)
            } else {
                gap.rfind(',').map(|i| previous + i + 1)
            };
            if let Some(start) = start {
                self.site(
                    TextRange::new(start, end.max(start)),
                    Scope::Variables(module.clone()),
                    Insertion::EmptyObjectKey,
                    None,
                );
            }
            let Some(property) = property else {
                break;
            };
            previous = node_range(self.file, property).end;
            let name = match property.kind() {
                Kind::PropertyAssignment => property.as_property_assignment().name(),
                Kind::ShorthandPropertyAssignment => {
                    property.as_shorthand_property_assignment().name()
                }
                _ => continue,
            };
            let computed = name.kind() == Kind::ComputedPropertyName;
            let name = if name.kind() == Kind::ComputedPropertyName {
                name.as_computed_property_name().expression()
            } else {
                name
            };
            if computed
                && name.kind() == Kind::Identifier
                && node_range(self.file, name).start != node_range(self.file, name).end
            {
                continue;
            }
            if ast::is_string_literal_like(name) {
                self.string(name, Scope::Variables(module.clone()), false);
            } else if name.kind() == Kind::Identifier {
                self.site(
                    node_range(self.file, name),
                    Scope::Variables(module.clone()),
                    if computed {
                        Insertion::Quoted
                    } else {
                        Insertion::ObjectKey
                    },
                    None,
                );
            }
            if self
                .snapshot
                .module_interface(&module)
                .is_some_and(|m| m.variables.contains_key(name.text()))
            {
                let range = if ast::is_string_literal_like(name) {
                    self.string_range(name, false).map(|(r, _)| r)
                } else {
                    Some(node_range(self.file, name))
                };
                if let Some(range) = range {
                    self.navigation(
                        range,
                        NavigationTarget::Variable(module.clone(), name.text().into()),
                        Some("xcssProvidedVariable"),
                    );
                }
            }
        }
    }

    fn group_argument(&mut self, node: P<Node>, module: &FileId) {
        if node.kind() == Kind::UnionType {
            for &part in node.as_union_type_node().types().nodes() {
                self.group_argument(part, module);
            }
        } else if node.kind() == Kind::LiteralType {
            let literal = node.as_literal_type_node().literal();
            if ast::is_string_literal_like(literal) {
                self.string(literal, Scope::Groups(module.clone()), false);
            }
        }
    }

    fn empty_group_argument(&mut self, node: P<Node>, name: P<Node>, module: FileId) {
        let start = node_range(self.file, name).end;
        let end = node_range(self.file, node).end;
        let source = self.file.text();
        let Some(tail) = source.get(start..) else {
            return;
        };
        let trimmed = tail.trim_start_matches([' ', '\t']);
        let Some(after) = trimmed.strip_prefix('<') else {
            return;
        };
        let open_end = source.len() - after.len();
        let whitespace_end = source.len() - after.trim_start_matches([' ', '\t']).len();
        if open_end <= end || start == end {
            self.site(
                TextRange::new(open_end, whitespace_end),
                Scope::Groups(module),
                Insertion::Quoted,
                None,
            );
        }
    }

    fn contextual_string(&mut self, node: P<Node>) {
        let parent = node.parent();
        if parent.is_some_and(|p| {
            p.kind() == Kind::LiteralType
                || p.kind() == Kind::ElementAccessExpression
                    && p.as_element_access_expression().argument_expression() == node
        }) {
            return;
        }
        let mut ancestor = parent;
        let mut variant = false;
        while let Some(p) = ancestor {
            match p.kind() {
                Kind::JsxAttribute => {
                    variant = p.as_jsx_attribute().name().text() == "xVariant";
                }
                Kind::PropertyAssignment
                    if matches!(
                        p.as_property_assignment().name().kind(),
                        Kind::Identifier | Kind::StringLiteral
                    ) && p.as_property_assignment().name().text() == "xVariant" =>
                {
                    variant = true
                }
                Kind::JsxOpeningElement | Kind::JsxSelfClosingElement => {
                    let tag = if p.kind() == Kind::JsxOpeningElement {
                        p.as_jsx_opening_element().tag_name()
                    } else {
                        p.as_jsx_self_closing_element().tag_name()
                    };
                    if variant
                        && tag.kind() == Kind::Identifier
                        && tag.text().starts_with(|c: char| c.is_ascii_lowercase())
                        && let Some(owner) = &self.owner
                        && let Some(interface) = self.snapshot.module_interface(owner)
                    {
                        let groups = interface
                            .variants
                            .keys()
                            .map(|g| (owner.clone(), g.clone()))
                            .collect();
                        self.string(
                            node,
                            Scope::Members(groups),
                            parent.is_some_and(|p| p.kind() == Kind::JsxAttribute),
                        );
                        return;
                    }
                    break;
                }
                Kind::JsxExpression
                | Kind::JsxAttributes
                | Kind::ArrayLiteralExpression
                | Kind::ParenthesizedExpression
                | Kind::AsExpression
                | Kind::SatisfiesExpression
                | Kind::JsxSpreadAttribute
                | Kind::ObjectLiteralExpression => {}
                _ => break,
            }
            ancestor = p.parent();
        }
        let jsx = parent.filter(|p| p.kind() == Kind::JsxAttribute);
        let expected = if let Some(attribute) = jsx {
            self.checker
                .get_contextual_type_for_jsx_attribute_exported(attribute)
        } else {
            self.checker.get_contextual_type(node, ContextFlags::None)
        };
        let Some(expected) = expected else { return };
        let groups: BTreeSet<_> = contextual_groups(self.checker, self.snapshot, expected)
            .into_iter()
            .map(|(module, group)| (module, group.to_owned()))
            .collect();
        if !groups.is_empty() {
            self.string(node, Scope::Members(groups), jsx.is_some());
        }
    }

    fn string_range(&self, node: P<Node>, jsx: bool) -> Option<(TextRange, char)> {
        let mut range = node_range(self.file, node);
        let raw = self.file.text().get(range.start..range.end)?;
        let Some(quote @ ('"' | '\'' | '\u{60}')) = raw.chars().next() else {
            return None;
        };
        range.start += 1;
        if raw.len() > 1 && raw.ends_with(quote) {
            let backslashes = raw.as_bytes()[..raw.len() - 1]
                .iter()
                .rev()
                .take_while(|&&b| b == b'\\')
                .count();
            if jsx || backslashes % 2 == 0 {
                range.end -= 1;
            }
        }
        Some((range, quote))
    }

    fn string(&mut self, node: P<Node>, scope: Scope, jsx: bool) {
        let Some((range, quote)) = self.string_range(node, jsx) else {
            return;
        };
        self.site(
            range,
            scope,
            Insertion::String(quote, jsx),
            Some(node.text()),
        );
    }

    fn site(&mut self, range: TextRange, scope: Scope, insertion: Insertion, name: Option<&str>) {
        if let Some(name) = name.filter(|name| !name.is_empty()) {
            let symbols = scope.resolve(self.snapshot, name);
            if !symbols.is_empty() {
                self.index.occurrences.push(Occurrence {
                    local_binding: None,
                    location: Location {
                        file: self.id.clone(),
                        range,
                    },
                    symbols,
                });
            }
        }
        self.index
            .sites
            .entry(self.id.clone())
            .or_default()
            .push(Site {
                range,
                scope,
                insertion,
            });
    }
}
