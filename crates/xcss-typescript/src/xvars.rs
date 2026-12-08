use std::collections::{BTreeMap, BTreeSet};
use xcss_source::{DiagnosticPart as Part, diagnostic_message as message};

use tsrs_ast::{self as ast, Kind, Node, SourceFile, Symbol, SymbolFlags};
use tsrs_checker::{Checker, LiteralValue, Type, TypeFlags};
use tsrs_compiler::{Context, Program};
use tsrs_core::P;
use xcss_analysis::{AnalysisSnapshot, DIMENSION_UNITS, VALUE_KINDS, ValueType, infer_type};
use xcss_source::{Diagnostic, FileId, TextRange};

use crate::Project;
use crate::diagnostics::{
    contextual_groups, node_range, project_file, styles_module, variants_module,
};

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ClassOrigin {
    pub module: FileId,
    pub class: String,
    pub variant_label: Option<String>,
}

#[derive(Clone, Debug)]
pub struct StateDefinition {
    pub key: String,
    pub value: Option<String>,
    pub locations: Vec<xcss_source::Location>,
}

#[derive(Default)]
pub struct ClassUsagePlan {
    pub states: BTreeMap<FileId, BTreeMap<String, StateDefinition>>,
    pub connections: BTreeMap<FileId, FileId>,
    pub cascade_levels: BTreeMap<FileId, u32>,
    pub injected_variables: BTreeSet<(FileId, String)>,
    pub sites: BTreeMap<FileId, Vec<ClassSite>>,
    pub diagnostics: Vec<Diagnostic>,
}

pub struct ClassSite {
    pub props: bool,
    pub range: TextRange,
    pub origins: BTreeSet<ClassOrigin>,
}

pub(crate) const CONTRACT_PATH: &str = "/node_modules/.xcss-internal/jsx-props.d.ts";
pub(crate) fn declaration(value_contracts: bool) -> String {
    let mut text = String::from(crate::CLASS_NAME);
    if !value_contracts {
        return text;
    }
    for &kind in VALUE_KINDS {
        let expected = ValueType::named(kind);
        let brands = VALUE_KINDS
            .iter()
            .filter(|name| expected.accepts(&ValueType::named(name)))
            .map(|name| format!("\"{name}\""))
            .collect::<Vec<_>>()
            .join(" | ");
        let mut types = vec![format!(
            "(string & {{ readonly __xcssCssValue__: {brands} }})"
        )];
        for &(dimension, units) in DIMENSION_UNITS {
            if expected.accepts(&ValueType::named(dimension)) {
                types.extend(units.iter().map(|unit| format!("`${{number}}{unit}`")));
            }
        }
        if kind == "number" {
            types.extend(["number".into(), "`${number}`".into()]);
        }
        text.push_str(&format!(
            "export type X_{} = {};\n",
            kind.replace('-', "_"),
            types.join(" | ")
        ));
    }
    text
}

