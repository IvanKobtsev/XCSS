use xcss_language_service::LanguageService;
use xcss_source::FileId;

#[test]
fn duplicate_properties_warn_on_each_repeated_name() {
    let mut service = LanguageService::new();
    let file = FileId("a.xcss".into());
    let source =
        ".box {\n  width: 12px;\n  height: 20px;\n  width: 20px;\n  WIDTH: 30px !important;\n}";
    service.set_file(file.clone(), 1, source.into()).unwrap();
    let snapshot = service.snapshot();
    assert!(snapshot.diagnostics(&file).is_empty());
    let warnings = snapshot.warnings(&file);
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    for (warning, line) in warnings.iter().zip([3, 4]) {
        assert_eq!(warning.code, "XC-519");
        assert_eq!(warning.category, "duplicate-property");
        assert_eq!(warning.range.start.line, line);
        assert_eq!(warning.range.start.character, 2);
        assert_eq!(warning.range.end.character, 7);
    }
    assert_eq!(
        warnings[0].message,
        "Property 'width' is declared more than once in this block."
    );
}

#[test]
fn duplicate_properties_respect_block_boundaries_and_css_names() {
    let mut service = LanguageService::new();
    let file = FileId("a.global.xcss".into());
    let source = r#"
.box {
    width: 12px;
    &:hover { width: 20px; }
    @media (width > 100px) { width: 30px; width: 40px; }
    w\69 dth: 20px;
    --Size: 1px;
    --size: 2px;
    --Size: 3px;
    -webkit-transform: none;
    transform: none;
    margin: 0;
    margin-left: 1px;
}
.box { width: 50px; }
.other { width: 60px; }
@raw { .raw { width: 1px; width: 2px; } }
"#;
    service.set_file(file.clone(), 1, source.into()).unwrap();
    let warnings = service.snapshot().warnings(&file);
    let duplicates: Vec<_> = warnings.iter().filter(|w| w.code == "XC-519").collect();
    assert_eq!(duplicates.len(), 3, "{warnings:?}");
    assert_eq!(
        duplicates
            .iter()
            .map(|w| w.range.start.line)
            .collect::<Vec<_>>(),
        [4, 5, 8]
    );
}

#[test]
fn duplicate_properties_support_suppression_and_revision_updates() {
    for newline in ["\n", "\r\n"] {
        let mut service = LanguageService::new();
        let file = FileId("a.xcss".into());
        let source =
            ".box {\n width: 12px;\n // @xcss-ignore xc-519\n width: 20px;\n width: 30px;\n}"
                .replace('\n', newline);
        service.set_file(file.clone(), 1, source).unwrap();
        let old = service.snapshot();
        let warnings = old.warnings(&file);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(warnings[0].code, "XC-519");
        assert_eq!(warnings[0].range.start.line, 4);
        service
            .set_file(file.clone(), 2, ".box { width: 12px; }".into())
            .unwrap();
        assert!(service.snapshot().warnings(&file).is_empty());
        assert_eq!(old.warnings(&file).len(), 1);
    }
}

#[test]
fn constants_and_callable_parameters_warn_by_bound_declaration() {
    let mut service = LanguageService::new();
    let file = FileId("a.xcss".into());
    let source = r#"$unused = 1px;
$used = 2px;
$default = 3px;
$initializer = 4px;
$unread = $initializer;
@function scale($size: length, $extra: length = $default): length => $size;
@injection paint($size: length, $earlier: length, $later: length = $earlier) {
    $local = $used;
    .nested { width: $local; }
}
@util gap($size: length) { margin: $size; }
.a { @:paint(1px, 2px); width: @:scale(1px); }
"#;
    service.set_file(file.clone(), 1, source.into()).unwrap();
    let snapshot = service.snapshot();
    assert!(
        snapshot.diagnostics(&file).is_empty(),
        "{:?}",
        snapshot.diagnostics(&file)
    );
    let warnings = snapshot.warnings(&file);
    assert_eq!(
        warnings
            .iter()
            .map(|w| (w.code, w.category, w.message.as_str()))
            .collect::<Vec<_>>(),
        [
            (
                "XC-512",
                "unused-constant",
                "Constant '$unused' is unused in this module."
            ),
            (
                "XC-512",
                "unused-constant",
                "Constant '$unread' is unused in this module."
            ),
            (
                "XC-513",
                "unused-parameter",
                "Parameter '$extra' is unused in this callable."
            ),
            (
                "XC-513",
                "unused-parameter",
                "Parameter '$size' is unused in this callable."
            ),
            (
                "XC-513",
                "unused-parameter",
                "Parameter '$later' is unused in this callable."
            ),
        ]
    );
    assert!(snapshot.class_warnings(&file).is_empty());
}

