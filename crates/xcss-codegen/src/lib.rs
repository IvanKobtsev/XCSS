//! Scoped CSS emission from an immutable XCSS analysis snapshot.
use std::collections::{BTreeMap, BTreeSet};
use xcss_analysis::{AnalysisSnapshot, SymbolId, SymbolKind};
pub use xcss_source::scoped_property;
use xcss_source::{Diagnostic, FileId, Location, Severity, TextRange};
use xcss_syntax::{Node, NodeKind, ParseResult};
mod lower;
mod names;
pub use names::{ProjectNames, project_names};
mod mapped;
mod raw;
mod registration;
mod values;
use mapped::Mapped;

/// Host-resolved asset URLs by definition file and decoded URL.
pub type AssetResolutions = BTreeMap<FileId, BTreeMap<String, Result<String, String>>>;

#[derive(Clone, Debug, Default)]
pub struct GenerateOptions {
    /// The host establishes generated layer order before loading module CSS.
    /// Standalone utility artifacts retain their own ordering prelude.
    pub omit_layer_order: bool,
    /// Project-wide component cascade plan. Unassigned modules use level zero.
    pub cascade_levels: BTreeMap<FileId, u32>,
    /// Host-owned plan, valid only for the current snapshot.
    pub planned_names: Option<std::sync::Arc<ProjectNames>>,
    /// Host-resolved URLs, keyed by definition file and decoded URL. Targets use source-root coordinates.
    pub asset_resolutions: AssetResolutions,
    pub minify: bool,
    /// Include discovered global files before this entry. Hosts sharing CSS use generate_globals instead.
    pub include_globals: bool,
    pub injected_variables: BTreeSet<(FileId, String)>,
    pub output_paths: BTreeMap<FileId, String>,
    pub bundle: bool,
    /// Optional host path coordinate system for asset rebasing; never used for hashes.
    pub source_root: Option<String>,
    /// Destination used to rebase assets in the shared utility stylesheet.
    pub utilities_output_path: Option<String>,
}

#[derive(Clone, Debug)]
pub struct GeneratedModule {
    pub module_id: FileId,
    pub css: String,
    pub source_map: String,
    pub classes: BTreeMap<String, String>,
    pub custom_properties: BTreeMap<String, String>,
    pub css_vars: BTreeMap<String, String>,
    pub state_attributes: BTreeMap<String, String>,
    pub stylesheet_dependencies: Vec<FileId>,
    pub native_imports: Vec<String>,
    pub source_dependencies: Vec<FileId>,
}
#[derive(Clone, Debug)]
pub struct GeneratedProject {
    pub entry: FileId,
    pub modules: Vec<GeneratedModule>,
    pub diagnostics: Vec<Diagnostic>,
    pub utilities: Option<GeneratedUtilities>,
}

#[derive(Clone, Debug)]
pub struct GeneratedConstants {
    pub values: BTreeMap<String, String>,
    pub source_dependencies: Vec<FileId>,
}

/// Expand marked values without lowering or emitting the module's stylesheet.
pub fn generate_constants(
    snapshot: &AnalysisSnapshot,
    entry: &FileId,
    options: &GenerateOptions,
) -> Result<GeneratedConstants, Vec<Diagnostic>> {
    let mut required = BTreeSet::from([entry.clone()]);
    loop {
        let before = required.len();
        for dependency in snapshot.dependencies() {
            if required.contains(&dependency.from) {
                required.insert(dependency.to.clone());
            }
        }
        if required.len() == before {
            break;
        }
    }
    let errors: Vec<_> = snapshot
        .diagnostics()
        .iter()
        .filter(|d| d.severity == Severity::Error && required.contains(&d.location.file))
        .cloned()
        .collect();
    if !errors.is_empty() {
        return Err(errors);
    }
    let Some(interface) = snapshot.module_interface(entry) else {
        return Err(vec![Diagnostic::error(
            "generate.module",
            entry,
            TextRange::default(),
            "Unknown XCSS module",
        )]);
    };
    let output_identity = options
        .output_paths
        .get(entry)
        .map(String::as_str)
        .unwrap_or(&entry.0);
    let mut lower = lower::Lowerer::new(
        snapshot,
        entry,
        output_identity,
        options.source_root.as_deref(),
    );
    lower.asset_resolutions = Some(&options.asset_resolutions);
    lower.sources.insert(entry.clone());
    let mut values = BTreeMap::new();
    for (key, id) in &interface.constants {
        let (parse, initial) = snapshot.constant_initializer(*id).unwrap();
        let value = values::render(
            &mut lower,
            parse,
            &initial,
            &lower::Frame::default(),
            values::Context::default(),
        )?;
        values.insert(key.clone(), value.text.trim().to_owned());
    }
    Ok(GeneratedConstants {
        values,
        source_dependencies: lower.sources.into_iter().collect(),
    })
}
#[derive(Clone, Debug)]
pub struct GeneratedUtilities {
    pub css: String,
    pub source_map: String,
    pub source_dependencies: Vec<FileId>,
    /// Independently mapped rules allow hosts to union several entry compilations.
    pub rules: BTreeMap<String, GeneratedUtilityRule>,
    pub rule_order: Vec<String>,
}
#[derive(Clone, Debug)]
pub struct GeneratedUtilityRule {
    pub css: String,
    pub source_map: String,
}

