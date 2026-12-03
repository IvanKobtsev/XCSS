use xcss_language_service::{HoverType, LanguageService, TOKEN_TYPES};
use xcss_source::{FileId, Position, SourceFile};

fn at(text: &str, needle: &str) -> Position {
    SourceFile::new(FileId("test".into()), 0, text)
        .byte_to_utf16(text.find(needle).unwrap())
        .unwrap()
}

#[test]
fn custom_states_complete_navigate_and_invalidate() {
    let css = ".Button { $:selected:hover { color: red; } $:phase--draft { color: blue; } $:phase--published { color: green; } }";
    let ts = "import styles from './a.xcss'; declare global { namespace JSX { interface IntrinsicElements { div: any } } } declare const phase: 'draft' | 'published'; <div xState={{ selected: true, phase }} />;";
    let file = FileId("a.xcss".into());
    let ts_file = FileId("app.tsx".into());
    let mut service = LanguageService::new();
    service.set_file(file.clone(), 1, css.into()).unwrap();
    service.set_typescript_project(Some("tsconfig.json".into()));
    service.set_typescript_file(FileId("tsconfig.json".into()), 1,
        r#"{"compilerOptions":{"strict":true,"jsx":"preserve","module":"esnext","moduleResolution":"bundler"},"files":["app.tsx"]}"#.into()).unwrap();
    service
        .set_typescript_file(ts_file.clone(), 1, ts.into())
        .unwrap();
    let snapshot = service.snapshot();
    assert!(snapshot.diagnostics(&file).is_empty());
    let definitions = snapshot.definition(&file, at(css, "$:phase--draft"));
    assert_eq!(definitions.len(), 1);
    assert_eq!(definitions[0].file, ts_file);
    let hover = snapshot.hover(&file, at(css, "$:selected")).unwrap();
    assert_eq!(
        hover.value_type,
        HoverType::Named("selected: boolean".into())
    );
    let references = snapshot.references(&ts_file, at(ts, "phase }}"), false);
    assert_eq!(references.len(), 2);
    let completions = snapshot.completion(&file, at(css, "phase--draft"));
    assert!(completions.iter().any(|c| c.label == "phase--published"));
    assert!(
        snapshot
            .semantic_tokens(&file)
            .iter()
            .any(|t| TOKEN_TYPES[t.token_type] == "pseudoClass" && t.length == "$:selected".len())
    );
    assert_eq!(
        snapshot.selectors(&file).selectors[1]
            .specificity
            .unwrap()
            .classes,
        3
    );
    service
        .set_typescript_file(ts_file.clone(), 2, ts.replace("selected: true, ", ""))
        .unwrap();
    assert!(
        service
            .snapshot()
            .diagnostics(&file)
            .iter()
            .any(|d| d.code == "XC-016")
    );
    assert!(snapshot.diagnostics(&file).is_empty());
    let incomplete = ".Button { $: }";
    service
        .set_file(file.clone(), 2, incomplete.into())
        .unwrap();
    let mut position = at(incomplete, "$:");
    position.character += 2;
    assert!(
        service
            .snapshot()
            .completion(&file, position)
            .iter()
            .any(|c| c.label == "phase--draft")
    );
    service.remove_typescript_file(&ts_file, 3).unwrap();
    assert!(
        service
            .snapshot()
            .definition(&file, at(css, "$:phase--draft"))
            .is_empty()
    );
}
