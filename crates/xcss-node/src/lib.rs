use napi::bindgen_prelude::{JsObjectValue, Object, ToNapiValue};
use napi_derive::napi;
use std::collections::BTreeMap;
use xcss_core::{AnalysisHost, Diagnostic, FileId, GenerateOptions, GeneratedProject, Severity};
pub mod language_service;

#[napi(object)]
pub struct NativeSpan {
    pub start: u32,
    pub end: u32,
}
#[napi(object)]
pub struct NativeLocation {
    pub module_id: String,
    pub span: NativeSpan,
}
#[napi(object)]
pub struct NativeDiagnostic {
    pub code: String,
    pub message: String,
    pub severity: String,
    pub module_id: String,
    pub span: NativeSpan,
    pub line: u32,
    pub column: u32,
    pub related: Vec<NativeLocation>,
}
#[napi(object, object_from_js = false)]
pub struct NativeArtifact {
    pub module_id: String,
    pub css: String,
    pub source_map: String,
    #[napi(ts_type = "Record<string, string>")]
    pub classes: StringMap,
    #[napi(ts_type = "Record<string, string>")]
    pub custom_properties: StringMap,
    #[napi(ts_type = "Record<string, string>")]
    pub css_vars: StringMap,
    #[napi(ts_type = "Record<string, string>")]
    pub state_attributes: StringMap,
    #[napi(ts_type = "'camelCase' | 'kebab-case'")]
    pub state_convention: String,
    pub stylesheet_dependencies: Vec<String>,
    pub native_imports: Vec<String>,
    pub source_dependencies: Vec<String>,
}
#[napi(object, object_from_js = false)]
pub struct NativeCompilation {
    pub success: bool,
    pub artifacts: Vec<NativeArtifact>,
    pub diagnostics: Vec<NativeDiagnostic>,
    pub utilities: Option<NativeUtilities>,
}
#[napi(object, object_from_js = false)]
pub struct NativeConstants {
    pub success: bool,
    #[napi(ts_type = "Record<string, string>")]
    pub values: StringMap,
    pub source_dependencies: Vec<String>,
    pub diagnostics: Vec<NativeDiagnostic>,
}
#[napi(object, object_from_js = false)]
pub struct NativeUtilities {
    pub css: String,
    pub source_map: String,
    pub source_dependencies: Vec<String>,
    pub rules: Vec<NativeUtilityRule>,
}
#[napi(object, object_from_js = false)]
pub struct NativeUtilityRule {
    pub key: String,
    pub css: String,
    pub source_map: String,
}
/// Define own data properties rather than invoking JavaScript prototype setters.
pub struct StringMap(BTreeMap<String, String>);
impl ToNapiValue for StringMap {
    unsafe fn to_napi_value(
        raw: napi::sys::napi_env,
        value: Self,
    ) -> napi::Result<napi::sys::napi_value> {
        let env = napi::Env::from(raw);
        let mut object = Object::new(&env)?;
        for (key, value) in value.0 {
            let string = env.create_string(value)?;
            object.define_properties(&[napi::Property::new()
                .with_utf8_name(&key)?
                .with_value(&string)])?;
        }
        unsafe { Object::to_napi_value(raw, object) }
    }
}
#[napi(object)]
pub struct NativeInspection {
    pub imports: Vec<String>,
    pub variant_sources: Vec<String>,
}

#[derive(Clone)]
#[napi(object)]
pub struct NativeProjectSource {
    pub path: String,
    pub text: String,
}

#[napi(object, object_from_js = false)]
pub struct NativeClassOrigin {
    pub module_id: String,
    pub class_name: String,
    pub variant_label: Option<String>,
}

#[napi(object, object_from_js = false)]
pub struct NativeClassSite {
    pub props: bool,
    pub module_id: String,
    pub start: u32,
    pub end: u32,
    pub origins: Vec<NativeClassOrigin>,
}

#[napi(object, object_from_js = false)]
pub struct NativeClassUsagePlan {
    pub connections: BTreeMap<String, String>,
    pub cascade_levels: BTreeMap<String, u32>,
    pub sites: Vec<NativeClassSite>,
    pub diagnostics: Vec<NativeDiagnostic>,
}
#[napi]
pub fn inspect(source: String) -> NativeInspection {
    let inspection = xcss_core::inspect_project_file(&source);
    NativeInspection {
        imports: inspection.imports,
        variant_sources: inspection.variant_sources,
    }
}

