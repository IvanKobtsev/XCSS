//! Resolve external variant contracts using the same TS project as consumer checking.
use super::{Project, with_program};
use std::sync::Arc;
use tsrs_ast::{self as ast, Kind, Node, Symbol, SymbolFlags};
use tsrs_checker::{Checker, LiteralValue, TypeFlags};
use tsrs_compiler::Context;
use tsrs_core::P;
use xcss_analysis::{AnalysisSnapshot, ExternalVariants, VariantResolutions};
use xcss_source::{FileId, Location, SourceFile};

fn location(node: P<Node>) -> Option<Location> {
    let file = ast::get_source_file_of_node(node)?;
    Some(Location {
        file: FileId(file.file_name().trim_start_matches('/').to_owned()),
        range: super::diagnostics::node_range(file, node),
    })
}

fn enum_declarations(checker: &mut Checker, mut symbol: P<Symbol>, depth: usize) -> Vec<P<Node>> {
    if depth > 64 {
        return Vec::new();
    }
    if symbol.flags().intersects(SymbolFlags::Alias) {
        symbol = checker.get_aliased_symbol(symbol);
    }
    let mut result = Vec::new();
    for &declaration in symbol.declarations() {
        if declaration.kind() == Kind::EnumDeclaration {
            result.push(declaration);
        } else if declaration.kind() == Kind::TypeAliasDeclaration {
            let mut ty = declaration.as_type_alias_declaration().type_();
            while let Some(node) = ty.filter(|node| node.kind() == Kind::ParenthesizedType) {
                ty = Some(node.as_parenthesized_type_node().type_());
            }
            if let Some(ty) = ty.filter(|node| node.kind() == Kind::TypeReference)
                && let Some(target) =
                    checker.get_symbol_at_location_exported(ty.as_type_reference_node().type_name())
            {
                result.extend(enum_declarations(checker, target, depth + 1));
            }
        }
    }
    result
}

