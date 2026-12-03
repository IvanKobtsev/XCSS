//! Type information for original-source completion, independent of edited names.
use super::*;

pub(super) fn expected(parse: &ParseResult, editing: TextRange) -> ValueType {
    let Some(declaration) = parse
        .tree
        .descendants()
        .filter_map(|n| parse.declaration(n))
        .find(|d| d.value.range.start <= editing.start && editing.end <= d.value.range.end)
    else {
        return ValueType::Unknown;
    };
    let property = decode_identifier(declaration.property);
    if property.starts_with("--") || variable_inference::unordered(&property) {
        return ValueType::Unknown;
    }
    // Replace explicit casts with the hole; their syntax is not part of CSS.
    let mut hole = declaration
        .value
        .descendants()
        .into_iter()
        .filter(|v| v.range.start <= editing.start && editing.end <= v.range.end)
        .filter(|v| matches!(v.kind, ValueKind::Annotation { .. }))
        .max_by_key(|v| v.range.end - v.range.start)
        .map_or(editing, |v| v.range);
    let value = declaration.value.range;
    // Unfinished function AST ranges may end at the function name. Tokens retain
    // the entire edit slot, so use them to recover var() wrappers at EOF too.
    let tokens: Vec<_> = parse
        .tokens
        .iter()
        .filter(|t| {
            t.range.start >= value.start
                && t.range.end <= value.end
                && !matches!(t.kind, TokenKind::Whitespace | TokenKind::Comment)
        })
        .collect();
    let mut removals = vec![];
    for (i, token) in tokens.iter().enumerate() {
        if !decode_identifier(parse.slice(token.range)).eq_ignore_ascii_case("var")
            || !tokens.get(i + 1).is_some_and(|next| {
                parse.slice(next.range) == "(" && token.range.end == next.range.start
            })
        {
            continue;
        }
        let mut depth = 0;
        let mut end = value.end;
        let mut close = value.end;
        let mut comma = None;
        for token in &tokens[i + 1..] {
            match parse.slice(token.range) {
                "(" => depth += 1,
                ")" => {
                    depth -= 1;
                    if depth == 0 {
                        close = token.range.start;
                        end = token.range.end;
                        break;
                    }
                }
                "," if depth == 1 && comma.is_none() => comma = Some(token.range),
                _ => {}
            }
        }
        if token.range.start <= editing.start && editing.end <= end {
            if let Some(comma) = comma.filter(|comma| comma.end <= editing.start) {
                // Unwrap a fallback instead of erasing it, so e.g. rgb() and
                // arithmetic inside the fallback retain their argument types.
                removals.push(TextRange::new(token.range.start, comma.end));
                removals.push(TextRange::new(close, end));
            } else if end - token.range.start > hole.end - hole.start {
                hole = TextRange::new(token.range.start, end);
            }
        }
    }
    // Parse a standalone value with a real hole token, so empty slots and lone
    // sigils have exactly the same behavior as complete references.
    let prefix = format!(".completion {{ {property}: ");
    let marker = "--xcss-completion";
    removals.retain(|r| r.start < r.end && (r.end <= hole.start || r.start >= hole.end));
    removals.push(hole);
    removals.sort_by_key(|r| r.start);
    let mut text = prefix;
    let mut cursor = value.start;
    let mut start = 0;
    for range in removals {
        text.push_str(parse.slice(TextRange::new(cursor, range.start)));
        if range == hole {
            start = text.len();
            text.push_str(marker);
        }
        cursor = range.end;
    }
    text.push_str(parse.slice(TextRange::new(cursor, value.end)));
    text.push_str("; }");
    let temporary = xcss_syntax::parse(Arc::new(SourceFile::new(parse.source.id.clone(), 0, text)));
    let Some(declaration) = temporary
        .tree
        .descendants()
        .find_map(|n| temporary.declaration(n))
    else {
        return ValueType::Unknown;
    };
    let ty = variable_inference::contextual(
        &temporary,
        &property,
        &declaration.value,
        TextRange::new(start, start + marker.len()),
    );
    // The grammar matcher enumerates length and percentage separately; the
    // combined type must also accept candidates declared length-percentage.
    if let ValueType::Union(members) = &ty
        && members.contains(&ValueType::named("length"))
        && members.contains(&ValueType::named("percentage"))
    {
        return ValueType::union(
            members
                .iter()
                .filter(|t| {
                    **t != ValueType::named("length") && **t != ValueType::named("percentage")
                })
                .cloned()
                .chain([ValueType::named("length-percentage")]),
        );
    }
    ty
}

pub(super) fn variable_type(
    db: &Database,
    file: &FileId,
    variable: &VariableContract,
    editing: TextRange,
) -> ValueType {
    if variable.declared || !variable.uses.iter().any(|at| at.range == editing) {
        return variable.value_type.clone();
    }
    let Some(parse) = db.files.get(file) else {
        return ValueType::Unknown;
    };
    let name = decode_identifier(parse.slice(variable.location.range));
    let mut annotations = vec![];
    let mut constraints = vec![];
    for node in parse.tree.descendants() {
        for value in parse.values(node) {
            let mut found = vec![];
            variables::uses(&value, &mut found);
            for (candidate, range, hole, annotation) in found {
                if candidate != name || range == editing {
                    continue;
                }
                if let Some(annotation) = annotation {
                    let cleaned = types::without_comments(&annotation);
                    let names: Vec<_> = cleaned.split('|').map(str::trim).collect();
                    annotations.push(if names.iter().all(|name| VALUE_KINDS.contains(name)) {
                        ValueType::union(names.into_iter().map(ValueType::named))
                    } else {
                        ValueType::Unknown
                    });
                }
                if let Some(d) = parse.declaration(node) {
                    constraints.push(variable_inference::contextual(
                        parse,
                        &decode_identifier(d.property),
                        &value,
                        hole,
                    ));
                }
            }
        }
    }
    if let Some(first) = annotations.first() {
        return if annotations.iter().all(|t| t == first) {
            first.clone()
        } else {
            ValueType::Unknown
        };
    }
    let mut ty = ValueType::Unknown;
    for constraint in constraints {
        let Some(combined) = variables::intersect(&ty, &constraint) else {
            return ValueType::Unknown;
        };
        ty = combined;
    }
    ty
}

pub(super) fn global_types(db: &Database) -> BTreeMap<String, ValueType> {
    let mut types: BTreeMap<String, Vec<ValueType>> = BTreeMap::new();
    for (file, parse) in db.files.iter().filter(|(file, _)| file.is_global()) {
        let roots: BTreeSet<_> = variables::root_declarations(parse, &parse.tree, false)
            .into_iter()
            .map(|(_, location)| location.range.start)
            .collect();
        for d in parse
            .tree
            .descendants()
            .filter_map(|n| parse.declaration(n))
            .filter(|d| roots.contains(&d.property_range.start))
        {
            let name = decode_identifier(d.property);
            if db.local(file, &name, SymbolKind::Variable).is_some() {
                continue;
            }
            types
                .entry(name)
                .or_default()
                .push(expression_type(db, file, &d.value));
        }
    }
    types
        .into_iter()
        .map(|(name, types)| (name, ValueType::union(types)))
        .collect()
}
