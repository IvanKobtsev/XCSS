//! Owned component/prop graph. Checker objects never escape the program lifetime.
use crate::{
    Project,
    diagnostics::{node_range, project_file},
};
use std::collections::{BTreeMap, BTreeSet};
use tsrs_ast::{self as ast, Kind, Node, SymbolFlags};
use tsrs_checker::{Checker, LiteralValue, Type, TypeFlags};
use tsrs_compiler::{Context, Program};
use tsrs_core::P;
use xcss_analysis::AnalysisSnapshot;
use xcss_source::{Diagnostic, FileId, Location, Severity, TextRange};

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct Component(FileId, usize);
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct Vertex(Component, Option<String>);
struct Edge {
    from: Vertex,
    to: Vertex,
    weight: u32,
    origin: Option<FileId>,
    location: Location,
}
#[derive(Default)]
struct Inputs {
    classes: BTreeSet<FileId>,
    props: BTreeSet<String>,
}
struct ComponentData {
    name: String,
    location: Location,
    classes: BTreeSet<FileId>,
}
fn display_file(file: &FileId) -> &str {
    file.0
        .split_once("__xcss_project_root__/")
        .map_or(file.0.as_str(), |(_, path)| path)
}

fn function(node: P<Node>) -> bool {
    matches!(
        node.kind(),
        Kind::FunctionDeclaration
            | Kind::FunctionExpression
            | Kind::ArrowFunction
            | Kind::MethodDeclaration
    )
}
fn jsx(node: P<Node>) -> bool {
    matches!(
        node.kind(),
        Kind::JsxOpeningElement | Kind::JsxSelfClosingElement
    )
}
fn callback(node: P<Node>) -> bool {
    if !matches!(node.kind(), Kind::ArrowFunction | Kind::FunctionExpression) {
        return false;
    }
    let mut parent = node.parent();
    while let Some(node) = parent {
        match node.kind() {
            Kind::VariableDeclaration | Kind::ExportAssignment => return false,
            Kind::CallExpression | Kind::ParenthesizedExpression | Kind::AsExpression => {
                parent = node.parent()
            }
            _ => return true,
        }
    }
    true
}
fn contains_jsx(node: P<Node>) -> bool {
    jsx(node)
        || node
            .iter_children()
            .into_iter()
            .any(|n| (!function(n) || callback(n)) && contains_jsx(n))
}
fn identity(project: &Project, node: P<Node>) -> Option<Component> {
    let file = ast::get_source_file_of_node(node)?;
    Some(Component(
        project_file(project, file)?,
        node_range(file, node).start,
    ))
}
fn alternatives(ty: &P<Type>) -> &[P<Type>] {
    if ty.is_union() {
        ty.as_union_type().types()
    } else {
        std::slice::from_ref(ty)
    }
}
fn branded(checker: &mut Checker, ty: P<Type>) -> bool {
    let mut found = false;
    for &ty in alternatives(&ty) {
        if ty
            .flags()
            .intersects(TypeFlags::Nullable | TypeFlags::Never)
        {
            continue;
        }
        if ty.flags().intersects(TypeFlags::Any | TypeFlags::Unknown)
            || checker
                .get_property_of_type(ty, "__xcssClassName__")
                .is_none()
        {
            return false;
        }
        found = true;
    }
    found
}
fn class_modules(checker: &mut Checker, ty: P<Type>, out: &mut BTreeSet<FileId>) {
    for &ty in alternatives(&ty) {
        if let Some(marker) = checker.get_property_of_type(ty, "__xcssClassModule__") {
            let value = checker.get_type_of_symbol_exported(marker);
            if value.flags().intersects(TypeFlags::StringLiteral)
                && let Some(LiteralValue::String(module)) = value.as_literal_type().value()
            {
                out.insert(FileId(module.into()));
            }
        }
    }
}
fn parameter_owner(mut node: P<Node>, owner: P<Node>) -> bool {
    loop {
        if node.kind() == Kind::Parameter {
            return node.parent() == Some(owner);
        }
        if function(node) {
            return false;
        }
        let Some(parent) = node.parent() else {
            return false;
        };
        node = parent;
    }
}

