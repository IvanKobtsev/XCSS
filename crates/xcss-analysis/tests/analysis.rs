use xcss_analysis::{AnalysisHost, SymbolKind, UpdateError, ValueType};
use xcss_source::FileId;

fn id(name: &str) -> FileId {
    FileId(name.into())
}

#[test]
fn parameter_unions_accept_members_defaults_and_forwarding() {
    for keyword in ["injection", "util"] {
        let source = format!(
            "$default = 25%;
             @{keyword} take($p: percentage | number) {{ opacity: $p; }}
             @{keyword} forward($p: number | percentage = $default) {{ @:take($p); }}
             @{keyword} subset($p: integer) {{ @:take($p); }}
             @{keyword} defaults($p: percentage /* type */ | number = 0) {{ opacity: $p; }}
             @{keyword} many($p: percentage | number | color | number) {{}}
             .a {{ @:take(50%); @:take(0.5); @:take(2); @:take(-1); @:take(0); @:forward; @:subset(1); @:defaults; @:many(red); }}"
        );
        let mut h = host(&[("a.xcss", &source)]);
        let snapshot = h.snapshot();
        assert!(
            snapshot.diagnostics().is_empty(),
            "{keyword}: {:?}",
            snapshot.diagnostics()
        );
    }
}

#[test]
fn parameter_unions_reject_incompatible_arguments_and_defaults() {
    for (source, code) in [
        (
            "@injection f($p: percentage | number) {} .a { @:f(red); }",
            "type.argument-mismatch",
        ),
        ("@util f($p: percentage | number = red) {}", "type.mismatch"),
        (
            "$c = red; @injection f($p: percentage | number = $c) {}",
            "type.mismatch",
        ),
        (
            "@injection f($p: percentage) {} @util g($p: percentage | number = 50%) { @:f($p); }",
            "type.argument-mismatch",
        ),
        (
            "@util g($p: percentage | number) { $n: percentage = $p; }",
            "type.mismatch",
        ),
    ] {
        let mut h = host(&[("a.xcss", source)]);
        let snapshot = h.snapshot();
        assert!(
            snapshot.diagnostics().iter().any(|d| d.code == code),
            "{source}: {:?}",
            snapshot.diagnostics()
        );
        assert!(
            snapshot
                .diagnostics()
                .iter()
                .all(|d| !d.message.to_string().contains("Named("))
        );
    }
}

#[test]
fn union_annotations_are_parameter_only_and_validate_every_member() {
    for source in [
        "$p: percentage | number = 50%;",
        "@vars { --p: percentage | number = 50%; }",
        "@vars { --p: percentage | number; }",
        "@injection f($p: percentage | missing) {}",
        "@injection f($p: percentage || number) {}",
        "@util f($p: | number) {}",
        "@util f($p: number |) {}",
        "@util f($p:) {}",
        "@injection f($p: (percentage | number)) {}",
    ] {
        let mut h = host(&[("a.xcss", source)]);
        let snapshot = h.snapshot();
        assert!(!snapshot.diagnostics().is_empty(), "{source}");
    }
    let mut h = host(&[(
        "a.xcss",
        "@util bad($p: number || percentage) {} @util later($p: percentage | number) {} .a { @:later(red); }",
    )]);
    assert!(
        h.snapshot()
            .diagnostics()
            .iter()
            .any(|d| d.code == "type.argument-mismatch")
    );
}

#[test]
fn union_arithmetic_checks_all_member_combinations() {
    let mut h = host(&[(
        "a.xcss",
        "@injection take($n: number | percentage) {} @util f($p: percentage | number) { $twice = $p * 2; $half = $twice / 2; @:take($half); opacity: $p * 2; }",
    )]);
    let snapshot = h.snapshot();
    assert!(
        snapshot.diagnostics().is_empty(),
        "{:?}",
        snapshot.diagnostics()
    );
    assert_eq!(
        snapshot
            .symbols()
            .iter()
            .find(|s| s.name == "$half")
            .unwrap()
            .value_type
            .to_string(),
        "percentage | number"
    );
    for source in [
        "@util f($p: percentage | number) { $bad = $p + 2; }",
        "@util f($p: percentage | number) { opacity: $p + 2; }",
        "@injection take($n: number) {} @util f($p: percentage | number) { @:take($p + 2); }",
        "@util f($p: percentage | number) { $bad = $p * $p; }",
    ] {
        let mut h = host(&[("a.xcss", source)]);
        let snapshot = h.snapshot();
        assert!(
            snapshot
                .diagnostics()
                .iter()
                .any(|d| d.code == "type.arithmetic"),
            "{source}: {:?}",
            snapshot.diagnostics()
        );
    }
}