#[test]
fn constant_and_parameter_reads_are_lexical_even_in_global_files() {
    let mut service = LanguageService::new();
    let file = FileId("a.global.xcss".into());
    service
        .set_file(
            file.clone(),
            1,
            r#"
$outside = 1px;
.a { $same = 2px; width: $same; }
.b { $same = 3px; }
@function used($same: length): length => $same;
@function unused($same: length): length => 1px;
@injection uncalled($read: length) { width: $read; }
@util uncalled-util($unused: length) { height: 1px; }
"#
            .into(),
        )
        .unwrap();
    service
        .set_file(FileId("b.xcss".into()), 1, ".b { width: $outside; }".into())
        .unwrap();
    let snapshot = service.snapshot();
    assert!(
        snapshot.diagnostics(&file).is_empty(),
        "{:?}",
        snapshot.diagnostics(&file)
    );
    let warnings = snapshot.warnings(&file);
    assert_eq!(warnings.len(), 4, "{warnings:?}");
    assert_eq!(
        warnings[0].message,
        "Constant '$outside' is unused in this module."
    );
    assert_eq!(
        warnings[1].message,
        "Constant '$same' is unused in this module."
    );
    assert_eq!(warnings[1].range.start.line, 3);
    assert_eq!(
        warnings[2].message,
        "Parameter '$same' is unused in this callable."
    );
    assert_eq!(warnings[2].range.start.line, 5);
    assert_eq!(
        warnings[3].message,
        "Parameter '$unused' is unused in this callable."
    );
}

#[test]
fn constant_and_parameter_warnings_preserve_names_and_ignore_opaque_text() {
    let mut service = LanguageService::new();
    let file = FileId("a.xcss".into());
    service
        .set_file(
            file.clone(),
            1,
            r#"/* 😀 */ $s\69 ze = 1px;
@injection paint($r\61 w: length) {
    content: "$size $raw";
    /* width: $size; */ // width: $raw;
    @raw { width: $size; height: $raw; $opaque = 1px; }
}
"#
            .into(),
        )
        .unwrap();
    let warnings = service.snapshot().warnings(&file);
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert_eq!(
        warnings[0].message,
        r#"Constant '$s\69 ze' is unused in this module."#
    );
    assert_eq!(warnings[0].range.start.character, 9);
    assert_eq!(warnings[0].range.end.character, 17);
    assert_eq!(
        warnings[1].message,
        r#"Parameter '$r\61 w' is unused in this callable."#
    );
    assert_eq!(warnings[1].range.start.line, 1);
    assert_eq!(warnings[1].range.start.character, 17);
    assert_eq!(warnings[1].range.end.character, 24);
}

