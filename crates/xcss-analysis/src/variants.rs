use super::*;
use xcss_source::{DiagnosticPart as Part, diagnostic_message as message};

/// The static contract of an XCSS module, independent of CSS generation.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ModuleInterface {
    pub classes: BTreeSet<String>,
    pub variants: BTreeMap<String, Vec<String>>,
    pub class_locations: BTreeMap<String, Vec<Location>>,
    pub variant_locations: BTreeMap<String, VariantLocations>,
    pub variables: BTreeMap<String, VariableContract>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VariableContract {
    pub scoped_name: String,
    pub value_type: ValueType,
    pub location: Location,
    pub declarations: Vec<Location>,
    pub uses: Vec<Location>,
    pub declared: bool,
    pub scoped: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VariantLocations {
    pub group: Location,
    pub members: BTreeMap<String, Location>,
}

#[derive(Clone)]
struct Content {
    file: FileId,
    nodes: Vec<Node>,
    parent: Option<Box<Content>>,
    stack: Vec<SymbolId>,
}

fn classes(
    db: &Database,
    file: &FileId,
    nodes: &[Node],
    stack: &mut Vec<SymbolId>,
    out: &mut BTreeMap<String, Vec<Location>>,
    content: Option<&Content>,
    count: &mut usize,
) {
    let parse = &db.files[file];
    for node in nodes {
        *count += 1;
        if *count > 100_000 {
            return;
        }
        match node.kind {
            NodeKind::Injection | NodeKind::Util | NodeKind::Raw => continue,
            NodeKind::Rule => {
                for (name, range, global) in xcss_syntax::selector_classes(parse, node) {
                    if global {
                        continue;
                    }
                    let locations = out.entry(name).or_default();
                    let location = Location {
                        file: file.clone(),
                        range,
                    };
                    if !locations.contains(&location) {
                        locations.push(location);
                    }
                }
            }
            NodeKind::Call => {
                if let Some(call) = parse.call(node)
                    && let Some(target) = db
                        .references
                        .iter()
                        .find(|r| r.location.file == *file && r.location.range == call.name_range)
                        .and_then(|r| r.target)
                    && !stack.contains(&target)
                    && stack.len() < 128
                {
                    let symbol = &db.symbols[target.0];
                    let source = &db.files[&symbol.location.file];
                    if let Some(definition) = source.tree.descendants().find(|n| {
                        source
                            .injection(n)
                            .is_some_and(|i| i.name_range == symbol.location.range)
                    }) {
                        let supplied = node.block.map(|_| Content {
                            file: file.clone(),
                            nodes: node.children.clone(),
                            parent: content.cloned().map(Box::new),
                            stack: stack.clone(),
                        });
                        stack.push(target);
                        classes(
                            db,
                            &symbol.location.file,
                            &definition.children,
                            stack,
                            out,
                            supplied.as_ref(),
                            count,
                        );
                        stack.pop();
                    }
                }
                continue;
            }
            NodeKind::Content => {
                if let Some(content) = content {
                    classes(
                        db,
                        &content.file,
                        &content.nodes,
                        &mut content.stack.clone(),
                        out,
                        content.parent.as_deref(),
                        count,
                    );
                }
                continue;
            }
            _ => {}
        }
        classes(db, file, &node.children, stack, out, content, count);
    }
}

pub(super) fn analyze(db: &mut Database) {
    let files: Vec<_> = db.files.keys().cloned().collect();
    for file in files {
        let parse = db.files[&file].clone();
        let mut interface = db.interfaces.remove(&file).unwrap_or_default();
        classes(
            db,
            &file,
            &parse.tree.children,
            &mut Vec::new(),
            &mut interface.class_locations,
            None,
            &mut 0,
        );
        interface.classes = interface.class_locations.keys().cloned().collect();

        let top: BTreeSet<_> = parse.tree.children.iter().map(|n| n.range.start).collect();
        for node in parse
            .tree
            .descendants()
            .filter(|n| n.kind == NodeKind::Variants)
        {
            if !top.contains(&node.range.start) {
                db.error(
                    "variants.placement",
                    &file,
                    node.header,
                    xcss_source::diagnostic_message![
                        xcss_source::DiagnosticPart::code("@variants"),
                        " must be top-level"
                    ],
                );
                continue;
            }
            let Some(group) = parse.variants(node) else {
                continue;
            };
            let name = decode_identifier(group.name);
            if interface.variants.contains_key(&name) {
                db.error(
                    "variants.duplicate-group",
                    &file,
                    group.name_range,
                    message!["Duplicate variant group ", Part::backtick(&name)],
                );
                continue;
            }
            let mut members = Vec::new();
            let mut locations = VariantLocations {
                group: Location {
                    file: file.clone(),
                    range: group.name_range,
                },
                members: BTreeMap::new(),
            };
            for (member, range) in group.members {
                let member = decode_identifier(member);
                if members.contains(&member) {
                    db.error(
                        "variants.duplicate-member",
                        &file,
                        range,
                        message!["Duplicate variant ", Part::backtick(&member)],
                    );
                }
                if !interface.classes.contains(&member) {
                    db.error(
                        "variants.unknown-class",
                        &file,
                        range,
                        message![
                            "Variant ",
                            Part::backtick(&member),
                            " is not an exported local class"
                        ],
                    );
                }
                locations
                    .members
                    .entry(member.clone())
                    .or_insert_with(|| Location {
                        file: file.clone(),
                        range,
                    });
                members.push(member);
            }
            interface.variant_locations.insert(name.clone(), locations);
            interface.variants.insert(name, members);
        }
        db.interfaces.insert(file, interface);
    }
}
