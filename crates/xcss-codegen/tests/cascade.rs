use std::sync::Arc;
use xcss_analysis::AnalysisHost;
use xcss_codegen::{GenerateOptions, generate, merge_utilities};
use xcss_source::FileId;
use xcss_syntax::{NodeKind, parse};

fn host(files: &[(&str, &str)]) -> AnalysisHost {
    let mut host = AnalysisHost::new();
    for (name, source) in files {
        host.set_file(FileId((*name).into()), 1, *source).unwrap();
    }
    host
}
fn declarations(css: &str) -> Vec<(String, Vec<String>)> {
    let p = parse(Arc::new(xcss_source::SourceFile::new(
        FileId("output.css".into()),
        0,
        css,
    )));
    fn visit(
        p: &xcss_syntax::ParseResult,
        n: &xcss_syntax::Node,
        layers: &[String],
        out: &mut Vec<(String, Vec<String>)>,
    ) {
        let mut layers = layers.to_vec();
        let h = p.slice(n.header).trim();
        if n.kind == NodeKind::AtRule && n.block.is_some() && h.starts_with("@layer ") {
            layers.push(h.into());
        }
        if n.kind == NodeKind::Declaration {
            out.push((h.into(), layers.clone()));
        }
        for child in &n.children {
            visit(p, child, &layers, out);
        }
    }
    let mut out = Vec::new();
    visit(&p, &p.tree, &[], &mut out);
    out
}
#[test]
fn module_level_prelude_nested_opt_out_and_maps() {
    let mut h = host(&[(
        "a.xcss",
        ".a { color: red; @media (width > 1px) { width: 1px; @unlayered { width: 2px; > .b { opacity: .5; } } width: 3px; } color: blue; } @unlayered { @supports (display: grid) { .c { display: grid; } } }",
    )]);
    let mut options = GenerateOptions::default();
    options.cascade_levels.insert(FileId("a.xcss".into()), 2);
    for minify in [false, true] {
        options.minify = minify;
        let p = generate(&h.snapshot(), &FileId("a.xcss".into()), &options).unwrap();
        let css = &p.modules[0].css;
        assert!(
            css.starts_with(if minify {
                "@layer layer-0,layer-1,layer-2;"
            } else {
                "@layer layer-0, layer-1, layer-2;"
            }),
            "{css}"
        );
        assert!(!css.contains("@unlayered"), "{css}");
        assert!(!css.contains('&'), "{css}");
        for (declaration, layers) in declarations(css) {
            let unlayered = declaration.starts_with("width: 2px")
                || declaration.starts_with("width:2px")
                || declaration.starts_with("opacity:")
                || declaration.starts_with("display:");
            assert_eq!(
                layers.is_empty(),
                unlayered,
                "{declaration}: {layers:?}\n{css}"
            );
        }
        assert!(css.contains("@media"));
        assert!(css.contains("@supports"));
        let map: serde_json::Value = serde_json::from_str(&p.modules[0].source_map).unwrap();
        assert!(
            map["sources"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s == "a.xcss")
        );
    }
}
#[test]
fn utility_identity_includes_layer_and_opt_out_context() {
    let mut h = host(&[
        ("util.xcss", "@util paint { color: red; }"),
        (
            "a.xcss",
            "@import { paint } from './util.xcss'; .a { @:paint; } @unlayered { .b { @:paint; } }",
        ),
        (
            "b.xcss",
            "@import { paint } from './util.xcss'; .a { @:paint; }",
        ),
    ]);

    for f in ["a.xcss", "b.xcss"] {
        h.set_resolution(
            FileId(f.into()),
            "./util.xcss",
            Some(FileId("util.xcss".into())),
        );
    }
    let mut options = GenerateOptions::default();
    options.cascade_levels.insert(FileId("b.xcss".into()), 1);
    let a = generate(&h.snapshot(), &FileId("a.xcss".into()), &options).unwrap();
    let b = generate(&h.snapshot(), &FileId("b.xcss".into()), &options).unwrap();
    assert_ne!(
        a.modules[0].classes["a"].split_whitespace().last(),
        b.modules[0].classes["a"].split_whitespace().last()
    );
    let shared = merge_utilities(vec![a.utilities.unwrap(), b.utilities.unwrap()])
        .unwrap()
        .unwrap();
    let declarations = declarations(&shared.css);
    assert_eq!(declarations.len(), 3, "{}", shared.css);
    assert!(declarations.iter().any(|(_, l)| l.is_empty()));
    for level in [0, 1] {
        assert!(
            declarations
                .iter()
                .any(|(_, l)| l.first() == Some(&format!("@layer layer-{level}"))),
            "{}\n{declarations:?}",
            shared.css
        );
    }
}
#[test]
fn invalid_opt_out_blocks_are_diagnostics() {
    for source in [
        "@unlayered;",
        "@unlayered foo { .a {} }",
        "@unlayered { color: red; }",
        "@unlayered { @font-face { font-family: x; } }",
        "@unlayered { @keyframes x { from { opacity: 0; } } }",
        "@unlayered { @raw { .a {} } }",
    ] {
        let mut h = host(&[("a.xcss", source)]);
        let errors = generate(
            &h.snapshot(),
            &FileId("a.xcss".into()),
            &GenerateOptions::default(),
        )
        .unwrap_err();
        assert!(
            errors.iter().any(|d| d.code == "syntax.unlayered"),
            "{source}: {errors:?}"
        );
    }
}
#[test]
fn expanded_opt_out_contents_are_validated() {
    let mut h = host(&[(
        "a.xcss",
        "@injection bad { @font-face { font-family: x; } } @unlayered { .a { @:bad; } }",
    )]);
    let errors = generate(
        &h.snapshot(),
        &FileId("a.xcss".into()),
        &GenerateOptions::default(),
    )
    .unwrap_err();
    assert!(
        errors.iter().any(|d| d.code == "generate.unlayered-rule"),
        "{errors:?}"
    );
}

#[test]
fn comments_user_layers_and_utility_opt_outs_are_extracted() {
    let mut h = host(&[(
        "a.xcss",
        "@util paint { color: red; @unlayered/* opt out */ { color: blue; } } .a { @layer custom { @unlayered /* lift */ { width: 1px; } } @:paint; }",
    )]);
    let result = generate(
        &h.snapshot(),
        &FileId("a.xcss".into()),
        &GenerateOptions::default(),
    )
    .unwrap();
    assert!(!result.modules[0].css.contains("@unlayered"));
    let local = declarations(&result.modules[0].css);
    assert!(
        local
            .iter()
            .any(|(d, layers)| d.starts_with("width:") && layers.is_empty()),
        "{local:?}"
    );
    let utility = declarations(&result.utilities.unwrap().css);
    assert!(
        utility
            .iter()
            .any(|(d, layers)| d == "color: #00f" && layers.is_empty()),
        "{utility:?}"
    );
    assert!(
        utility
            .iter()
            .any(|(d, layers)| d == "color: red" && !layers.is_empty()),
        "{utility:?}"
    );
}

#[test]
fn css_conditional_names_remain_case_insensitive() {
    let mut h = host(&[(
        "a.xcss",
        ".a { @MEDIA (width > 1px) { color: red; @unlayered { color: blue; } } } @unlayered { @SUPPORTS (display: grid) { .a { display: grid; } } }",
    )]);
    let result = generate(
        &h.snapshot(),
        &FileId("a.xcss".into()),
        &GenerateOptions::default(),
    )
    .unwrap();
    let css = &result.modules[0].css;
    for (declaration, layers) in declarations(css) {
        assert_eq!(layers.is_empty(), declaration != "color: red", "{css}");
    }
}