/// Union utility artifacts from independent entries, preserving their source maps.
pub fn merge_utilities(
    artifacts: Vec<GeneratedUtilities>,
) -> Result<Option<GeneratedUtilities>, Vec<Diagnostic>> {
    let mut rules = BTreeMap::new();
    let mut rule_order = Vec::new();
    let mut sources = BTreeSet::new();
    for mut artifact in artifacts {
        sources.extend(artifact.source_dependencies);
        for key in artifact.rule_order {
            if !rules.contains_key(&key) {
                rule_order.push(key.clone());
                rules.insert(key.clone(), artifact.rules.remove(&key).unwrap());
            }
        }
    }
    if rules.is_empty() {
        return Ok(None);
    }
    // Layer-order declarations must precede the first rule that establishes a layer.
    rule_order.sort_by_key(|key| !key.starts_with("@layer-order:"));
    let entry = FileId("xcss-utils.css".into());
    let mut modules: Vec<_> = rule_order
        .iter()
        .map(|key| {
            let rule = &rules[key];
            GeneratedModule {
                module_id: FileId(key.clone()),
                css: rule.css.clone(),
                source_map: rule.source_map.clone(),
                classes: BTreeMap::new(),
                custom_properties: BTreeMap::new(),
                css_vars: BTreeMap::new(),
                state_attributes: BTreeMap::new(),
                stylesheet_dependencies: Vec::new(),
                native_imports: Vec::new(),
                source_dependencies: Vec::new(),
            }
        })
        .collect();
    let dependencies = modules.iter().map(|m| m.module_id.clone()).collect();
    modules.push(GeneratedModule {
        module_id: entry.clone(),
        css: String::new(),
        source_map: "{\"version\":3,\"sources\":[],\"names\":[],\"mappings\":\"\"}".into(),
        classes: BTreeMap::new(),
        custom_properties: BTreeMap::new(),
        css_vars: BTreeMap::new(),
        state_attributes: BTreeMap::new(),
        stylesheet_dependencies: dependencies,
        native_imports: Vec::new(),
        source_dependencies: Vec::new(),
    });
    let bundled = bundle_modules(&entry, &modules)?;
    Ok(Some(GeneratedUtilities {
        css: bundled.css,
        source_map: bundled.source_map,
        source_dependencies: sources.into_iter().collect(),
        rules,
        rule_order,
    }))
}

