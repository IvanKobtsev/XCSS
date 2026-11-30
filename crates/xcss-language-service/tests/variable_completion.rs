use xcss_language_service::{Completion, LanguageService, ServiceSnapshot};
use xcss_source::{FileId, Position, SourceFile};

fn id(name: &str) -> FileId {
    FileId(name.into())
}

fn marked(source: &str) -> (String, Position) {
    let offset = source.find('|').unwrap();
    let text = source.replacen('|', "", 1);
    let position = SourceFile::new(id("test"), 1, text.clone())
        .byte_to_utf16(offset)
        .unwrap();
    (text, position)
}

fn labels(snapshot: &ServiceSnapshot, file: &str, position: Position) -> Vec<String> {
    snapshot
        .completion(&id(file), position)
        .into_iter()
        .map(|item| {
            assert_eq!(item.kind, "variable");
            item.label
        })
        .collect()
}

fn complete(source: &str) -> Vec<Completion> {
    let (text, position) = marked(source);
    let mut service = LanguageService::new();
    service.set_file(id("main.xcss"), 1, text).unwrap();
    service.snapshot().completion(&id("main.xcss"), position)
}

#[test]
fn value_contexts_offer_complete_lists_without_type_or_prefix_filtering() {
    let definitions = "@vars { --gap: length = 2px; } .a { --color: red; width: --external; }";
    for context in [
        ".b { color: --|; }",
        ".b { color: --zz|; }",
        ".b { color: var(|); }",
        ".b { color: VAR(  |  , red); }",
        ".b { color: var(|",
        ".b { color: var(--|",
        ".b { width: calc(1px + --|); }",
        ".b { color: var(--missing, --|); }",
        ".b { color: var(--missing, var(|)); }",
        ".b { @:paint(--|); }",
        "$x = --|;",
        "@vars { --initial = --|; }",
        "@function size(): length => --|;",
        "@injection paint($x: length = --|) {}",
        ".b { width: (--| as length); }",
        "@supports (width: --|) {}",
        "@media (width > --|) {}",
    ] {
        let items = complete(&format!("{definitions} {context}"));
        let names: Vec<_> = items.iter().map(|item| item.label.as_str()).collect();
        for name in ["--color", "--external", "--gap"] {
            assert!(names.contains(&name), "{context}: {names:?}");
        }
        assert!(!names.contains(&"--"), "{context}");
        assert!(!names.contains(&"--zz"), "{context}");
        assert!(items.iter().all(|item| item.kind == "variable"));
    }
}

#[test]
fn non_reference_contexts_have_no_variable_candidates() {
    for context in [
        ".b { color: |; }",
        ".b { --|: red; }",
        ".--| {}",
        "/* --| */",
        ".b { color: '--|'; }",
        ".b { color: var(/* --| */); }",
        ".b { color: url(--|); }",
        ".b { color: url(var(|)); }",
        "@raw { color: --|; }",
        "@vars { --|: length; }",
        "@vars { --x: --|; }",
        ".b { width: (--gap as --|); }",
        ".b { color: var(--gap, |); }",
        ".b { color: var(--gap |); }",
        ".b { color: var(| --gap); }",
        ".b { color: @:--|(); }",
        "@supports (--|: red) {}",
        "@supports selector(.--|) {}",
    ] {
        assert!(
            complete(&format!("@vars {{ --gap = 1px; }} {context}")).is_empty(),
            "{context}"
        );
    }
}

#[test]
fn globals_reuse_root_visibility_and_module_names_are_not_generated_names() {
    let (text, position) = marked(
        "@vars { --gap = 2px; } :root { --module-root: 3px; } .a { --local: red; width: --external; height: --external; color: --g|; }",
    );
    let mut service = LanguageService::new();
    service.set_file(id("main.xcss"), 1, text).unwrap();
    service.set_file(id("theme.global.xcss"), 1, ":root { --brand: red; --gap: 1px; } @media (dark) { :root { --conditional: blue; } } :root { @supports (display: grid) { --nested: 1px; } } :root .child { --child: red; } @vars { --scoped = 2px; }".into()).unwrap();
    service
        .set_file(
            id("other.xcss"),
            1,
            ":root { --other-root: red; } .a { --other: red; } @vars { --private = 1px; }".into(),
        )
        .unwrap();
    let old = service.snapshot();
    assert_eq!(
        labels(&old, "main.xcss", position),
        [
            "--brand",
            "--conditional",
            "--external",
            "--gap",
            "--local",
            "--module-root",
            "--nested"
        ]
    );
    service
        .set_file(id("theme.global.xcss"), 2, ":root { --new: red; }".into())
        .unwrap();
    let updated = service.snapshot();
    assert!(labels(&updated, "main.xcss", position).contains(&"--new".into()));
    assert!(!labels(&updated, "main.xcss", position).contains(&"--brand".into()));
    assert!(labels(&old, "main.xcss", position).contains(&"--brand".into()));
    service.remove_file(&id("theme.global.xcss"), 3).unwrap();
    assert!(!labels(&service.snapshot(), "main.xcss", position).contains(&"--new".into()));
}

