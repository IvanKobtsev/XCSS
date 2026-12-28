use super::*;
use xcss_source::Severity;

pub(super) fn warning(
    db: &mut Database,
    code: &'static str,
    location: &Location,
    text: String,
    related: Vec<Location>,
) {
    let mut diagnostic = Diagnostic::error(code, &location.file, location.range, text);
    diagnostic.severity = Severity::Warning;
    diagnostic.related = related;
    db.diagnostics.push(diagnostic);
}
fn annotation_type(db: &mut Database, location: &Location, annotation: &str) -> ValueType {
    let cleaned = types::without_comments(annotation);
    let names: Vec<_> = cleaned.split('|').map(str::trim).collect();
    if names.iter().any(|name| !VALUE_KINDS.contains(name)) {
        db.error(
            "type.unknown-type",
            &location.file,
            location.range,
            "Expected a supported CSS type or union after as",
        );
        return ValueType::Unknown;
    }
    ValueType::union(names.into_iter().map(ValueType::named))
}
pub(super) fn uses(value: &Value, out: &mut Vec<(String, TextRange, TextRange, Option<String>)>) {
    match &value.kind {
        ValueKind::Annotation {
            value: inner,
            annotation,
        } => {
            if let ValueKind::CustomProperty(name) = &inner.kind {
                out.push((
                    name.clone(),
                    inner.range,
                    value.range,
                    Some(annotation.clone()),
                ));
            }
        }
        ValueKind::CustomProperty(name) => out.push((name.clone(), value.range, value.range, None)),
        ValueKind::Function { name, arguments } if name.eq_ignore_ascii_case("var") => {
            if let Some(Value {
                kind: ValueKind::CustomProperty(name),
                range,
            }) = arguments.first()
            {
                out.push((name.clone(), *range, value.range, None));
                for argument in arguments.iter().skip(1) {
                    uses(argument, out);
                }
            }
        }
        ValueKind::Function { arguments, .. }
        | ValueKind::Call { arguments, .. }
        | ValueKind::Group(arguments)
        | ValueKind::Sequence(arguments) => {
            for argument in arguments {
                uses(argument, out);
            }
        }
        _ => {}
    }
}
pub(super) fn intersect(a: &ValueType, b: &ValueType) -> Option<ValueType> {
    if *a == ValueType::Unknown {
        return Some(b.clone());
    }
    if *b == ValueType::Unknown {
        return Some(a.clone());
    }
    let members = match a {
        ValueType::Union(members) => members.clone(),
        _ => vec![a.clone()],
    };
    let other = match b {
        ValueType::Union(members) => members.clone(),
        _ => vec![b.clone()],
    };
    let mut result = vec![];
    for a in &members {
        for b in &other {
            if a.accepts(b) {
                result.push(b.clone());
            } else if b.accepts(a) {
                result.push(a.clone());
            }
        }
    }
    (!result.is_empty()).then(|| ValueType::union(result))
}
#[derive(Default)]
struct Raw {
    declarations: Vec<Location>,
    initial: Vec<ValueType>,
    uses: Vec<Location>,
    constraints: Vec<(Location, ValueType)>,
    annotations: Vec<(Location, ValueType)>,
}
fn validate_negation(db: &mut Database, parse: &ParseResult, value: &Value) {
    for parent in value.descendants() {
        let parts = match &parent.kind {
            ValueKind::Sequence(parts) | ValueKind::Group(parts) => parts,
            ValueKind::Function { name, arguments } if !name.eq_ignore_ascii_case("url") => {
                arguments
            }
            _ => continue,
        };
        for (i, part) in parts.iter().enumerate() {
            let ValueKind::CustomProperty(name) = &part.kind else {
                continue;
            };
            if i == 0
                && matches!(&parent.kind, ValueKind::Function { name, .. } if name.eq_ignore_ascii_case("var"))
            {
                continue;
            }
            let (range, variable) = if parse.slice(part.range).starts_with("---") {
                (part.range, &name[1..])
            } else if i > 0
                && matches!(parts[i - 1].kind, ValueKind::Operator('-'))
                && (i == 1
                    || matches!(parts[i - 2].kind, ValueKind::Operator(_))
                    || parse.slice(parts[i - 2].range) == ",")
            {
                (
                    TextRange::new(parts[i - 1].range.start, part.range.end),
                    name.as_str(),
                )
            } else {
                continue;
            };
            db.error(
                "syntax.variable-negation",
                &parse.source.id,
                range,
                format!("Wrap the CSS variable in parentheses to negate it. Use -({variable})"),
            );
        }
    }
}

