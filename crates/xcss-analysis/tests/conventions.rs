use xcss_analysis::{AnalysisHost, NamingConvention, NamingConventions};
use xcss_source::{FileId, Severity};

fn naming_errors(host: &mut AnalysisHost) -> Vec<String> {
    host.snapshot()
        .diagnostics()
        .iter()
        .filter(|d| d.code == "binding.naming-convention")
        .map(|d| {
            assert_eq!(d.severity, Severity::Error);
            d.message.to_string()
        })
        .collect()
}

#[test]
fn conventions_are_independent_and_reconfigure_existing_sources() {
    let mut host = AnalysisHost::new();
    host.set_file(FileId("a.xcss".into()), 1,
        "$header-height = 2px; .ButtonRoot { $nested-value = 1px; $:is-selected {} $:load-phase--InProgress {} } @variants button-kind: .ButtonRoot;")
        .unwrap();
    assert_eq!(naming_errors(&mut host).len(), 5);
    let conventions = NamingConventions {
        constants: NamingConvention::KebabCase,
        states: NamingConvention::KebabCase,
        variant_groups: NamingConvention::KebabCase,
        ..Default::default()
    };
    host.set_naming_conventions(conventions);
    assert!(naming_errors(&mut host).is_empty());
    let old = host.snapshot();
    host.set_naming_conventions(NamingConventions {
        classes: NamingConvention::KebabCase,
        ..conventions
    });
    assert_eq!(naming_errors(&mut host).len(), 1); // the local class declaration
    assert_eq!(old.naming_conventions(), conventions);
    host.set_naming_conventions(Default::default());
    assert_eq!(naming_errors(&mut host).len(), 5);
}

#[test]
fn decoded_local_names_and_unused_callable_bodies_are_checked() {
    let mut host = AnalysisHost::new();
    host.set_file(
        FileId("a.xcss".into()),
        1,
        r#"
        $headerHeight = 1px; $HeaderHeight = 2px;
        .ButtonRoot .buttonLabel .\42 uttonIcon { $:isSelected {} $:LoadPhase--in-progress {} }
        :global(.third-party) { color: red; }
        @injection unused { .bad-name { color: red; } }
        @variants ButtonKind: .ButtonRoot;
        @variants buttonKind: .buttonLabel;
        @variants ExternalKind from './types.ts' as local-kind;
    "#,
    )
    .unwrap();
    host.set_file(
        FileId("reset.global.xcss".into()),
        1,
        ".third-party { color: red; }",
    )
    .unwrap();
    let errors = naming_errors(&mut host);
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(errors.iter().any(|e| e.contains("bad-name")));
    assert!(errors.iter().any(|e| e.contains("local-kind")));
}

#[test]
fn kebab_constants_keep_camel_case_export_keys() {
    let mut host = AnalysisHost::new();
    host.set_naming_conventions(NamingConventions {
        constants: NamingConvention::KebabCase,
        ..Default::default()
    });
    let file = FileId("a.xcss".into());
    host.set_file(file.clone(), 1, "@export $header-height = 2px;")
        .unwrap();
    assert!(host.snapshot().diagnostics().is_empty());
    assert!(
        host.snapshot()
            .module_interface(&file)
            .unwrap()
            .constants
            .contains_key("headerHeight")
    );
}