#[test]
fn replacement_preserves_surroundings_and_uses_utf16_and_css_escaping() {
    for (context, original) in [
        (".b { /* 😀 */ color: --ga|rbage; }", "--garbage"),
        (".b { /* 😀 */ color: var( --ga|rbage, red); }", "--garbage"),
        (".b { /* 😀 */ color: var( | , red); }", ""),
        (".b { /* 😀 */ color: var(ga|rbage, red); }", "garbage"),
        (r".b { /* 😀 */ color: --g\61 |p; }", r"--g\61 p"),
    ] {
        let marked_source = format!(r".a {{ --a\+b: red; }} {context}");
        let (source, cursor) = marked(&marked_source);
        let item = complete(&marked_source)
            .into_iter()
            .find(|item| item.label == "--a+b")
            .unwrap();
        assert_eq!(item.new_text, r"--a\2b b");
        let file = SourceFile::new(id("main.xcss"), 1, source.clone());
        let start = file.utf16_to_byte(item.range.start).unwrap();
        let end = file.utf16_to_byte(item.range.end).unwrap();
        assert_eq!(&source[start..end], original, "{context}");
        assert!(item.range.start.character <= cursor.character);
        assert!(cursor.character <= item.range.end.character);
        let edited = format!("{}{}{}", &source[..start], item.new_text, &source[end..]);
        let expected = if original.is_empty() {
            marked_source.replacen('|', &item.new_text, 1)
        } else {
            source.replacen(original, &item.new_text, 1)
        };
        assert_eq!(edited, expected, "{context}");
    }
}

fn typescript_service(ts: &str) -> LanguageService {
    let mut service = LanguageService::new();
    service.set_file(id("a.xcss"), 1, "@vars { --gap = 1px; } .a { --border-color: red; width: --external; color: --brand; --123: red; --quote\\'key: red; }".into()).unwrap();
    service
        .set_file(id("theme.global.xcss"), 1, ":root { --brand: red; }".into())
        .unwrap();
    service.set_typescript_project(Some("tsconfig.json".into()));
    service
        .set_typescript_file(id("tsconfig.json"), 1, r#"{"files":["app.ts"]}"#.into())
        .unwrap();
    service
        .set_typescript_file(id("app.ts"), 1, ts.into())
        .unwrap();
    service
}

#[test]
fn typescript_variables_use_export_keys_and_contextual_insertion() {
    for (access, replacement) in [
        ("vars.|", "borderColor"),
        ("vars.ga|rbage", "borderColor"),
        ("vars['ga|rbage']", "borderColor"),
        ("vars[\"|\"]", "borderColor"),
        ("vars[|]", "\"borderColor\""),
        ("vars[`|`]", "borderColor"),
    ] {
        let (source, cursor) = marked(&format!(
            "import {{ cssVars as vars }} from './a.xcss'; /* 😀 */ {access}"
        ));
        let mut service = typescript_service(&source);
        let items = service.snapshot().completion(&id("app.ts"), cursor);
        let names: Vec<_> = items.iter().map(|item| item.label.as_str()).collect();
        for name in ["borderColor", "external", "gap"] {
            assert!(names.contains(&name), "{access}: {names:?}");
        }
        assert!(!names.contains(&"brand"));
        assert!(items.iter().all(|item| item.kind == "variable"));
        let item = items
            .iter()
            .find(|item| item.label == "borderColor")
            .unwrap();
        assert_eq!(item.new_text, replacement);
        let start = item.range.start.character;
        let end = item.range.end.character;
        let units: Vec<_> = source.encode_utf16().collect();
        assert_eq!(
            String::from_utf16(&units[start..end]).unwrap(),
            if access.contains("ga|rbage") {
                "garbage"
            } else {
                ""
            }
        );
        if access.starts_with("vars.") {
            assert!(!names.contains(&"123"));
            assert!(!names.contains(&"quote'key"));
        } else {
            assert!(names.contains(&"123"));
            let quoted = items.iter().find(|item| item.label == "quote'key").unwrap();
            assert_eq!(
                quoted.new_text,
                if access == "vars['ga|rbage']" {
                    "quote\\'key"
                } else if access == "vars[|]" {
                    "\"quote'key\""
                } else {
                    "quote'key"
                }
            );
        }
    }
}

#[test]
fn typescript_candidates_follow_revisions_and_resolved_receivers() {
    let (source, position) = marked("import { cssVars as vars } from './a.xcss'; vars.|");
    let mut service = typescript_service(&source);
    let old = service.snapshot();
    service
        .set_file(id("a.xcss"), 2, ".a { --new: red; }".into())
        .unwrap();
    assert_eq!(labels(&service.snapshot(), "app.ts", position), ["new"]);
    assert!(labels(&old, "app.ts", position).contains(&"gap".into()));
    for access in ["vars[dynamic|]", "plain.|", "missing.|"] {
        let (source, position) = marked(&format!(
            "import {{ cssVars as vars }} from './a.xcss'; const plain = {{}}; {access}"
        ));
        let mut service = typescript_service(&source);
        assert!(
            labels(&service.snapshot(), "app.ts", position).is_empty(),
            "{access}"
        );
    }
}
