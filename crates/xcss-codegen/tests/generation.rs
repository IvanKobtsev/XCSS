use xcss_analysis::AnalysisHost;
use xcss_codegen::{GenerateOptions, GeneratedProject, generate};
use xcss_source::FileId;
fn id(name: &str) -> FileId {
    FileId(name.into())
}

#[test]
fn custom_states_attach_to_the_element_and_keep_modules_isolated() {
    let source = ".Button { $:selected:hover, $:phase--draft$:selected { color: red; } & > $:status--draft { color: blue; } &:not($:selected) { opacity: .5; } }";
    let result = compile(&[("a.xcss", source), ("b.xcss", source)], "a.xcss", &[]).unwrap();
    let module = &result.modules[0];
    let selected = &module.state_attributes["selected"];
    assert!(
        module
            .css
            .contains(&format!(".Button_000[{selected}=\"true\"]:hover")),
        "{}",
        module.css
    );
    assert!(
        module.css.contains(&format!("[{selected}=\"true\"]")),
        "{}",
        module.css
    );
    assert_eq!(module.state_attributes.len(), 3);
    assert!(!module.css.contains("$:"));
    let other = compile(&[("a.xcss", source), ("b.xcss", source)], "b.xcss", &[]).unwrap();
    assert_ne!(selected, &other.modules[0].state_attributes["selected"]);
}

#[test]
fn custom_states_escape_values_and_preserve_opaque_text() {
    let source = r#".Button { $:phase--Draft, $:phase--draft { color: red; } $:phase--needs\ review { color: blue; } [data-example='$:selected'] { content: '$:selected'; } }"#;
    let result = compile(&[("a.xcss", source)], "a.xcss", &[]).unwrap();
    let module = &result.modules[0];
    assert_ne!(
        module.state_attributes["phase--Draft"],
        module.state_attributes["phase--draft"]
    );
    assert!(module.state_attributes.contains_key("phase--needs review"));
    assert!(!module.state_attributes.contains_key("selected"));
    for attribute in module.state_attributes.values() {
        assert!(
            attribute
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_'))
        );
        assert!(module.css.contains(attribute));
    }
    assert!(module.css.contains("$:selected"));
}

#[test]
fn placeholders_are_erased_but_classes_stay_exported() {
    let result = compile(&[("a.xcss", ".Button { &.selected { @not-implemented; } &.inactive { color: red; } } :global(.pending) { @not-implemented; }")], "a.xcss", &[]).unwrap();
    let module = &result.modules[0];
    assert!(module.classes.contains_key("selected"));
    assert!(!module.css.contains("@not-implemented"));
    assert!(module.css.contains("color: red"));
}

#[test]
fn flattened_lists_keep_branch_specificity_and_declaration_order() {
    let result = compile(&[("a.xcss", ".primary, .override:is(*, #boost) { color: red; &.secondary { color: blue; } color: green; & + & { margin: 1px; } }")], "a.xcss", &[]).unwrap();
    let css = &result.modules[0].css;
    assert!(css.contains(".primary_000.secondary_000,"), "{css}");
    assert!(
        css.contains(".override_000:is(*, #boost_000).secondary_000"),
        "{css}"
    );
    assert!(!css.contains('&'), "{css}");
    assert!(!css.contains(":is(.primary"), "{css}");
    assert!(css.find("color: red").unwrap() < css.find("color: #00f").unwrap());
    assert!(css.find("color: #00f").unwrap() < css.find("color: green").unwrap());
    for selector in [
        ".primary_000 + .primary_000",
        ".primary_000 + .override_000",
        ".override_000:is(*, #boost_000) + .primary_000",
    ] {
        assert!(css.contains(selector), "{selector}: {css}");
    }
}

#[test]
fn flattening_preserves_conditions_layers_scope_and_keyframes() {
    let result = compile(&[("a.xcss", ".a { @media (width > 1px) { color: red; @supports (display: grid) { > .b { display: grid; } } } @layer components { &:hover { opacity: .5; } } @scope (&) { .c { color: blue; } } } @keyframes spin { from { opacity: 0; } to { opacity: 1; } } @font-face { font-family: test; src: url('./font.woff'); }")], "a.xcss", &[]).unwrap();
    let css = &result.modules[0].css;
    for text in [
        "@media",
        "@supports",
        "@layer components",
        "@scope (.a_000)",
        ".a_000 > .b_000",
        ".a_000:hover",
        ".a_000 .c_000",
        "@keyframes spin_000",
        "from {",
        "@font-face",
    ] {
        assert!(css.contains(text), "{text}: {css}");
    }
    assert!(!css.contains('&'), "{css}");
}

#[test]
fn grouping_at_rules_without_whitespace_still_flatten() {
    let result = compile(
        &[(
            "a.xcss",
            ".a { @media(width > 1px) { @supports(display: grid) { &.b { color: red; } } } }",
        )],
        "a.xcss",
        &[],
    )
    .unwrap();
    assert!(result.modules[0].css.contains(".a_000.b_000"));
    assert!(!result.modules[0].css.contains('&'));
}

#[test]
fn flattening_handles_injections_functions_scoping_and_shared_utilities() {
    let result = compile(&[("a.xcss", "@injection nested { &.active { color: red; } } @util paint { color: blue; &:hover { opacity: .5; } } .a, :global(.external) { @:nested; :not(&) { color: green; } } .composed { @:paint; } .host { > .target { @:paint as injection; } }")], "a.xcss", &[]).unwrap();
    let css = &result.modules[0].css;
    assert!(
        css.contains(".a_000.active_000, .external.active_000"),
        "{css}"
    );
    assert!(css.contains(":not(.a_000, .external)"), "{css}");
    assert!(css.contains(".host_000 > .target_000:hover"), "{css}");
    assert!(!css.contains('&'), "{css}");
    let shared = result.utilities.unwrap();
    assert!(shared.css.contains(":hover"));
    assert!(!shared.css.contains('&'));
}

#[test]
fn content_is_inserted_once_before_splitting_declaration_runs() {
    let result = compile(&[("a.xcss", ".a::before { content: 'hello'; &:hover { color: red; } color: blue; } .b::before { width: 1px; &:hover { color: red; } height: 2px; } .c::before { content: preserve; &:hover { color: red; } width: 1px; }")], "a.xcss", &[]).unwrap();
    let css = &result.modules[0].css;
    assert_eq!(css.matches("content:").count(), 2, "{css}");
    assert!(!css.contains("preserve"));
}

#[test]
fn selector_combinations_fail_with_a_bounded_diagnostic() {
    let source = format!(
        ".a, .b {{ {} {{ color: red; }} }}",
        vec!["&"; 18].join(" + ")
    );
    let errors = compile(&[("a.xcss", &source)], "a.xcss", &[]).unwrap_err();
    assert!(errors.iter().any(|d| d.code == "generate.expansion-limit"));
}