#[test]
fn union_types_normalize_and_compare_member_compatibility() {
    let union = ValueType::union([
        ValueType::named("percentage"),
        ValueType::union([ValueType::named("number"), ValueType::named("percentage")]),
    ]);
    assert_eq!(union.to_string(), "percentage | number");
    assert!(union.accepts(&ValueType::named("integer")));
    assert!(union.accepts(&ValueType::union([
        ValueType::named("number"),
        ValueType::named("percentage")
    ])));
    assert!(!ValueType::named("percentage").accepts(&union));
    assert!(!union.accepts(&ValueType::union([
        ValueType::named("number"),
        ValueType::named("color")
    ])));
    assert_eq!(
        ValueType::union([ValueType::named("number"), ValueType::named("number")]),
        ValueType::named("number")
    );
    assert_eq!(
        ValueType::union([union, ValueType::Unknown]),
        ValueType::Unknown
    );
}
#[test]
fn raw_contents_have_no_semantics() {
    let mut host = AnalysisHost::new();
    host.set_file(id("a.xcss"),1,"@raw { @import { missing } from './absent.xcss'; @vars { --raw: length = nonsense; } $x = $unknown; .raw { @:missing; composes: absent; } @keyframes raw {} } .normal { color: red; }").unwrap();
    let snapshot = host.snapshot();
    assert!(
        snapshot.diagnostics().is_empty(),
        "{:?}",
        snapshot.diagnostics()
    );
    assert!(snapshot.dependencies().is_empty());
    assert!(snapshot.references().iter().all(|r| r.name == "normal"));
    assert_eq!(snapshot.symbols().len(), 1);
    assert_eq!(snapshot.symbols()[0].name, "normal");
}
#[test]
fn utilities_validate_context_order_types_and_transitive_bodies() {
    for (source, code) in [
        ("@util u {} @:u;", "syntax.util-selector"),
        (
            "@util u {} .a { color: red; @:u; width: 1px; }",
            "syntax.util-order",
        ),
        (
            "@util u { .local { color: red; } }",
            "syntax.util-local-class",
        ),
        (
            "@injection bad { .local {} } @util u { @:bad; }",
            "syntax.util-local-class",
        ),
        ("@util u { @content; }", "syntax.util-content"),
        ("@util u {} .a { @:u {} }", "syntax.util-content"),
        (
            "@injection i {} .a { @:i as injection; }",
            "syntax.util-modifier",
        ),
        (
            "@util u($n: integer) {} .a { @:u(red); }",
            "type.argument-mismatch",
        ),
        ("@util u { @:u; } .a { @:u; }", "binding.injection-cycle"),
    ] {
        let mut h = host(&[("a.xcss", source)]);
        let snapshot = h.snapshot();
        assert!(
            snapshot.diagnostics().iter().any(|d| d.code == code),
            "{source}: {:?}",
            snapshot.diagnostics()
        );
    }
    let mut h = host(&[(
        "a.xcss",
        "@util u($n: integer = 3) { &:hover { color: red; } :global(.icon) { width: $n * 1px; } } .a { @:u; color: red; @:u(4); }",
    )]);
    let s = h.snapshot();
    assert!(s.diagnostics().is_empty(), "{:?}", s.diagnostics());
    assert!(s.symbols().iter().any(|s| s.kind == SymbolKind::Util));
}
#[test]
fn constants_infer_through_references_and_dimensional_arithmetic() {
    let mut h = host(&[(
        "a.xcss",
        "@vars { --height: length = 4px; } $base = 56px; $height = $base + --height / 2; $gradient = linear-gradient(to right, #000 --start, #fff (--end + --offset)); .a { $local = $height; height: $local; }",
    )]);
    let s = h.snapshot();
    assert!(
        s.diagnostics()
            .iter()
            .all(|d| d.severity != xcss_source::Severity::Error),
        "{:#?}",
        s.diagnostics()
    );
    for (name, ty) in [
        ("$base", "length"),
        ("$height", "length"),
        ("$gradient", "image"),
        ("$local", "length"),
    ] {
        let symbol = s.symbols().iter().find(|s| s.name == name).unwrap();
        assert_eq!(symbol.kind, SymbolKind::Constant);
        assert_eq!(symbol.value_type, ValueType::named(ty));
        assert!(s.constant_initializer(symbol.id).is_some());
    }
}