// Trace expressions, not arbitrary calls: hooks and runtime helpers do not create edges.
fn inputs(checker: &mut Checker, node: P<Node>, owner: P<Node>, out: &mut Inputs, depth: usize) {
    if depth > 64 || ast::is_type_node(node) {
        return;
    }
    let node = ast::skip_parentheses(node);
    if node.kind() == Kind::PropertyAccessExpression {
        let access = node.as_property_access_expression();
        spread_inputs(
            checker,
            access.expression(),
            access.name().text(),
            owner,
            out,
            depth + 1,
        );
        return;
    }
    if node.kind() == Kind::ElementAccessExpression {
        let access = node.as_element_access_expression();
        if ast::is_string_literal_like(access.argument_expression()) {
            spread_inputs(
                checker,
                access.expression(),
                access.argument_expression().text(),
                owner,
                out,
                depth + 1,
            );
            return;
        }
        let ty = checker.get_type_at_location(node);
        class_modules(checker, ty, &mut out.classes);
    }
    if node.kind() == Kind::Identifier {
        if let Some(mut symbol) = checker.get_symbol_at_location_exported(node) {
            if symbol.flags().intersects(SymbolFlags::Alias) {
                symbol = checker.get_aliased_symbol(symbol);
            }
            for &decl in symbol.declarations() {
                if decl.kind() == Kind::BindingElement && parameter_owner(decl, owner) {
                    let binding = decl.as_binding_element();
                    if let Some(name) = binding.property_name().or(binding.name()) {
                        out.props.insert(name.text().into());
                    }
                } else if decl.kind() == Kind::BindingElement {
                    let binding = decl.as_binding_element();
                    if let Some(name) = binding.property_name().or(binding.name())
                        && let Some(variable) = decl.parent().and_then(|p| p.parent())
                        && variable.kind() == Kind::VariableDeclaration
                        && let Some(value) = variable.as_variable_declaration().initializer()
                    {
                        spread_inputs(checker, value, name.text(), owner, out, depth + 1);
                    }
                } else if decl.kind() == Kind::VariableDeclaration
                    && let Some(value) = decl.as_variable_declaration().initializer()
                {
                    inputs(checker, value, owner, out, depth + 1);
                }
            }
        }
        return;
    }
    if matches!(node.kind(), Kind::CallExpression | Kind::NewExpression) {
        return;
    }
    if node.kind() == Kind::ConditionalExpression {
        let c = node.as_conditional_expression();
        inputs(checker, c.when_true(), owner, out, depth + 1);
        inputs(checker, c.when_false(), owner, out, depth + 1);
        return;
    }
    if node.kind() == Kind::BinaryExpression {
        let b = node.as_binary_expression();
        inputs(checker, b.right(), owner, out, depth + 1);
        if b.operator_token().kind() != Kind::AmpersandAmpersandToken {
            inputs(checker, b.left(), owner, out, depth + 1);
        }
        return;
    }
    for child in node.iter_children() {
        if ast::is_expression_node(child)
            || matches!(
                child.kind(),
                Kind::SpreadElement
                    | Kind::PropertyAssignment
                    | Kind::ComputedPropertyName
                    | Kind::ShorthandPropertyAssignment
            )
        {
            inputs(checker, child, owner, out, depth + 1);
        }
    }
}