#[napi]
pub struct Compiler {
    resolver: xcss_resolver::Resolver,
    root: std::path::PathBuf,
    assets: GenerateOptions,
    host: AnalysisHost,
    class_diagnostics: Vec<Diagnostic>,
    typescript: xcss_language_service::TypeScriptProject,
    variants_dirty: bool,
}

impl Compiler {
    fn analysis_snapshot(&mut self) -> xcss_core::AnalysisSnapshot {
        if self.variants_dirty {
            let snapshot = self.host.snapshot();
            self.host
                .set_variant_resolutions(xcss_language_service::resolve_variants(
                    &self.typescript,
                    &snapshot,
                ));
            self.variants_dirty = false;
        }
        self.host.snapshot()
    }
}
#[napi]
impl Compiler {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self {
            resolver: xcss_resolver::Resolver::default(),
            root: std::path::PathBuf::new(),
            assets: GenerateOptions::default(),
            host: AnalysisHost::new(),
            class_diagnostics: Vec::new(),
            typescript: Default::default(),
            variants_dirty: true,
        }
    }

    #[napi]
    pub fn configure_project(
        &mut self,
        root: String,
        config: Option<String>,
    ) -> napi::Result<Vec<String>> {
        self.root = std::path::PathBuf::from(root);
        let project =
            xcss_resolver::ProjectConfig::load(&self.root).map_err(napi::Error::from_reason)?;
        self.host.set_naming_conventions(project.naming_conventions);
        self.host
            .set_suffix_length(project.suffix_length)
            .map_err(napi::Error::from_reason)?;
        self.resolver =
            xcss_resolver::Resolver::load(&self.root, config.as_deref().map(std::path::Path::new))
                .map_err(napi::Error::from_reason)?;
        self.assets = GenerateOptions::default();
        self.class_diagnostics.clear();
        self.variants_dirty = true;
        Ok(self
            .resolver
            .configs
            .iter()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .collect())
    }
    #[napi]
    pub fn project_tsconfig(&self) -> napi::Result<String> {
        Ok(xcss_resolver::ProjectConfig::load(&self.root)
            .map_err(napi::Error::from_reason)?
            .tsconfig
            .to_string_lossy()
            .replace('\\', "/"))
    }
    #[napi]
    pub fn resolve_import(
        &self,
        importer: String,
        specifier: String,
    ) -> napi::Result<Option<String>> {
        self.resolver
            .import(std::path::Path::new(&importer), &specifier)
            .map(|p| p.map(|p| p.to_string_lossy().replace('\\', "/")))
            .map_err(napi::Error::from_reason)
    }
    #[napi]
    pub fn clear_class_usage(&mut self) {
        self.class_diagnostics.clear();
        self.assets.cascade_levels.clear();
        self.assets.injected_variables.clear();
        self.assets.planned_names = None;
    }

    /// Replace the immutable TS project inputs independently of class-usage planning.
    #[napi]
    pub fn set_typescript_sources(
        &mut self,
        config: Option<String>,
        sources: Vec<NativeProjectSource>,
    ) {
        self.typescript = xcss_language_service::TypeScriptProject {
            config: config.unwrap_or_default(),
            files: sources
                .into_iter()
                .map(|source| {
                    let id = FileId(source.path);
                    let file =
                        std::sync::Arc::new(xcss_core::SourceFile::new(id.clone(), 0, source.text));
                    (id, file)
                })
                .collect(),
        };
        self.variants_dirty = true;
        self.clear_class_usage();
    }

    #[napi]
    pub fn plan_class_usage(
        &mut self,
        config: String,
        sources: Vec<NativeProjectSource>,
    ) -> napi::Result<NativeClassUsagePlan> {
        self.clear_class_usage();
        self.assets.planned_names = None;
        self.set_typescript_sources(Some(config.clone()), sources.clone());
        let snapshot = self.analysis_snapshot();
        let project = xcss_language_service::TypeScriptProject {
            config,
            files: sources
                .into_iter()
                .map(|source| {
                    let id = FileId(source.path);
                    let file = xcss_core::SourceFile::new(id.clone(), 0, source.text);
                    (id, std::sync::Arc::new(file))
                })
                .collect(),
        };
        let plan = xcss_language_service::class_usage(&project, &snapshot)
            .map_err(napi::Error::from_reason)?;
        self.class_diagnostics = plan.diagnostics.clone();
        let diagnostics = plan
            .diagnostics
            .into_iter()
            .map(|diagnostic| {
                let position = project
                    .files
                    .get(&diagnostic.location.file)
                    .and_then(|file| file.byte_to_utf16(diagnostic.location.range.start));
                let mut converted = convert_diagnostic(diagnostic, &snapshot);
                if let Some(position) = position {
                    converted.line = position.line as u32 + 1;
                    converted.column = position.character as u32 + 1;
                }
                if let Some((_, path)) = converted.module_id.split_once("__xcss_project_root__/") {
                    converted.module_id = path.to_owned();
                }
                converted
            })
            .collect();
        self.assets.injected_variables = plan.injected_variables;
        self.assets.cascade_levels = plan.cascade_levels;
        let mut sites = Vec::new();
        for (id, entries) in plan.sites {
            for entry in entries {
                let offset = |byte| project.files[&id].text()[..byte].encode_utf16().count() as u32;
                sites.push(NativeClassSite {
                    props: entry.props,
                    module_id: id
                        .0
                        .split_once("__xcss_project_root__/")
                        .map_or(id.0.as_str(), |(_, path)| path)
                        .to_owned(),
                    start: offset(entry.range.start),
                    end: offset(entry.range.end),
                    origins: entry
                        .origins
                        .into_iter()
                        .map(|origin| NativeClassOrigin {
                            module_id: origin.module.0,
                            class_name: origin.class,
                            variant_label: origin.variant_label,
                        })
                        .collect(),
                });
            }
        }
        let options = self.assets.clone();
        let names = xcss_core::project_names(&snapshot, &options).map_err(|errors| {
            napi::Error::from_reason(
                errors
                    .into_iter()
                    .map(|d| d.message.to_string())
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
        })?;
        self.assets.planned_names = Some(std::sync::Arc::new(names));
        Ok(NativeClassUsagePlan {
            connections: plan
                .connections
                .into_iter()
                .map(|(file, owner)| {
                    (
                        file.0
                            .split_once("__xcss_project_root__/")
                            .map_or(file.0.as_str(), |(_, p)| p)
                            .to_owned(),
                        owner.0,
                    )
                })
                .collect(),
            cascade_levels: self
                .assets
                .cascade_levels
                .iter()
                .map(|(f, &n)| (f.0.clone(), n))
                .collect(),
            sites,
            diagnostics,
        })
    }
    #[napi]
    pub fn set_file(
        &mut self,
        module_id: String,
        revision: u32,
        source: String,
    ) -> napi::Result<()> {
        self.clear_class_usage();
        self.variants_dirty = true;
        self.assets
            .asset_resolutions
            .remove(&FileId(module_id.clone()));
        self.resolver
            .assets(
                &self.root,
                &FileId(module_id.clone()),
                &source,
                &mut self.assets,
            )
            .map_err(napi::Error::from_reason)?;
        self.host
            .set_file(FileId(module_id), u64::from(revision), source)
            .map_err(|e| napi::Error::from_reason(format!("{e:?}")))
    }
    #[napi]
    pub fn remove_file(&mut self, module_id: String, revision: u32) -> napi::Result<()> {
        self.clear_class_usage();
        self.variants_dirty = true;
        self.assets
            .asset_resolutions
            .remove(&FileId(module_id.clone()));
        self.host
            .remove_file(&FileId(module_id), u64::from(revision))
            .map_err(|e| napi::Error::from_reason(format!("{e:?}")))
    }
    #[napi]
    pub fn set_resolution(&mut self, importer: String, specifier: String, target: Option<String>) {
        self.clear_class_usage();
        self.host
            .set_resolution(FileId(importer), specifier, target.map(FileId));
    }
    #[napi]
    pub fn compile_utilities(&mut self, entries: Vec<String>) -> NativeCompilation {
        let snapshot = self.analysis_snapshot();
        if self.class_diagnostics.iter().any(|d| d.code == "XC-010") {
            return convert_compilation(Err(self.class_diagnostics.clone()), &snapshot);
        }
        let state_errors: Vec<_> = self
            .class_diagnostics
            .iter()
            .filter(|d| d.code == "XC-016" && entries.contains(&d.location.file.0))
            .cloned()
            .collect();
        if !state_errors.is_empty() {
            return convert_compilation(Err(state_errors), &snapshot);
        }
        let planning = self.assets.clone();
        if let Ok(names) = xcss_core::project_names(&snapshot, &planning) {
            self.assets.planned_names = Some(std::sync::Arc::new(names));
        }
        let mut artifacts = Vec::new();
        let mut diagnostics = Vec::new();
        for entry in entries {
            match xcss_core::generate(
                &snapshot,
                &FileId(entry),
                &GenerateOptions {
                    cascade_levels: self.assets.cascade_levels.clone(),
                    planned_names: self.assets.planned_names.clone(),
                    injected_variables: self.assets.injected_variables.clone(),
                    asset_resolutions: self.assets.asset_resolutions.clone(),
                    ..GenerateOptions::default()
                },
            ) {
                Ok(project) => {
                    diagnostics.extend(project.diagnostics);
                    if let Some(shared) = project.utilities {
                        artifacts.push(shared);
                    }
                }
                Err(errors) => diagnostics.extend(errors),
            }
        }
        let mut success = !diagnostics.iter().any(|d| d.severity == Severity::Error);
        let utilities = if success {
            match xcss_core::merge_utilities(artifacts) {
                Ok(shared) => shared.map(convert_utilities),
                Err(errors) => {
                    diagnostics.extend(errors);
                    success = false;
                    None
                }
            }
        } else {
            None
        };
        NativeCompilation {
            success,
            artifacts: Vec::new(),
            utilities,
            diagnostics: diagnostics
                .into_iter()
                .map(|d| convert_diagnostic(d, &snapshot))
                .collect(),
        }
    }
    #[napi]
    pub fn compile_globals(&mut self) -> NativeCompilation {
        let snapshot = self.analysis_snapshot();
        if self.class_diagnostics.iter().any(|d| d.code == "XC-010") {
            return convert_compilation(Err(self.class_diagnostics.clone()), &snapshot);
        }
        let result = xcss_core::generate_globals(&snapshot, &self.assets, None).map(|module| {
            GeneratedProject {
                entry: FileId("__xcss_globals__.css".into()),
                modules: module.into_iter().collect(),
                utilities: None,
                diagnostics: snapshot
                    .diagnostics()
                    .iter()
                    .filter(|d| d.location.file.is_global() && d.severity == Severity::Warning)
                    .cloned()
                    .chain(
                        snapshot
                            .variable_diagnostics(&self.assets.injected_variables)
                            .into_iter()
                            .filter(|d| d.location.file.is_global()),
                    )
                    .collect(),
            }
        });
        convert_compilation(result, &snapshot)
    }
    #[napi]
    pub fn compile_constants(&mut self, entry: String) -> NativeConstants {
        let snapshot = self.analysis_snapshot();
        match xcss_core::generate_constants(&snapshot, &FileId(entry), &self.assets) {
            Ok(result) => NativeConstants {
                success: true,
                values: StringMap(result.values),
                source_dependencies: result
                    .source_dependencies
                    .into_iter()
                    .map(|f| f.0)
                    .collect(),
                diagnostics: Vec::new(),
            },
            Err(errors) => NativeConstants {
                success: false,
                values: StringMap(BTreeMap::new()),
                source_dependencies: Vec::new(),
                diagnostics: errors
                    .into_iter()
                    .map(|d| convert_diagnostic(d, &snapshot))
                    .collect(),
            },
        }
    }

    #[napi]
    pub fn compile(
        &mut self,
        entry: String,
        minify: Option<bool>,
        bundle: Option<bool>,
        omit_layer_order: Option<bool>,
    ) -> NativeCompilation {
        let snapshot = self.analysis_snapshot();
        if self.class_diagnostics.iter().any(|d| d.code == "XC-010") {
            return convert_compilation(Err(self.class_diagnostics.clone()), &snapshot);
        }
        let state_errors: Vec<_> = self
            .class_diagnostics
            .iter()
            .filter(|d| d.code == "XC-016" && d.location.file.0 == entry)
            .cloned()
            .collect();
        if !state_errors.is_empty() {
            return convert_compilation(Err(state_errors), &snapshot);
        }
        let planning = self.assets.clone();
        if let Ok(names) = xcss_core::project_names(&snapshot, &planning) {
            self.assets.planned_names = Some(std::sync::Arc::new(names));
        }
        let result = xcss_core::generate(
            &snapshot,
            &FileId(entry),
            &GenerateOptions {
                cascade_levels: self.assets.cascade_levels.clone(),
                injected_variables: self.assets.injected_variables.clone(),
                asset_resolutions: self.assets.asset_resolutions.clone(),
                planned_names: self.assets.planned_names.clone(),
                minify: minify.unwrap_or(false),
                bundle: bundle.unwrap_or(false),
                omit_layer_order: omit_layer_order.unwrap_or(false),
                ..GenerateOptions::default()
            },
        );
        convert_compilation(result, &snapshot)
    }
}
fn convert_utilities(mut u: xcss_core::GeneratedUtilities) -> NativeUtilities {
    NativeUtilities {
        css: u.css,
        source_map: u.source_map,
        source_dependencies: u.source_dependencies.into_iter().map(|f| f.0).collect(),
        rules: u
            .rule_order
            .into_iter()
            .map(|key| {
                let r = u.rules.remove(&key).unwrap();
                NativeUtilityRule {
                    key,
                    css: r.css,
                    source_map: r.source_map,
                }
            })
            .collect(),
    }
}
impl Default for Compiler {
    fn default() -> Self {
        Self::new()
    }
}
fn convert_diagnostic(d: Diagnostic, snapshot: &xcss_core::AnalysisSnapshot) -> NativeDiagnostic {
    let position = snapshot
        .syntax(&d.location.file)
        .and_then(|p| p.source.byte_to_utf16(d.location.range.start));
    NativeDiagnostic {
        code: d.code.into(),
        message: d.message.to_string(),
        severity: match d.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Information => "information",
        }
        .into(),
        module_id: d.location.file.0,
        span: NativeSpan {
            start: d.location.range.start as u32,
            end: d.location.range.end as u32,
        },
        line: position.map(|p| p.line as u32 + 1).unwrap_or(1),
        column: position.map(|p| p.character as u32 + 1).unwrap_or(1),
        related: d
            .related
            .into_iter()
            .map(|l| NativeLocation {
                module_id: l.file.0,
                span: NativeSpan {
                    start: l.range.start as u32,
                    end: l.range.end as u32,
                },
            })
            .collect(),
    }
}