pub(crate) fn check(
    program: &Program,
    project: &Project,
    snapshot: &AnalysisSnapshot,
) -> ClassUsagePlan {
    let contracts = program
        .get_source_file(CONTRACT_PATH)
        .map(|file| {
            file.statements()
                .nodes()
                .iter()
                .filter_map(|node| {
                    let alias = node.as_type_alias_declaration();
                    Some((
                        alias.name().text().strip_prefix("X_")?.replace('_', "-"),
                        alias.type_()?,
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    let mut diagnostics = Vec::new();
    let mut injected = BTreeSet::new();
    let mut sites = BTreeMap::new();
    let mut connections = BTreeMap::new();
    let mut states = BTreeMap::new();
    let context = Context::default();
    for &file in program.source_files() {
        let name = file.file_name();
        let javascript = [".js", ".jsx", ".mjs", ".cjs"]
            .iter()
            .any(|ext| name.ends_with(ext));
        if ![".ts", ".tsx", ".mts", ".cts"]
            .iter()
            .any(|ext| name.ends_with(ext))
            && !javascript
        {
            continue;
        }
        if [".d.ts", ".d.mts", ".d.cts"]
            .iter()
            .any(|ext| name.ends_with(ext))
            || name.contains("/node_modules/")
        {
            continue;
        }
        let Some(id) = project_file(project, file) else {
            continue;
        };
        let mut checker = program.get_type_checker_for_file_exclusive(&context, file);
        let (owner, errors) = crate::connection::resolve(&mut checker, snapshot, file, &id);
        let ambiguous = !errors.is_empty();
        diagnostics.extend(errors);
        if let Some(owner) = &owner {
            connections.insert(id.clone(), owner.clone());
        }
        let mut check = Check {
            owner,
            states: &mut states,
            ambiguous,
            injected: &mut injected,
            file,
            id: &id,
            contracts: &contracts,
            diagnostics: &mut diagnostics,
            snapshot,
            sites: sites.entry(id.clone()).or_insert_with(Vec::new),
        };
        // TS may suppress semantic diagnostics for JavaScript files with checkJs off.
        check.visit(&mut checker, file.as_node(), javascript.then_some(snapshot));
    }
    for module in connections.values().collect::<BTreeSet<_>>() {
        let Some(parse) = snapshot.syntax(module) else {
            continue;
        };
        let known = states.get(module);
        for node in parse.tree.descendants() {
            for state in parse.states(node) {
                if !known.is_some_and(|s| s.contains_key(&state.name)) {
                    diagnostics.push(Diagnostic::error(
                        "XC-016",
                        module,
                        state.range,
                        format!("Unknown custom state '{}'.", state.name),
                    ));
                }
            }
        }
    }
    diagnostics.extend(snapshot.variable_diagnostics(&injected));
    let (cascade_levels, cascade_diagnostics) = crate::cascade::plan(program, project, snapshot);
    diagnostics.extend(cascade_diagnostics);
    ClassUsagePlan {
        states,
        connections,
        cascade_levels,
        sites,
        diagnostics,
        injected_variables: injected,
    }
}

struct Check<'a> {
    states: &'a mut BTreeMap<FileId, BTreeMap<String, StateDefinition>>,
    file: P<SourceFile>,
    id: &'a FileId,
    owner: Option<FileId>,
    ambiguous: bool,
    injected: &'a mut BTreeSet<(FileId, String)>,
    contracts: &'a BTreeMap<String, P<Node>>,
    diagnostics: &'a mut Vec<Diagnostic>,
    snapshot: &'a AnalysisSnapshot,
    sites: &'a mut Vec<ClassSite>,
}

fn jsx_parts(node: P<Node>) -> Option<(P<Node>, P<Node>)> {
    match node.kind() {
        Kind::JsxOpeningElement => {
            let jsx = node.as_jsx_opening_element();
            Some((jsx.tag_name(), jsx.attributes()))
        }
        Kind::JsxSelfClosingElement => {
            let jsx = node.as_jsx_self_closing_element();
            Some((jsx.tag_name(), jsx.attributes()))
        }
        _ => None,
    }
}

fn intrinsic(tag: P<Node>) -> bool {
    tag.kind() == Kind::Identifier
        && (tag.text().starts_with(|c: char| c.is_ascii_lowercase()) || tag.text().contains('-'))
}

impl Check<'_> {
    fn state_error(&mut self, code: &'static str, range: TextRange, message: impl Into<String>) {
        self.diagnostics
            .push(Diagnostic::error(code, self.id, range, message.into()));
    }

    fn state_map(&mut self, checker: &mut Checker, ty: P<Type>, range: TextRange) {
        let Some(owner) = self.owner.clone() else {
            if !self.ambiguous {
                self.state_error(
                    "XC-012",
                    range,
                    "xState requires a default-imported XCSS module.",
                );
            }
            return;
        };
        let ty = constraint(checker, ty);
        for &ty in alternatives(&ty) {
            if ty
                .flags()
                .intersects(TypeFlags::Nullable | TypeFlags::Never)
            {
                continue;
            }
            if !ty
                .flags()
                .intersects(TypeFlags::Object | TypeFlags::Intersection)
                || !checker.get_index_infos_of_type_exported(ty).is_empty()
            {
                self.state_error(
                    "XC-013",
                    range,
                    "xState requires a map with statically known keys.",
                );
                continue;
            }
            let properties = checker.get_properties_of_type_exported(ty).to_vec();
            for property in properties {
                let key = property.name().to_owned();
                let (value, value_range) = self.property_value(checker, property, range);
                let value = constraint(checker, value);
                let mut labels = Vec::new();
                let mut boolean = false;
                let mut strings = false;
                let mut valid = !key.is_empty();
                for &member in alternatives(&value) {
                    if member
                        .flags()
                        .intersects(TypeFlags::Nullable | TypeFlags::Never)
                    {
                        continue;
                    }
                    if member.flags().intersects(TypeFlags::BooleanLike) {
                        boolean = true;
                        labels.push((
                            self.snapshot.naming_conventions().states.state_key(&key),
                            None,
                        ));
                    } else if member.flags().intersects(TypeFlags::StringLiteral)
                        && let Some(LiteralValue::String(value)) = member.as_literal_type().value()
                    {
                        strings = true;
                        valid &= !value.is_empty();
                        labels.push((
                            format!(
                                "{}--{value}",
                                self.snapshot.naming_conventions().states.state_key(&key)
                            ),
                            Some(value.to_owned()),
                        ));
                    } else {
                        valid = false;
                    }
                }
                if !valid || boolean && strings {
                    self.state_error("XC-014", value_range,
                        format!("State '{key}' must be boolean or a finite string literal union, optionally null or undefined."));
                    continue;
                }
                // A nullish-only use clears a state without declaring its kind.
                if labels.is_empty() {
                    continue;
                }
                let location = property
                    .declarations()
                    .first()
                    .and_then(|&node| {
                        let file = ast::get_source_file_of_node(node)?;
                        let node = match node.kind() {
                            Kind::PropertyAssignment => node.as_property_assignment().name(),
                            Kind::ShorthandPropertyAssignment => {
                                node.as_shorthand_property_assignment().name()
                            }
                            Kind::PropertySignature => {
                                node.as_property_signature_declaration().name()
                            }
                            _ => node,
                        };
                        Some(xcss_source::Location {
                            file: FileId(file.file_name().trim_start_matches('/').to_owned()),
                            range: node_range(file, node),
                        })
                    })
                    .unwrap_or_else(|| xcss_source::Location {
                        file: self.id.clone(),
                        range: value_range,
                    });
                let definitions = self.states.entry(owner.clone()).or_default();
                let conflict = definitions
                    .values()
                    .find(|old| old.key == key && old.value.is_some() != strings);
                if let Some(old) = conflict {
                    let mut diagnostic = Diagnostic::error(
                        "XC-015",
                        self.id,
                        value_range,
                        format!("State '{key}' has incompatible boolean and string uses."),
                    );
                    diagnostic.related.extend(old.locations.clone());
                    self.diagnostics.push(diagnostic);
                    continue;
                }
                for (label, value) in labels {
                    if let Some(old) = definitions.get_mut(&label) {
                        if old.key != key || old.value != value {
                            let mut diagnostic = Diagnostic::error(
                                "XC-015",
                                self.id,
                                value_range,
                                format!("Custom state selector '$:{label}' is ambiguous."),
                            );
                            diagnostic.related.extend(old.locations.clone());
                            self.diagnostics.push(diagnostic);
                        } else if !old.locations.contains(&location) {
                            old.locations.push(location.clone());
                        }
                    } else {
                        definitions.insert(
                            label,
                            StateDefinition {
                                key: key.clone(),
                                value,
                                locations: vec![location.clone()],
                            },
                        );
                    }
                }
            }
        }
    }

    fn variant_site(&mut self, range: TextRange, origins: BTreeSet<ClassOrigin>) {
        let mut origins: BTreeSet<_> = origins
            .into_iter()
            .filter(|o| o.variant_label.is_some())
            .collect();
        if origins.is_empty() {
            return;
        }
        let existing = self.sites.iter().position(|s| s.range == range);
        if let Some(index) = existing {
            origins.extend(self.sites[index].origins.iter().cloned());
        }
        if let Some(index) = existing {
            self.sites[index].origins = origins;
        } else {
            self.sites.push(ClassSite {
                props: false,
                range,
                origins,
            });
        }
    }

    fn variant_value(&mut self, checker: &mut Checker, expression: P<Node>, depth: usize) {
        if depth > 64 {
            return;
        }
        let expression = ast::skip_parentheses(expression);
        let ty = checker.get_type_at_location(expression);
        if self.has_variants(checker, ty, 0) {
            self.invalid_class(self.range(expression));
            return;
        }
        match expression.kind() {
            Kind::ArrayLiteralExpression => {
                for &child in expression.as_array_literal_expression().elements().nodes() {
                    self.variant_value(checker, child, depth + 1);
                }
            }
            Kind::ObjectLiteralExpression => {
                for &property in expression
                    .as_object_literal_expression()
                    .properties()
                    .nodes()
                {
                    if property.kind() == Kind::PropertyAssignment {
                        let key = property.as_property_assignment().name();
                        if key.kind() == Kind::ComputedPropertyName {
                            self.variant_value(
                                checker,
                                key.as_computed_property_name().expression(),
                                depth + 1,
                            );
                        }
                    }
                }
            }
            Kind::AsExpression => self.variant_value(
                checker,
                expression.as_as_expression().expression(),
                depth + 1,
            ),
            Kind::SatisfiesExpression => self.variant_value(
                checker,
                expression.as_satisfies_expression().expression(),
                depth + 1,
            ),
            Kind::ConditionalExpression => {
                let c = expression.as_conditional_expression();
                self.variant_value(checker, c.when_true(), depth + 1);
                self.variant_value(checker, c.when_false(), depth + 1);
            }
            Kind::BinaryExpression => {
                let b = expression.as_binary_expression();
                self.variant_value(checker, b.right(), depth + 1);
                if b.operator_token().kind() != Kind::AmpersandAmpersandToken {
                    self.variant_value(checker, b.left(), depth + 1);
                }
            }
            _ => {}
        }
    }

    fn has_variants(&self, checker: &mut Checker, ty: P<Type>, depth: usize) -> bool {
        if depth > 32 {
            return false;
        }
        let ty = constraint(checker, ty);
        for &member in alternatives(&ty) {
            if !contextual_groups(checker, self.snapshot, member).is_empty() {
                return true;
            }
            if checker.is_array_type_exported(member)
                || tsrs_checker::is_tuple_type_exported(member)
            {
                let number = checker.get_number_type();
                if let Some(element) = checker.get_index_type_of_type(member, number)
                    && self.has_variants(checker, element, depth + 1)
                {
                    return true;
                }
            }
        }
        false
    }

    fn variant_module(&mut self, module: FileId, range: TextRange) {
        if self.ambiguous {
            return;
        }
        match &self.owner {
            None => self.state_error(
                "XC-012",
                range,
                "Variants requires a default-imported XCSS module.",
            ),
            Some(owner) if *owner != module => self.state_error(
                "XC-018",
                range,
                format!(
                    "Variants from '{}' cannot be used here; the connected XCSS module is '{}'.",
                    module.0, owner.0
                ),
            ),
            _ => {}
        }
    }

    fn variant_input(
        &mut self,
        checker: &mut Checker,
        ty: P<Type>,
        range: TextRange,
        array: bool,
    ) -> BTreeSet<ClassOrigin> {
        let mut origins = BTreeSet::new();
        let ty = constraint(checker, ty);
        for &member in alternatives(&ty) {
            if member
                .flags()
                .intersects(TypeFlags::Nullable | TypeFlags::Never)
            {
                continue;
            }
            if member.flags().intersects(TypeFlags::BooleanLiteral)
                && matches!(
                    member.as_literal_type().value(),
                    Some(LiteralValue::Boolean(false))
                )
            {
                continue;
            }
            let groups = contextual_groups(checker, self.snapshot, member);
            if !groups.is_empty() {
                for (module, group) in groups {
                    if self.owner.as_ref() != Some(&module) {
                        self.variant_module(module, range);
                        continue;
                    }
                    if let Some(interface) = self.snapshot.module_interface(&module) {
                        if interface.unresolved_variants.contains(group) {
                            self.state_error("XC-017", range, "xVariant requires a resolved variant group with statically known labels.");
                            continue;
                        }
                        for label in interface
                            .variants
                            .get(group)
                            .into_iter()
                            .flatten()
                            .filter(|label| interface.classes.contains(*label))
                        {
                            origins.insert(ClassOrigin {
                                module: module.clone(),
                                class: label.clone(),
                                variant_label: Some(label.clone()),
                            });
                        }
                    }
                }
                continue;
            }
            if member.flags().intersects(TypeFlags::StringLiteral)
                && checker
                    .get_property_of_type(member, "__xcssClassExport__")
                    .is_none()
                && let Some(LiteralValue::String(label)) = member.as_literal_type().value()
            {
                let owner = self.owner.as_ref().unwrap();
                if self.snapshot.module_interface(owner).is_some_and(|i| {
                    i.variants
                        .values()
                        .any(|labels| labels.iter().any(|v| v == label))
                }) {
                    origins.insert(ClassOrigin {
                        module: owner.clone(),
                        class: label.into(),
                        variant_label: Some(label.into()),
                    });
                } else {
                    self.state_error(
                        "XC-017",
                        range,
                        format!("Unknown xVariant label '{label}' in the connected XCSS module."),
                    );
                }
                continue;
            }
            if array
                && (checker.is_array_type_exported(member)
                    || tsrs_checker::is_tuple_type_exported(member))
            {
                let number = checker.get_number_type();
                if let Some(element) = checker.get_index_type_of_type(member, number) {
                    origins.extend(self.variant_input(checker, element, range, false));
                    continue;
                }
            }
            self.state_error("XC-017", range, "xVariant requires statically known variant labels or a flat array of labels; false, null and undefined are allowed.");
        }
        origins
    }

    fn variant_prop(
        &mut self,
        checker: &mut Checker,
        ty: P<Type>,
        range: TextRange,
        props: bool,
        expression: Option<P<Node>>,
    ) {
        if self.owner.is_none() {
            if !self.ambiguous {
                self.state_error(
                    "XC-012",
                    range,
                    "xVariant requires a default-imported XCSS module.",
                );
            }
            return;
        }
        let expression = expression.map(ast::skip_parentheses);
        let origins = if let Some(literal) = expression.filter(|e| ast::is_string_literal_like(*e))
        {
            let label = literal.text();
            let owner = self.owner.as_ref().unwrap();
            if self.snapshot.module_interface(owner).is_some_and(|i| {
                i.variants
                    .values()
                    .any(|labels| labels.iter().any(|v| v == label))
            }) {
                BTreeSet::from([ClassOrigin {
                    module: owner.clone(),
                    class: label.into(),
                    variant_label: Some(label.into()),
                }])
            } else {
                self.state_error(
                    "XC-017",
                    range,
                    format!("Unknown xVariant label '{label}' in the connected XCSS module."),
                );
                BTreeSet::new()
            }
        } else if let Some(array) = expression.filter(|e| e.kind() == Kind::ArrayLiteralExpression)
        {
            let mut origins = BTreeSet::new();
            for &item in array.as_array_literal_expression().elements().nodes() {
                let (item, spread) = if item.kind() == Kind::SpreadElement {
                    (item.as_spread_element().expression(), true)
                } else {
                    (item, false)
                };
                let ty = checker.get_type_at_location(item);
                origins.extend(self.variant_input(checker, ty, self.range(item), spread));
            }
            origins
        } else {
            self.variant_input(checker, ty, range, true)
        };
        self.variant_site(range, origins);
        if props && let Some(site) = self.sites.iter_mut().find(|s| s.range == range) {
            site.props = true;
        }
    }

    fn visit(
        &mut self,
        checker: &mut Checker,
        node: P<Node>,
        javascript: Option<&AnalysisSnapshot>,
    ) {
        let reference = match node.kind() {
            Kind::ImportSpecifier => Some(node.as_import_specifier().name()),
            Kind::TypeReference
                if node.as_type_reference_node().type_name().kind() == Kind::QualifiedName =>
            {
                Some(node.as_type_reference_node().type_name())
            }
            Kind::ImportType => node.as_import_type_node().qualifier(),
            _ => None,
        };
        if let Some(reference) = reference
            && let Some(module) = variants_module(checker, self.snapshot, reference)
        {
            self.variant_module(module, self.range(reference));
        }
        if javascript.is_some() {
            let access = match node.kind() {
                Kind::PropertyAccessExpression => {
                    let a = node.as_property_access_expression();
                    Some((a.expression(), a.name()))
                }
                Kind::ElementAccessExpression => {
                    let a = node.as_element_access_expression();
                    ast::is_string_literal_like(a.argument_expression())
                        .then_some((a.expression(), a.argument_expression()))
                }
                _ => None,
            };
            if let Some((receiver, key)) = access
                && let Some(module) = styles_module(checker, self.snapshot, receiver)
                && self
                    .snapshot
                    .module_interface(&module)
                    .is_some_and(|m| !m.classes.contains(key.text()))
            {
                self.diagnostics.push(Diagnostic::error(
                    "XC-001",
                    self.id,
                    self.range(key),
                    message![
                        "Class ",
                        Part::single_quote(key.text()),
                        " can't be found in ",
                        Part::single_quote(&module.0),
                        "."
                    ],
                ));
            }
        }
        if let Some((tag, attributes)) = jsx_parts(node)
            && intrinsic(tag)
        {
            let attributes = attributes.as_jsx_attributes().properties().nodes();
            self.attributes(checker, attributes, "xVars");
            self.attributes(checker, attributes, "xState");
            self.attributes(checker, attributes, "xClass");
            self.attributes(checker, attributes, "xVariant");
        }
        node.for_each_child(&mut |child| {
            self.visit(checker, child, javascript);
            false
        });
    }

    fn attributes(&mut self, checker: &mut Checker, attributes: &[P<Node>], name: &str) {
        // Later props override earlier ones. A spread with an optional
        // property can still leave the preceding value in place.
        for &node in attributes.iter().rev() {
            match node.kind() {
                Kind::JsxAttribute if node.as_jsx_attribute().name().text() == name => {
                    let attribute = node.as_jsx_attribute();
                    if let Some(expression) = attribute
                        .initializer()
                        .filter(|init| init.kind() == Kind::JsxExpression)
                        .and_then(|init| init.as_jsx_expression().expression())
                    {
                        let ty = checker.get_type_at_location(expression);
                        self.value(checker, name, ty, self.range(expression), Some(expression));
                    } else if name == "xVariant" {
                        if let Some(literal) = attribute
                            .initializer()
                            .filter(|n| ast::is_string_literal_like(*n))
                        {
                            let ty = checker.get_type_at_location(literal);
                            self.variant_prop(
                                checker,
                                ty,
                                self.range(literal),
                                false,
                                Some(literal),
                            );
                        } else {
                            self.state_error(
                                "XC-017",
                                self.range(node),
                                "xVariant requires a variant label or flat array.",
                            );
                        }
                    } else if name == "xState" {
                        self.state_error(
                            "XC-013",
                            self.range(node),
                            "xState requires an object map.",
                        );
                    } else if name == "xVars" {
                        self.invalid_map(self.range(node));
                    }
                    break;
                }
                Kind::JsxSpreadAttribute => {
                    let expression = node.as_jsx_spread_attribute().expression();
                    let ty = checker.get_type_at_location(expression);
                    let ty = constraint(checker, ty);
                    let mut required = true;
                    for &alternative in alternatives(&ty) {
                        let Some(prop) = checker.get_property_of_type(alternative, name) else {
                            required = false;
                            continue;
                        };
                        required &= !prop.flags().intersects(SymbolFlags::Optional);
                        let range = self.range(expression);
                        let (ty, range) = self.property_value(checker, prop, range);
                        if name == "xClass" {
                            if self.has_variants(checker, ty, 0) {
                                self.invalid_class(self.range(expression));
                            }
                            continue;
                        }
                        if name == "xVariant" {
                            let initializer = prop
                                .declarations()
                                .first()
                                .copied()
                                .filter(|d| {
                                    d.kind() == Kind::PropertyAssignment
                                        && ast::get_source_file_of_node(*d) == Some(self.file)
                                })
                                .map(|d| d.as_property_assignment().initializer())
                                .filter(|n| {
                                    let r = self.range(*n);
                                    let outer = self.range(expression);
                                    r.start >= outer.start && r.end <= outer.end
                                });
                            self.variant_prop(
                                checker,
                                ty,
                                self.range(expression),
                                true,
                                initializer,
                            );
                            continue;
                        }
                        let expression = prop
                            .declarations()
                            .first()
                            .copied()
                            .filter(|decl| decl.kind() == Kind::PropertyAssignment)
                            .map(|decl| decl.as_property_assignment().initializer());
                        self.value(checker, name, ty, range, expression);
                    }
                    if required {
                        break;
                    }
                }
                _ => {}
            }
        }
    }

    fn value(
        &mut self,
        checker: &mut Checker,
        name: &str,
        ty: P<Type>,
        range: TextRange,
        expression: Option<P<Node>>,
    ) {
        if name == "xState" {
            self.state_map(checker, ty, range);
        } else if name == "xVars" {
            if self.owner.is_none() {
                if !self.ambiguous {
                    self.diagnostics.push(Diagnostic::error(
                        "XC-012",
                        self.id,
                        range,
                        "xVars requires a default-imported XCSS module.",
                    ));
                }
                return;
            }
            self.map_properties(checker, ty, range);
        } else if name == "xVariant" {
            self.variant_prop(checker, ty, range, false, expression);
        } else {
            if let Some(expression) = expression {
                self.variant_value(checker, expression, 0);
            } else if self.has_variants(checker, ty, 0) {
                self.invalid_class(range);
            }
        }
    }

    fn map_properties(&mut self, checker: &mut Checker, ty: P<Type>, range: TextRange) {
        let ty = constraint(checker, ty);
        for &ty in alternatives(&ty) {
            if ty
                .flags()
                .intersects(TypeFlags::Nullable | TypeFlags::Never)
            {
                continue;
            }
            if !ty
                .flags()
                .intersects(TypeFlags::Object | TypeFlags::Intersection)
            {
                self.invalid_map(range);
                continue;
            }
            if !checker.get_index_infos_of_type_exported(ty).is_empty() {
                self.invalid_map(range);
            }
            for &property in checker.get_properties_of_type_exported(ty) {
                let key = property.name();
                let Some(module) = self.owner.as_ref() else {
                    continue;
                };
                let Some(variable) = self
                    .snapshot
                    .module_interface(module)
                    .and_then(|m| m.variables.get(key))
                else {
                    self.diagnostics.push(Diagnostic::error(
                        "XC-007",
                        self.id,
                        range,
                        message!["Unknown xVars key ", Part::single_quote(key), "."],
                    ));
                    continue;
                };
                let (actual, value_range) = self.property_value(checker, property, range);
                self.injected
                    .insert((module.clone(), variable.scoped_name.clone()));
                let members = match &variable.value_type {
                    ValueType::Unknown => continue,
                    ValueType::Union(m) => m.clone(),
                    ty => vec![ty.clone()],
                };
                let actual = constraint(checker, actual);
                let valid = alternatives(&actual).iter().all(|&actual| {
                    members.iter().any(|ty| {
                        let ValueType::Named(kind) = ty else {
                            return false;
                        };
                        let expected = checker.get_type_from_type_node(self.contracts[kind]);
                        accepts(checker, ty, expected, actual)
                    })
                });
                if !valid {
                    let mut diagnostic = Diagnostic::error(
                        if variable.scoped { "XC-008" } else { "XC-510" },
                        self.id,
                        value_range,
                        message![
                            "Value for ",
                            Part::single_quote(key),
                            " must be a CSS ",
                            Part::value_type(&variable.value_type),
                            "."
                        ],
                    );
                    if !variable.scoped {
                        diagnostic.severity = xcss_source::Severity::Warning;
                    }
                    diagnostic.related.push(variable.location.clone());
                    self.diagnostics.push(diagnostic);
                }
            }
        }
    }

    fn property_value(
        &self,
        checker: &mut Checker,
        symbol: P<Symbol>,
        range: TextRange,
    ) -> (P<Type>, TextRange) {
        // Fresh object literals widen their property values. Check the actual
        // initializer when it is part of this JSX expression, and the checked
        // property type for aliased maps and spreads from elsewhere.
        if let &[decl] = symbol.declarations()
            && decl.kind() == Kind::PropertyAssignment
            && ast::get_source_file_of_node(decl) == Some(self.file)
        {
            let value = decl.as_property_assignment().initializer();
            let value_range = self.range(value);
            if value_range.start >= range.start && value_range.end <= range.end {
                return (checker.get_type_at_location(value), value_range);
            }
        }
        (checker.get_type_of_symbol_exported(symbol), range)
    }

    fn range(&self, node: P<Node>) -> TextRange {
        node_range(self.file, node)
    }

    fn invalid_map(&mut self, range: TextRange) {
        self.diagnostics.push(Diagnostic::error(
            "XC-007",
            self.id,
            range,
            xcss_source::diagnostic_message![
                xcss_source::DiagnosticPart::code("xVars"),
                " requires a map with statically known variable alias keys."
            ],
        ));
    }

    fn invalid_class(&mut self, range: TextRange) {
        self.diagnostics.push(Diagnostic::error(
            "XC-009",
            self.id,
            range,
            xcss_source::diagnostic_message![
                "Typed variants are no longer supported in ",
                xcss_source::DiagnosticPart::code("xClass"),
                "; pass them to xVariant instead."
            ],
        ));
    }
}

fn constraint(checker: &mut Checker, ty: P<Type>) -> P<Type> {
    if ty.is_type_parameter() {
        checker
            .get_base_constraint_of_type_exported(ty)
            .unwrap_or(ty)
    } else {
        ty
    }
}

fn alternatives(ty: &P<Type>) -> &[P<Type>] {
    if ty.is_union() {
        ty.as_union_type().types()
    } else {
        std::slice::from_ref(ty)
    }
}

fn accepts(checker: &mut Checker, kind: &ValueType, expected: P<Type>, actual: P<Type>) -> bool {
    let actual = constraint(checker, actual);
    alternatives(&actual).iter().all(|&ty| {
        if ty.flags().intersects(TypeFlags::Nullable) {
            return ty.flags().intersects(TypeFlags::Undefined);
        }
        if ty.flags().intersects(TypeFlags::StringOrNumberLiteral)
            && let Some(literal) = ty.as_literal_type().value()
        {
            let value = match literal {
                LiteralValue::String(value) => value.to_owned(),
                LiteralValue::Number(value) => value.to_string(),
                _ => unreachable!(),
            };
            if ["inherit", "initial", "unset", "revert", "revert-layer"]
                .iter()
                .any(|keyword| value.trim().eq_ignore_ascii_case(keyword))
            {
                return true;
            }
            let inferred = infer_type(&value);
            return inferred != ValueType::Unknown && kind.accepts(&inferred)
                || value.trim() == "0" && matches!(kind, ValueType::Named(name) if name == "number" || name == "integer");
        }
        checker.is_type_assignable_to(ty, expected)
    })
}
