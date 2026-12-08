use super::*;

pub(super) fn validate(db: &mut Database) {
    let parsed: Vec<_> = db.files.values().cloned().collect();
    for parse in parsed {
        let file = &parse.source.id;
        for node in parse.tree.descendants() {
            if let Some(constant) = parse.constant(node) {
                check(
                    db,
                    file,
                    constant.range,
                    "Constant",
                    decode_identifier(constant.name).trim_start_matches('$'),
                    db.naming_conventions.constants,
                );
            }
            if let Some(group) = parse.variants(node) {
                check(
                    db,
                    file,
                    group.name_range,
                    "Variant group",
                    &decode_identifier(group.name),
                    db.naming_conventions.variant_groups,
                );
            }
            if node.kind == NodeKind::Rule {
                if !file.is_global() {
                    for (name, range, global) in xcss_syntax::selector_classes(&parse, node) {
                        if !global {
                            check(
                                db,
                                file,
                                range,
                                "Class",
                                &name,
                                db.naming_conventions.classes,
                            );
                        }
                    }
                }
                for state in parse.states(node) {
                    let key = state
                        .name
                        .split_once("--")
                        .map_or(state.name.as_str(), |(key, _)| key);
                    check(
                        db,
                        file,
                        state.range,
                        "Custom state",
                        key,
                        db.naming_conventions.states,
                    );
                }
            }
        }
    }
}

fn check(
    db: &mut Database,
    file: &FileId,
    range: TextRange,
    category: &str,
    name: &str,
    convention: NamingConvention,
) {
    if !convention.accepts(name) {
        db.error(
            "binding.naming-convention",
            file,
            range,
            message![
                format!("{category} "),
                Part::backtick(name),
                format!(" must use {}.", convention.description())
            ],
        );
    }
}
