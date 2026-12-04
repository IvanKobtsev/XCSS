use xcss_analysis::{AnalysisHost, SymbolKind, ValueType};
use xcss_source::{FileId, TextRange};

fn id(s: &str) -> FileId {
    FileId(s.into())
}

#[test]
fn constants_are_lexical_importable_and_global_without_export_marks() {
    let mut host = AnalysisHost::new();
    host.set_file(
        id("lib.xcss"),
        1,
        "$private = 3px; @export $public = $private; .x { $nested = 1px; }",
    )
    .unwrap();
    host.set_file(
        id("theme.global.xcss"),
        1,
        "$global = 4px; @injection shared {}",
    )
    .unwrap();
    let source = "@import ns from 'lib'; @import { $private } from 'lib'; $copy = ns.$public; .a { width: $copy; height: $private; padding: $global; @:shared; }";
    host.set_file(id("a.xcss"), 1, source).unwrap();
    host.set_resolution(id("a.xcss"), "lib", Some(id("lib.xcss")));
    let s = host.snapshot();
    assert!(s.diagnostics().is_empty(), "{:?}", s.diagnostics());
    let copy = s.symbols().iter().find(|s| s.name == "$copy").unwrap();
    assert_eq!(copy.value_type, ValueType::named("length"));
    assert_eq!(
        s.module_interface(&id("lib.xcss")).unwrap().constants.len(),
        1
    );
    let offset = source.find("padding:").unwrap();
    let visible = s.visible_lexical_symbols(&id("a.xcss"), TextRange::new(offset, offset));
    assert!(visible.iter().any(|(name, _)| name == "$global"));
    assert!(visible.iter().any(|(name, _)| name == "$private"));
    assert!(visible.iter().any(|(name, _)| name == "ns.$public"));
    assert!(!visible.iter().any(|(name, _)| name.contains("nested")));
    assert!(!visible.iter().any(|(name, _)| name == "$public"));
}

#[test]
fn global_constant_ambiguity_and_local_precedence_are_consistent() {
    let mut host = AnalysisHost::new();
    host.set_file(id("one.global.xcss"), 1, "$gap = 1px; @injection paint {}")
        .unwrap();
    host.set_file(id("two.global.xcss"), 1, "$gap = 2px; @injection paint {}")
        .unwrap();
    host.set_file(id("unrelated.xcss"), 1, "$gap = red; @injection paint {}")
        .unwrap();
    host.set_file(id("a.xcss"), 1, ".a { width: $gap; @:paint; }")
        .unwrap();
    let s = host.snapshot();
    assert!(
        s.diagnostics()
            .iter()
            .any(|d| d.code == "binding.ambiguous-constant")
    );
    assert!(
        s.diagnostics()
            .iter()
            .any(|d| d.code == "binding.ambiguous-injection")
    );
    assert!(s.visible_callables(&id("a.xcss")).is_empty());
    host.set_file(
        id("a.xcss"),
        2,
        "@import { $gap, paint } from 'one'; .a { width: $gap; @:paint; }",
    )
    .unwrap();
    host.set_resolution(id("a.xcss"), "one", Some(id("one.global.xcss")));
    assert!(host.snapshot().diagnostics().is_empty());
    host.set_file(
        id("a.xcss"),
        3,
        "$gap = 3px; @injection paint {} .a { width: $gap; @:paint; }",
    )
    .unwrap();
    let s = host.snapshot();
    assert!(s.diagnostics().is_empty(), "{:?}", s.diagnostics());
    assert_eq!(
        s.symbol(s.visible_callables(&id("a.xcss"))[0].1)
            .unwrap()
            .location
            .file,
        id("a.xcss")
    );
    assert_eq!(
        s.symbols()
            .iter()
            .filter(|s| s.kind == SymbolKind::Constant)
            .count(),
        4
    );
}

#[test]
fn constants_keep_order_and_missing_imports_do_not_cascade() {
    let mut host = AnalysisHost::new();
    host.set_file(id("global.global.xcss"), 1, "$gap = 1px;")
        .unwrap();
    host.set_file(id("a.xcss"), 1, ".a { width: $gap; } $gap = 2px;")
        .unwrap();
    assert!(
        host.snapshot()
            .diagnostics()
            .iter()
            .any(|d| d.code == "binding.parameter-scope")
    );
    host.set_file(
        id("a.xcss"),
        2,
        "@import { $missing } from 'missing'; .a { width: $missing; }",
    )
    .unwrap();
    let s = host.snapshot();
    assert_eq!(s.diagnostics().len(), 1, "{:?}", s.diagnostics());
    assert_eq!(s.diagnostics()[0].code, "binding.unresolved-import");
}