/// No host I/O or compiler-owned objects escape this query. An empty config selects
/// a minimal project, allowing relative imports without a tsconfig.
pub fn resolve_variants(project: &Project, snapshot: &AnalysisSnapshot) -> VariantResolutions {
    let requests = snapshot.variant_requests();
    if requests.is_empty() {
        return VariantResolutions::new();
    }
    let mut project = project.clone();
    if project.config.is_empty() {
        let prefix = project
            .files
            .keys()
            .find_map(|file| {
                file.0
                    .split_once("__xcss_project_root__/")
                    .map(|(parent, _)| format!("{parent}__xcss_project_root__/"))
            })
            .unwrap_or_default();
        project.config = format!("{prefix}__xcss_variants_config__.json");
        let id = FileId(project.config.clone());
        project.files.insert(id.clone(), Arc::new(SourceFile::new(id, 0,
            r#"{"compilerOptions":{"target":"ESNext","module":"ESNext","moduleResolution":"Bundler","allowImportingTsExtensions":true},"include":["**/*.__xcss_variants.ts"]}"#)));
    }
    let prefix = project
        .config
        .split_once("__xcss_project_root__/")
        .map_or(String::new(), |(parent, _)| {
            format!("{parent}__xcss_project_root__/")
        });
    let probes: Vec<_> = requests
        .iter()
        .enumerate()
        .map(|(index, request)| {
            let parent = request
                .location
                .file
                .0
                .rsplit_once('/')
                .map_or("", |(parent, _)| parent);
            let path = if parent.is_empty() {
                format!("{prefix}{index}.__xcss_variants.ts")
            } else {
                format!("{prefix}{parent}/{index}.__xcss_variants.ts")
            };
            let id = FileId(path);
            let text = format!(
                "import type {{ {} as __Value }} from {};\ntype __Resolved = __Value;\n",
                serde_json::to_string(&request.name).unwrap(),
                serde_json::to_string(&request.specifier).unwrap()
            );
            project
                .files
                .insert(id.clone(), Arc::new(SourceFile::new(id.clone(), 0, text)));
            id
        })
        .collect();
    let result = with_program(&project, snapshot, false, |program| {
        let context = Context::default();
        let dependencies: Vec<_> = program
            .source_files()
            .iter()
            .filter_map(|&file| super::diagnostics::project_file(&project, file))
            .filter(|id| !probes.contains(id))
            .map(|id| {
                FileId(
                    id.0.split_once("__xcss_project_root__/")
                        .map_or(id.0.as_str(), |(_, path)| path)
                        .to_owned(),
                )
            })
            .collect();
        requests.iter().zip(&probes).map(|(request, probe)| {
            let mut resolved = ExternalVariants {
                members: Vec::new(), definition: None, dependencies: dependencies.clone(), warning: None,
            };
            let mut extract = || -> Result<(), (&'static str, String)> {
                let file = program.source_files().iter().copied()
                    .find(|file| file.file_name().trim_start_matches('/') == probe.0)
                    .ok_or_else(|| ("XC-515", format!("Cannot load variant source '{}'.", request.specifier)))?;
                if file.imports().first().is_none_or(|&specifier| program
                    .get_resolved_module_from_module_specifier(file, specifier)
                    .is_none_or(|module| !module.is_resolved())) {
                    return Err(("XC-515", format!("Cannot resolve variant source '{}'.", request.specifier)));
                }
                let mut checker = program.get_type_checker_for_file_exclusive(&context, file);
                let alias = file.statements().nodes().last().unwrap().as_type_alias_declaration();
                let reference = alias.type_().unwrap();
                let symbol = checker.get_symbol_at_location_exported(reference.as_type_reference_node().type_name());
                let symbol = symbol.map(|symbol| if symbol.flags().intersects(SymbolFlags::Alias) {
                    checker.get_aliased_symbol(symbol)
                } else { symbol });
                let symbol = symbol.filter(|symbol| !symbol.declarations().is_empty())
                    .ok_or_else(|| ("XC-516", format!("Variant source '{}' does not export '{}'.", request.specifier, request.name)))?;
                resolved.definition = symbol.declarations().first().and_then(|&node| location(node));
                let ty = checker.get_type_from_type_node(reference);
                // Enum unions collapse duplicate values. Read enum declarations to retain
                // every numeric member's name, including aliases for the same value.
                let enums = enum_declarations(&mut checker, symbol, 0);
                if !enums.is_empty() {
                    for declaration in enums {
                        for &member in declaration.as_enum_declaration().members().nodes() {
                            let name = member.as_enum_member().name();
                            let member_type = checker.get_type_at_location(name);
                            let value = if member_type.flags().intersects(TypeFlags::StringLiteral) {
                                match member_type.as_literal_type().value() {
                                    Some(LiteralValue::String(value)) => value.to_owned(),
                                    _ => name.text().to_owned(),
                                }
                            } else { name.text().to_owned() };
                            if value.is_empty() || value.chars().any(char::is_whitespace) {
                                return Err(("XC-517", format!("Enum '{}' contains a value that is not a class-name string.", request.name)));
                            }
                            if !resolved.members.iter().any(|(name, _)| name == &value) {
                                resolved.members.push((value, location(name).unwrap()));
                            }
                        }
                    }
                    return Ok(());
                }
                let alternatives = if ty.is_union() { ty.as_union_type().types() } else { std::slice::from_ref(&ty) };
                for &alternative in alternatives {
                    let declaration = alternative.symbol().and_then(|symbol| symbol.declarations().first().copied());
                    let member = if alternative.flags().intersects(TypeFlags::StringLiteral) {
                        match alternative.as_literal_type().value() {
                            Some(LiteralValue::String(value)) => Some(value.to_owned()),
                            _ => None,
                        }
                    } else {
                        declaration.filter(|node| node.kind() == Kind::EnumMember)
                            .map(|declaration| declaration.as_enum_member().name().text().to_owned())
                    };
                    let Some(member) = member.filter(|m| !m.is_empty() && !m.chars().any(char::is_whitespace)) else {
                        return Err(("XC-517", format!("Imported variant '{}' must resolve to an enum or a finite union of nonempty class-name strings.", request.name)));
                    };
                    let source = declaration.and_then(location).or_else(|| resolved.definition.clone()).unwrap();
                    if !resolved.members.iter().any(|(name, _)| name == &member) {
                        resolved.members.push((member, source));
                    }
                }
                Ok(())
            };
            if let Err(warning) = extract() {
                resolved.members.clear();
                resolved.warning = Some(warning);
            }
            ((request.location.file.clone(), request.location.range.start), resolved)
        }).collect()
    });
    result.unwrap_or_else(|reason| {
        requests
            .iter()
            .map(|request| {
                (
                    (request.location.file.clone(), request.location.range.start),
                    ExternalVariants {
                        members: Vec::new(),
                        definition: None,
                        dependencies: Vec::new(),
                        warning: Some((
                            "XC-515",
                            format!(
                                "Cannot resolve variant source '{}': {reason}",
                                request.specifier
                            ),
                        )),
                    },
                )
            })
            .collect()
    })
}