pub fn generate(
    snapshot: &AnalysisSnapshot,
    entry: &FileId,
    options: &GenerateOptions,
) -> Result<GeneratedProject, Vec<Diagnostic>> {
    if snapshot.syntax(entry).is_none() {
        return Err(vec![Diagnostic::error(
            "generate.missing-entry",
            entry,
            TextRange::default(),
            "Entry module is not loaded",
        )]);
    }
    let names = project_names(snapshot, options)?;
    let mut required = BTreeSet::from([entry.clone()]);
    let mut changed = true;
    while changed {
        changed = false;
        for dep in snapshot.dependencies() {
            if required.contains(&dep.from) {
                changed |= required.insert(dep.to.clone());
            }
        }
    }
    let errors: Vec<_> = snapshot
        .diagnostics()
        .iter()
        .filter(|d| {
            (required.contains(&d.location.file) || d.code == "naming.capacity")
                && d.severity == Severity::Error
        })
        .cloned()
        .collect();
    if !errors.is_empty() {
        return Err(errors);
    }
    for file in &required {
        if file.0.starts_with('/') || file.0.contains(':') {
            return Err(vec![Diagnostic::error(
                "generate.module-id",
                file,
                TextRange::default(),
                "Generation requires project-relative module identities",
            )]);
        }
    }
    let mut modules = Vec::new();
    let mut diagnostics: Vec<_> = snapshot
        .diagnostics()
        .iter()
        .filter(|d| required.contains(&d.location.file) && d.severity == Severity::Warning)
        .cloned()
        .collect();
    diagnostics.extend(
        snapshot
            .variable_diagnostics(&options.injected_variables)
            .into_iter()
            .filter(|d| required.contains(&d.location.file)),
    );
    let mut utility_rules = BTreeMap::new();
    let mut utility_order = Vec::new();
    let mut utility_sources = BTreeSet::new();
    let mut utility_globals = BTreeMap::new();
    let utility_identity = if options.bundle {
        options.output_paths.get(entry).cloned().unwrap_or_else(|| {
            options
                .source_root
                .as_ref()
                .map(|root| format!("{root}/{}", entry.0))
                .unwrap_or_else(|| entry.0.clone())
        })
    } else {
        options.utilities_output_path.clone().unwrap_or_else(|| {
            options
                .source_root
                .as_ref()
                .map(|root| format!("{root}/xcss-utils.css"))
                .unwrap_or_else(|| "xcss-utils.css".into())
        })
    };
    for file in std::iter::once(entry) {
        let output_file = if options.bundle { entry } else { file };
        let output_identity = options
            .output_paths
            .get(output_file)
            .cloned()
            .unwrap_or_else(|| {
                options
                    .source_root
                    .as_ref()
                    .map(|root| format!("{root}/{}", output_file.0))
                    .unwrap_or_else(|| output_file.0.clone())
            });
        let mut lower = lower::Lowerer::new(
            snapshot,
            file,
            &output_identity,
            options.source_root.as_deref(),
        );
        lower.asset_resolutions = Some(&options.asset_resolutions);
        lower.cascade_level = options.cascade_levels.get(file).copied().unwrap_or(0);
        lower.cascade_max = options.cascade_levels.values().copied().max().unwrap_or(0);
        lower.omit_layer_order = options.omit_layer_order;
        lower.utility_output_identity = &utility_identity;
        let mapped = lower.module()?;
        utility_globals.extend(lower.globals.clone());
        let parse = snapshot.syntax(file).unwrap();
        for node in &parse.tree.children {
            let header = parse.slice(node.header).trim();
            if node.kind == NodeKind::AtRule
                && node.block.is_none()
                && header.to_ascii_lowercase().starts_with("@layer ")
            {
                let declaration = if file.is_global() {
                    format!("{header};\n")
                } else {
                    format!("@layer layer-{} {{ {header}; }}\n", lower.cascade_level)
                };
                let key = format!("@layer-order:{declaration}");
                if let std::collections::btree_map::Entry::Vacant(entry) =
                    utility_rules.entry(key.clone())
                {
                    let mut mapped = Mapped::default();
                    mapped.push(
                        &declaration,
                        &Location {
                            file: file.clone(),
                            range: node.header,
                        },
                    );
                    utility_order.push(key.clone());
                    entry.insert(mapped);
                    utility_sources.insert(file.clone());
                }
            }
        }
        for key in &lower.utility_order {
            if !utility_rules.contains_key(key) {
                utility_order.push(key.clone());
                utility_rules.insert(key.clone(), lower.utilities[key].clone());
            }
        }
        if !lower.utilities.is_empty() {
            utility_sources.extend(lower.sources.iter().cloned());
        }
        diagnostics.extend(lower.diagnostics);
        let (css, source_map, exports) =
            backend(snapshot, file, &mapped, options, &lower.globals, &names)?;
        let mut classes = BTreeMap::new();
        // Share the static export contract with TS checking, including expanded injections.
        for name in &snapshot.module_interface(file).unwrap().classes {
            if let Some(compiled) = exports.get(name) {
                classes.insert(name.clone(), compiled.clone());
            }
        }
        for (owner, utilities) in &lower.utility_classes {
            // Empty rules can be removed by the backend, but their class still needs an export.
            let value = classes
                .entry(owner.clone())
                .or_insert_with(|| exports.get(owner).cloned().unwrap_or_default());
            let mut emitted: Vec<_> = value.split_whitespace().map(str::to_owned).collect();
            emitted.extend(utilities.iter().map(|name| {
                names
                    .global
                    .get(name)
                    .cloned()
                    .unwrap_or_else(|| name.clone())
            }));
            let mut seen = BTreeSet::new();
            *value = emitted
                .into_iter()
                .filter(|name| seen.insert(name.clone()))
                .collect::<Vec<_>>()
                .join(" ");
        }
        modules.push(GeneratedModule {
            module_id: file.clone(),
            css,
            source_map,
            classes,
            custom_properties: lower.properties,
            state_attributes: lower.state_attributes,
            css_vars: snapshot
                .module_interface(file)
                .into_iter()
                .flat_map(|interface| &interface.variables)
                .map(|(key, variable)| (key.clone(), variable.scoped_name.clone()))
                .collect(),
            stylesheet_dependencies: Vec::new(),
            native_imports: lower.native_imports.into_iter().collect(),
            source_dependencies: lower
                .sources
                .into_iter()
                .chain(snapshot.variant_dependencies(file))
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
        });
    }
    let utilities = if utility_rules.is_empty() {
        None
    } else {
        let key = "@layer-order:generated".to_owned();
        let mut prelude = Mapped::default();
        let order = (0..=options.cascade_levels.values().copied().max().unwrap_or(0))
            .map(|n| format!("layer-{n}"))
            .collect::<Vec<_>>()
            .join(", ");
        prelude.push(
            &format!("@layer {order};\n"),
            &Location {
                file: entry.clone(),
                range: TextRange::default(),
            },
        );
        utility_order.insert(0, key.clone());
        utility_rules.insert(key, prelude);
        let mut mapped = Mapped::default();
        let mut rules = BTreeMap::new();
        utility_order.sort_by_key(|key| !key.starts_with("@layer-order:"));
        for key in &utility_order {
            let rule = utility_rules.remove(key).unwrap();
            mapped.append(&rule);
            let (css, source_map, _) = backend(
                snapshot,
                &FileId("xcss-utils.css".into()),
                &rule,
                options,
                &utility_globals,
                &names,
            )?;
            rules.insert(key.clone(), GeneratedUtilityRule { css, source_map });
        }
        let (css, source_map, _) = backend(
            snapshot,
            &FileId("xcss-utils.css".into()),
            &mapped,
            options,
            &utility_globals,
            &names,
        )?;
        Some(GeneratedUtilities {
            css,
            source_map,
            source_dependencies: utility_sources.into_iter().collect(),
            rules,
            rule_order: utility_order,
        })
    };
    if options.bundle {
        if let Some(shared) = &utilities {
            // The existing bundler combines mapped module artifacts and preserves import placement.
            modules.insert(
                0,
                GeneratedModule {
                    module_id: FileId("__xcss_utilities__".into()),
                    css: shared.css.clone(),
                    source_map: shared.source_map.clone(),
                    classes: BTreeMap::new(),
                    custom_properties: BTreeMap::new(),
                    css_vars: BTreeMap::new(),
                    state_attributes: BTreeMap::new(),
                    stylesheet_dependencies: Vec::new(),
                    native_imports: Vec::new(),
                    source_dependencies: shared.source_dependencies.clone(),
                },
            );
            for module in modules.iter_mut().skip(1) {
                module
                    .stylesheet_dependencies
                    .insert(0, FileId("__xcss_utilities__".into()));
            }
        }
        modules = vec![bundle_modules(entry, &modules)?];
    }
    if options.include_globals
        && let Some(global) =
            generate_globals(snapshot, options, options.output_paths.get(entry).cloned())?
    {
        let global_id = global.module_id.clone();
        diagnostics.extend(
            snapshot
                .diagnostics()
                .iter()
                .filter(|d| d.location.file.is_global() && d.severity == Severity::Warning)
                .cloned(),
        );
        diagnostics.extend(
            snapshot
                .variable_diagnostics(&options.injected_variables)
                .into_iter()
                .filter(|d| d.location.file.is_global()),
        );
        let module = modules.iter_mut().find(|m| m.module_id == *entry).unwrap();
        if entry.is_global() {
            module.css = global.css;
            module.source_map = global.source_map;
            module.source_dependencies = global.source_dependencies;
        } else {
            module.stylesheet_dependencies.insert(0, global_id);
            modules.push(global);
            modules = vec![bundle_modules(entry, &modules)?];
        }
    }
    diagnostics.retain(|d| !snapshot.warning_suppressed(d));
    diagnostics.dedup();
    Ok(GeneratedProject {
        entry: entry.clone(),
        modules,
        diagnostics,
        utilities: if options.bundle { None } else { utilities },
    })
}
fn bundle_modules(
    entry: &FileId,
    modules: &[GeneratedModule],
) -> Result<GeneratedModule, Vec<Diagnostic>> {
    fn visit<'a>(
        file: &FileId,
        modules: &'a [GeneratedModule],
        seen: &mut BTreeSet<FileId>,
        out: &mut Vec<&'a GeneratedModule>,
    ) {
        if !seen.insert(file.clone()) {
            return;
        }
        let module = modules.iter().find(|m| m.module_id == *file).unwrap();
        for dep in &module.stylesheet_dependencies {
            visit(dep, modules, seen, out);
        }
        out.push(module);
    }
    let mut ordered = Vec::new();
    visit(entry, modules, &mut BTreeSet::new(), &mut ordered);
    let mut artifact = modules
        .iter()
        .find(|m| m.module_id == *entry)
        .unwrap()
        .clone();
    artifact.css.clear();
    artifact.stylesheet_dependencies.clear();
    let mut map = parcel_sourcemap::SourceMap::new("/");
    let mut sources = BTreeSet::new();
    let mut imports = Vec::new();
    let mut preludes = Vec::new();
    let mut seen_preludes = BTreeSet::new();
    let mut bodies = Vec::new();
    let mut native_imports = BTreeSet::new();
    for module in &ordered {
        let raw_ranges = raw::ranges(&module.source_map);
        let parsed = xcss_syntax::parse(std::sync::Arc::new(xcss_source::SourceFile::new(
            module.module_id.clone(),
            0,
            raw::masked(&module.css, &raw_ranges),
        )));
        let mut cursor = 0;
        for node in parsed.tree.children.iter().filter(|n| {
            n.kind == NodeKind::Import
                || n.kind == NodeKind::AtRule
                    && n.block.is_none()
                    && parsed.slice(n.header).starts_with("@layer ")
        }) {
            if cursor < node.range.start {
                bodies.push((*module, TextRange::new(cursor, node.range.start)));
            }
            if node.kind == NodeKind::Import {
                imports.push((*module, node.range));
            } else if seen_preludes.insert(parsed.slice(node.header).to_owned()) {
                preludes.push((*module, node.range));
            }
            cursor = node.range.end;
        }
        if cursor < module.css.len() {
            bodies.push((*module, TextRange::new(cursor, module.css.len())));
        }
        sources.extend(module.source_dependencies.iter().cloned());
        native_imports.extend(module.native_imports.iter().cloned());
    }
    let mut raw_ranges = Vec::new();
    for (module, range) in imports.into_iter().chain(preludes).chain(bodies) {
        let source =
            parcel_sourcemap::SourceMap::from_json("/", &module.source_map).map_err(|e| {
                vec![Diagnostic::error(
                    "generate.source-map",
                    entry,
                    TextRange::default(),
                    e.to_string(),
                )]
            })?;
        let base = artifact.css.len();
        for raw in raw::ranges(&module.source_map) {
            if raw.start >= range.start && raw.end <= range.end {
                raw_ranges.push(TextRange::new(
                    base + raw.start - range.start,
                    base + raw.end - range.start,
                ));
            }
        }
        artifact.css.push_str(&module.css[range.start..range.end]);
        if !artifact.css.ends_with('\n') {
            artifact.css.push('\n');
        }
        let original =
            xcss_source::SourceFile::new(module.module_id.clone(), 0, module.css.clone());
        let generated = xcss_source::SourceFile::new(entry.clone(), 0, artifact.css.clone());
        let indexes: Vec<_> = source
            .get_sources()
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let index = map.add_source(name);
                if let Ok(content) = source.get_source_content(i as u32) {
                    let _ = map.set_source_content(index as usize, content);
                }
                index
            })
            .collect();
        for mapping in source.get_mappings() {
            let Some(offset) = original.utf16_to_byte(xcss_source::Position {
                line: mapping.generated_line as usize,
                character: mapping.generated_column as usize,
            }) else {
                continue;
            };
            if !range.contains(offset) {
                continue;
            }
            let position = generated
                .byte_to_utf16(base + offset - range.start)
                .unwrap();
            let origin = mapping.original.map(|mut origin| {
                origin.source = indexes[origin.source as usize];
                origin.name = origin
                    .name
                    .and_then(|i| source.get_name(i).ok())
                    .map(|name| map.add_name(name));
                origin
            });
            map.add_mapping(position.line as u32, position.character as u32, origin);
        }
    }
    artifact.source_dependencies = sources.into_iter().collect();
    artifact.native_imports = native_imports.into_iter().collect();
    artifact.source_map = map.to_json(None).map_err(|e| {
        vec![Diagnostic::error(
            "generate.source-map",
            entry,
            TextRange::default(),
            e.to_string(),
        )]
    })?;
    artifact.source_map = raw::tag(artifact.source_map, &raw_ranges);
    Ok(artifact)
}
fn backend(
    snapshot: &AnalysisSnapshot,
    file: &FileId,
    input: &Mapped,
    options: &GenerateOptions,
    globals: &BTreeMap<String, String>,
    names: &ProjectNames,
) -> Result<(String, String, BTreeMap<String, String>), Vec<Diagnostic>> {
    use lightningcss::{
        css_modules::{Config, Pattern},
        stylesheet::{ParserOptions, PrinterOptions, StyleSheet},
    };
    let mut cleaned = input.clone();
    cleaned.text = without_line_comments(&cleaned.text);
    let input = &cleaned;
    let css_modules = Config {
        pattern: Pattern::parse("xcss_[hash]_[local]").unwrap(),
        dashed_idents: false,
        ..Config::default()
    };
    let sheet = StyleSheet::parse(
        &input.text,
        ParserOptions {
            filename: file.0.clone(),
            css_modules: Some(css_modules),
            ..ParserOptions::default()
        },
    )
    .map_err(|error| {
        vec![input.error(
            snapshot,
            file,
            "generate.css-parse",
            error.to_string(),
            error.loc.map(|l| (l.line, l.column.saturating_sub(1))),
        )]
    })?;
    let mut map = parcel_sourcemap::SourceMap::new("/");
    let mut result = sheet
        .to_css(PrinterOptions {
            minify: options.minify,
            source_map: Some(&mut map),
            ..PrinterOptions::default()
        })
        .map_err(|error| {
            vec![input.error(
                snapshot,
                file,
                "generate.css-print",
                error.to_string(),
                error.loc.map(|l| (l.line, l.column.saturating_sub(1))),
            )]
        })?;
    let mut original = input.source_map(snapshot);
    map.extends(&mut original).map_err(|e| {
        vec![Diagnostic::error(
            "generate.source-map",
            file,
            TextRange::default(),
            e.to_string(),
        )]
    })?;
    let mut globals = globals.clone();
    if let Some(exports) = &result.exports {
        for name in exports.keys() {
            if !globals.contains_key(name) {
                let namespace = if snapshot.symbols().iter().any(|s| {
                    s.location.file == *file && s.name == *name && s.kind == SymbolKind::Keyframe
                }) {
                    "keyframe"
                } else {
                    "class"
                };
                globals.insert(
                    name.clone(),
                    if file.is_global() {
                        name.clone()
                    } else {
                        names
                            .local
                            .get(&(file.clone(), name.clone()))
                            .cloned()
                            .unwrap_or_else(|| snapshot.scoped_name(namespace, file, name))
                    },
                );
            }
        }
    }
    if !globals.is_empty() || !names.global.is_empty() {
        use lightningcss::traits::ToCss;
        let mut replacements: BTreeMap<_, _> = globals
            .iter()
            .filter_map(|(placeholder, name)| {
                result
                    .exports
                    .as_ref()?
                    .get(placeholder)
                    .map(|export| (export.name.clone(), name.clone()))
            })
            .collect();
        replacements.extend(names.global.clone());
        let printed = xcss_syntax::parse(std::sync::Arc::new(xcss_source::SourceFile::new(
            file.clone(),
            0,
            result.code.clone(),
        )));
        for token in printed
            .tokens
            .iter()
            .rev()
            .filter(|t| t.kind == xcss_syntax::TokenKind::Word)
        {
            if let Some(name) = replacements.get(printed.token_text(token)) {
                let name = lightningcss::values::ident::CustomIdent(name.as_str().into())
                    .to_css_string(PrinterOptions::default())
                    .unwrap();
                let position = printed.source.byte_to_utf16(token.range.end).unwrap();
                map.offset_columns(
                    position.line as u32,
                    position.character as u32,
                    name.encode_utf16().count() as i64
                        - printed.token_text(token).encode_utf16().count() as i64,
                )
                .map_err(|e| {
                    vec![Diagnostic::error(
                        "generate.source-map",
                        file,
                        TextRange::default(),
                        e.to_string(),
                    )]
                })?;
                result
                    .code
                    .replace_range(token.range.start..token.range.end, &name);
            }
        }
    }
    input.map_printed(snapshot, &result.code, &mut map);
    let source_map = map.to_json(None).map_err(|e| {
        vec![Diagnostic::error(
            "generate.source-map",
            file,
            TextRange::default(),
            e.to_string(),
        )]
    })?;
    let exports = result
        .exports
        .unwrap_or_default()
        .into_iter()
        .map(|(name, value)| {
            let output = globals.get(&name).cloned().unwrap_or(value.name);
            (name, output)
        })
        .collect();
    let (css, source_map) = raw::restore(snapshot, result.code, source_map, input);
    Ok((css, source_map, exports))
}