#[test]
fn flattened_selector_fragments_and_repeated_declarations_keep_source_maps() {
    let library = "@injection nested { &.active { width: 9px; } }";
    let caller = "@import { nested } from 'lib'; .parent { @:nested; color: red; &.child { height: 7px; } color: blue; }";
    let result = compile(
        &[("lib.xcss", library), ("a.xcss", caller)],
        "a.xcss",
        &[("a.xcss", "lib", "lib.xcss")],
    )
    .unwrap();
    let module = &result.modules[0];
    let mut map = parcel_sourcemap::SourceMap::from_json("/", &module.source_map).unwrap();
    let generated = xcss_source::SourceFile::new(id("css"), 0, module.css.clone());
    for (text, file, original) in [
        ("parent_000", "a.xcss", caller.find("parent").unwrap()),
        ("active_000", "lib.xcss", library.find("active").unwrap()),
        ("child_000", "a.xcss", caller.find("child").unwrap()),
        ("width", "lib.xcss", library.find("width").unwrap()),
        ("height", "a.xcss", caller.find("height").unwrap()),
        ("color: #00f", "a.xcss", caller.rfind("color").unwrap()),
    ] {
        let position = generated
            .byte_to_utf16(module.css.find(text).unwrap())
            .unwrap();
        let mapping = map
            .find_closest_mapping(position.line as u32, position.character as u32)
            .unwrap()
            .original
            .unwrap();
        assert_eq!(map.get_source(mapping.source).unwrap(), file, "{text}");
        assert_eq!(mapping.original_column as usize, original, "{text}");
    }
}
#[test]
fn parameter_unions_substitute_arguments_defaults_and_forwarded_values() {
    let result = compile(&[("a.xcss", "@injection fade($p: percentage | number) { opacity: $p; --supplied: $p; } @util faded($p: number | percentage = 50%) { @:fade($p); } .number { @:faded(0.5); } .percent { @:faded(75%); } .default { @:faded; } .forced { @:faded(25%) as injection; }")], "a.xcss", &[]).unwrap();
    let css = format!(
        "{}\n{}",
        result.modules[0].css,
        result.utilities.as_ref().unwrap().css
    );
    for expected in [
        "opacity: .5",
        "opacity: .75",
        "--supplied: 75%",
        "--supplied: 50%",
        "--supplied: 25%",
    ] {
        assert!(css.contains(expected), "{expected}: {css}");
    }
    assert!(!css.contains("@property"));
    assert!(!css.contains("@util"));
    assert!(!css.contains("@injection"));
}

#[test]
fn provided_variable_exports_match_scoped_css() {
    let result = compile(
        &[(
            "a.xcss",
            "
        @vars {
            --provided-width = 0px;
             local --other-provided-var: angle;
            --private = 1px;
        }
        .a { width: --provided-width; rotate: --other-provided-var; margin: --private; }
    ",
        )],
        "a.xcss",
        &[],
    )
    .unwrap();
    let module = &result.modules[0];
    assert_eq!(module.css_vars.len(), 3);
    let width = &module.css_vars["providedWidth"];
    let angle = &module.css_vars["otherProvidedVar"];
    assert_eq!(width, &module.custom_properties["--provided-width"]);
    assert_eq!(angle, &module.custom_properties["--other-provided-var"]);
    for property in [width, angle] {
        assert!(module.css.contains(&format!("@property {property}")));
        assert!(module.css.contains(&format!("var({property})")));
    }
    assert!(module.css.contains("inherits: false"));
    assert!(!module.css.contains("@provided"));
    assert!(module.css_vars.contains_key("private"));
}
#[test]
fn variants_are_erased_and_static_exports_match_generation() {
    let mut host = AnalysisHost::new();
    host.set_file(id("a.xcss"), 1, "@variants Button: .primary; @injection used() { &.primary { color: red; } @content; } @injection ignored() { @content; } .button { @:used() { &.secondary { color: blue; } } @:ignored() { &.third { color: green; } } } :global(.outside) {}" ).unwrap();
    let snapshot = host.snapshot();
    let result = generate(&snapshot, &id("a.xcss"), &GenerateOptions::default()).unwrap();
    let module = &result.modules[0];
    assert!(!module.css.contains("@variants"));
    assert_eq!(
        module
            .classes
            .keys()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>(),
        snapshot.module_interface(&id("a.xcss")).unwrap().classes
    );
}