#[test]
fn constants_enforce_visibility_immutability_and_types() {
    for source in [
        "$x = 1px; $x = 1px;",
        "$x = 1px; .a { $x = 2px; }",
        "$x = $x;",
        "$x = $later; $later = 1px;",
        ".a { $x = 1px; } .b { width: $x; }",
        ".a { $x = 1px; } .a { width: $x; }",
        "$x: color = 1px;",
        "$x = var(--unknown);",
        "$x = 1px; @injection f($x: length) {}",
        "@injection f($x: length) { $x = 1px; }",
        "$x = 1px; @injection f($p: color) {} .a { @:f($x); }",
        "$x = 1px; .$x { color: red; }",
        "$x = 1px; @keyframes $x { to { opacity: 1; } }",
        "$x = 1px; @import $x;",
        "$x = 1px; .a { background: url($x); }",
        "$x: length = red + 1px;",
        "$x: color = red + blue;",
        "$x: length = 1px * 2px;",
    ] {
        let mut h = host(&[("a.xcss", source)]);
        assert!(
            !h.snapshot().diagnostics().is_empty(),
            "Expected error: {source}"
        );
    }
    let mut h = host(&[(
        "a.xcss",
        "$x: length = var(--unknown); .a { $local = 2px; &:hover { width: $local; } } .b { $local = 3px; width: $local; }",
    )]);
    assert!(
        h.snapshot()
            .diagnostics()
            .iter()
            .all(|d| d.severity != xcss_source::Severity::Error),
        "{:#?}",
        h.snapshot().diagnostics()
    );
}
#[test]
fn constants_are_block_scoped_and_file_local() {
    let mut h = host(&[
        (
            "a.xcss",
            "@media (width > 1px) { $size = 2px; .a { width: $size; } } .b { width: $size; }",
        ),
        ("b.xcss", "$size = 3px; .c { width: $size; }"),
    ]);
    let snapshot = h.snapshot();
    assert_eq!(
        snapshot
            .diagnostics()
            .iter()
            .filter(|d| d.code == "binding.parameter-scope")
            .count(),
        1
    );
    assert!(
        snapshot
            .diagnostics()
            .iter()
            .all(|d| d.location.file == id("a.xcss"))
    );
}
#[test]
fn constant_dependent_defaults_are_inferred_and_checked() {
    let mut h = host(&[(
        "a.xcss",
        "$size = 3px; @injection f($p = $size) { $local = $p * 2; width: $local; } .a { @:f(); }",
    )]);
    let snapshot = h.snapshot();
    assert!(
        snapshot.diagnostics().is_empty(),
        "{:#?}",
        snapshot.diagnostics()
    );
    for name in ["$p", "$local"] {
        assert_eq!(
            snapshot
                .symbols()
                .iter()
                .find(|s| s.name == name)
                .unwrap()
                .value_type,
            ValueType::named("length")
        );
    }
    let mut h = host(&[("a.xcss", "$size = 3px; @injection f($p: color = $size) {}")]);
    assert!(
        h.snapshot()
            .diagnostics()
            .iter()
            .any(|d| d.code == "type.mismatch")
    );
}
fn host(files: &[(&str, &str)]) -> AnalysisHost {
    let mut host = AnalysisHost::new();
    for (name, text) in files {
        host.set_file(id(name), 1, *text).unwrap();
    }
    host
}
#[test]
fn type_mismatch_diagnostics_show_plain_type_names() {
    for (source, code, message) in [
        (
            "@vars { --hello: percentage = #ae9c9c; }",
            "type.mismatch",
            "Expected percentage, found color",
        ),
        (
            "$hello: percentage = #ae9c9c;",
            "type.mismatch",
            "Expected percentage, found color",
        ),
        (
            "$hello = #ae9c9c; @injection f($p: percentage = $hello) {}",
            "type.mismatch",
            "Expected percentage, found color",
        ),
        (
            "@injection f($p: percentage) {} .a { @:f(#ae9c9c); }",
            "type.argument-mismatch",
            "Argument of type color is not assignable to parameter of type percentage",
        ),
    ] {
        let mut h = host(&[("a.xcss", source)]);
        let snapshot = h.snapshot();
        let diagnostics: Vec<_> = snapshot
            .diagnostics()
            .iter()
            .filter(|d| d.code == code)
            .collect();
        assert!(
            !diagnostics.is_empty(),
            "{source}: {:?}",
            snapshot.diagnostics()
        );
        for diagnostic in diagnostics {
            assert_eq!(diagnostic.message.to_string(), message, "{source}");
        }
    }
}
#[test]
fn resolves_injections_parameters_vars_and_classes() {
    let mut h = host(&[
        (
            "lib.xcss",
            "@injection tone($color: color = red) { color: $color; @content; }",
        ),
        (
            "a.xcss",
            "@import { tone } from \"lib.xcss\"; @vars { --size = 2px; } .a { @:tone(blue) { width: --size; } }",
        ),
    ]);
    h.set_resolution(id("a.xcss"), "lib.xcss", Some(id("lib.xcss")));
    let s = h.snapshot();
    assert!(s.diagnostics().is_empty(), "{:#?}", s.diagnostics());
    let injection = s
        .symbols()
        .iter()
        .find(|s| s.kind == SymbolKind::Injection)
        .unwrap();
    assert_eq!(s.references_to(injection.id).count(), 2);
    assert_eq!(s.signature(injection.id).unwrap().parameters.len(), 1);
    let variable = s.symbols().iter().find(|s| s.name == "--size").unwrap();
    assert_eq!(variable.value_type, ValueType::named("length"));
    assert_eq!(s.references_to(variable.id).count(), 1);
    let reference = s.references_to(variable.id).next().unwrap();
    assert_eq!(
        s.symbol_at(&id("a.xcss"), reference.location.range.start)
            .unwrap()
            .id,
        variable.id
    );
}
#[test]
fn edits_global_index_and_preserves_snapshots() {
    let mut h = host(&[
        ("a.global.xcss", "@injection shared {}"),
        ("b", ".b { @:shared; }"),
    ]);
    let old = h.snapshot();
    assert!(old.diagnostics().is_empty());
    let parsed = old.syntax(&id("b")).unwrap() as *const _;
    h.set_file(id("c.global.xcss"), 1, "@injection shared {}")
        .unwrap();
    let conflict = h.snapshot();
    assert!(
        conflict
            .diagnostics()
            .iter()
            .any(|d| d.code == "binding.ambiguous-injection")
    );
    assert_eq!(parsed, conflict.syntax(&id("b")).unwrap() as *const _);
    h.remove_file(&id("c.global.xcss"), 2).unwrap();
    assert!(h.snapshot().diagnostics().is_empty());
    assert!(old.diagnostics().is_empty());
    assert_eq!(
        h.set_file(id("c.global.xcss"), 1, ""),
        Err(UpdateError::StaleRevision)
    );
}
#[test]
fn resolution_precedence_and_exact_names() {
    let mut h = host(&[
        ("a", "@injection same {} @injection foo-bar {}"),
        (
            "b",
            "@import { foo-bar } from \"a\"; @injection same {} @injection foo_bar {} .b { @:same; @:foo_bar; @:foo-bar; }",
        ),
        (
            "c",
            "@import lib from \"a\"; @import { same } from \"a\"; .c { @:lib.same; @:same; }",
        ),
    ]);
    h.set_resolution(id("c"), "a", Some(id("a")));
    h.set_resolution(id("b"), "a", Some(id("a")));
    assert!(
        h.snapshot().diagnostics().is_empty(),
        "{:#?}",
        h.snapshot().diagnostics()
    );
}
#[test]
fn diagnostics_and_cycles() {
    let mut h = host(&[(
        "a",
        "@injection a($size: length) { @:b; width: $size; } @injection b { @:a(2px); } .a { @:a(red); color: $outside; @:missing; }",
    )]);
    let s = h.snapshot();
    for code in [
        "binding.injection-cycle",
        "type.argument-mismatch",
        "binding.parameter-scope",
        "binding.unknown-injection",
    ] {
        assert!(
            s.diagnostics().iter().any(|d| d.code == code),
            "Missing {code}: {:#?}",
            s.diagnostics()
        );
    }
}
#[test]
fn missing_import_does_not_cascade() {
    let mut h = host(&[("a", "@import { tone } from \"missing\"; .a { @:tone; }")]);
    let s = h.snapshot();
    assert_eq!(s.diagnostics().len(), 1, "{:#?}", s.diagnostics());
}
#[test]
fn dynamic_values_do_not_cause_type_errors() {
    let mut h = host(&[(
        "a",
        "@vars { --size: length; } @injection size($x: length) { width: $x; } .a { @:size(calc(1px + 2%)); width: var(--external); }",
    )]);
    assert!(
        h.snapshot().diagnostics().is_empty(),
        "{:#?}",
        h.snapshot().diagnostics()
    );
}

