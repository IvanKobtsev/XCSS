use xcss_analysis::{AnalysisHost, ValueType};
use xcss_source::{FileId, TextRange};
fn id(s: &str) -> FileId {
    FileId(s.into())
}

#[test]
fn visible_names_include_other_uses_but_exclude_the_reference_being_edited() {
    let mut host = AnalysisHost::new();
    let source =
        "@vars { --scoped = 1px; } .a { width: --external; height: --external; color: --partial; }";
    host.set_file(id("a.xcss"), 1, source).unwrap();
    host.set_file(
        id("theme.global.gen.xcss"),
        1,
        ":root { --brand: red; } @vars { --private = 1px; }",
    )
    .unwrap();
    let snapshot = host.snapshot();
    let start = source.find("--partial").unwrap();
    assert_eq!(
        snapshot.visible_variables(&id("a.xcss"), TextRange::new(start, start + 9)),
        ["--brand", "--external", "--scoped"]
    );
    let start = source.find("--external").unwrap();
    assert_eq!(
        snapshot.visible_variables(&id("a.xcss"), TextRange::new(start, start + 10)),
        ["--brand", "--external", "--partial", "--scoped"]
    );
}
#[test]
fn exports_every_non_global_variable_and_infers_consuming_types() {
    let mut host = AnalysisHost::new();
    host.set_file(id("reset.global.xcss"), 1, ":root { --theme: red; }")
        .unwrap();
    host.set_file(id("box.xcss"), 1, "@vars { --scoped = 1px; } .box { --raw: 2px; width: --width; color: var(--theme); height: var(--height, 0px); transition: width (--duration as time) linear; }").unwrap();
    let s = host.snapshot();
    let vars = &s.module_interface(&id("box.xcss")).unwrap().variables;
    assert_eq!(
        vars.keys().map(String::as_str).collect::<Vec<_>>(),
        ["duration", "height", "raw", "scoped", "width"]
    );
    assert_ne!(vars["scoped"].scoped_name, "--scoped");
    assert_eq!(vars["raw"].scoped_name, "--raw");
    assert_eq!(vars["raw"].value_type, ValueType::named("length"));
    assert_eq!(
        vars["width"].value_type,
        ValueType::union([ValueType::named("length"), ValueType::named("percentage")])
    );
    assert_eq!(vars["height"].value_type, vars["width"].value_type);
    assert_eq!(vars["duration"].value_type, ValueType::named("time"));
    assert!(
        !s.diagnostics().iter().any(|d| d.code == "XC-508"),
        "{:?}",
        s.diagnostics()
    );
    let warnings = s.variable_diagnostics(&Default::default());
    assert_eq!(warnings.len(), 3, "{warnings:?}");
}
#[test]
fn global_roots_are_structural_and_invalidated_on_removal() {
    let mut host = AnalysisHost::new();
    host.set_file(id("theme.global.xcss"), 1, "@media (prefers-color-scheme: dark) { :where(:root)[data-theme] { --theme: red; } } :root .child { --local: 2px; }").unwrap();
    host.set_file(id("box.xcss"), 1, ":root { --ordinary: red; } .box { color: --theme; width: --local; background: --ordinary; }").unwrap();
    let s = host.snapshot();
    assert_eq!(s.variable_diagnostics(&Default::default()).len(), 1);
    assert!(s.diagnostics().iter().any(|d| d.code == "XC-507"));
    host.remove_file(&id("theme.global.xcss"), 2).unwrap();
    assert_eq!(
        host.snapshot()
            .variable_diagnostics(&Default::default())
            .len(),
        2
    );
}
#[test]
fn intersections_annotations_and_unknown_types_warn() {
    let mut host = AnalysisHost::new();
    host.set_file(id("box.xcss"), 1, ".box { width: --conflict; animation-duration: --conflict; unknown-property: --unknown; width: (--typed as length); height: --typed; --raw: 1px; } .other { --raw: 20%; }").unwrap();
    let s = host.snapshot();
    assert!(
        s.diagnostics().iter().any(|d| d.code == "XC-509"),
        "{:?}",
        s.diagnostics()
    );
    assert!(s.diagnostics().iter().any(|d| d.code == "XC-508"));
    assert_eq!(
        s.module_interface(&id("box.xcss")).unwrap().variables["typed"].value_type,
        ValueType::named("length")
    );
    assert_eq!(
        s.module_interface(&id("box.xcss")).unwrap().variables["raw"].value_type,
        ValueType::union([ValueType::named("length"), ValueType::named("percentage")])
    );
}

#[test]
fn webref_animation_subject_accepts_length_or_percentage() {
    let mut host = AnalysisHost::new();
    host.set_file(
        id("box.xcss"),
        1,
        ".box { animation-range-center: source 10%, target --offset; }",
    )
    .unwrap();
    let s = host.snapshot();
    assert_eq!(
        s.module_interface(&id("box.xcss")).unwrap().variables["offset"].value_type,
        ValueType::union([ValueType::named("length"), ValueType::named("percentage")])
    );
}

#[test]
fn webref_gap_rules_infer_types_through_shorthands_and_lists() {
    let mut host = AnalysisHost::new();
    host.set_file(id("box.xcss"), 1, ".box { rule: 1px solid --ink; row-rule: --size dashed red; rule-color: red, --accent; rule-width: --weight; }").unwrap();
    let s = host.snapshot();
    let variables = &s.module_interface(&id("box.xcss")).unwrap().variables;
    for (name, kind) in [
        ("ink", "color"),
        ("size", "length"),
        ("accent", "color"),
        ("weight", "length"),
    ] {
        assert_eq!(variables[name].value_type, ValueType::named(kind), "{name}");
    }
}

#[test]
fn contextual_grammar_handles_functions_shorthands_math_and_important() {
    let mut host = AnalysisHost::new();
    host.set_file(id("box.xcss"), 1, ".box { border: 1px solid --color; transition: width --duration linear; transform: translateX(--distance); width: --width * 2; height: calc(--height * 2); margin-left: --offset !important; }").unwrap();
    let s = host.snapshot();
    let variables = &s.module_interface(&id("box.xcss")).unwrap().variables;
    assert_eq!(variables["color"].value_type, ValueType::named("color"));
    assert_eq!(variables["duration"].value_type, ValueType::named("time"));
    for key in ["distance", "width", "height", "offset"] {
        assert_eq!(
            variables[key].value_type,
            ValueType::union([ValueType::named("length"), ValueType::named("percentage")]),
            "{key}: {:?}",
            s.diagnostics()
        );
    }
}
#[test]
fn raw_names_reserve_generated_names_and_global_root_conditionals_work() {
    let mut host = AnalysisHost::new();
    host.set_file(
        id("theme.global.xcss"),
        1,
        ":root { @media (width > 1px) { --theme: red; } }",
    )
    .unwrap();
    host.set_file(
        id("box.xcss"),
        1,
        "@vars { --size = 1px; } .box { --size_000: 2px; width: --size; color: --theme; }",
    )
    .unwrap();
    let s = host.snapshot();
    let variables = &s.module_interface(&id("box.xcss")).unwrap().variables;
    assert_ne!(variables["size"].scoped_name, "--size_000");
    assert!(!variables.contains_key("theme"));
    assert!(s.variable_diagnostics(&Default::default()).is_empty());
}