// Preserve byte offsets so backend diagnostics and mappings still refer to the source.
fn without_line_comments(text: &str) -> String {
    if !text.contains("//") {
        return text.to_owned();
    }
    let parsed = xcss_syntax::parse(std::sync::Arc::new(xcss_source::SourceFile::new(
        FileId("lowered-comments".into()),
        0,
        text.to_owned(),
    )));
    let mut bytes = text.as_bytes().to_vec();
    for token in parsed.tokens.iter().filter(|t| {
        t.kind == xcss_syntax::TokenKind::Comment && parsed.slice(t.range).starts_with("//")
    }) {
        bytes[token.range.start..token.range.end].fill(b' ');
    }
    String::from_utf8(bytes).unwrap()
}

/// Compile all discovered global roots in deterministic order into one mapped stylesheet.
pub fn generate_globals(
    snapshot: &AnalysisSnapshot,
    options: &GenerateOptions,
    output: Option<String>,
) -> Result<Option<GeneratedModule>, Vec<Diagnostic>> {
    let mut files: Vec<_> = snapshot.global_files().cloned().collect();
    if files.is_empty() {
        return Ok(None);
    }
    let entry = FileId("__xcss_globals__.css".into());
    let mut options = options.clone();
    options.include_globals = false;
    options.bundle = false;
    options.utilities_output_path = Some(output.clone().unwrap_or_else(|| entry.0.clone()));
    for file in &files {
        options.output_paths.insert(
            file.clone(),
            output.clone().unwrap_or_else(|| entry.0.clone()),
        );
    }
    let mut modules = vec![];
    let mut utilities = vec![];
    for file in &files {
        let project = generate(snapshot, file, &options)?;
        modules.extend(project.modules);
        utilities.extend(project.utilities);
    }
    if let Some(shared) = merge_utilities(utilities)? {
        let utility_id = FileId("__xcss_global_utilities__.css".into());
        modules.push(GeneratedModule {
            module_id: utility_id.clone(),
            css: shared.css,
            source_map: shared.source_map,
            classes: BTreeMap::new(),
            custom_properties: BTreeMap::new(),
            css_vars: BTreeMap::new(),
            state_attributes: BTreeMap::new(),
            stylesheet_dependencies: vec![],
            native_imports: vec![],
            source_dependencies: shared.source_dependencies,
        });
        files.insert(0, utility_id);
    }
    modules.push(GeneratedModule {
        module_id: entry.clone(),
        css: String::new(),
        source_map: "{\"version\":3,\"sources\":[],\"names\":[],\"mappings\":\"\"}".into(),
        classes: BTreeMap::new(),
        custom_properties: BTreeMap::new(),
        css_vars: BTreeMap::new(),
        state_attributes: BTreeMap::new(),
        stylesheet_dependencies: files,
        native_imports: vec![],
        source_dependencies: vec![],
    });
    bundle_modules(&entry, &modules).map(Some)
}