#[test]
fn expressions_and_transition_property_positions() {
    let mut h = host(&[(
        "a",
        "@vars { --theme: color; --duration = 1s; --width = 2px; } .a { width: --width; transition: (color, --theme) --duration ease; transition-property: --theme; margin: 10px + 2px 20px; }",
    )]);
    let s = h.snapshot();
    assert!(
        s.diagnostics()
            .iter()
            .any(|d| d.code == "type.ambiguous-arithmetic")
    );
    let theme = s.symbols().iter().find(|s| s.name == "--theme").unwrap();
    assert_eq!(s.references_to(theme.id).count(), 0);
    let duration = s.symbols().iter().find(|s| s.name == "--duration").unwrap();
    assert_eq!(s.references_to(duration.id).count(), 1);
    assert!(
        s.expressions()
            .iter()
            .any(|e| e.value_type == ValueType::named("length"))
    );
}

#[test]
fn malformed_projects_still_offer_symbols() {
    let mut h = host(&[(
        "a",
        "@injection tone($x: length) { width: $x; } .broken { @:tone(\n height: 1px; } .later { color: red; }",
    )]);
    let s = h.snapshot();
    assert!(!s.diagnostics().is_empty());
    assert!(s.symbols().iter().any(|s| s.name == "later"));
    assert!(s.symbols().iter().any(|s| s.name == "tone"));
}