fn spread_inputs(
    checker: &mut Checker,
    expression: P<Node>,
    name: &str,
    owner: P<Node>,
    out: &mut Inputs,
    depth: usize,
) {
    if depth > 64 {
        return;
    }
    let expression = ast::skip_parentheses(expression);
    if expression.kind() == Kind::PropertyAccessExpression {
        let access = expression.as_property_access_expression();
        if access.expression().kind() == Kind::ThisKeyword && access.name().text() == "props" {
            out.props.insert(name.into());
            return;
        }
    }
    if let Some(symbol) = checker.get_symbol_at_location_exported(expression) {
        for &decl in symbol.declarations() {
            if decl.kind() == Kind::Parameter && parameter_owner(decl, owner) {
                out.props.insert(name.into());
                return;
            }
            if decl.kind() == Kind::VariableDeclaration
                && let Some(value) = decl.as_variable_declaration().initializer()
            {
                spread_inputs(checker, value, name, owner, out, depth + 1);
                return;
            }
        }
    }
    let ty = checker.get_type_at_location(expression);
    for &alternative in alternatives(&ty) {
        let Some(prop) = checker.get_property_of_type(alternative, name) else {
            continue;
        };
        // Only a runtime access to the generated styles dictionary introduces
        // classes. A prop annotated with typeof styles.foo is still forwarding.
        if prop.declarations().iter().any(|&d| {
            ast::get_source_file_of_node(d).is_some_and(|f| f.file_name().ends_with(".d.xcss.ts"))
        }) {
            let ty = checker.get_type_of_symbol_exported(prop);
            class_modules(checker, ty, &mut out.classes);
        }
        for &decl in prop.declarations() {
            if decl.kind() == Kind::PropertyAssignment {
                inputs(
                    checker,
                    decl.as_property_assignment().initializer(),
                    owner,
                    out,
                    depth + 1,
                );
            }
            if decl.kind() == Kind::ShorthandPropertyAssignment {
                let value = decl.as_shorthand_property_assignment().name();
                if let Some(symbol) = checker.get_shorthand_assignment_value_symbol(Some(decl)) {
                    for &d in symbol.declarations() {
                        if d.kind() == Kind::BindingElement && parameter_owner(d, owner) {
                            let binding = d.as_binding_element();
                            out.props
                                .insert(binding.property_name().unwrap_or(value).text().into());
                        }
                        if d.kind() == Kind::VariableDeclaration
                            && let Some(v) = d.as_variable_declaration().initializer()
                        {
                            inputs(checker, v, owner, out, depth + 1);
                        }
                    }
                }
            }
        }
    }
}

fn resolve_component(
    checker: &mut Checker,
    project: &Project,
    tag: P<Node>,
    depth: usize,
) -> Option<Component> {
    if depth > 32 {
        return None;
    }
    if function(tag) {
        return identity(project, tag);
    }
    let tag = ast::skip_parentheses(tag);
    if tag.kind() == Kind::CallExpression {
        return tag
            .as_call_expression()
            .arguments()
            .nodes()
            .iter()
            .find_map(|&n| resolve_component(checker, project, n, depth + 1));
    }
    let mut symbol = checker.get_symbol_at_location_exported(tag)?;
    if symbol.flags().intersects(SymbolFlags::Alias) {
        symbol = checker.get_aliased_symbol(symbol);
    }
    for &decl in symbol.declarations() {
        if matches!(decl.kind(), Kind::ClassDeclaration | Kind::ClassExpression)
            && let Some(render) = decl.iter_children().into_iter().find(|n| {
                n.kind() == Kind::MethodDeclaration
                    && n.iter_children()
                        .into_iter()
                        .any(|name| name.kind() == Kind::Identifier && name.text() == "render")
            })
        {
            return identity(project, render);
        }
        if function(decl) && decl.body().is_some() {
            return identity(project, decl);
        }
        if decl.kind() == Kind::VariableDeclaration
            && let Some(value) = decl.as_variable_declaration().initializer()
            && let Some(id) = resolve_component(checker, project, value, depth + 1)
        {
            return Some(id);
        }
    }
    None
}

