//! Resolve value default bindings once for checking, planning and editor features.
use crate::diagnostics::{node_range, styles_module};
use std::collections::BTreeMap;
use tsrs_ast::{Kind, Node, SourceFile};
use tsrs_checker::Checker;
use tsrs_core::P;
use xcss_analysis::AnalysisSnapshot;
use xcss_source::{Diagnostic, FileId, Location};

pub(crate) fn bindings(
    checker: &mut Checker,
    snapshot: &AnalysisSnapshot,
    file: P<SourceFile>,
) -> Vec<(FileId, P<Node>)> {
    let mut result = Vec::new();
    for &statement in file.statements().nodes() {
        if statement.kind() != Kind::ImportDeclaration {
            continue;
        }
        let import = statement.as_import_declaration();
        if import.module_specifier().text().contains('?') {
            continue;
        }
        let Some(clause) = import.import_clause() else {
            continue;
        };
        let clause = clause.as_import_clause();
        if clause.phase_modifier() == Kind::TypeKeyword {
            continue;
        }
        let mut names: Vec<_> = clause.name().into_iter().collect();
        if let Some(named) = clause
            .named_bindings()
            .filter(|n| n.kind() == Kind::NamedImports)
        {
            for &node in named.as_named_imports().elements().nodes() {
                let binding = node.as_import_specifier();
                if !binding.is_type_only()
                    && binding.property_name().unwrap_or(binding.name()).text() == "default"
                {
                    names.push(binding.name());
                }
            }
        }
        for name in names {
            if let Some(module) = styles_module(checker, snapshot, name) {
                result.push((module, name));
            }
        }
    }
    result
}

pub(crate) fn resolve(
    checker: &mut Checker,
    snapshot: &AnalysisSnapshot,
    file: P<SourceFile>,
    id: &FileId,
) -> (Option<FileId>, Vec<Diagnostic>) {
    let mut modules = BTreeMap::new();
    let mut diagnostics = Vec::new();
    let mut first: Option<Location> = None;
    for (module, binding) in bindings(checker, snapshot, file) {
        if modules.contains_key(&module) {
            continue;
        }
        let range = node_range(file, binding);
        if let Some(first) = &first {
            let mut diagnostic = Diagnostic::error(
                "XC-011",
                id,
                range,
                "A source file can connect to only one default-imported XCSS module.",
            );
            diagnostic.related.push(first.clone());
            diagnostics.push(diagnostic);
        } else {
            first = Some(Location {
                file: id.clone(),
                range,
            });
        }
        modules.insert(module, ());
    }
    (
        (modules.len() == 1).then(|| modules.into_keys().next().unwrap()),
        diagnostics,
    )
}