#[test]
fn repeated_injection_in_caller_content_keeps_its_class_exports() {
    let mut host = AnalysisHost::new();
    host.set_file(id("a.xcss"), 1, "@variants V: .inner; @injection wrap() { @content; } .outer { @:wrap() { @:wrap() { &.inner { color: red; } } } }").unwrap();
    let snapshot = host.snapshot();
    assert!(
        snapshot.diagnostics().is_empty(),
        "{:?}",
        snapshot.diagnostics()
    );
    let result = generate(&snapshot, &id("a.xcss"), &GenerateOptions::default()).unwrap();
    assert!(result.modules[0].classes.contains_key("inner"));
}
#[test]
fn raw_css_bypasses_all_transformations_and_bundling_import_hoisting() {
    let body = "\r\n/* ordinary 😀 */ .untouched#id::before { x: $missing + --unknown; content: '}' }\r\n@import './missing.xcss'; @raw { @include literal; }\r\n";
    let mut host = AnalysisHost::new();
    host.set_file(
        id("a.xcss"),
        1,
        format!(".before {{ color: red; }} @raw {{{body}}} .after {{ color: blue; }}"),
    )
    .unwrap();
    let snapshot = host.snapshot();
    assert!(
        snapshot.diagnostics().is_empty(),
        "{:?}",
        snapshot.diagnostics()
    );
    assert!(snapshot.dependencies().is_empty());
    for minify in [false, true] {
        for bundle in [false, true] {
            let result = generate(
                &snapshot,
                &id("a.xcss"),
                &GenerateOptions {
                    minify,
                    bundle,
                    ..Default::default()
                },
            )
            .unwrap();
            let module = &result.modules[0];
            assert!(module.css.contains(body), "{}", module.css);
            assert_eq!(module.classes.len(), 2);
            assert!(module.native_imports.is_empty());
            assert!(!module.css.contains("--xcss-raw-"));
            assert!(
                module.css.find(&module.classes["before"]).unwrap()
                    < module.css.find(body).unwrap()
            );
            assert!(
                module.css.find(body).unwrap() < module.css.find(&module.classes["after"]).unwrap()
            );
        }
    }
}
#[test]
fn raw_expands_in_injections_and_shared_utilities() {
    let body = " /* untouched */ color: $n; --name: --literal; ";
    let mut host = AnalysisHost::new();
    host.set_file(id("a.xcss"),1,format!("@injection i($n: number) {{ @raw {{{body}}} }} @util u {{ @raw {{{body}}} }} .a {{ @:u; @:i(1); }} .b {{ @:i(2); }}")).unwrap();
    let snapshot = host.snapshot();
    for minify in [false, true] {
        for bundle in [false, true] {
            let result = generate(
                &snapshot,
                &id("a.xcss"),
                &GenerateOptions {
                    minify,
                    bundle,
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(
                result.modules[0].css.matches(body).count(),
                if bundle { 3 } else { 2 }
            );
            if let Some(shared) = result.utilities {
                assert!(shared.css.contains(body));
                let merged = xcss_codegen::merge_utilities(vec![shared.clone(), shared])
                    .unwrap()
                    .unwrap();
                assert_eq!(merged.css.matches(body).count(), 1);
            }
        }
    }
}
#[test]
fn raw_source_maps_preserve_unicode_and_following_declarations() {
    let library = "@injection i { @raw {\r\n/* 😀 */ color: future(é);\r\n} }";
    let caller =
        "@import { i } from 'lib'; @raw {} .a { @:i; width: 123px; } .b { @:i; height: 234px; }";
    let mut host = AnalysisHost::new();
    host.set_file(id("lib.xcss"), 1, library).unwrap();
    host.set_file(id("a.xcss"), 1, caller).unwrap();
    host.set_resolution(id("a.xcss"), "lib", Some(id("lib.xcss")));
    let snapshot = host.snapshot();
    for minify in [false, true] {
        for bundle in [false, true] {
            let result = generate(
                &snapshot,
                &id("a.xcss"),
                &GenerateOptions {
                    minify,
                    bundle,
                    ..Default::default()
                },
            )
            .unwrap();
            let module = &result.modules[0];
            let mut map = parcel_sourcemap::SourceMap::from_json("/", &module.source_map).unwrap();
            let generated = xcss_source::SourceFile::new(id("css"), 0, module.css.clone());
            for (text, file, source) in [
                ("future", "lib.xcss", library),
                ("width", "a.xcss", caller),
                ("height", "a.xcss", caller),
            ] {
                for (offset, _) in module.css.match_indices(text) {
                    let position = generated.byte_to_utf16(offset).unwrap();
                    let mapping = map
                        .find_closest_mapping(position.line as u32, position.character as u32)
                        .unwrap()
                        .original
                        .unwrap();
                    let expected = xcss_source::SourceFile::new(id(file), 0, source)
                        .byte_to_utf16(source.find(text).unwrap())
                        .unwrap();
                    assert_eq!(map.get_source(mapping.source).unwrap(), file);
                    assert_eq!(
                        (mapping.original_line, mapping.original_column),
                        (expected.line as u32, expected.character as u32),
                        "{text}"
                    );
                }
            }
        }
    }
}
#[test]
fn raw_nested_conditions_keep_literal_names_urls_and_comments() {
    let body = "\n/*! once */\ncontent: preserve; color: $constant; width: --size; background: url('../original.svg');\n";
    let mut host = AnalysisHost::new();
    host.set_file(id("src/a.xcss"),1,format!("$constant = red; @vars {{ --size: length = 1px; }} @media (width > 1px) {{ .a::before {{ @supports (display: grid) {{ @raw {{{body}}} }} }} }}")).unwrap();
    let result = generate(
        &host.snapshot(),
        &id("src/a.xcss"),
        &GenerateOptions {
            minify: true,
            output_paths: std::collections::BTreeMap::from([(
                id("src/a.xcss"),
                "dist/out.css".into(),
            )]),
            ..Default::default()
        },
    )
    .unwrap();
    let css = &result.modules[0].css;
    assert!(css.contains(body), "{css}");
    assert_eq!(css.matches("/*! once */").count(), 1);
    assert!(css.contains("@media") && css.contains("@supports"));
}
#[test]
fn raw_blocks_in_vars_are_emitted_and_placeholder_collisions_are_avoided() {
    // This literal unknown at-rule has the exact name initially chosen for the
    // raw block at bytes 0..17. It must not be mistaken for the private marker.
    let source = "@raw {color: red;} @--xcss-raw-612e78637373-6-17; @vars { @raw { @property --literal { syntax: '*'; inherits: false; } } }";
    let project = compile(&[("a.xcss", source)], "a.xcss", &[]).unwrap();
    let css = &project.modules[0].css;
    assert!(css.contains("color: red;"));
    assert!(css.contains("@--xcss-raw-612e78637373-6-17;"), "{css}");
    assert!(
        css.contains(" @property --literal { syntax: '*'; inherits: false; } "),
        "{css}"
    );
}
#[test]
fn utilities_compose_defaults_and_keep_injected_rules_local() {
    let result = compile(&[("a.xcss", "@util truncate($lines: integer = 3) { display: -webkit-box; max-height: $lines * 1lh; } .a, :local(.b) { @:truncate(2); color: white; } .c { @:truncate; } .d { @:truncate(3); } span[data-truncate] { @:truncate(3); color: black; } .forced:hover { @:truncate(4) as injection; }")], "a.xcss", &[]).unwrap();
    let module = &result.modules[0];
    let shared = result.utilities.as_ref().unwrap();
    assert_eq!(
        shared
            .rules
            .keys()
            .filter(|key| !key.starts_with("@layer-order:"))
            .count(),
        2,
        "{}",
        shared.css
    );
    assert!(shared.css.contains("._util_truncate_2"), "{}", shared.css);
    assert!(shared.css.contains("@layer utils"));
    assert!(module.classes["a"].contains("_util_truncate_2"));
    assert!(module.classes["b"].contains("_util_truncate_2"));
    assert!(module.classes["c"].contains("_util_truncate_3"));
    assert!(!module.classes.keys().any(|key| key.starts_with("_util_")));
    assert!(!module.classes["forced"].contains("_util_"));
    assert!(module.css.contains("_util_inj_"), "{}", module.css);
    assert!(module.css.contains("span[data-truncate]"));
    assert!(module.css.contains("4lh"), "{}", module.css);
}
#[test]
fn utilities_share_across_modules_and_preserve_conditions_assets_and_maps() {
    let mut host = AnalysisHost::new();
    for (file, source) in [
        (
            "lib/util.xcss",
            "$default = 3; @util trim($n: integer = $default) { max-height: $n * 1lh; background: url('./icon.svg'); &:hover { color: red; } :global(.icon) { display: block; } }",
        ),
        (
            "src/a.xcss",
            "@import { trim } from 'util'; .a { @:trim(3); } @media (width > 10px) { @layer components { .c { @:trim; } } } .parent { &:hover { @:trim(4); } }",
        ),
        ("src/b.xcss", "@import { trim } from 'util'; .b { @:trim; }"),
    ] {
        host.set_file(id(file), 1, source).unwrap();
    }
    for file in ["src/a.xcss", "src/b.xcss"] {
        host.set_resolution(id(file), "util", Some(id("lib/util.xcss")));
    }
    let snapshot = host.snapshot();
    let options = GenerateOptions {
        utilities_output_path: Some("dist/shared/utils.css".into()),
        ..Default::default()
    };
    let project = generate(&snapshot, &id("src/a.xcss"), &options).unwrap();
    let shared = project.utilities.as_ref().unwrap();
    assert_eq!(
        shared
            .rules
            .keys()
            .filter(|key| !key.starts_with("@layer-order:"))
            .count(),
        2,
        "{}",
        shared.css
    );
    assert!(shared.css.contains("../../lib/icon.svg"), "{}", shared.css);
    assert!(shared.css.contains("@media"));
    assert!(!shared.css.contains("components"));
    assert!(shared.css.contains(".icon"));
    assert!(shared.source_map.contains("lib/util.xcss"));
    let caller = project
        .modules
        .iter()
        .find(|m| m.module_id == id("src/a.xcss"))
        .unwrap();
    assert!(caller.css.contains(":hover"), "{}", caller.css);
    assert!(caller.css.contains("_util_inj_"));
    assert_eq!(caller.classes["a"].matches("_util_trim_3").count(), 1);
    assert!(!caller.classes["parent"].contains("_util_"));
    let bundled = generate(
        &snapshot,
        &id("src/a.xcss"),
        &GenerateOptions {
            bundle: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(bundled.utilities.is_none());
    assert_eq!(
        bundled.modules[0]
            .css
            .matches("._util_trim_3_000 {")
            .count(),
        2
    ); // unconditional + media
}

#[test]
fn utility_selectors_and_nested_calls_choose_the_right_emission_mode() {
    let result = compile(&[("a.xcss", "@injection plain { border-width: 1px; } @util inner { @:plain; color: red; } @util outer { @:inner; &:hover { opacity: .5; } } .a.b, .c:hover { @:outer; } .parent .descendant { @:outer; } :global(.g), .mixed { @:outer; } .composed { @:outer; color: blue; @:outer; }")], "a.xcss", &[]).unwrap();
    let shared = result.utilities.unwrap();
    assert_eq!(
        shared
            .rules
            .keys()
            .filter(|key| !key.starts_with("@layer-order:"))
            .count(),
        1
    );
    assert!(shared.css.contains("_util_outer"));
    assert!(!shared.css.contains("_util_inner"));
    let m = &result.modules[0];
    assert!(m.classes["composed"].contains("_util_outer"));
    for name in ["a", "b", "c", "parent", "descendant", "mixed"] {
        assert!(!m.classes[name].contains("_util_"));
    }
    assert_eq!(m.css.matches("_util_inj_").count(), 6);
}

#[test]
fn imported_utilities_names_and_rule_order_are_stable() {
    let files = [
        (
            "left.xcss",
            "@util same($n: integer = 2) { width: $n * 1px; }",
        ),
        (
            "right.xcss",
            "@util same($n: integer = 2) { height: $n * 1px; }",
        ),
        (
            "a.xcss",
            "@import l from './left.xcss'; @import r from './right.xcss'; .a { @:r.same; @:l.same; }",
        ),
    ];
    let resolutions = [
        ("a.xcss", "./left.xcss", "left.xcss"),
        ("a.xcss", "./right.xcss", "right.xcss"),
    ];
    let result = compile(&files, "a.xcss", &resolutions).unwrap();
    let shared = result.utilities.unwrap();
    assert_eq!(
        shared
            .rules
            .keys()
            .filter(|key| !key.starts_with("@layer-order:"))
            .count(),
        2
    );
    assert_eq!(result.modules[0].classes["a"].split_whitespace().count(), 3);
    assert!(shared.css.find("height:").unwrap() < shared.css.find("width:").unwrap());
    let merged = xcss_codegen::merge_utilities(vec![shared.clone(), shared.clone()])
        .unwrap()
        .unwrap();
    assert_eq!(
        merged
            .rules
            .keys()
            .filter(|key| !key.starts_with("@layer-order:"))
            .count(),
        2
    );
    assert!(merged.css.find("height:").unwrap() < merged.css.find("width:").unwrap());
    let minified = {
        let mut host = AnalysisHost::new();
        host.set_file(
            id("a.xcss"),
            1,
            "@util u($n: integer = 2) { width: $n * 1px; } .a { @:u; }",
        )
        .unwrap();
        generate(
            &host.snapshot(),
            &id("a.xcss"),
            &GenerateOptions {
                minify: true,
                ..Default::default()
            },
        )
        .unwrap()
    };
    assert!(minified.utilities.unwrap().css.contains("@layer utils"));
}

#[test]
fn utility_layer_preludes_global_keyframes_and_bundle_assets_keep_their_meaning() {
    let mut host = AnalysisHost::new();
    host.set_file(id("lib/util.xcss"), 1, "@keyframes :global(spin) { to { opacity: 1; } } @util u { animation: spin 1s; background: url('./icon.svg'); }").unwrap();
    host.set_file(
        id("src/a.xcss"),
        1,
        "@import { u } from 'util'; @layer components, utils; .a { @:u; }",
    )
    .unwrap();
    host.set_resolution(id("src/a.xcss"), "util", Some(id("lib/util.xcss")));
    let snapshot = host.snapshot();
    let project = generate(&snapshot, &id("src/a.xcss"), &GenerateOptions::default()).unwrap();
    let shared = project.utilities.unwrap();
    assert!(shared.css.starts_with("@layer layer-0;"), "{}", shared.css);
    assert!(
        shared.css.find("@layer components, utils;").unwrap()
            < shared.css.find("@layer utils {").unwrap(),
        "{}",
        shared.css
    );
    assert!(shared.css.contains("animation: 1s spin"), "{}", shared.css);
    assert!(!shared.css.contains("__xcss_global_"));
    let bundled = generate(
        &snapshot,
        &id("src/a.xcss"),
        &GenerateOptions {
            bundle: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        bundled.modules[0].css.contains("../lib/icon.svg"),
        "{}",
        bundled.modules[0].css
    );
}

#[test]
fn invalid_unrelated_utils_do_not_poison_ordinary_injection_consumers() {
    let project = compile(
        &[
            (
                "injection.xcss",
                "@injection ordinary { .child { color: red; } }",
            ),
            (
                "invalid-util.xcss",
                "@import { ordinary } from 'injection'; @util invalid { @:ordinary; }",
            ),
            (
                "a.xcss",
                "@import { ordinary } from 'injection'; .a { @:ordinary; }",
            ),
        ],
        "a.xcss",
        &[
            ("a.xcss", "injection", "injection.xcss"),
            ("invalid-util.xcss", "injection", "injection.xcss"),
        ],
    )
    .unwrap();
    assert!(project.modules[0].classes.contains_key("child"));
    assert!(project.utilities.is_none());
}
#[test]
fn constant_values_gradients_math_and_conditions() {
    let result = compile(&[("a.xcss", "$base = 56px; $height: length = $base + --my-height / 2; $gradient = linear-gradient(to right, #000 --start-value, #fff (--end-value + --offset)); @media (width > $base) { .a { height: $height; background: $gradient; width: $height * 2; } }")], "a.xcss", &[]).unwrap();
    let css = &result.modules[0].css;
    for expected in [
        "56px",
        "var(--my-height)",
        "var(--start-value)",
        "var(--end-value)",
        "var(--offset)",
        "linear-gradient",
        "@media",
    ] {
        assert!(css.contains(expected), "Missing {expected}: {css}");
    }
    assert!(!css.contains('$'), "{css}");
    assert!(!css.contains("@property"), "{css}");
    assert!(result.modules[0].source_map.contains("a.xcss"));
}

#[test]
fn constants_capture_definition_values_and_expand_per_call() {
    let result = compile(&[
        ("lib/paint.xcss", "$asset = url('./icon.svg'); $default = 3px; @injection paint($size: length = $default) { $double = $size * 2; background-image: $asset; width: $double; @content; }"),
        ("a.xcss", "@import { paint } from './lib/paint.xcss'; $caller = 7px; .a { @:paint(5px) { height: $caller; } } .b { @:paint(); }")
    ], "a.xcss", &[("a.xcss", "./lib/paint.xcss", "lib/paint.xcss")]).unwrap();
    let css = &result.modules[0].css;
    for expected in ["10px", "6px", "7px", "lib/icon.svg"] {
        assert!(css.contains(expected), "Missing {expected}: {css}");
    }
    assert!(!css.contains('$'));
}
#[test]
fn constant_substitution_preserves_precedence_and_conditions() {
    let result = compile(&[("a.xcss", "$sum: length = 10px + --offset; $min = 56px; @supports (width: $min) { @container layout (width > $min) { .a { width: $sum * 2; } } }")], "a.xcss", &[]).unwrap();
    let css = &result.modules[0].css;
    assert!(css.contains("(10px + var(--offset)) * 2"), "{css}");
    assert!(css.contains("@supports (width: 56px)"), "{css}");
    assert!(css.contains("layout_000 (width > 56px)"), "{css}");
}

#[test]
fn constant_expansion_depth_is_bounded() {
    let mut source = "$c0 = 1px;".to_string();
    for i in 1..140 {
        source.push_str(&format!("$c{i} = $c{};", i - 1));
    }
    source.push_str(".a { width: $c139; }");
    let errors = compile(&[("a.xcss", &source)], "a.xcss", &[]).unwrap_err();
    assert!(errors.iter().any(|e| e.code == "generate.expansion-limit"));
}
fn compile(
    files: &[(&str, &str)],
    entry: &str,
    resolutions: &[(&str, &str, &str)],
) -> Result<GeneratedProject, Vec<xcss_source::Diagnostic>> {
    let mut host = AnalysisHost::new();
    for (file, text) in files {
        host.set_file(id(file), 1, *text).unwrap();
    }
    for (file, specifier, target) in resolutions {
        host.set_resolution(id(file), *specifier, Some(id(target)));
    }
    generate(&host.snapshot(), &id(entry), &GenerateOptions::default())
}
#[test]
fn scoped_css_and_existing_value_extensions() {
    let result=compile(&[("a.xcss",".button { color: --accent; padding: --spacing * 2; margin: (10px + 2px) 20px; transition: (display, opacity) .5s ease; &:hover { width: calc(100% - --gap); } }")],"a.xcss",&[]).unwrap();
    let module = &result.modules[0];
    let css = &module.css;
    assert!(module.classes.contains_key("button"));
    assert!(css.contains(&module.classes["button"]));
    for text in [
        "var(--accent)",
        "calc(var(--spacing) * 2)",
        "12px 20px",
        "allow-discrete",
        ".button_000:hover",
    ] {
        assert!(css.contains(text), "Missing {text}: {css}");
    }
    assert!(!css.contains("(display, opacity)"));
}
#[test]
fn registrations_inference_defaults_and_wildcards() {
    let result=compile(&[("a.xcss","@vars { --n = 2px; --color: color; local --anything; --flex: flex; } .a { --n: 3px; color: --color; }")],"a.xcss",&[]).unwrap();
    let module = &result.modules[0];
    assert_eq!(module.custom_properties.len(), 4);
    for text in [
        "<length>",
        "#0000",
        "inherits: false",
        "syntax: \"*\"",
        "0fr",
    ] {
        assert!(module.css.contains(text), "{text}: {}", module.css);
    }
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "generate.registration-wildcard")
    );
}
#[test]
fn injection_substitution_content_scope_and_assets() {
    let result=compile(&[("lib/mixins.xcss","@vars { --ink: color = red; } @injection outline($size: length = 1px) { border-width: $size; color: --ink; .icon { background: url('./icon.svg'); @content; @content; } } .unrelated { color: blue; }"),("src/a.xcss","@import { outline } from 'mixins'; .a { @:outline(2px) { width: --gap; } }")],"src/a.xcss",&[("src/a.xcss", "mixins", "lib/mixins.xcss")]).unwrap();
    let module = &result.modules[0];
    assert!(module.classes.contains_key("icon"));
    assert!(!module.css.contains("unrelated"));
    assert!(module.css.contains("2px"));
    assert!(module.css.contains("../lib/icon.svg"));
    assert_eq!(module.css.matches("var(--gap)").count(), 2);
    assert!(!module.css.contains("@injection"));
    assert!(!module.css.contains("$size"));
    let map: serde_json::Value = serde_json::from_str(&module.source_map).unwrap();
    assert!(
        map["sources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s.as_str().unwrap().contains("mixins.xcss"))
    );
}
#[test]
fn composes_is_rejected_but_raw_is_preserved() {
    let mut host = AnalysisHost::new();
    let file = id("a.xcss");
    host.set_file(file.clone(), 1, ".a { composes: b; }")
        .unwrap();
    assert_eq!(
        generate(&host.snapshot(), &file, &GenerateOptions::default()).unwrap_err()[0].code,
        "syntax.unsupported-composes"
    );
    host.set_file(file.clone(), 2, "@raw { .a { composes: b; } }")
        .unwrap();
    assert!(
        generate(&host.snapshot(), &file, &GenerateOptions::default())
            .unwrap()
            .modules[0]
            .css
            .contains(".a { composes: b; }")
    );
}

#[test]
fn keyframes_and_global_switches() {
    let result=compile(&[("a.xcss","@keyframes spin { from { opacity: 0; } to { opacity: 1; } } .a :global .external { animation: spin 1s; } :global(.outside) { color: red; }")],"a.xcss",&[]).unwrap();
    let module = &result.modules[0];
    assert!(module.classes.contains_key("a"));
    assert!(!module.classes.contains_key("external"));
    assert!(module.css.contains(".external"));
    assert!(!module.css.contains(":global"));
    assert!(module.css.contains("@keyframes spin_000"));
}
#[test]
fn pseudo_content_after_expansion() {
    let result=compile(&[("a.xcss","@injection content { content: 'provided'; } .a::before { @:content; } .b::after { width: 1px; } .c::before { content: preserve; }")],"a.xcss",&[]).unwrap();
    let css = &result.modules[0].css;
    assert!(css.contains("provided"));
    assert!(!css.contains("preserve"));
    assert_eq!(css.matches("content:").count(), 2);
}
#[test]
fn failures_and_unrelated_errors() {
    assert!(
        compile(
            &[("a.xcss", "@vars { --x: length = 1em; } .a {}")],
            "a.xcss",
            &[]
        )
        .unwrap_err()
        .iter()
        .any(|d| matches!(
            d.code,
            "generate.property-initial" | "type.property-initial"
        ))
    );
    assert!(
        compile(
            &[
                ("a.xcss", ".a {}"),
                ("broken.xcss", ".broken { @:missing; }")
            ],
            "a.xcss",
            &[]
        )
        .is_ok()
    );
    assert!(
        compile(
            &[("a.xcss", "@injection a { @:a; } .a { @:a; }")],
            "a.xcss",
            &[]
        )
        .is_err()
    );
}
#[test]
fn stable_names_and_defaults() {
    let a = compile(
        &[(
            "a.xcss",
            "@injection f($x: length = 2px) { width: $x; } .a { @:f; }",
        )],
        "a.xcss",
        &[],
    )
    .unwrap();
    let b = compile(
        &[("a.xcss", "/* edit */ .a { width: 3px; }")],
        "a.xcss",
        &[],
    )
    .unwrap();
    assert_eq!(a.modules[0].classes, b.modules[0].classes);
    assert!(a.modules[0].css.contains("2px"));
}

#[test]
fn maps_injection_declarations_arguments_and_content_to_their_origins() {
    let library = "@injection f($size: length) { width: $size; @content; }";
    let caller = "@import { f } from 'lib'; .a { @:f(9px) { height: 7px; } }";
    let result = compile(
        &[("lib.xcss", library), ("a.xcss", caller)],
        "a.xcss",
        &[("a.xcss", "lib", "lib.xcss")],
    )
    .unwrap();
    let module = &result.modules[0];
    let mut map = parcel_sourcemap::SourceMap::from_json("/", &module.source_map).unwrap();
    let generated = xcss_source::SourceFile::new(id("css"), 0, module.css.clone());
    for (text, file, original) in [
        ("width", "lib.xcss", library.find("width").unwrap()),
        ("9px", "a.xcss", caller.find("9px").unwrap()),
        ("height", "a.xcss", caller.find("height").unwrap()),
    ] {
        let position = generated
            .byte_to_utf16(module.css.find(text).unwrap())
            .unwrap();
        let mapping = map
            .find_closest_mapping(position.line as u32, position.character as u32)
            .unwrap()
            .original
            .unwrap();
        assert_eq!(map.get_source(mapping.source).unwrap(), file);
        assert_eq!(mapping.original_column as usize, original, "{text}");
    }
}

#[test]
fn supports_global_keyframes_without_scoping_their_references() {
    let result=compile(&[("a.xcss","@keyframes :global(spin) { from { opacity: 0; } to { opacity: 1; } } .a { animation: spin 1s; }")],"a.xcss",&[]).unwrap();
    let css = &result.modules[0].css;
    assert!(css.contains("@keyframes spin"), "{css}");
    assert!(css.contains("1s spin"), "{css}");
}

#[test]
fn defaults_cover_all_supported_types_and_invalid_values_fail() {
    for kind in [
        "number",
        "integer",
        "percentage",
        "length",
        "length-percentage",
        "angle",
        "time",
        "resolution",
        "color",
        "image",
        "url",
        "transform-function",
        "transform-list",
        "frequency",
        "flex",
    ] {
        let source = format!("@vars {{ local --x: {kind}; }} .a {{ width: --x; }}");
        assert!(
            compile(&[("a.xcss", &source)], "a.xcss", &[]).is_ok(),
            "{kind}"
        );
    }
    for source in [
        "@vars { --x = var(--external); }",
        "@vars { --x: length = var(--external); }",
        "@vars { --x: color = currentColor; }",
        "@vars { --x: length = 1rem; }",
    ] {
        assert!(
            compile(&[("a.xcss", source)], "a.xcss", &[]).is_err(),
            "{source}"
        );
    }
}

#[test]
fn expansion_depth_is_bounded() {
    let mut source = String::new();
    for index in 0..130 {
        source.push_str(&format!("@injection f{index} {{ @:f{}; }}\n", index + 1));
    }
    source.push_str("@injection f130 { color: red; } .a { @:f0; }");
    let errors = compile(&[("a.xcss", &source)], "a.xcss", &[]).unwrap_err();
    assert!(errors.iter().any(|d| d.code == "generate.expansion-limit"));
}

#[test]
fn unary_negation() {
    let source = "$gap = 5px; $sum = $gap + 2px; @vars { --local = 1px; }
        .a { right: -$gap; left: -(--Some-Spacing-1); top: -$sum; bottom: -(--local);
             --constant: -$gap; --ratio: 10px / -(--factor); --offset: calc(100% - --gap);
             transform: translateX(-(--shift)); margin-left: -5px;
             --math: calc(100% + -(--shift)); padding-left: 10px - $gap;
             ---real: 1px; width: var(---real); }";
    let result = compile(&[("a.xcss", source)], "a.xcss", &[]).unwrap();
    let module = &result.modules[0];
    let css = &module.css;
    for expected in [
        "right: -5px",
        "left: calc(var(--Some-Spacing-1) * -1)",
        "top: -7px",
        "--constant: calc(5px * -1)",
        "--ratio: calc(10px / (var(--factor) * -1))",
        "--offset: calc(100% - var(--gap))",
        "translateX(calc(var(--shift) * -1))",
        "--math: calc(100% + (var(--shift) * -1))",
        "padding-left: 5px",
        "margin-left: -5px",
        "width: var(---real)",
    ] {
        assert!(css.contains(expected), "missing {expected} in {css}");
    }
    assert!(
        css.contains(&format!(
            "bottom: calc(var({}) * -1)",
            module.custom_properties["--local"]
        )),
        "{css}"
    );
}

#[test]
fn unary_negation_requires_grouped_variables() {
    for value in [
        "---gap",
        "- --gap",
        "calc(2 * - --gap)",
        "min(1px, - --gap)",
    ] {
        let source = format!(".a {{ right: {value}; }}");
        let errors = compile(&[("a.xcss", &source)], "a.xcss", &[]).unwrap_err();
        assert!(
            errors.iter().any(|d| d.code == "syntax.variable-negation"),
            "{errors:?}"
        );
    }
}

#[test]
fn arithmetic_respects_slash_separators_and_content_directive_comments() {
    let result=compile(&[("a.xcss",".a { background-size: --size * 2; border-radius: --radius + 2px; font: 12px / 1.5 serif; color: rgb(1 2 3 / .5); width: min(100% - --gap, --size * 2); } .a::before { content: preserve; /* supplied elsewhere */ }")],"a.xcss",&[]).unwrap();
    let css = &result.modules[0].css;
    assert!(css.contains("calc(var(--size) * 2)"));
    assert!(css.contains("calc(var(--radius) + 2px)"));
    assert!(!css.contains("content:"));
    assert!(!css.contains("calc(12px"));
    let comments = compile(
        &[(
            "a.xcss",
            ".a::before { content: preserve /* supplied elsewhere */; }",
        )],
        "a.xcss",
        &[],
    )
    .unwrap();
    assert!(!comments.modules[0].css.contains("content:"));
}

#[test]
fn annotated_independent_math_initial_values_are_valid() {
    assert!(
        compile(
            &[(
                "a.xcss",
                "@vars { --size: length = calc(1px + 2px); } .a { width: --size; }"
            )],
            "a.xcss",
            &[]
        )
        .is_ok()
    );
}

#[test]
fn statement_expansion_is_bounded_and_never_returns_partial_artifacts() {
    let mut source = String::new();
    for index in 0..17 {
        source.push_str(&format!(
            "@injection f{index} {{ @:f{}; @:f{}; }}\n",
            index + 1,
            index + 1
        ));
    }
    source.push_str("@injection f17 { color: red; } .a { @:f0; }");
    assert!(
        compile(&[("a.xcss", &source)], "a.xcss", &[])
            .unwrap_err()
            .iter()
            .any(|d| d.code == "generate.expansion-limit")
    );
}

#[test]
fn golden_css_and_exports() {
    let result = compile(
        &[("basic.xcss", include_str!("fixtures/basic.xcss"))],
        "basic.xcss",
        &[],
    )
    .unwrap();
    assert_eq!(
        result.modules[0].css,
        include_str!("fixtures/basic.css").replace("\r\n", "\n")
    );
    let expected: std::collections::BTreeMap<String, String> =
        serde_json::from_str(include_str!("fixtures/basic.exports.json")).unwrap();
    assert_eq!(result.modules[0].classes, expected);
    assert!(
        result.modules[0]
            .css
            .contains("/*! XCSS fixture license */")
    );
}

#[test]
fn minified_output_keeps_exports_and_original_maps() {
    let mut host = AnalysisHost::new();
    host.set_file(id("a.xcss"),1,"@keyframes :global(spin) { from { opacity: 0; } } .a { animation: spin 1s; width: --size * 2; }").unwrap();
    let snapshot = host.snapshot();
    let readable = generate(&snapshot, &id("a.xcss"), &GenerateOptions::default()).unwrap();
    let minified = generate(
        &snapshot,
        &id("a.xcss"),
        &GenerateOptions {
            minify: true,
            ..GenerateOptions::default()
        },
    )
    .unwrap();
    assert_eq!(readable.modules[0].classes, minified.modules[0].classes);
    assert!(!minified.modules[0].css.contains("__xcss_global"));
    let map: serde_json::Value = serde_json::from_str(&minified.modules[0].source_map).unwrap();
    assert!(!map["mappings"].as_str().unwrap().is_empty());
}

#[test]
fn zero_registration_and_silent_line_comments() {
    let mut host = AnalysisHost::new();
    host.set_file(id("a.xcss"), 1, "// leading\n@vars { --gap = 0 // zero 😀\n; } @injection f($n: integer = 0) { z-index: $n; } .a // selector\n{ @:f(0 // argument\n); margin: --gap; color: // color\nred; width: calc(1px + // inside\n2px); background: url(//cdn.example.com/a); content: \"//literal\"; }").unwrap();
    let snapshot = host.snapshot();
    assert!(
        snapshot.diagnostics().is_empty(),
        "{:?}",
        snapshot.diagnostics()
    );
    for minify in [false, true] {
        let result = generate(
            &snapshot,
            &id("a.xcss"),
            &GenerateOptions {
                minify,
                ..Default::default()
            },
        )
        .unwrap();
        let css = &result.modules[0].css;
        assert!(css.contains("<length>"), "{css}");
        assert!(css.contains("//literal"), "{css}");
        assert!(css.contains("//cdn.example.com/a"), "{css}");
        for comment in [
            "// leading",
            "// zero",
            "// selector",
            "// argument",
            "// color",
            "// inside",
        ] {
            assert!(!css.contains(comment), "{css}");
        }
    }
}

#[test]
fn compact_names_are_project_wide_and_entry_independent() {
    let files = [
        ("z.xcss", ".button { color: red; }"),
        ("a.xcss", ".button { color: blue; } .card { color: green; }"),
    ];
    let mut host = AnalysisHost::new();
    for (file, source) in files {
        host.set_file(id(file), 1, source).unwrap();
    }
    let snapshot = host.snapshot();
    let a = generate(&snapshot, &id("a.xcss"), &GenerateOptions::default()).unwrap();
    let z = generate(&snapshot, &id("z.xcss"), &GenerateOptions::default()).unwrap();
    assert_eq!(a.modules[0].classes["button"], "button_000");
    assert_eq!(a.modules[0].classes["card"], "card_000");
    assert_eq!(z.modules[0].classes["button"], "button_001");
    assert!(z.modules[0].css.contains(".button_001"));
    host.set_suffix_length(4).unwrap();
    let z = generate(&host.snapshot(), &id("z.xcss"), &GenerateOptions::default()).unwrap();
    assert_eq!(z.modules[0].classes["button"], "button_0001");
}

#[test]
fn global_names_are_reserved_and_capacity_errors_are_project_wide() {
    let mut host = AnalysisHost::new();
    host.set_file(
        id("a.xcss"),
        1,
        ".button { color: red; } :global(.button_000) { color: blue; }",
    )
    .unwrap();
    let output = generate(&host.snapshot(), &id("a.xcss"), &GenerateOptions::default()).unwrap();
    assert_eq!(output.modules[0].classes["button"], "button_001");
    assert!(output.modules[0].css.contains(".button_000"));
    let mut host = AnalysisHost::new();
    host.set_suffix_length(1).unwrap();
    for i in 0..37 {
        host.set_file(id(&format!("{i:03}.xcss")), 1, ".button { color: red; }")
            .unwrap();
    }
    let errors = generate(
        &host.snapshot(),
        &id("036.xcss"),
        &GenerateOptions::default(),
    )
    .unwrap_err();
    assert!(errors.iter().any(|d| d.code == "naming.capacity"));
}

#[test]
fn expression_functions_expand_and_compose() {
    let source = r#"
        @function transparentize($color: color, $opacity: percentage | number): color
            => rgb(from $color r g b / $opacity);
        @function equalColumns($columns: integer) => repeat($columns, minmax(0, 1fr));
        @function identity($value: length): length => $value;
        @function twice($value: length = 2px): length => $value * 2;
        $gap = @:identity(@:twice());
        @injection padded($p: length = @:identity(3px)) { padding: $p; }
        .box { background: @:transparentize(#000, 0.5); grid-template-columns: @:equalColumns(3); margin: $gap; @:padded(); --pair: @:identity(1px) @:identity(2px); }
        @media (width > @:identity(20px)) { .wide { color: red; } }
    "#;
    let result = compile(&[("a.xcss", source)], "a.xcss", &[]).unwrap();
    let css = &result.modules[0].css;
    for text in [
        "background: #00000080",
        "repeat(3, minmax(0, 1fr))",
        "margin: 4px",
        "padding: 3px",
        "--pair: 1px 2px",
        "width > 20px",
    ] {
        assert!(css.contains(text), "{text}: {css}");
    }
    assert!(!css.contains("@function"));
    assert!(!css.contains("@:"));
}

#[test]
fn functions_keep_definition_and_argument_origins() {
    let result = compile(&[
        ("lib/functions.xcss", r#"$size = 7px; @vars { --accent: color = red; } @function size(): length => $size; @function image(): url => url('./image.png'); @function paint($c: color = --accent): color => $c;"#),
        ("app/main.xcss", r#"@import fn from '../lib/functions.xcss'; @import { size } from '../lib/functions.xcss'; .box { width: @:size(); background: @:fn.image(); color: @:fn.paint(); }"#),
    ], "app/main.xcss", &[("app/main.xcss", "../lib/functions.xcss", "lib/functions.xcss")]).unwrap();
    let module = result
        .modules
        .iter()
        .find(|m| m.module_id == id("app/main.xcss"))
        .unwrap();
    assert!(module.css.contains("width: 7px"), "{}", module.css);
    assert!(module.css.contains("../lib/image.png"), "{}", module.css);
    assert!(module.css.contains("var(--accent_"), "{}", module.css);
}

#[test]
fn functions_preserve_arithmetic_grouping_and_register_initializers() {
    let result = compile(&[("a.xcss", "@function plus($n: length) => $n + 2px; @vars { --gap = @:plus(3px); } .a { width: 2 * @:plus(3px); height: --gap; }")], "a.xcss", &[]).unwrap();
    let css = &result.modules[0].css;
    assert!(css.contains("width: 10px"), "{css}");
    assert!(
        css.contains("initial-value: 5px") || css.contains("initial-value: calc(3px + 2px)"),
        "{css}"
    );
    assert!(css.contains("syntax: \"<length>\""), "{css}");
    assert!(result.modules[0].css_vars.contains_key("gap"));
}

#[test]
fn function_expansion_is_bounded_and_maps_keep_argument_origins() {
    let library = "@function f($size: length) => min($size, 10vw);";
    let caller = "@import { f } from 'lib'; .a { width: @:f(9px); }";
    let result = compile(
        &[("lib.xcss", library), ("a.xcss", caller)],
        "a.xcss",
        &[("a.xcss", "lib", "lib.xcss")],
    )
    .unwrap();
    let module = &result.modules[0];
    assert!(module.source_dependencies.contains(&id("lib.xcss")));
    let mut map = parcel_sourcemap::SourceMap::from_json("/", &module.source_map).unwrap();
    let generated = xcss_source::SourceFile::new(id("css"), 0, module.css.clone());
    for (text, file, original) in [
        ("min(", "lib.xcss", library.find("min(").unwrap()),
        ("9px", "a.xcss", caller.find("9px").unwrap()),
    ] {
        let position = generated
            .byte_to_utf16(module.css.find(text).unwrap())
            .unwrap();
        let mapping = map
            .find_closest_mapping(position.line as u32, position.character as u32)
            .unwrap()
            .original
            .unwrap();
        assert_eq!(map.get_source(mapping.source).unwrap(), file);
        assert_eq!(mapping.original_column as usize, original, "{text}");
    }
    let mut source = String::new();
    for i in 0..130 {
        source.push_str(&format!("@function f{i}(): length => @:f{}();", i + 1));
    }
    source.push_str("@function f130(): length => 1px; .a { width: @:f0(); }");
    let errors = compile(&[("a.xcss", &source)], "a.xcss", &[]).unwrap_err();
    assert!(
        errors.iter().any(|d| d.code == "generate.expansion-limit"),
        "{errors:?}"
    );
}

#[test]
fn generated_global_files_and_inline_annotations_emit_mapped_css_in_order() {
    let mut host = AnalysisHost::new();
    host.set_file(id("a-reset.global.gen.xcss"), 1, ":root { --theme: red; } .reset { margin: 0; } @keyframes spin { to { rotate: 1turn; } } .reset { animation: spin 1s; }").unwrap();
    host.set_file(id("z-theme.global.xcss"), 1, ":root { --theme: blue; }")
        .unwrap();
    host.set_file(id("box.xcss"), 1, ".box { --raw: 1px; width: (--width as length); transition: width (--duration as time) linear; color: --theme; }").unwrap();
    let snapshot = host.snapshot();
    let globals = xcss_codegen::generate_globals(&snapshot, &GenerateOptions::default(), None)
        .unwrap()
        .unwrap();
    assert!(globals.css.contains(".reset {"), "{}", globals.css);
    assert!(globals.css.contains("@keyframes spin"), "{}", globals.css);
    assert!(globals.css.find("red").unwrap() < globals.css.find("blue").unwrap());
    let result = generate(
        &snapshot,
        &id("box.xcss"),
        &GenerateOptions {
            include_globals: true,
            ..GenerateOptions::default()
        },
    )
    .unwrap();
    let module = &result.modules[0];
    assert!(!module.css.contains(" as "), "{}", module.css);
    assert!(
        module
            .css
            .contains("transition: width var(--duration) linear"),
        "{}",
        module.css
    );
    assert!(module.css.contains("width: var(--width)"));
    assert_eq!(module.css_vars["raw"], "--raw");
    assert_eq!(module.css_vars["width"], "--width");
    assert!(!module.css_vars.contains_key("theme"));
    assert!(module.css.find(".reset").unwrap() < module.css.find(".box_").unwrap());
    assert!(module.source_map.contains("a-reset.global.gen.xcss"));
    assert!(module.source_map.contains("box.xcss"));
}