#[test]
fn constant_and_parameter_warnings_support_suppression_and_revision_updates() {
    for newline in ["\n", "\r\n"] {
        let mut service = LanguageService::new();
        let file = FileId("a.xcss".into());
        let source = "// @xcss-ignore xc-512\n$hidden = 1px;\n$visible = 2px;\n@injection paint(\n// @xcss-ignore xc-513\n$ignored: length,\n$parameter: length\n) { BODY }".replace('\n', newline);
        service
            .set_file(file.clone(), 1, source.replace("BODY", ""))
            .unwrap();
        let old = service.snapshot();
        let warnings = old.warnings(&file);
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert_eq!(warnings[0].code, "XC-512");
        assert_eq!(warnings[1].code, "XC-513");
        let read_source = source.replace("BODY", "width: $parameter;");
        service
            .set_file(
                file.clone(),
                2,
                format!("{read_source}\n.a {{ width: $visible; }}"),
            )
            .unwrap();
        assert!(service.snapshot().warnings(&file).is_empty());
        assert_eq!(old.warnings(&file).len(), 2);
        service
            .set_file(file.clone(), 3, source.replace("BODY", ""))
            .unwrap();
        assert_eq!(service.snapshot().warnings(&file).len(), 2);
    }
}

#[test]
fn unused_variables_warn_at_every_declaration_in_source_order() {
    let mut service = LanguageService::new();
    let file = FileId("a.xcss".into());
    service.set_file(file.clone(), 1, "@vars { --z = 1px; --used = 2px; }\n.a { --z: 3px; --raw: 20px; --raw: 30px; width: --used; }\n.b { --used: 4px; }".into()).unwrap();
    let snapshot = service.snapshot();
    let warnings = snapshot.warnings(&file);
    assert_eq!(warnings.iter().filter(|w| w.code == "XC-519").count(), 1);
    let warnings: Vec<_> = warnings.iter().filter(|w| w.code == "XC-511").collect();
    assert_eq!(warnings.len(), 4, "{warnings:?}");
    assert_eq!(
        warnings
            .iter()
            .map(|w| w.message.as_str())
            .collect::<Vec<_>>(),
        [
            "Variable '--z' is unused in this module.",
            "Variable '--z' is unused in this module.",
            "Variable '--raw' is unused in this module.",
            "Variable '--raw' is unused in this module.",
        ]
    );
    for warning in &warnings {
        assert_eq!(warning.code, "XC-511");
        assert_eq!(warning.category, "unused-variable");
    }
    assert_eq!(warnings[0].range.start.line, 0);
    assert_eq!(warnings[0].range.start.character, 8);
    assert_eq!(warnings[0].range.end.character, 11);
    assert!(warnings.windows(2).all(|w| {
        (w[0].range.start.line, w[0].range.start.character)
            < (w[1].range.start.line, w[1].range.start.character)
    }));
    assert!(snapshot.class_warnings(&file).is_empty());
}

#[test]
fn variable_reads_anywhere_in_the_module_count_without_reachability_analysis() {
    let mut service = LanguageService::new();
    let file = FileId("a.xcss".into());
    service
        .set_file(
            file.clone(),
            1,
            r#"
@vars {
    --short = 1px; --native = 2px; --fallback = 3px; --nested = 4px;
    --function = 5px; --injection = 6px; --initial = 7px;
    --scoped-initial = 8px; --unused-initializer = --scoped-initial;
    --annotated = 9px;
}
.a {
    width: --short; height: var(--native); margin: var(--external, var(--fallback));
    --unused-raw: --initial;
    &:hover { width: --nested; height: (--annotated as length); }
}
@function size(): length => --function;
@injection paint { width: --injection; }
"#
            .into(),
        )
        .unwrap();
    let warnings = service.snapshot().warnings(&file);
    let unused: Vec<_> = warnings.iter().filter(|w| w.code == "XC-511").collect();
    assert_eq!(unused.len(), 2, "{warnings:?}");
    assert!(unused[0].message.contains("'--unused-initializer'"));
    assert!(unused[1].message.contains("'--unused-raw'"));
}