fn visit_component(
    checker: &mut Checker,
    project: &Project,
    owner: P<Node>,
    node: P<Node>,
    id: &Component,
    classes: &mut BTreeSet<FileId>,
    edges: &mut Vec<Edge>,
) {
    if ast::is_type_node(node) {
        return;
    }
    if node != owner && function(node) && !callback(node) {
        return;
    }
    if ast::is_expression_node(node)
        && matches!(
            node.kind(),
            Kind::Identifier | Kind::PropertyAccessExpression | Kind::ElementAccessExpression
        )
    {
        let mut origins = Inputs::default();
        inputs(checker, node, owner, &mut origins, 0);
        classes.extend(origins.classes);
    }
    if jsx(node) {
        let (tag, attrs) = if node.kind() == Kind::JsxOpeningElement {
            let e = node.as_jsx_opening_element();
            (e.tag_name(), e.attributes())
        } else {
            let e = node.as_jsx_self_closing_element();
            (e.tag_name(), e.attributes())
        };
        let intrinsic = tag.kind() == Kind::Identifier
            && tag.text().starts_with(|c: char| c.is_ascii_lowercase());
        if !intrinsic {
            let target = resolve_component(checker, project, tag, 0)
                .unwrap_or(Component(FileId("<external>".into()), 0));
            let signature = checker.get_resolved_signature_exported(node);
            let props = signature
                .parameters()
                .first()
                .map(|&p| checker.get_type_of_symbol_exported(p));
            if let Some(props) = props {
                let mut candidates: BTreeMap<String, Vec<(P<Node>, bool)>> = BTreeMap::new();
                let mut overwritten = BTreeSet::new();
                for &attr in attrs.as_jsx_attributes().properties().nodes().iter().rev() {
                    if attr.kind() == Kind::JsxAttribute {
                        let a = attr.as_jsx_attribute();
                        let name = a.name().text().to_owned();
                        if !overwritten.insert(name.clone()) {
                            continue;
                        }
                        if let Some(value) = a
                            .initializer()
                            .filter(|n| n.kind() == Kind::JsxExpression)
                            .and_then(|n| n.as_jsx_expression().expression())
                        {
                            candidates.entry(name).or_default().push((value, false));
                        }
                    } else if attr.kind() == Kind::JsxSpreadAttribute {
                        let expression = attr.as_jsx_spread_attribute().expression();
                        let ty = checker.get_type_at_location(expression);
                        let mut names = BTreeSet::new();
                        for &alternative in alternatives(&ty) {
                            names.extend(
                                checker
                                    .get_properties_of_type(alternative)
                                    .iter()
                                    .map(|p| p.name().to_owned()),
                            );
                        }
                        for name in names {
                            if overwritten.contains(&name) {
                                continue;
                            }
                            candidates
                                .entry(name.clone())
                                .or_default()
                                .push((expression, true));
                            if alternatives(&ty).iter().all(|&alternative| {
                                checker
                                    .get_property_of_type(alternative, &name)
                                    .is_some_and(|p| !p.flags().intersects(SymbolFlags::Optional))
                            }) {
                                overwritten.insert(name);
                            }
                        }
                    }
                }
                for (name, values) in candidates {
                    let Some(prop) = checker.get_property_of_type(props, &name) else {
                        continue;
                    };
                    let ty = checker.get_type_of_symbol_exported(prop);
                    if !branded(checker, ty) {
                        continue;
                    }
                    let destination = Vertex(target.clone(), Some(name.clone()));
                    let file = ast::get_source_file_of_node(node).unwrap();
                    let location = Location {
                        file: id.0.clone(),
                        range: node_range(file, node),
                    };
                    for (value, spread) in values {
                        let mut value_inputs = Inputs::default();
                        if spread {
                            spread_inputs(checker, value, &name, owner, &mut value_inputs, 0);
                        } else {
                            inputs(checker, value, owner, &mut value_inputs, 0);
                        }
                        classes.extend(value_inputs.classes.iter().cloned());
                        for module in value_inputs.classes {
                            edges.push(Edge {
                                from: Vertex(id.clone(), None),
                                to: destination.clone(),
                                weight: 1,
                                origin: Some(module),
                                location: location.clone(),
                            });
                        }
                        for prop in value_inputs.props {
                            edges.push(Edge {
                                from: Vertex(id.clone(), Some(prop)),
                                to: destination.clone(),
                                weight: 0,
                                origin: None,
                                location: location.clone(),
                            });
                        }
                    }
                }
            }
        }
    }
    for child in node.iter_children() {
        visit_component(checker, project, owner, child, id, classes, edges);
    }
}