#[test]
fn imports_and_file_replacements_drop_stale_targets() {
    let mut h = host(&[
        ("a", "@injection foo {}"),
        ("b", "@import ns from \"a\"; .b { @:ns.foo; }"),
    ]);
    h.set_resolution(id("b"), "a", Some(id("a")));
    let old = h.snapshot();
    assert!(old.diagnostics().is_empty());
    h.set_file(id("a"), 2, "@injection bar {}").unwrap();
    assert!(
        h.snapshot()
            .diagnostics()
            .iter()
            .any(|d| d.code == "binding.unknown-injection")
    );
    h.set_resolution(id("b"), "a", None);
    assert_eq!(h.snapshot().diagnostics().len(), 1);
    assert!(old.diagnostics().is_empty());
    assert_eq!(h.set_file(id("a"), 2, ""), Err(UpdateError::StaleRevision));
}

#[test]
fn declaration_signature_and_import_diagnostics() {
    let mut h = host(&[
        (
            "a",
            "@vars { --x: mystery; --x = 2px; --bad: length = red; } @injection f($x: length = 1px, $y: time) {} @import { missing } from \"b\"; @import { missing } from \"b\"; .a { @:f; @:f(2px, 1s) {} @content; }",
        ),
        ("b", "@injection other {}"),
    ]);
    h.set_resolution(id("a"), "b", Some(id("b")));
    let s = h.snapshot();
    for code in [
        "type.unknown-type",
        "binding.duplicate",
        "type.mismatch",
        "type.parameter-order",
        "binding.missing-export",
        "binding.import-conflict",
        "type.argument-count",
        "type.unexpected-content",
        "binding.content-scope",
    ] {
        assert!(
            s.diagnostics().iter().any(|d| d.code == code),
            "Missing {code}: {:#?}",
            s.diagnostics()
        );
    }
    assert!(
        s.diagnostics()
            .iter()
            .find(|d| d.code == "binding.duplicate")
            .unwrap()
            .related
            .len()
            == 1
    );
}