#[test]
fn variable_warnings_ignore_opaque_text_and_preserve_escaped_names_and_utf16() {
    let mut service = LanguageService::new();
    let file = FileId("a.xcss".into());
    service
        .set_file(
            file.clone(),
            1,
            r#"/* 😀 */ @vars { --s\69 ze = 1px; --read = 2px; }
.a { --r\61 w: 20px; --only-text: 1px; width: var(--r\65 ad); content: "--size --raw --only-text"; }
/* width: --size; */ // height: var(--raw);
@raw { .a { width: --size; height: var(--raw); --opaque: 1px; color: --only-text; } }
"#
            .into(),
        )
        .unwrap();
    let warnings = service.snapshot().warnings(&file);
    let unused: Vec<_> = warnings.iter().filter(|w| w.code == "XC-511").collect();
    assert_eq!(unused.len(), 3, "{warnings:?}");
    assert_eq!(
        unused[0].message,
        r#"Variable '--s\69 ze' is unused in this module."#
    );
    assert_eq!(unused[0].range.start.line, 0);
    assert_eq!(unused[0].range.start.character, 17);
    assert_eq!(unused[0].range.end.character, 26);
    assert_eq!(
        unused[1].message,
        r#"Variable '--r\61 w' is unused in this module."#
    );
    assert_eq!(unused[1].range.start.character, 5);
    assert_eq!(unused[1].range.end.character, 13);
    assert!(unused[2].message.contains("'--only-text'"));
}

#[test]
fn variable_warnings_are_module_local_and_global_files_are_exempt() {
    let mut service = LanguageService::new();
    let file = FileId("a.xcss".into());
    let global = FileId("theme.global.xcss".into());
    service
        .set_file(
            file.clone(),
            1,
            "@vars { --size = 1px; } .a { --raw: 2px; }".into(),
        )
        .unwrap();
    service
        .set_file(
            FileId("b.xcss".into()),
            1,
            ".b { width: --size; height: var(--raw); }".into(),
        )
        .unwrap();
    service
        .set_file(
            global.clone(),
            1,
            "@vars { --scoped = 1px; } :root { --theme: red; } .a { --other: 2px; }".into(),
        )
        .unwrap();
    service
        .set_typescript_file(
            FileId("tsconfig.json".into()),
            1,
            r#"{"files":["app.ts"]}"#.into(),
        )
        .unwrap();
    service.set_typescript_file(FileId("app.ts".into()), 1,
        "import { vars, xVars } from './a.xcss'; vars.size; vars.raw; xVars({ size: '3px', raw: '4px' });".into()).unwrap();
    service.set_typescript_project(Some("tsconfig.json".into()));
    let snapshot = service.snapshot();
    assert!(snapshot.typescript_project_warning().is_none());
    assert!(snapshot.diagnostics(&FileId("app.ts".into())).is_empty());
    assert_eq!(
        snapshot
            .warnings(&file)
            .iter()
            .filter(|w| w.code == "XC-511")
            .count(),
        2
    );
    assert!(
        snapshot
            .warnings(&global)
            .iter()
            .all(|w| w.code != "XC-511")
    );
    assert!(
        snapshot
            .warnings(&FileId("b.xcss".into()))
            .iter()
            .all(|w| w.code != "XC-511")
    );
}

#[test]
fn variable_warning_suppression_and_updates_preserve_old_snapshots() {
    for newline in ["\n", "\r\n"] {
        let mut service = LanguageService::new();
        let file = FileId("a.xcss".into());
        let source = "@vars {\n// @xcss-ignore xc-511\n--hidden = 1px;\n--visible = 2px;\n}\n.a {\n// @xcss-ignore xc-511\n--raw: 3px;\n--visible-raw: 4px;\n}".replace('\n', newline);
        service.set_file(file.clone(), 1, source.clone()).unwrap();
        let old = service.snapshot();
        assert_eq!(old.warnings(&file).len(), 2);
        service
            .set_file(
                file.clone(),
                2,
                format!("{source}\n.b {{ width: --visible; height: var(--visible-raw); }}"),
            )
            .unwrap();
        assert!(service.snapshot().warnings(&file).is_empty());
        assert_eq!(old.warnings(&file).len(), 2);
        service.set_file(file.clone(), 3, source).unwrap();
        assert_eq!(service.snapshot().warnings(&file).len(), 2);
        service.remove_file(&file, 4).unwrap();
        assert!(service.snapshot().warnings(&file).is_empty());
    }
}

