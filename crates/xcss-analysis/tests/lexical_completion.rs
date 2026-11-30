use xcss_analysis::{AnalysisHost, SymbolKind};
use xcss_source::{FileId, TextRange};

#[test]
fn lexical_candidates_use_binding_targets_and_restrict_parameter_defaults() {
    for (source, expected) in [
        (
            "$base = 1px; @injection paint($first: length, $current: length = $query, $later: length = 1px) {}",
            vec![
                ("$base", SymbolKind::Constant),
                ("$first", SymbolKind::Parameter),
            ],
        ),
        (
            "$base = 1px; @injection paint($arg: length) { $local = 2px; width: $query; }",
            vec![
                ("$arg", SymbolKind::Parameter),
                ("$base", SymbolKind::Constant),
                ("$local", SymbolKind::Constant),
            ],
        ),
        (
            "$base = 1px; .a { $self = $query; } $later = 2px;",
            vec![("$base", SymbolKind::Constant)],
        ),
    ] {
        let file = FileId("a.xcss".into());
        let mut host = AnalysisHost::new();
        host.set_file(file.clone(), 1, source).unwrap();
        let snapshot = host.snapshot();
        let start = source.find("$query").unwrap();
        let actual: Vec<_> = snapshot
            .visible_lexical_symbols(&file, TextRange::new(start, start + 6))
            .into_iter()
            .map(|(name, id)| {
                let symbol = snapshot.symbol(id).unwrap();
                assert_eq!(name, symbol.name);
                assert_eq!(symbol.location.file, file);
                (name, symbol.kind)
            })
            .collect();
        assert_eq!(
            actual,
            expected
                .into_iter()
                .map(|(name, kind)| (name.to_owned(), kind))
                .collect::<Vec<_>>(),
            "{source}"
        );
    }
}