#[test]
fn literal_types_comments_and_scoped_assignments() {
    let mut h = host(&[(
        "a",
        "@vars { --color /*name*/: color /*type*/ = lime /*value*/; --size = 1e2px; } @injection f($x /*name*/: length /*type*/ = 1px) { width: $x; } .a { --color: blue; @:f(--color); }",
    )]);
    let s = h.snapshot();
    assert_eq!(
        s.diagnostics().iter().map(|d| d.code).collect::<Vec<_>>(),
        vec!["type.argument-mismatch"]
    );
    let color = s.symbols().iter().find(|s| s.name == "--color").unwrap();
    assert_eq!(color.value_type, ValueType::named("color"));
    assert_eq!(s.references_to(color.id).count(), 2);
    assert_eq!(
        xcss_analysis::infer_type("1e2px"),
        ValueType::named("length")
    );
}

#[test]
fn invalid_updates_are_atomic_and_snapshots_are_cached() {
    let mut h = host(&[("a", ".a {}")]);
    let first = h.snapshot();
    let pointer = first.symbols().as_ptr();
    assert_eq!(pointer, h.snapshot().symbols().as_ptr());
    assert_eq!(
        h.set_file(id("a"), 0, "broken"),
        Err(UpdateError::StaleRevision)
    );
    assert_eq!(h.set_file(id(""), 1, ""), Err(UpdateError::InvalidModuleId));
    assert_eq!(pointer, h.snapshot().symbols().as_ptr());
    assert_eq!(first.syntax(&id("a")).unwrap().source.text(), ".a {}");
}

#[test]
fn zero_defaults_to_length_with_contextual_numeric_support() {
    for (literal, kind) in [
        ("0", "length"),
        (" 0 /* x */", "length"),
        ("0 // x\n", "length"),
        ("-0", "integer"),
        ("+0", "integer"),
        ("0.0", "number"),
        ("0e0", "number"),
        ("1", "integer"),
    ] {
        assert_eq!(
            xcss_analysis::infer_type(literal),
            ValueType::named(kind),
            "{literal}"
        );
    }
    let mut h = host(&[(
        "a",
        "@vars { --zero = 0; --n: number = 0; --i: integer = 0; } $count: integer = 0; $product = 0 * 2; @injection f($i: integer = 0, $n: number = 0, $l: length = 0) { width: $l; } .a { @:f(0, 0, 0); }",
    )]);
    let s = h.snapshot();
    assert!(s.diagnostics().is_empty(), "{:?}", s.diagnostics());
    assert_eq!(
        s.symbols()
            .iter()
            .find(|s| s.name == "--zero")
            .unwrap()
            .value_type,
        ValueType::named("length")
    );
    let mut h = host(&[(
        "a",
        "@vars { --zero = 0; } @injection f($i: integer, $l: length) {} .a { @:f(0px, 2); @:f(--zero, 0); }",
    )]);
    assert_eq!(
        h.snapshot()
            .diagnostics()
            .iter()
            .filter(|d| d.code == "type.argument-mismatch")
            .count(),
        3
    );
}
#[test]
fn variables_require_a_type_and_unique_export_names() {
    let mut host = AnalysisHost::new();
    host.set_file(
        id("provided.xcss"),
        1,
        "
        --outside = 0px;
        @vars {
            --no-type;
            --a-b = 0px;

                --aB = 0px;
                 --nested = 0px;

        }
    ",
    )
    .unwrap();
    let snapshot = host.snapshot();
    let codes: Vec<_> = snapshot.diagnostics().iter().map(|d| d.code).collect();
    assert!(codes.contains(&"XC-508"));
    assert!(codes.contains(&"vars.duplicate-export"));
}