pub(crate) fn plan(
    program: &Program,
    project: &Project,
    snapshot: &AnalysisSnapshot,
) -> (BTreeMap<FileId, u32>, Vec<Diagnostic>) {
    let mut components = BTreeMap::new();
    let mut edges = Vec::new();
    let context = Context::default();
    for &file in program.source_files() {
        if file.file_name().contains("/node_modules/") || file.file_name().ends_with(".d.ts") {
            continue;
        }
        if project_file(project, file).is_none() {
            continue;
        }
        let mut checker = program.get_type_checker_for_file_exclusive(&context, file);
        let mut functions = Vec::new();
        fn collect(node: P<Node>, out: &mut Vec<P<Node>>) {
            if function(node) && !callback(node) && contains_jsx(node) {
                out.push(node);
            }
            for child in node.iter_children() {
                collect(child, out);
            }
        }
        collect(file.as_node(), &mut functions);
        for owner in functions {
            let Some(id) = identity(project, owner) else {
                continue;
            };
            let range = node_range(file, owner);
            let text = &project.files[&id.0].text()[range.start..range.end];
            let name = text
                .split(['\n', '{', '='])
                .next()
                .unwrap_or("component")
                .trim()
                .to_owned();
            let mut classes = BTreeSet::new();
            visit_component(
                &mut checker,
                project,
                owner,
                owner,
                &id,
                &mut classes,
                &mut edges,
            );
            classes.retain(|f| !f.is_global());
            components.insert(
                id.clone(),
                ComponentData {
                    name,
                    location: Location {
                        file: id.0.clone(),
                        range,
                    },
                    classes,
                },
            );
        }
    }
    let mut consumers: BTreeMap<FileId, Vec<Component>> = BTreeMap::new();
    for (id, data) in &components {
        for module in &data.classes {
            consumers
                .entry(module.clone())
                .or_default()
                .push(id.clone());
        }
    }
    let shared: BTreeSet<_> = consumers
        .iter()
        .filter(|(_, consumers)| consumers.iter().any(|c| c.0 != consumers[0].0))
        .map(|(m, _)| m.clone())
        .collect();
    let mut diagnostics = Vec::new();
    for module in &shared {
        let names = consumers[module]
            .iter()
            .map(|c| format!("{} ({})", components[c].name, display_file(&c.0)))
            .collect::<Vec<_>>()
            .join(", ");
        let mut d = Diagnostic::error(
            "XC-514",
            module,
            TextRange::default(),
            format!(
                "XCSS module '{}' is consumed by components in multiple source files: {names}. It is pinned to layer-0; split it into separate modules or make it global.",
                module.0
            ),
        );
        d.severity = Severity::Warning;
        d.related = consumers[module]
            .iter()
            .map(|c| components[c].location.clone())
            .collect();
        diagnostics.push(d);
    }
    edges.retain(|e| {
        e.origin
            .as_ref()
            .is_none_or(|m| !shared.contains(m) && !m.is_global())
    });
    let ports: BTreeSet<_> = edges
        .iter()
        .flat_map(|e| [e.from.clone(), e.to.clone()])
        .filter(|v| v.1.is_some())
        .collect();
    for port in ports {
        if let Some(data) = components.get(&port.0)
            && data.classes.iter().any(|m| !shared.contains(m))
        {
            edges.push(Edge {
                from: port.clone(),
                to: Vertex(port.0.clone(), None),
                weight: 0,
                origin: None,
                location: data.location.clone(),
            });
        }
    }
    let vertices: Vec<_> = edges
        .iter()
        .flat_map(|e| [e.from.clone(), e.to.clone()])
        .chain(components.keys().cloned().map(|c| Vertex(c, None)))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let indices: BTreeMap<_, _> = vertices
        .iter()
        .cloned()
        .enumerate()
        .map(|(i, v)| (v, i))
        .collect();
    let mut outgoing = vec![Vec::new(); vertices.len()];
    let mut incoming = vec![Vec::new(); vertices.len()];
    for (i, edge) in edges.iter().enumerate() {
        outgoing[indices[&edge.from]].push(i);
        incoming[indices[&edge.to]].push(i);
    }
    // Iterative Kosaraju: zero-weight forwarding cycles form a single graph vertex.
    let mut seen = vec![false; vertices.len()];
    let mut order = Vec::new();
    for root in 0..vertices.len() {
        let mut stack = vec![(root, false)];
        while let Some((v, finished)) = stack.pop() {
            if finished {
                order.push(v);
                continue;
            }
            if seen[v] {
                continue;
            }
            seen[v] = true;
            stack.push((v, true));
            for &e in &outgoing[v] {
                stack.push((indices[&edges[e].to], false));
            }
        }
    }
    let mut groups = vec![usize::MAX; vertices.len()];
    let mut count = 0;
    for &root in order.iter().rev() {
        if groups[root] != usize::MAX {
            continue;
        }
        let mut stack = vec![root];
        groups[root] = count;
        while let Some(v) = stack.pop() {
            for &e in &incoming[v] {
                let from = indices[&edges[e].from];
                if groups[from] == usize::MAX {
                    groups[from] = count;
                    stack.push(from);
                }
            }
        }
        count += 1;
    }
    let cyclic: BTreeSet<_> = edges
        .iter()
        .filter(|e| e.weight > 0 && groups[indices[&e.from]] == groups[indices[&e.to]])
        .map(|e| groups[indices[&e.from]])
        .collect();
    let mut reported = BTreeSet::new();
    for group in &cyclic {
        let cycle: Vec<_> = edges
            .iter()
            .filter(|e| groups[indices[&e.from]] == *group && groups[indices[&e.to]] == *group)
            .collect();
        let label = |vertex: &Vertex| {
            let name = components
                .get(&vertex.0)
                .map(|d| d.name.as_str())
                .unwrap_or("external component");
            format!(
                "{} ({}){}",
                name,
                display_file(&vertex.0.0),
                vertex
                    .1
                    .as_ref()
                    .map(|p| format!(".{p}"))
                    .unwrap_or_default()
            )
        };
        let description = cycle
            .iter()
            .filter(|e| e.origin.is_some() || e.from.1.is_some() && e.to.1.is_some())
            .map(|e| format!("{} -> {}", label(&e.from), label(&e.to)))
            .collect::<Vec<_>>()
            .join("; ");
        for edge in &cycle {
            if let Some(module) = &edge.origin
                && reported.insert(module.clone())
            {
                let mut d = Diagnostic::error(
                    "XC-010",
                    module,
                    TextRange::default(),
                    format!(
                        "Circular style passing prevents assigning a cascade level to '{}': {description}",
                        module.0
                    ),
                );
                d.related = cycle.iter().map(|e| e.location.clone()).collect();
                diagnostics.push(d);
            }
        }
    }
    let mut levels = vec![0u32; count];
    if cyclic.is_empty() {
        let mut dependencies = vec![0usize; count];
        let mut dependents = vec![Vec::new(); count];
        for edge in &edges {
            let from = groups[indices[&edge.from]];
            let to = groups[indices[&edge.to]];
            if from != to {
                dependencies[from] += 1;
                dependents[to].push((from, edge.weight));
            }
        }
        let mut ready: Vec<_> = (0..count).filter(|&i| dependencies[i] == 0).collect();
        while let Some(to) = ready.pop() {
            for &(from, weight) in &dependents[to] {
                levels[from] = levels[from].max(levels[to] + weight);
                dependencies[from] -= 1;
                if dependencies[from] == 0 {
                    ready.push(from);
                }
            }
        }
    }
    let mut result: BTreeMap<_, _> = snapshot
        .files()
        .filter(|m| !m.is_global())
        .cloned()
        .map(|m| (m, 0))
        .collect();
    if reported.is_empty() {
        for (component, data) in components {
            for module in data.classes {
                if !shared.contains(&module) {
                    let level = levels[groups[indices[&Vertex(component.clone(), None)]]];
                    let module_level = result.entry(module).or_default();
                    *module_level = (*module_level).max(level);
                }
            }
        }
    }
    (result, diagnostics)
}
