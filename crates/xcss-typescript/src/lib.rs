//! XCSS-specific TypeScript checking over host-supplied, immutable project inputs.
use std::{collections::BTreeMap, sync::Arc};
use tsrs_compiler::{
    ProgramOptions, ProgramRegions, free_unshared_program, new_compiler_host, new_program,
};
use tsrs_core::{P, Tristate};
use tsrs_tsoptions::ParseConfigHost;
use tsrs_vfs::{FS, bundled, vfstest};
use xcss_analysis::{AnalysisSnapshot, ModuleInterface};
use xcss_source::{Diagnostic, FileId, SourceFile};

mod cascade;
mod connection;
mod diagnostics;
mod editor;
mod variants;
mod xvars;
use diagnostics::{
    Issues, VARIANT_GROUP_MARKER, contract_errors, missing_modules, semantic_issues, variant_errors,
};
pub use editor::{Completion, EditorIndex, NavigationTarget, Occurrence, Symbol, editor_index};
pub use variants::resolve_variants;
pub use xvars::{ClassOrigin, ClassSite, ClassUsagePlan, StateDefinition};

const CLASS_NAME: &str = "type ClassName = string & { readonly __xcssClassName__: true };\n";

/// Paths are project-relative forward-slash paths. Include configs, package metadata,
/// dependencies and declarations as well as TS sources. No disk reads occur here.
#[derive(Clone, Default)]
pub struct Project {
    pub config: String,
    pub files: BTreeMap<FileId, Arc<SourceFile>>,
}

pub fn declaration(file: &FileId, interface: &ModuleInterface, precise: bool) -> String {
    let quote = |s: &str| serde_json::to_string(s).unwrap();
    let mut text = String::from(CLASS_NAME);
    let module = quote(&file.0);
    text.push_str("declare const styles: {\n");
    for class in &interface.classes {
        text.push_str(&format!(
            "  {}: ClassName & {{ readonly __xcssClassExport__: {}; readonly __xcssClassModule__: {module} }};\n",
            quote(class),
            quote(class)
        ));
    }
    text.push_str("};\nexport default styles;\ntype Groups = {\n");
    for (group, members) in &interface.variants {
        let unresolved = interface.unresolved_variants.contains(group);
        let group = quote(group);
        let values = if precise && !unresolved {
            let labels = members
                .iter()
                .map(|m| quote(m))
                .collect::<Vec<_>>()
                .join(" | ");
            let labels = if labels.is_empty() {
                "never".to_owned()
            } else {
                labels
            };
            format!(
                "({labels}) & {{ readonly {VARIANT_GROUP_MARKER}?: {group}; readonly __xcssVariantModule__?: {module} }}"
            )
        } else {
            format!(
                "string & {{ readonly {VARIANT_GROUP_MARKER}?: {group}; readonly __xcssVariantModule__?: {module} }}"
            )
        };
        text.push_str(&format!("  {group}: {values};\n"));
    }
    text.push_str("};\nexport type Variants<Group extends keyof Groups> = Groups[Group];\n");
    text.push_str("export declare const xConstants: {\n");
    for key in interface.constants.keys() {
        text.push_str(&format!("  readonly {}: string;\n", quote(key)));
    }
    text.push_str("};\n");
    text
}

struct Host {
    fs: Arc<dyn FS>,
}
impl ParseConfigHost for Host {
    fn fs(&self) -> &dyn FS {
        &*self.fs
    }
    fn get_current_directory(&self) -> &str {
        "/"
    }
}

fn memory_fs(files: &BTreeMap<String, String>) -> Result<Arc<dyn FS>, String> {
    // The pinned tsrs bulk loader can panic while sorting mixed file and
    // directory prefixes. Incremental writes also create parent directories.
    let fs = vfstest::from_map(std::iter::empty::<(&str, &str)>(), true);
    for (path, text) in files {
        fs.write_file(path, text)?;
    }
    Ok(Arc::new(bundled::wrap_fs(fs)))
}

