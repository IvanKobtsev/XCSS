use xcss_language_service::LanguageService;
use xcss_source::FileId;

#[test]
fn imported_variants_follow_unsaved_sources_and_keep_old_snapshots() {
    let mut service = LanguageService::new();
    let file = FileId("a.xcss".into());
    let dto = FileId("dto.ts".into());
    service
        .set_file(
            file.clone(),
            1,
            "@variants Status from './dto.ts' as State; .a { @not-implemented; } .empty {}".into(),
        )
        .unwrap();
    service
        .set_typescript_file(dto.clone(), 1, "export type Status = 'a' | 'b';".into())
        .unwrap();
    let old = service.snapshot();
    let diagnostics = old.diagnostics(&file);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert_eq!(diagnostics[0].code, "XC-518");
    assert_eq!(diagnostics[0].related[0].file, dto);
    assert_eq!(
        old.warnings(&file)
            .iter()
            .filter(|w| w.code == "XC-503")
            .count(),
        1
    );
    assert!(old.warnings(&file).iter().all(|w| w.code != "XC-505"));
    let definition = old.definition(
        &file,
        xcss_source::Position {
            line: 0,
            character: 12,
        },
    );
    assert_eq!(definition[0].file, dto);
    service
        .set_typescript_file(dto.clone(), 2, "export type Status = 'a';".into())
        .unwrap();
    assert!(service.snapshot().diagnostics(&file).is_empty());
    assert_eq!(old.diagnostics(&file).len(), 1);
    service.remove_typescript_file(&dto, 3).unwrap();
    assert_eq!(service.snapshot().diagnostics(&file)[0].code, "XC-515");
    service
        .set_typescript_file(dto.clone(), 4, "export type Status = 'a';".into())
        .unwrap();
    assert!(service.snapshot().diagnostics(&file).is_empty());
    service
        .set_file(
            file.clone(),
            2,
            "// @xcss-ignore XC-518\n@variants Status from './dto.ts';".into(),
        )
        .unwrap();
    assert!(service.snapshot().diagnostics(&file).is_empty());
}

#[test]
fn revisions_snapshots_unsaved_edits_and_utf16() {
    let mut service = LanguageService::new();
    let xcss = FileId("a.xcss".into());
    let ts = FileId("index.ts".into());
    service
        .set_file(xcss.clone(), 1, "@variants V: .one; .one {}".into())
        .unwrap();
    service
        .set_typescript_file(
            FileId("tsconfig.json".into()),
            1,
            r#"{"compilerOptions":{"strict":true},"files":["index.ts"]}"#.into(),
        )
        .unwrap();
    service.set_typescript_file(ts.clone(), 1, "import { styles, type Variants } from './a.xcss'; /* 😀 */ styles.absent; const v: Variants<'V'> = 'two';".into()).unwrap();
    service.set_typescript_project(Some("tsconfig.json".into()));
    let old = service.snapshot();
    let diagnostics = old.diagnostics(&ts);
    assert_eq!(diagnostics.len(), 2, "{diagnostics:?}");
    let missing = diagnostics.iter().find(|d| d.code == "XC-001").unwrap();
    assert_eq!(missing.location.range.start.character, 66);
    service
        .set_file(
            xcss.clone(),
            2,
            "@variants V: .two; .two {} .absent {}".into(),
        )
        .unwrap();
    let next = service.snapshot();
    assert!(
        next.diagnostics(&ts).is_empty(),
        "{:?}",
        next.diagnostics(&ts)
    );
    assert!(next.revision() > old.revision());
    assert_eq!(old.diagnostics(&ts).len(), 2);
    service.remove_typescript_file(&ts, 2).unwrap();
    assert!(
        service
            .set_typescript_file(ts.clone(), 2, String::new())
            .is_err()
    );
    service
        .set_typescript_file(ts.clone(), 3, "export {};".into())
        .unwrap();
    assert!(service.snapshot().diagnostics(&ts).is_empty());
    service.remove_file(&xcss, 3).unwrap();
    service
        .set_typescript_file(
            ts.clone(),
            4,
            "import { styles as s } from './a.xcss'; s.one;".into(),
        )
        .unwrap();
    let diagnostics = service.snapshot().diagnostics(&ts);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert_eq!(diagnostics[0].code, "XC-004");
}

#[test]
fn tsconfig_and_resolution_updates_invalidate_the_checker() {
    let mut service = LanguageService::new();
    let config = FileId("tsconfig.json".into());
    let ts = FileId("index.ts".into());
    service
        .set_file(FileId("a.xcss".into()), 1, ".one {}".into())
        .unwrap();
    service
        .set_file(FileId("b.xcss".into()), 1, ".two {}".into())
        .unwrap();
    service.set_typescript_project(Some(config.0.clone()));
    service
        .set_typescript_file(
            ts.clone(),
            1,
            "import { styles as s } from 'styles.xcss'; s.one;".into(),
        )
        .unwrap();
    service
        .set_typescript_file(
            config.clone(),
            1,
            r#"{"compilerOptions":{"paths":{"styles.xcss":["./a.xcss"]}},"files":["index.ts"]}"#
                .into(),
        )
        .unwrap();
    let old = service.snapshot();
    assert!(
        old.diagnostics(&ts).is_empty(),
        "{:?}",
        old.diagnostics(&ts)
    );
    service
        .set_typescript_file(
            config,
            2,
            r#"{"compilerOptions":{"paths":{"styles.xcss":["./b.xcss"]}},"files":["index.ts"]}"#
                .into(),
        )
        .unwrap();
    assert_eq!(service.snapshot().diagnostics(&ts).len(), 1);
    assert!(old.diagnostics(&ts).is_empty());
    service.set_typescript_project(None);
    assert!(service.snapshot().diagnostics(&ts).is_empty());
}