#[test]
fn functions_infer_returns_in_dependency_order() {
    let mut h = host(&[(
        "a.xcss",
        "$base = 2px; $answer = @:outer(); @function outer() => @:inner($base); @function inner($n: length) => $n * 2; @function union($n: percentage | number): percentage | number => $n; .a { width: $answer; opacity: @:union(0.5); }",
    )]);
    let s = h.snapshot();
    assert!(s.diagnostics().is_empty(), "{:?}", s.diagnostics());
    for name in ["outer", "inner", "$answer"] {
        let symbol = s.symbols().iter().find(|s| s.name == name).unwrap();
        assert_eq!(symbol.value_type, ValueType::named("length"));
    }
}

#[test]
fn functions_reject_invalid_calls_returns_and_cycles() {
    for (source, code) in [
        (
            "@function f($x: color) => $x; .a { color: @:f(2px); }",
            "type.argument-mismatch",
        ),
        (
            "@function f($x: color) => $x; .a { color: @:f(); }",
            "type.argument-count",
        ),
        ("@function f(): length => red;", "type.return-mismatch"),
        (
            "@function f(): color | length => 1s;",
            "type.return-mismatch",
        ),
        (
            "@function f() => red; .a { @:f(); }",
            "binding.callable-kind",
        ),
        (
            "@injection f() {} .a { color: @:f(); }",
            "binding.callable-kind",
        ),
        (
            "@function f() => @:g(); @function g() => @:f();",
            "binding.function-cycle",
        ),
        (
            "$a: length = @:f(); @function f(): length => $a;",
            "binding.function-cycle",
        ),
        ("@function f() => red; @util f() {}", "binding.duplicate"),
        (".a { @function f() => red; }", "syntax.function-placement"),
    ] {
        let mut h = host(&[("a.xcss", source)]);
        let s = h.snapshot();
        assert!(
            s.diagnostics().iter().any(|d| d.code == code),
            "{source}: {:?}",
            s.diagnostics()
        );
    }
}

#[test]
fn function_defaults_and_invalid_return_annotations_are_checked() {
    for (source, code) in [
        (
            "@function f($x: length = $later, $later: length = 1px) => $x;",
            "binding.parameter-scope",
        ),
        (
            "$a: length = @:f(); @function f($x: length = $a): length => 1px;",
            "binding.function-cycle",
        ),
        ("@function f(): nonsense => 1px;", "type.unknown-type"),
        (
            "@function f($n: percentage | number) => $n + 1;",
            "type.arithmetic",
        ),
        (
            "@function f($n: number = @:g()) => $n; @function g() => red;",
            "type.mismatch",
        ),
        (
            "@function f() => red; @vars { --x: length = @:f(); }",
            "type.mismatch",
        ),
        (".a { color: @:missing(); }", "binding.unknown-function"),
    ] {
        let mut h = host(&[("a.xcss", source)]);
        let s = h.snapshot();
        assert!(
            s.diagnostics().iter().any(|d| d.code == code),
            "{source}: {:?}",
            s.diagnostics()
        );
    }
    let mut h = host(&[(
        "a.xcss",
        "@function f($a: length = 1px, $b: length = $a): length => $b; .a { width: @:f(/* default */); }",
    )]);
    assert!(
        h.snapshot().diagnostics().is_empty(),
        "{:?}",
        h.snapshot().diagnostics()
    );
}