#[test]
fn unknown_at_rules_use_name_ranges_and_preserve_class_queries() {
    let mut service = LanguageService::new();
    let file = FileId("a.xcss".into());
    service.set_file(file.clone(), 1,
        "/* 😀 */ @medai screen;\n.empty {}\n@injection paint { @suports (display: grid) {} }\n@function f(): number { @retun 1; }\n.a { @VARs {} @-webkit-keyframe foo {} }".into()).unwrap();
    let snapshot = service.snapshot();
    let warnings = snapshot.warnings(&file);
    let unknown: Vec<_> = warnings.iter().filter(|w| w.code == "XC-505").collect();
    assert_eq!(unknown.len(), 5, "{warnings:?}");
    assert_eq!(unknown[0].message, "Unknown at-rule '@medai'.");
    assert_eq!(unknown[0].category, "unknown-at-rule");
    assert_eq!(unknown[0].range.start.line, 0);
    assert_eq!(unknown[0].range.start.character, 9);
    assert_eq!(unknown[0].range.end.character, 15);
    assert!(warnings.windows(2).all(|w| {
        (w[0].range.start.line, w[0].range.start.character)
            <= (w[1].range.start.line, w[1].range.start.character)
    }));
    assert!(
        snapshot
            .class_warnings(&file)
            .iter()
            .all(|w| w.code != "XC-505")
    );
    assert!(
        snapshot
            .class_warnings(&file)
            .iter()
            .any(|w| w.code == "XC-503")
    );
}

#[test]
fn css_names_directives_and_opaque_regions_are_not_unknown() {
    let mut service = LanguageService::new();
    let file = FileId("a.xcss".into());
    service
        .set_file(
            file.clone(),
            1,
            r#"
@MEDIA screen {} @supports(display: grid) {} @container card {} @layer a;
@scope {} @starting-style {} @keyframes spin {} @-webkit-keyframes spin {}
@font-face {} @font-palette-values --p {} @counter-style foo {} @property --x {}
@page { @top-left {} @bottom-right-corner {} @left-middle {} }
@font-feature-values Font { @swash {} @styleset {} @character-variant {} @historical-forms {} }
@view-transition {} @position-try --x {} @custom-media --small (width < 1px);
@charset "utf-8"; @namespace svg "x"; @document url(x) {} @-moz-document url(x) {}
@m\65 dia screen {} @\73 upports(display: grid) {}
@vars { --x: number = 1; --y: number = 2; }
@injection paint { @content; } @util .util { color: red; }
@function value(): number => 1; @variants V: .a; @:paint;
@raw { @bogus; // @xcss-ignore xc-505
  @other {} }
/* @comment; */ // @line;
.a { content: "@string;"; background: url("@url"); }
@mixin foo {} @include foo; @return 1;
@; @-; @?;
"#
            .into(),
        )
        .unwrap();
    let snapshot = service.snapshot();
    assert!(
        snapshot.warnings(&file).iter().all(|w| w.code != "XC-505"),
        "{:?}",
        snapshot.warnings(&file)
    );
    assert!(
        snapshot
            .diagnostics(&file)
            .iter()
            .any(|d| d.legacy_code == Some("syntax.sass"))
    );
}