pub(super) fn analyze(db: &mut Database) {
    let parsed: Vec<_> = db.files.values().cloned().collect();
    let mut globals = BTreeSet::new();
    for parse in &parsed {
        for (name, location) in root_declarations(parse, &parse.tree, false) {
            if parse.source.id.is_global() {
                if db
                    .local(&parse.source.id, &name, SymbolKind::Variable)
                    .is_none()
                {
                    globals.insert(name);
                }
            } else {
                warning(db, "XC-507", &location,
                    "A :root variable in a non-global file is available only to this module's analysis. Move it to a *.global.xcss file to make it a project-wide variable.".into(), vec![]);
            }
        }
    }
    db.global_variables = globals.clone();
    for parse in parsed {
        let file = &parse.source.id;
        let mut raw = BTreeMap::<String, Raw>::new();
        for node in parse.tree.descendants() {
            if let Some(decl) = parse.declaration(node) {
                let name = decode_identifier(decl.property);
                if name.starts_with("--") {
                    let entry = raw.entry(name).or_default();
                    entry.declarations.push(Location {
                        file: file.clone(),
                        range: decl.property_range,
                    });
                    entry.initial.push(expression_type(db, file, &decl.value));
                }
            }
            for value in parse.values(node) {
                validate_negation(db, &parse, &value);
                let mut found = vec![];
                uses(&value, &mut found);
                for (name, range, hole, annotation) in found {
                    let location = Location {
                        file: file.clone(),
                        range,
                    };
                    let entry = raw.entry(name).or_default();
                    if !entry.uses.contains(&location) {
                        entry.uses.push(location.clone());
                    }
                    if let Some(annotation) = annotation {
                        let ty = annotation_type(db, &location, &annotation);
                        entry.annotations.push((location.clone(), ty));
                    }
                    if let Some(decl) = parse.declaration(node)
                        && !decode_identifier(decl.property).starts_with("--")
                    {
                        entry.constraints.push((
                            location,
                            variable_inference::contextual(
                                &parse,
                                &decode_identifier(decl.property),
                                &value,
                                hole,
                            ),
                        ));
                    }
                }
            }
        }
        for symbol in db
            .symbols
            .iter()
            .filter(|s| s.location.file == *file && s.kind == SymbolKind::Variable)
        {
            raw.entry(symbol.name.clone())
                .or_default()
                .declarations
                .insert(0, symbol.location.clone());
        }
        let mut exports: BTreeMap<String, VariableContract> = BTreeMap::new();
        for (name, entry) in raw {
            let scoped = db
                .local(file, &name, SymbolKind::Variable)
                .map(|id| db.symbols[id.0].clone());
            if scoped.is_none()
                && globals.contains(&name)
                && (entry.declarations.is_empty() || file.is_global())
            {
                continue;
            }
            let location = entry
                .declarations
                .first()
                .or(entry.uses.first())
                .unwrap()
                .clone();
            let declared = !entry.declarations.is_empty();
            let mut ty = if let Some(symbol) = &scoped {
                symbol.value_type.clone()
            } else if declared {
                ValueType::union(entry.initial)
            } else {
                ValueType::Unknown
            };
            if scoped.is_some() {
                for (at, annotation) in &entry.annotations {
                    if *annotation != ty {
                        warning(
                            db,
                            "XC-509",
                            at,
                            format!(
                                "Type annotation for {name} conflicts with its @vars declaration ({ty})."
                            ),
                            vec![location.clone()],
                        );
                    }
                }
            }
            if scoped.is_none() && !entry.annotations.is_empty() {
                ty = entry.annotations[0].1.clone();
                for (at, annotation) in &entry.annotations[1..] {
                    if *annotation != ty {
                        warning(
                            db,
                            "XC-509",
                            at,
                            format!("Conflicting type annotations for {name}."),
                            vec![entry.annotations[0].0.clone()],
                        );
                    }
                }
            }
            let infer_from_uses = !declared && entry.annotations.is_empty();
            let mut conflict = false;
            for (at, constraint) in &entry.constraints {
                if *constraint == ValueType::Unknown {
                    continue;
                }
                if infer_from_uses {
                    if let Some(combined) = intersect(&ty, constraint) {
                        ty = combined;
                    } else {
                        conflict = true;
                        warning(
                            db,
                            "XC-509",
                            at,
                            format!(
                                "Variable {name} has incompatible type requirements ({ty} and {constraint})."
                            ),
                            entry.uses.iter().filter(|l| *l != at).cloned().collect(),
                        );
                    }
                } else if ty != ValueType::Unknown && !constraint.accepts(&ty) {
                    warning(
                        db,
                        "XC-509",
                        at,
                        format!(
                            "Variable {name} has type {ty}, which is incompatible with this use ({constraint})."
                        ),
                        vec![location.clone()],
                    );
                }
            }
            if conflict {
                ty = ValueType::Unknown;
            }
            if ty == ValueType::Unknown && !conflict {
                warning(
                    db,
                    "XC-508",
                    &location,
                    format!("Cannot infer the type of {name}; annotate a use as ({name} as type)."),
                    vec![],
                );
            }
            let mut parts = name
                .trim_start_matches("--")
                .split('-')
                .filter(|p| !p.is_empty());
            let mut key = parts.next().unwrap_or_default().to_owned();
            for part in parts {
                let mut chars = part.chars();
                key.extend(chars.next().unwrap().to_uppercase());
                key.push_str(chars.as_str());
            }
            if let Some(previous) = exports.get(&key) {
                db.error(
                    "vars.duplicate-export",
                    file,
                    location.range,
                    format!("Variables produce the same export key {key}."),
                );
                db.diagnostics
                    .last_mut()
                    .unwrap()
                    .related
                    .push(previous.location.clone());
                continue;
            }
            exports.insert(
                key,
                VariableContract {
                    scoped_name: if scoped.is_some() {
                        db.names
                            .get("variable", &name, &file.0)
                            .unwrap_or(&name)
                            .to_owned()
                    } else {
                        name
                    },
                    value_type: ty,
                    location,
                    declarations: entry.declarations,
                    uses: entry.uses,
                    declared,
                    scoped: scoped.is_some(),
                },
            );
        }
        db.interfaces.entry(file.clone()).or_default().variables = exports;
    }
}

pub(super) fn root_declarations(
    parse: &ParseResult,
    node: &Node,
    root: bool,
) -> Vec<(String, Location)> {
    if node.kind == NodeKind::Raw {
        return vec![];
    }
    let root = if node.kind == NodeKind::Rule {
        xcss_syntax::targets_root(parse, node)
    } else if node.kind == NodeKind::AtRule {
        root && [
            "@media",
            "@supports",
            "@container",
            "@layer",
            "@starting-style",
            "@unlayered",
        ]
        .iter()
        .any(|name| parse.slice(node.header).trim_start().starts_with(name))
    } else {
        root
    };
    let mut declarations = vec![];
    if root && let Some(decl) = parse.declaration(node) {
        let name = decode_identifier(decl.property);
        if name.starts_with("--") {
            declarations.push((
                name,
                Location {
                    file: parse.source.id.clone(),
                    range: decl.property_range,
                },
            ));
        }
    }
    for child in &node.children {
        declarations.extend(root_declarations(parse, child, root));
    }
    declarations
}
