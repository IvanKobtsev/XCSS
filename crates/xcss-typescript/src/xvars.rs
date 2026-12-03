use std::collections::{BTreeMap, BTreeSet};
use xcss_source::{DiagnosticPart as Part, diagnostic_message as message};

use tsrs_ast::{self as ast, Kind, Node, NodeFlags, SourceFile, Symbol, SymbolFlags};
use tsrs_checker::{Checker, LiteralValue, Type, TypeFlags};
use tsrs_compiler::{Context, Program};
use tsrs_core::P;
use xcss_analysis::{
    AnalysisSnapshot, DIMENSION_UNITS, VALUE_KINDS, ValueType, VariableContract, infer_type,
};
use xcss_source::{Diagnostic, FileId, TextRange};

use crate::Project;
use crate::diagnostics::{
    contextual_groups, node_range, project_file, string_type, styles_module, stylesheet,
    variable_member_error,
};

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ClassOrigin {
    pub module: FileId,
    pub class: String,
    pub variant_label: Option<String>,
}

#[derive(Default)]
pub struct ClassUsagePlan {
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
    let variables: BTreeMap<&str, Vec<(&FileId, &VariableContract)>> = snapshot
        .files()
        .flat_map(|file| {
            snapshot
                .module_interface(file)
                .into_iter()
                .flat_map(move |interface| {
                    interface
                        .variables
                        .values()
                        .map(move |variable| (file, variable))
                })
        })
        .fold(BTreeMap::new(), |mut map, (file, variable)| {
            map.entry(variable.scoped_name.as_str())
                .or_default()
                .push((file, variable));
            map
        });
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
        let imports = imported_modules(&mut checker, snapshot, file.as_node());
        let mut check = Check {
            imports,
            injected: &mut injected,
            file,
            id: &id,
            variables: &variables,
            contracts: &contracts,
            diagnostics: &mut diagnostics,
            snapshot,
            sites: sites.entry(id.clone()).or_insert_with(Vec::new),
        };
        // TS may suppress semantic diagnostics for JavaScript files with checkJs off.
        check.visit(&mut checker, file.as_node(), javascript.then_some(snapshot));
    }
    diagnostics.extend(snapshot.variable_diagnostics(&injected));
    let (cascade_levels, cascade_diagnostics) = crate::cascade::plan(program, project, snapshot);
    diagnostics.extend(cascade_diagnostics);
    ClassUsagePlan {
        cascade_levels,
        sites,
        diagnostics,
        injected_variables: injected,
    }
}

