use std::sync::Arc;
use xcss_analysis::AnalysisHost;
use xcss_source::{FileId, SourceFile};
use xcss_typescript::{Project, class_usage};

fn plan(code: &str, extra: &[(&str, &str)]) -> xcss_typescript::ClassUsagePlan {
    let mut host = AnalysisHost::new();
    for name in ["a.xcss", "b.xcss"] {
        host.set_file(FileId(name.into()), 1, "@variants Button: .primary, .secondary; @variants Other: .primary; .Button {} .primary {} .secondary {} .global {}").unwrap();
    }
    let mut files = vec![
        (
            "tsconfig.json",
            r#"{"compilerOptions":{"strict":true,"jsx":"preserve","module":"esnext","moduleResolution":"bundler"},"include":["**/*.ts","**/*.tsx"]}"#,
        ),
        ("app.tsx", code),
    ];
    files.extend_from_slice(extra);
    let project = Project {
        config: "tsconfig.json".into(),
        files: files
            .into_iter()
            .map(|(p, s)| {
                let id = FileId(p.into());
                (id.clone(), Arc::new(SourceFile::new(id, 1, s)))
            })
            .collect(),
    };
    class_usage(&project, &host.snapshot()).unwrap()
}

#[test]
fn labels_arrays_conditions_and_effective_spreads() {
    let result = plan(
        r#"
import styles, { type Variants } from './a.xcss';
declare const value: Variants<'Button'>;
declare const flag: boolean;
declare const optional: { xVariant?: readonly ('primary' | 'secondary' | false)[] };
const fixed = ['primary', 'secondary'] as const;
<button xClass={[styles.Button, 'global']} xVariant={value}/>;
<button xVariant="primary"/>;
<button xVariant={['primary', flag && 'secondary', null, undefined, false]}/>;
<button xVariant={fixed}/>;
<button xVariant={false}/>;
<button xVariant={['primary', ...fixed]}/>;
<button {...{xVariant: ['primary', 'secondary']}}/>;
<button xVariant="invalid" {...{xVariant: 'primary'}}/>;
<button xVariant="secondary" {...optional}/>;
"#,
        &[],
    );
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let sites = &result.sites[&FileId("app.tsx".into())];
    assert_eq!(sites.len(), 9);
    assert!(
        sites
            .iter()
            .all(|s| s.origins.iter().all(|o| o.module.0 == "a.xcss"))
    );
}

#[test]
fn rejects_invalid_shapes_and_unknown_labels() {
    for value in [
        "'global'",
        "'absent'",
        "[['primary']]",
        "{primary:true}",
        "true",
        "123",
        "broad",
        "unsafe",
        "unknownValue",
        "styles.primary",
    ] {
        let source = format!(
            "import styles from './a.xcss'; declare const broad: string; declare const unsafe: any; declare const unknownValue: unknown; <button xVariant={{{value}}}/>;"
        );
        let result = plan(&source, &[]);
        assert!(
            result.diagnostics.iter().any(|d| d.code == "XC-017"),
            "{value}: {:?}",
            result.diagnostics
        );
    }
}

#[test]
fn variants_imports_require_the_connected_module() {
    for import in [
        "import type { Variants as V } from './b.xcss';",
        "import type { Variants as V } from './barrel';",
        "import * as B from './b.xcss'; type V = B.Variants<'Button'>;",
        "type V = import('./b.xcss').Variants<'Button'>;",
    ] {
        let source = format!("import styles from './a.xcss'; {import}");
        let result = plan(
            &source,
            &[(
                "barrel.ts",
                "import styles from './b.xcss'; export type { Variants } from './b.xcss';",
            )],
        );
        assert!(
            result.diagnostics.iter().any(|d| d.code == "XC-018"),
            "{import}: {:?}",
            result.diagnostics
        );
    }
    let result = plan("import type {Variants} from './a.xcss';", &[]);
    assert!(result.diagnostics.iter().any(|d| d.code == "XC-012"));
    let result = plan(
        "import styles, {type Variants as V} from './a.xcss'; import type {Variants as W} from '././a.xcss'; type Variants<T> = T;",
        &[],
    );
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
}

#[test]
fn foreign_types_cannot_enter_through_shared_aliases() {
    let result = plan(
        "import styles from './a.xcss'; import type {Foreign} from './shared'; declare const v: Foreign; <button xVariant={v}/>;",
        &[(
            "shared.ts",
            "import styles, {type Variants} from './b.xcss'; export type Foreign = Variants<'Button'>;",
        )],
    );
    assert!(
        result.diagnostics.iter().any(|d| d.code == "XC-018"),
        "{:?}",
        result.diagnostics
    );
}

#[test]
fn xclass_reports_typed_variant_migration() {
    for value in ["v", "[v]", "{[v]:true}"] {
        let result = plan(
            &format!(
                "import styles, {{type Variants}} from './a.xcss'; declare const v: Variants<'Button'>; <button xClass={{{value}}}/>;"
            ),
            &[],
        );
        assert!(
            result
                .diagnostics
                .iter()
                .any(|d| d.code == "XC-009" && d.message.to_string().contains("xVariant")),
            "{value}: {:?}",
            result.diagnostics
        );
    }
    let result = plan(
        "import styles, {type Variants} from './a.xcss'; declare const props: {xClass: readonly Variants<'Button'>[]}; <button {...props}/>;",
        &[],
    );
    assert!(result.diagnostics.iter().any(|d| d.code == "XC-009"));
}

#[test]
fn external_string_enums_and_unions_keep_their_values() {
    let result = plan(
        "import styles from './a.xcss'; import {Tone, type Choice} from './dto'; declare const choice: Choice; <button xVariant={[Tone.Primary, choice]}/>;",
        &[(
            "dto.ts",
            "export enum Tone {Primary = 'primary', Secondary = 'secondary'}; export type Choice = 'primary' | 'secondary';",
        )],
    );
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
}

#[test]
fn xvariant_requires_a_connection_and_resolved_group() {
    assert!(
        plan("<button xVariant='primary'/>", &[])
            .diagnostics
            .iter()
            .any(|d| d.code == "XC-012")
    );
    let mut host = AnalysisHost::new();
    host.set_file(
        FileId("a.xcss".into()),
        1,
        "@variants Missing from './missing.ts' as Tone; .primary {}",
    )
    .unwrap();
    let files = [
        (
            "tsconfig.json",
            r#"{"compilerOptions":{"strict":true,"jsx":"preserve","module":"esnext","moduleResolution":"bundler"},"files":["app.tsx"]}"#,
        ),
        (
            "app.tsx",
            "import styles, {type Variants} from './a.xcss'; declare const v: Variants<'Tone'>; <button xVariant={v}/>;",
        ),
    ];
    let project = Project {
        config: "tsconfig.json".into(),
        files: files
            .into_iter()
            .map(|(p, s)| {
                let id = FileId(p.into());
                (id.clone(), Arc::new(SourceFile::new(id, 1, s)))
            })
            .collect(),
    };
    let resolutions = xcss_typescript::resolve_variants(&project, &host.snapshot());
    host.set_variant_resolutions(resolutions);
    let result = class_usage(&project, &host.snapshot()).unwrap();
    assert!(
        result.diagnostics.iter().any(|d| d.code == "XC-017"),
        "{:?}",
        result.diagnostics
    );
}
