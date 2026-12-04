use std::{collections::BTreeMap, sync::Arc};
use xcss_analysis::AnalysisHost;
use xcss_source::{FileId, SourceFile};
use xcss_typescript::{Project, check, resolve_variants};

fn project(files: &[(&str, &str)]) -> Project {
    Project {
        config: "tsconfig.json".into(),
        files: files
            .iter()
            .map(|(path, text)| {
                let id = FileId((*path).into());
                (id.clone(), Arc::new(SourceFile::new(id, 1, *text)))
            })
            .collect::<BTreeMap<_, _>>(),
    }
}

#[test]
fn resolves_unions_enums_aliases_and_reexports() {
    for (declaration, expected) in [
        (
            "export type Status = 'selected' | 'inactive';",
            vec!["inactive", "selected"],
        ),
        (
            "export enum Status { Selected = 'selected', Inactive = 'inactive' }",
            vec!["inactive", "selected"],
        ),
        (
            "export enum Status { Selected, Inactive }",
            vec!["Inactive", "Selected"],
        ),
        (
            "export enum Status { Selected = 0, Inactive = 0 }",
            vec!["Inactive", "Selected"],
        ),
        (
            "export enum Status { Selected = 'selected', Inactive = 2 }",
            vec!["Inactive", "selected"],
        ),
        (
            "type Values = 'selected' | 'inactive'; export type Status = Values;",
            vec!["inactive", "selected"],
        ),
        (
            "enum E { Selected, Inactive }; export type Status = E;",
            vec!["Inactive", "Selected"],
        ),
        (
            "enum E { Selected = 0, Inactive = 0 }; export type Status = E;",
            vec!["Inactive", "Selected"],
        ),
    ] {
        let mut host = AnalysisHost::new();
        let file = FileId("src/button.xcss".into());
        host.set_file(file.clone(), 1, "@variants Status from '@/barrel.ts' as State; .selected { @not-implemented; } .inactive { color: red; } .Selected {} .Inactive {}").unwrap();
        let project = project(&[
            (
                "tsconfig.json",
                r#"{"compilerOptions":{"strict":true,"module":"esnext","moduleResolution":"bundler","paths":{"@/*":["./src/*"]}},"files":["app.ts"]}"#,
            ),
            ("src/dto.ts", declaration),
            ("src/barrel.ts", "export { type Status } from './dto';"),
            (
                "app.ts",
                "import styles, { type Variants } from './src/button.xcss'; const good: Variants<'State'> = 'selected'; const bad: Variants<'State'> = 'wrong';",
            ),
        ]);
        let resolutions = resolve_variants(&project, &host.snapshot());
        assert!(
            resolutions.values().all(|r| r.warning.is_none()),
            "{declaration}: {resolutions:?}"
        );
        host.set_variant_resolutions(resolutions);
        let snapshot = host.snapshot();
        let interface = snapshot.module_interface(&file).unwrap();
        let mut members = interface.variants["State"].clone();
        members.sort();
        assert_eq!(members, expected, "{declaration}");
        assert!(!interface.variants.contains_key("Status"));
        let diagnostics = check(&project, &snapshot).unwrap();
        assert!(
            diagnostics.iter().any(|d| d.code == "XC-003"),
            "{diagnostics:?}"
        );
    }
}

#[test]
fn unresolved_contracts_warn_and_remain_permissive() {
    for (declaration, code) in [
        (None, "XC-515"),
        (Some("export type Other = 'a';"), "XC-516"),
        (Some("type Status = 'a'; export {};"), "XC-516"),
        (Some("type Status = 'a';"), "XC-516"),
        (Some("export type Status = string;"), "XC-517"),
        (Some("export type Status = 'a' | number;"), "XC-517"),
        (Some("export type Status = 'a' | 'missing';"), "XC-518"),
    ] {
        let mut host = AnalysisHost::new();
        let file = FileId("a.xcss".into());
        host.set_file(
            file.clone(),
            1,
            "@variants Status from './dto.ts'; .a { @not-implemented; }",
        )
        .unwrap();
        let mut project = project(&[
            (
                "tsconfig.json",
                r#"{"compilerOptions":{"strict":true,"module":"esnext","moduleResolution":"bundler"},"files":["app.ts"]}"#,
            ),
            (
                "app.ts",
                "import styles, { type Variants } from './a.xcss'; const v: Variants<'Status'> = 'anything';",
            ),
        ]);
        if let Some(text) = declaration {
            let id = FileId("dto.ts".into());
            project
                .files
                .insert(id.clone(), Arc::new(SourceFile::new(id, 1, text)));
        }
        let resolutions = resolve_variants(&project, &host.snapshot());
        host.set_variant_resolutions(resolutions);
        let snapshot = host.snapshot();
        assert!(
            snapshot.diagnostics().iter().any(|d| d.code == code),
            "{declaration:?}: {:?}",
            snapshot.diagnostics()
        );
        assert!(
            snapshot
                .diagnostics()
                .iter()
                .all(|d| d.severity == xcss_source::Severity::Warning)
        );
        if code != "XC-518" {
            assert!(check(&project, &snapshot).unwrap().is_empty());
        }
    }
}

#[test]
fn relative_import_without_tsconfig() {
    let mut host = AnalysisHost::new();
    host.set_file(
        FileId("a.xcss".into()),
        1,
        "@variants Status from './dto.ts'; .a {}",
    )
    .unwrap();
    let mut project = project(&[("dto.ts", "export type Status = 'a';")]);
    project.config.clear();
    let resolutions = resolve_variants(&project, &host.snapshot());
    assert!(
        resolutions.values().all(|r| r.warning.is_none()),
        "{resolutions:?}"
    );
}