#[test]
fn unknown_at_rule_suppression_is_selective_physical_and_revisioned() {
    for newline in ["\n", "\r\n"] {
        let mut service = LanguageService::new();
        let file = FileId("a.xcss".into());
        let source = "// @xcss-ignore xc-505\n@one; @two; .empty {}\n// @xcss-ignore xc-505\n\n@three;\n@four\n// @xcss-ignore xc-505\nfoo;\n@five;".replace('\n', newline);
        service.set_file(file.clone(), 1, source.clone()).unwrap();
        let old = service.snapshot();
        let warnings = old.warnings(&file);
        assert_eq!(
            warnings.iter().map(|w| w.code).collect::<Vec<_>>(),
            ["XC-503", "XC-505", "XC-505", "XC-505"]
        );
        assert_eq!(warnings[1].message, "Unknown at-rule '@three'.");
        assert_eq!(warnings[2].range.start.line, 5);
        let other = FileId("b.xcss".into());
        service.set_file(other.clone(), 1, "@one;".into()).unwrap();
        assert_eq!(service.snapshot().warnings(&other).len(), 1);
        service
            .set_file(
                file.clone(),
                2,
                source.replace("@xcss-ignore", "ordinary comment"),
            )
            .unwrap();
        assert_eq!(service.snapshot().warnings(&file).len(), 6);
        assert_eq!(old.warnings(&file).len(), 4);
        service
            .set_file(file.clone(), 3, "@media screen {}".into())
            .unwrap();
        assert!(service.snapshot().warnings(&file).is_empty());
        assert!(
            service
                .snapshot()
                .warnings(&FileId("missing.xcss".into()))
                .is_empty()
        );
    }
}

#[test]
fn non_standalone_suppressions_do_not_hide_unknown_rules() {
    let mut service = LanguageService::new();
    let file = FileId("a.xcss".into());
    service.set_file(file.clone(), 1, "@known-typo; // @xcss-ignore xc-505\n@second;\n/* @xcss-ignore xc-505 */\n@third;\n@raw { // @xcss-ignore xc-505\n@raw-typo; }\n@fourth;".into()).unwrap();
    assert_eq!(service.snapshot().warnings(&file).len(), 4);
}

#[test]
fn classes_count_only_typescript_and_variant_memberships() {
    let mut service = LanguageService::new();
    let file = FileId("a.xcss".into());
    service.set_file(file.clone(), 1, ".used { color: red; } .variant {} .unused {} .unused {} .parent { .child { color: red; } } @variants V: .variant;".into()).unwrap();
    let before = service.snapshot();
    assert!(
        before
            .class_warnings(&file)
            .iter()
            .all(|w| !w.message.contains("unused in"))
    );
    service
        .set_typescript_file(
            FileId("tsconfig.json".into()),
            1,
            r#"{"files":["app.ts"]}"#.into(),
        )
        .unwrap();
    service
        .set_typescript_file(
            FileId("app.ts".into()),
            1,
            "import { styles } from './a.xcss'; styles.used;".into(),
        )
        .unwrap();
    service.set_typescript_project(Some("tsconfig.json".into()));
    let warnings = service.snapshot().class_warnings(&file);
    let unused: Vec<_> = warnings
        .iter()
        .filter(|w| w.message.contains("unused in"))
        .map(|w| w.message.as_str())
        .collect();
    assert_eq!(unused.len(), 3, "{warnings:?}");
    assert!(unused.iter().any(|w| w.contains("'unused'")));
    assert!(unused.iter().any(|w| w.contains("'parent'")));
    assert!(unused.iter().any(|w| w.contains("'child'")));
    assert_eq!(
        warnings
            .iter()
            .filter(|w| w.message.contains("empty declaration"))
            .count(),
        3
    );
    service
        .set_typescript_file(FileId("tsconfig.json".into()), 2, "{ invalid:".into())
        .unwrap();
    assert!(
        service
            .snapshot()
            .class_warnings(&file)
            .iter()
            .all(|w| !w.message.contains("unused in"))
    );
}

#[test]
fn nested_rules_injections_and_comments() {
    let mut service = LanguageService::new();
    let file = FileId("a.xcss".into());
    service.set_file(file.clone(), 1, "@injection paint { color: red; } .empty { /* comment */ } .injected { @:paint; } .nested { &:hover { color: red; } } :global(.external) {}".into()).unwrap();
    let warnings = service.snapshot().class_warnings(&file);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].message.contains("'empty'"));
}