struct Check<'a> {
    file: P<SourceFile>,
    id: &'a FileId,
    variables: &'a BTreeMap<&'a str, Vec<(&'a FileId, &'a VariableContract)>>,
    imports: BTreeSet<FileId>,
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
        let mut labels = BTreeSet::new();
        if origins
            .iter()
            .any(|o| !labels.insert(o.variant_label.clone()))
        {
            self.invalid_class(range);
            return;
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
        if let Some(origins) = self
            .origins(checker, ty)
            .filter(|s| s.iter().any(|o| o.variant_label.is_some()))
        {
            self.variant_site(self.range(expression), origins);
            return;
        }
        if ty
            .flags()
            .intersects(TypeFlags::Object | TypeFlags::Intersection)
        {
            let number = checker.get_number_type();
            if let Some(element) = checker.get_index_type_of_type(ty, number)
                && let Some(origins) = self
                    .origins(checker, element)
                    .filter(|s| s.iter().any(|o| o.variant_label.is_some()))
            {
                self.variant_site(self.range(expression), origins);
                return;
            }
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

    fn variant_types(
        &self,
        checker: &mut Checker,
        ty: P<Type>,
        depth: usize,
    ) -> BTreeSet<ClassOrigin> {
        if depth > 32 {
            return BTreeSet::new();
        }
        if let Some(origins) = self.origins(checker, ty) {
            return origins
                .into_iter()
                .filter(|o| o.variant_label.is_some())
                .collect();
        }
        let mut origins = BTreeSet::new();
        for &alternative in alternatives(&ty) {
            if alternative
                .flags()
                .intersects(TypeFlags::Object | TypeFlags::Intersection)
            {
                let number = checker.get_number_type();
                if let Some(element) = checker.get_index_type_of_type(alternative, number) {
                    origins.extend(self.variant_types(checker, element, depth + 1));
                }
            }
        }
        origins
    }

    fn visit(
        &mut self,
        checker: &mut Checker,
        node: P<Node>,
        javascript: Option<&AnalysisSnapshot>,
    ) {
        if let Some(snapshot) = javascript
            && let Some(error) = variable_member_error(checker, snapshot, self.file, self.id, node)
        {
            self.diagnostics.push(error);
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
            self.attributes(checker, attributes, "xClass");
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
                            let origins = self.variant_types(checker, ty, 0);
                            let range = self.range(expression);
                            self.variant_site(range, origins);
                            if let Some(site) = self.sites.iter_mut().find(|s| s.range == range) {
                                site.props = true;
                            }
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
        if name == "xVars" {
            self.map(checker, ty, range, expression, 0);
        } else {
            if let Some(expression) = expression {
                self.variant_value(checker, expression, 0);
            } else if let Some(origins) = self.origins(checker, ty) {
                self.variant_site(range, origins);
            }
        }
    }

    fn origins(&self, checker: &mut Checker, ty: P<Type>) -> Option<BTreeSet<ClassOrigin>> {
        let ty = constraint(checker, ty);
        let mut result = BTreeSet::new();
        for &ty in alternatives(&ty) {
            if ty
                .flags()
                .intersects(TypeFlags::Nullable | TypeFlags::Never | TypeFlags::BooleanLike)
            {
                continue;
            }
            let groups = contextual_groups(checker, self.snapshot, ty);
            if !groups.is_empty() {
                for (module, group) in groups {
                    for class in self
                        .snapshot
                        .module_interface(&module)?
                        .variants
                        .get(group)?
                    {
                        if !self
                            .snapshot
                            .module_interface(&module)?
                            .classes
                            .contains(class)
                        {
                            continue;
                        }
                        result.insert(ClassOrigin {
                            module: module.clone(),
                            class: class.clone(),
                            variant_label: Some(class.clone()),
                        });
                    }
                }
                continue;
            }
            let marker = checker.get_property_of_type(ty, "__xcssClassExport__")?;
            let mut found = false;
            for &decl in marker.declarations() {
                if decl.kind() == Kind::PropertySignature
                    && let Some(module) = stylesheet(self.snapshot, decl)
                    && let Some(class) = decl
                        .as_property_signature_declaration()
                        .type_()
                        .and_then(string_type)
                {
                    found = true;
                    result.insert(ClassOrigin {
                        module,
                        class: class.into(),
                        variant_label: None,
                    });
                }
            }
            if !found {
                return None;
            }
        }
        Some(result)
    }

    fn map(
        &mut self,
        checker: &mut Checker,
        ty: P<Type>,
        range: TextRange,
        expression: Option<P<Node>>,
        depth: usize,
    ) {
        if depth < 64
            && let Some(expression) = expression
        {
            let expression = ast::skip_parentheses(expression);
            let inner = match expression.kind() {
                Kind::AsExpression => Some(expression.as_as_expression().expression()),
                Kind::SatisfiesExpression => {
                    Some(expression.as_satisfies_expression().expression())
                }
                Kind::NonNullExpression => Some(expression.as_non_null_expression().expression()),
                _ => None,
            };
            if let Some(inner) = inner {
                self.map(checker, ty, range, Some(inner), depth + 1);
                return;
            }
            if expression.kind() == Kind::Identifier
                && let Some(symbol) = checker.get_symbol_at_location_exported(expression)
                && let Some(decl) = symbol.value_declaration()
                && const_variable(decl)
                && let Some(value) = decl.as_variable_declaration().initializer()
            {
                self.map(checker, ty, range, Some(value), depth + 1);
                return;
            }
            if expression.kind() == Kind::ObjectLiteralExpression {
                let properties = expression
                    .as_object_literal_expression()
                    .properties()
                    .nodes();
                let mut missing = false;
                let mut other_dynamic = false;
                for &property in properties {
                    if property.kind() == Kind::PropertyAssignment {
                        let name = property.as_property_assignment().name();
                        if name.kind() == Kind::ComputedPropertyName {
                            let key = name.as_computed_property_name().expression();
                            if variable_member_error(
                                checker,
                                self.snapshot,
                                self.file,
                                self.id,
                                key,
                            )
                            .is_some()
                            {
                                missing = true;
                            } else {
                                let key_type = checker.get_type_at_location(key);
                                other_dynamic |= !key_type.flags().intersects(
                                    TypeFlags::StringLiteral | TypeFlags::NumberLiteral,
                                );
                            }
                        }
                    } else {
                        other_dynamic = true;
                    }
                }
                if missing && !other_dynamic {
                    self.map_properties(checker, ty, range, true);
                    return;
                }
            }
        }
        self.map_properties(checker, ty, range, false);
    }

    fn map_properties(
        &mut self,
        checker: &mut Checker,
        ty: P<Type>,
        range: TextRange,
        missing_key: bool,
    ) {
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
            if !missing_key && !checker.get_index_infos_of_type_exported(ty).is_empty() {
                self.invalid_map(range);
            }
            for &property in checker.get_properties_of_type_exported(ty) {
                let key = property.name();
                if !key.starts_with("--") {
                    self.diagnostics.push(Diagnostic::error(
                        "XC-007",
                        self.id,
                        range,
                        "xVars keys must be CSS custom-property names.",
                    ));
                    continue;
                }
                let (actual, value_range) = self.property_value(checker, property, range);
                let Some(variables) = self.variables.get(key) else {
                    continue;
                };
                for (module, variable) in variables
                    .iter()
                    .filter(|(module, _)| self.imports.contains(*module))
                {
                    self.injected.insert(((*module).clone(), key.into()));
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
                " requires a map with statically known custom-property keys."
            ],
        ));
    }

    fn invalid_class(&mut self, range: TextRange) {
        self.diagnostics.push(Diagnostic::error(
            "XC-009",
            self.id,
            range,
            xcss_source::diagnostic_message![
                "An ",
                xcss_source::DiagnosticPart::code("xClass"),
                " variant label refers to more than one stylesheet in this expression."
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

fn const_variable(node: P<Node>) -> bool {
    node.kind() == Kind::VariableDeclaration
        && node
            .parent()
            .is_some_and(|parent| parent.flags().intersects(NodeFlags::Const))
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

fn imported_modules(
    checker: &mut Checker,
    snapshot: &AnalysisSnapshot,
    node: P<Node>,
) -> BTreeSet<FileId> {
    let mut modules = BTreeSet::new();
    if node.kind() == Kind::ImportDeclaration {
        let specifier = node.as_import_declaration().module_specifier();
        if let Some(symbol) = checker.get_symbol_at_location_exported(specifier) {
            for &declaration in symbol.declarations() {
                if let Some(module) = stylesheet(snapshot, declaration) {
                    modules.insert(module);
                }
            }
        }
    }
    node.for_each_child(&mut |child| {
        modules.extend(imported_modules(checker, snapshot, child));
        false
    });
    modules
}
