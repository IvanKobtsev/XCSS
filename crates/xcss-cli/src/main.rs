use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
    process,
};
use xcss_core::{AnalysisHost, FileId, GenerateOptions, Severity};
mod check;
mod cross_figma;
use check::check_project;
fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        process::exit(1);
    }
}
fn run() -> Result<(), String> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.first().is_some_and(|s| s == "cross-figma") {
        return cross_figma::run(&args[1..]);
    }
    if args.first().is_some_and(|s| s == "check") {
        return check_project(&args[1..]);
    }
    if args.len() < 4 || args[0] != "compile" || !matches!(args[2].as_str(), "--output" | "-o") {
        return Err("usage: xcss compile <input.xcss> --output <output.css> [--root <directory>] [--project <tsconfig.json>]".into());
    }
    let mut root_arg = None;
    let mut project_arg = None;
    for pair in args[4..].chunks(2) {
        if pair.len() != 2 {
            return Err("Expected a value after compile option".into());
        }
        match pair[0].as_str() {
            "--root" if root_arg.is_none() => root_arg = Some(PathBuf::from(&pair[1])),
            "--project" if project_arg.is_none() => project_arg = Some(PathBuf::from(&pair[1])),
            _ => return Err(format!("Unknown or duplicate option {}", pair[0])),
        }
    }
    let input = PathBuf::from(&args[1]);
    let output = PathBuf::from(&args[3]);
    if input.extension().is_none_or(|s| s != "xcss") {
        return Err("input must end in .xcss".into());
    }
    if output.extension().is_none_or(|s| s != "css")
        || output.to_string_lossy().ends_with(".module.css")
    {
        return Err(
            "output must end in .css, without .module.css (XCSS already scopes names)".into(),
        );
    }
    let root = canonical(if let Some(root) = root_arg {
        root
    } else {
        env::current_dir().map_err(|e| e.to_string())?
    })
    .map_err(|e| e.to_string())?;
    let input = canonical(input).map_err(|e| e.to_string())?;
    let output = portable_path(if output.is_absolute() {
        output
    } else {
        env::current_dir().map_err(|e| e.to_string())?.join(output)
    });
    if input == output {
        return Err("input and output must differ".into());
    }
    let resolver = xcss_resolver::Resolver::load(&root, project_arg.as_deref())?;
    let mut asset_options = GenerateOptions::default();
    let mut paths = Vec::new();
    scan(&root, &mut paths)?;
    paths.sort();
    let mut host = AnalysisHost::new();
    let project_config = xcss_resolver::ProjectConfig::load(&root)?;
    host.set_naming_conventions(project_config.naming_conventions);
    host.set_suffix_length(project_config.suffix_length)?;
    let mut files = BTreeMap::new();
    for path in paths {
        let module = module_id(&root, &path)?;
        let source = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        host.set_file(module.clone(), 1, source.clone())
            .map_err(|e| format!("{e:?}"))?;
        files.insert(module, (path, source));
    }
    for (module, (path, source)) in &files {
        resolver.assets(&root, module, source, &mut asset_options)?;
        for specifier in xcss_core::inspect_project_file(source).imports {
            let target = resolver
                .import(path, &specifier)
                .map_err(|error| format!("{}: {error}", module.0))?
                .and_then(|p| module_id(&root, &p).ok())
                .filter(|id| files.contains_key(id));
            host.set_resolution(module.clone(), specifier, target);
        }
    }
    let entry = module_id(&root, &input)?;
    let destinations: BTreeMap<_, _> = files
        .keys()
        .map(|id| {
            let path = if *id == entry {
                output.clone()
            } else {
                output
                    .parent()
                    .unwrap()
                    .join(".xcss")
                    .join(&id.0)
                    .with_extension("css")
            };
            (id.clone(), path)
        })
        .collect();
    let output_paths = destinations
        .iter()
        .map(|(id, path)| (id.clone(), path.to_string_lossy().replace('\\', "/")))
        .collect();
    let preliminary = host.snapshot();
    let project_config = xcss_resolver::ProjectConfig::load(&root)?;
    let config_path = project_arg
        .clone()
        .unwrap_or_else(|| project_config.tsconfig.clone());
    if !preliminary.variant_requests().is_empty() {
        let project = check::class_inputs(&root, &config_path)?;
        host.set_variant_resolutions(xcss_language_service::resolve_variants(
            &project,
            &preliminary,
        ));
    }
    let snapshot = host.snapshot();
    let mut injected_variables = Default::default();
    let mut cascade_levels = Default::default();
    let project_config = xcss_resolver::ProjectConfig::load(&root)?;
    if let Some(config) = project_arg.or_else(|| {
        project_config
            .tsconfig
            .is_file()
            .then_some(project_config.tsconfig)
    }) {
        let config = canonical(config).map_err(|e| e.to_string())?;
        let project = check::class_inputs(&root, &config)?;
        let has_sources = project.files.keys().any(|id| {
            !id.0.contains("node_modules/")
                && ![".d.ts", ".d.mts", ".d.cts"]
                    .iter()
                    .any(|ext| id.0.ends_with(ext))
                && [".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs"]
                    .iter()
                    .any(|ext| id.0.ends_with(ext))
        });
        if has_sources {
            let plan = xcss_language_service::class_usage(&project, &snapshot)?;
            let errors = plan
                .diagnostics
                .iter()
                .filter(|d| d.severity == Severity::Error)
                .map(|d| format!("{}: {}: {}", d.location.file.0, d.code, d.message))
                .collect::<Vec<_>>();
            if !errors.is_empty() {
                return Err(errors.join("\n"));
            }
            injected_variables = plan.injected_variables;
            cascade_levels = plan.cascade_levels;
            for diagnostic in plan.diagnostics.iter().filter(|d| {
                d.severity == Severity::Warning
                    && (!d.location.file.0.ends_with(".xcss") || d.code == "XC-514")
            }) {
                eprintln!(
                    "{}: warning {}: {}",
                    diagnostic.location.file.0, diagnostic.code, diagnostic.message
                );
            }
        }
    }
    let utilities_path = output.with_extension("utils.css");
    let result = xcss_core::generate(
        &snapshot,
        &entry,
        &GenerateOptions {
            include_globals: true,
            injected_variables,
            cascade_levels,
            asset_resolutions: asset_options.asset_resolutions,
            output_paths,
            source_root: Some(root.to_string_lossy().replace('\\', "/")),
            utilities_output_path: Some(utilities_path.to_string_lossy().replace('\\', "/")),
            ..GenerateOptions::default()
        },
    )
    .map_err(|diagnostics| {
        diagnostics
            .into_iter()
            .map(|d| {
                let pos = snapshot
                    .syntax(&d.location.file)
                    .and_then(|p| p.source.byte_to_utf16(d.location.range.start));
                format!(
                    "{}:{}:{}: {}: {}",
                    d.location.file.0,
                    pos.map(|p| p.line + 1).unwrap_or(1),
                    pos.map(|p| p.character + 1).unwrap_or(1),
                    d.code,
                    d.message
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    })?;
    for warning in &result.diagnostics {
        if warning.severity == Severity::Warning {
            eprintln!(
                "{}: warning {}: {}",
                warning.location.file.0, warning.code, warning.message
            );
        }
    }
    let mut writes = Vec::new();
    if let Some(shared) = &result.utilities {
        let mut map: serde_json::Value =
            serde_json::from_str(&shared.source_map).map_err(|e| e.to_string())?;
        map["sourceRoot"] = serde_json::Value::String(
            pathdiff::diff_paths(&root, utilities_path.parent().unwrap())
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/"),
        );
        map["file"] = serde_json::Value::String(
            utilities_path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
        );
        let map_path = PathBuf::from(format!("{}.map", utilities_path.display()));
        writes.push((
            utilities_path.clone(),
            format!(
                "{}\n/*# sourceMappingURL={} */\n",
                shared.css,
                map_path.file_name().unwrap().to_string_lossy()
            ),
        ));
        writes.push((map_path, serde_json::to_string(&map).unwrap()));
    }
    for module in result.modules {
        let path = &destinations[&module.module_id];
        let parent = path.parent().unwrap();
        let mut imports = String::new();
        if result.utilities.is_some() {
            let relative = pathdiff::diff_paths(&utilities_path, parent)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            imports.push_str(&format!(
                "@import {};\n",
                serde_json::to_string(&format!("./{relative}")).unwrap()
            ));
        }
        for dependency in &module.stylesheet_dependencies {
            let relative = pathdiff::diff_paths(&destinations[dependency], parent)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            imports.push_str(&format!(
                "@import {};\n",
                serde_json::to_string(&format!("./{relative}")).unwrap()
            ));
        }
        let mut css = module.css;
        if css.starts_with("@charset ") {
            if let Some(end) = css.find(';') {
                css.insert_str(end + 1, &format!("\n{imports}"));
            }
        } else {
            css = format!("{imports}{css}");
        }
        let map_path = PathBuf::from(format!("{}.map", path.display()));
        css.push_str(&format!(
            "\n/*# sourceMappingURL={} */\n",
            map_path.file_name().unwrap().to_string_lossy()
        ));
        let mut map: serde_json::Value =
            serde_json::from_str(&module.source_map).map_err(|e| e.to_string())?;
        map["sourceRoot"] = serde_json::Value::String(
            pathdiff::diff_paths(&root, parent)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/"),
        );
        map["file"] =
            serde_json::Value::String(path.file_name().unwrap().to_string_lossy().into_owned());
        // @import insertion shifts generated lines in the CSS artifact.
        if !imports.is_empty() {
            let count = imports.lines().count();
            let mappings = map["mappings"].as_str().unwrap_or("");
            map["mappings"] = serde_json::Value::String(format!("{}{mappings}", ";".repeat(count)));
        }
        writes.push((path.clone(), css));
        writes.push((map_path, serde_json::to_string(&map).unwrap()));
        writes.push((
            path.with_extension("exports.json"),
            serde_json::to_string_pretty(&module.classes).unwrap(),
        ));
    }
    write_transaction(writes)
}
fn module_id(root: &Path, path: &Path) -> Result<FileId, String> {
    path.strip_prefix(root)
        .map(|p| FileId(p.to_string_lossy().replace('\\', "/")))
        .map_err(|_| format!("{} is outside project root", path.display()))
}
fn scan(directory: &Path, files: &mut Vec<PathBuf>) -> Result<(), String> {
    for entry in fs::read_dir(directory).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            if [
                "node_modules",
                ".git",
                ".cache",
                "dist",
                "target",
                "coverage",
                ".xcss",
            ]
            .iter()
            .any(|name| entry.file_name() == *name)
            {
                continue;
            }
            scan(&path, files)?;
        } else if path.extension().is_some_and(|s| s == "xcss") {
            files.push(canonical(path).map_err(|e| e.to_string())?);
        }
    }
    Ok(())
}
fn write_transaction(writes: Vec<(PathBuf, String)>) -> Result<(), String> {
    let mut staged = Vec::new();
    for (index, (path, text)) in writes.into_iter().enumerate() {
        fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        let temp = path.with_extension(format!("xcss-{}-{index}.tmp", process::id()));
        let backup = path.with_extension(format!("xcss-{}-{index}.bak", process::id()));
        if let Err(error) = fs::write(&temp, text) {
            for (_, temp, _) in &staged {
                let _ = fs::remove_file(temp);
            }
            return Err(error.to_string());
        }
        staged.push((path, temp, backup));
    }
    let mut installed = Vec::new();
    for (path, temp, backup) in &staged {
        let had_output = path.exists();
        let result = (|| {
            if had_output {
                fs::rename(path, backup)?;
            }
            fs::rename(temp, path)
        })();
        if let Err(error) = result {
            if had_output && backup.exists() {
                let _ = fs::rename(backup, path);
            }
            for (path, backup, had) in installed.iter().rev() {
                let _ = fs::remove_file(path);
                if *had {
                    let _ = fs::rename(backup, path);
                }
            }
            for (_, temp, _) in &staged {
                let _ = fs::remove_file(temp);
            }
            return Err(error.to_string());
        }
        installed.push((path.clone(), backup.clone(), had_output));
    }
    for (_, backup, had) in installed {
        if had {
            fs::remove_file(backup).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn canonical(path: impl AsRef<Path>) -> std::io::Result<PathBuf> {
    fs::canonicalize(path).map(portable_path)
}
fn portable_path(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let text = path.to_string_lossy().replace('\\', "/");
        if let Some(rest) = text.strip_prefix("//?/UNC/") {
            PathBuf::from(format!("//{rest}"))
        } else {
            PathBuf::from(text.strip_prefix("//?/").unwrap_or(&text))
        }
    }
    #[cfg(not(windows))]
    {
        path
    }
}