fn with_program<T>(
    project: &Project,
    snapshot: &AnalysisSnapshot,
    precise: bool,
    query: impl FnOnce(&'static tsrs_compiler::Program) -> T,
) -> Result<T, String> {
    // Config parsing and main-thread allocations also need a bounded lifetime in
    // the long-lived language service. Only owned Issue values leave this scope.
    let region = tsrs_core::arena::Region::new(1 << 20);
    let _scope = region.enter();
    let mut files: BTreeMap<String, String> = project
        .files
        .iter()
        .map(|(id, source)| (format!("/{}", id.0), source.text().to_owned()))
        .collect();
    // Discover root files from the real project inputs. Virtual declarations are
    // dependencies only and must not turn an otherwise empty project into a valid one.
    let fs = memory_fs(&files)?;
    let host = Host { fs };
    let value_contracts = precise
        && snapshot.files().any(|file| {
            snapshot
                .module_interface(file)
                .is_some_and(|interface| !interface.variables.is_empty())
        });
    if precise {
        files.insert(
            xvars::CONTRACT_PATH.into(),
            xvars::declaration(value_contracts),
        );
    }
    let prefix = project
        .config
        .split_once("__xcss_project_root__/")
        .map_or(String::new(), |(parent, _)| {
            format!("{parent}__xcss_project_root__/")
        });
    for file in snapshot.files() {
        if let Some(interface) = snapshot.module_interface(file) {
            let stem = file.0.strip_suffix(".xcss").unwrap_or(&file.0);
            files.insert(
                format!("/{prefix}{stem}.d.xcss.ts"),
                declaration(file, interface, precise),
            );
        }
    }
    files
        .entry(format!("/{prefix}node_modules/@cross-css/vite/index.d.ts"))
        .or_insert_with(|| CLASS_NAME.to_owned());
    files
        .entry(format!(
            "/{prefix}node_modules/@cross-css/vite/package.json"
        ))
        .or_insert(r#"{"name":"@cross-css/vite","types":"index.d.ts"}"#.into());
    let fs = memory_fs(&files)?;
    let overrides = tsrs_core::CompilerOptions {
        no_emit: Tristate::True,
        no_check: Tristate::False,
        no_implicit_any: Tristate::True,
        allow_arbitrary_extensions: Tristate::True,
        ..Default::default()
    };
    let (config, errors) = tsrs_tsoptions::get_parsed_command_line_of_config_file(
        &format!("/{}", project.config),
        Some(&overrides),
        None,
        &host,
        None,
    );
    let mut reasons = errors
        .iter()
        .chain(config.iter().flat_map(|config| &config.errors))
        .filter(|diagnostic| {
            diagnostic.code() != 18003
                || !project
                    .files
                    .keys()
                    .any(|id| id.0.ends_with(".__xcss_variants.ts"))
        })
        .map(|diagnostic| diagnostic.to_string())
        .collect::<Vec<_>>();
    reasons.sort();
    reasons.dedup();
    if !reasons.is_empty() {
        return Err(reasons.join(" "));
    }
    let mut config = config.ok_or_else(|| format!("Could not load '{}'.", project.config))?;
    for id in project
        .files
        .keys()
        .filter(|id| id.0.ends_with(".__xcss_variants.ts"))
    {
        let path = format!("/{}", id.0);
        if !config.file_names().contains(&path) {
            config.parsed_config.file_names.push(path);
        }
    }
    if let Some(missing) = config
        .file_names()
        .iter()
        .find(|path| !host.fs.file_exists(path))
    {
        return Err(format!("File '{missing}' not found."));
    }
    if precise {
        config
            .parsed_config
            .file_names
            .push(xvars::CONTRACT_PATH.into());
    }
    let mut options = ProgramOptions::new(
        P::new(config),
        new_compiler_host("/", fs, &bundled::lib_path(), None, None, None),
    );
    options.regions = Some(Arc::new(ProgramRegions::default()));
    options.checker_regions = true;
    options.checker_diagnostic_regions = true;
    options.canonical_diagnostics = false;
    let program = new_program(options);
    let result = query(program);
    // SAFETY: nothing from tsrs escapes this function; all diagnostics are owned copies.
    unsafe {
        free_unshared_program(program);
    }
    Ok(result)
}

fn run(
    project: &Project,
    snapshot: &AnalysisSnapshot,
    precise_issues: Option<Issues>,
) -> Result<(Vec<Diagnostic>, Issues), String> {
    with_program(project, snapshot, precise_issues.is_none(), |program| {
        let issues = semantic_issues(program, project);
        let diagnostics = if let Some(precise) = precise_issues {
            variant_errors(program, snapshot, precise, &issues)
        } else {
            let mut diagnostics = missing_modules(program, project);
            diagnostics.extend(contract_errors(program, snapshot, &issues));
            diagnostics.extend(xvars::check(program, project, snapshot).diagnostics);
            diagnostics.extend(constant_export_warnings(program, project, snapshot));
            diagnostics
        };
        (diagnostics, issues)
    })
}

pub fn class_usage(
    project: &Project,
    snapshot: &AnalysisSnapshot,
) -> Result<ClassUsagePlan, String> {
    let (mut plan, issues) = with_program(project, snapshot, true, |program| {
        let mut plan = xvars::check(program, project, snapshot);
        plan.diagnostics
            .extend(constant_export_warnings(program, project, snapshot));
        let issues = semantic_issues(program, project);
        plan.diagnostics
            .extend(contract_errors(program, snapshot, &issues));
        (plan, issues)
    })?;
    if issues
        .values()
        .flatten()
        .any(|issue| issue.is_value_error())
    {
        let (variants, _) = run(project, snapshot, Some(issues))?;
        plan.diagnostics.extend(variants);
    }
    Ok(plan)
}

/// Report XCSS contract diagnostics or return the reason TypeScript setup failed.
pub fn check(project: &Project, snapshot: &AnalysisSnapshot) -> Result<Vec<Diagnostic>, String> {
    let (mut diagnostics, precise) = run(project, snapshot, None)?;
    if precise
        .values()
        .flatten()
        .any(|issue| issue.is_value_error())
    {
        let (variants, _) = run(project, snapshot, Some(precise))?;
        diagnostics.extend(variants);
    }
    diagnostics.sort_by(|a, b| {
        (
            &a.location.file,
            a.location.range.start,
            a.location.range.end,
            a.code,
        )
            .cmp(&(
                &b.location.file,
                b.location.range.start,
                b.location.range.end,
                b.code,
            ))
    });
    diagnostics.dedup();
    Ok(diagnostics)
}

fn constant_export_warnings(
    program: &tsrs_compiler::Program,
    project: &Project,
    snapshot: &AnalysisSnapshot,
) -> Vec<Diagnostic> {
    if !snapshot.files().any(|file| {
        snapshot
            .module_interface(file)
            .is_some_and(|i| !i.constants.is_empty())
    }) {
        return Vec::new();
    }
    let index = editor::collect(program, project, snapshot);
    let mut warnings = Vec::new();
    for file in snapshot.files() {
        for (key, id) in snapshot
            .module_interface(file)
            .into_iter()
            .flat_map(|i| &i.constants)
        {
            if !index.used_constants.contains(&(file.clone(), key.clone())) {
                let symbol = snapshot.symbol(*id).unwrap();
                let mut warning = Diagnostic::error(
                    "XC-520",
                    file,
                    symbol.location.range,
                    format!(
                        "Exported constant '{}' is not used by any TS/TSX file.",
                        symbol.name
                    ),
                );
                warning.severity = xcss_source::Severity::Warning;
                if !snapshot.warning_suppressed(&warning) {
                    warnings.push(warning);
                }
            }
        }
    }
    warnings
}