pub mod formatting;

fn convert_compilation(
    result: Result<GeneratedProject, Vec<Diagnostic>>,
    snapshot: &xcss_core::AnalysisSnapshot,
) -> NativeCompilation {
    let (success, artifacts, diagnostics, utilities) = match result {
        Ok(GeneratedProject {
            modules,
            diagnostics,
            utilities,
            ..
        }) => (
            true,
            modules
                .into_iter()
                .map(|m| NativeArtifact {
                    module_id: m.module_id.0,
                    css: m.css,
                    source_map: m.source_map,
                    classes: StringMap(m.classes),
                    custom_properties: StringMap(m.custom_properties),
                    css_vars: StringMap(m.css_vars),
                    state_attributes: StringMap(m.state_attributes),
                    state_convention: match snapshot.naming_conventions().states {
                        xcss_core::NamingConvention::CamelCase => "camelCase",
                        xcss_core::NamingConvention::KebabCase => "kebab-case",
                    }
                    .into(),
                    stylesheet_dependencies: m
                        .stylesheet_dependencies
                        .into_iter()
                        .map(|s| s.0)
                        .collect(),
                    native_imports: m.native_imports,
                    source_dependencies: m.source_dependencies.into_iter().map(|s| s.0).collect(),
                })
                .collect(),
            diagnostics,
            utilities.map(convert_utilities),
        ),
        Err(diagnostics) => (false, Vec::new(), diagnostics, None),
    };
    NativeCompilation {
        success,
        artifacts,
        utilities,
        diagnostics: diagnostics
            .into_iter()
            .filter(|d| d.severity != Severity::Warning || !snapshot.warning_suppressed(d))
            .map(|d| convert_diagnostic(d, snapshot))
            .collect(),
    }
}
