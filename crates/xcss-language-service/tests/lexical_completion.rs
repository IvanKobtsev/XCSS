use xcss_language_service::{Completion, LanguageService};
use xcss_source::{FileId, Position, SourceFile};

fn id(name: &str) -> FileId {
    FileId(name.into())
}

fn marked(source: &str) -> (String, Position) {
    let offset = source.find('|').unwrap();
    let source = source.replacen('|', "", 1);
    let position = SourceFile::new(id("main.xcss"), 1, source.clone())
        .byte_to_utf16(offset)
        .unwrap();
    (source, position)
}

fn complete(source: &str) -> Vec<Completion> {
    let (source, position) = marked(source);
    let mut service = LanguageService::new();
    service.set_file(id("main.xcss"), 1, source).unwrap();
    service.snapshot().completion(&id("main.xcss"), position)
}

fn names(source: &str) -> Vec<(String, String)> {
    complete(source)
        .into_iter()
        .map(|item| (item.label, item.kind.into()))
        .collect()
}

#[test]
fn constants_follow_lexical_scope_and_declaration_order() {
    for source in [
        "$outer = 1px; .a { $local = red; color: $|; } $later = blue;",
        "$outer = 1px; .a { $local = red; &:hover { color: $zz|; } }",
        "$outer = 1px; .a { $local = red; @media (width > 1px) { color: $|; } }",
        "$outer = 1px; .sibling { $hidden = 2px; } .a { $local = red; color: $|; }",
    ] {
        assert_eq!(
            names(source),
            [
                ("$local".into(), "constant".into()),
                ("$outer".into(), "constant".into())
            ],
            "{source}"
        );
    }
    for source in [
        "$outer = 1px; $self = $|; $later = red;",
        "$outer = 1px; .a { $self = $|; }",
        "$outer = 1px; .a { $hidden = 1px; } .a { color: $|; }",
        "$outer = 1px; @media (width > 1px) { $hidden = 1px; } .a { color: $|; }",
    ] {
        assert_eq!(
            names(source),
            [("$outer".into(), "constant".into())],
            "{source}"
        );
    }
}

#[test]
fn callable_bodies_defaults_and_supplied_content_use_their_own_scopes() {
    for keyword in ["injection", "util", "function"] {
        let body = if keyword == "function" {
            ": length => $|;"
        } else {
            " { .nested { width: $|; } }"
        };
        let source = format!(
            "$base = 1px; @{keyword} paint($amount: length, $color: color){body} $later = blue;"
        );
        assert_eq!(
            names(&source),
            [
                ("$amount".into(), "parameter".into()),
                ("$base".into(), "constant".into()),
                ("$color".into(), "parameter".into())
            ],
            "{source}"
        );
        let body = if keyword == "function" {
            " => $first;"
        } else {
            " {}"
        };
        for parameters in [
            "$first: length, $current: length = $|, $later: length = 1px",
            "$first: length, $current: length = $zz|, $later: length = 1px",
        ] {
            let source = format!("$base = 1px; @{keyword} paint({parameters}){body} $after = 2px;");
            assert_eq!(
                names(&source),
                [
                    ("$base".into(), "constant".into()),
                    ("$first".into(), "parameter".into())
                ],
                "{source}"
            );
        }
    }
    assert_eq!(
        names("$base = 1px; @injection paint($arg: length) { $inside = 2px; color: $|; }"),
        [
            ("$arg".into(), "parameter".into()),
            ("$base".into(), "constant".into()),
            ("$inside".into(), "constant".into())
        ]
    );
    assert_eq!(
        names(
            "$base = 1px; @injection paint($callee: length) { $hidden = 1px; @content; } .a { $caller = 2px; @:paint(1px) { color: $|; } }"
        ),
        [
            ("$base".into(), "constant".into()),
            ("$caller".into(), "constant".into())
        ]
    );
    assert!(names("@injection paint($arg: length) {} .a { color: $|; }").is_empty());
}

#[test]
fn dollar_references_work_in_supported_values_and_unfinished_expressions() {
    for context in [
        ".a { width: $|; }",
        ".a { width: calc($| + 1px); }",
        ".a { color: rgb($| 0 0); }",
        "$next = $|;",
        "@vars { --gap = $|; }",
        ".a { @:paint($|); }",
        "@function size(): length => @:other($|);",
        "@supports (width: $|) {}",
        "@media (width > $|) {}",
        "@container (width > $|) {}",
        ".a { width: ($| + 1px); }",
        ".a { width: $|",
        ".a { width: calc($|",
        ".a { @:paint($|",
        "@function f(): length => $|",
        ".a { width: $|base; }",
        ".a { width: $| base; }",
    ] {
        assert_eq!(
            names(&format!("$base = 1px; {context}")),
            [("$base".into(), "constant".into())],
            "{context}"
        );
    }
}

#[test]
fn non_reference_contexts_and_empty_values_do_not_offer_dollar_names() {
    for context in [
        ".a { width: |; }",
        ".a { @:paint(|); }",
        "$| = 2px;",
        "$na|me = 2px;",
        "$name: $| = 2px;",
        "@injection paint($|: length) {}",
        "@injection paint($name: $|) {}",
        ".a { $|: red; }",
        ".$| {}",
        "@import lib from '$|';",
        "/* $| */",
        "// $|\n",
        ".a { color: '$|'; }",
        "@raw { color: $|; }",
        ".a { background: url($|); }",
        ".a { background: URL(calc($|)); }",
        "@supports selector(.$|) {}",
        ".a { width: (--gap as $|); }",
        ".a { color: @:si$|ze(); }",
        ".a { transition-property: $|; }",
        ".a { transition: ($|) 1s; }",
    ] {
        assert!(
            names(&format!("$base = 1px; {context}")).is_empty(),
            "{context}"
        );
    }
}

#[test]
fn edits_include_sigil_suffix_escapes_and_original_utf16_ranges() {
    for (reference, original) in [
        ("$pre|fix", "$prefix"),
        ("$|", "$"),
        ("$|prefix", "$prefix"),
        (r"$pr\65 |fix", r"$pr\65 fix"),
    ] {
        let source = format!(
            r"$a\+b = 1px; .a {{ /* 😀 */
  width: calc({reference} + 2px); }}"
        );
        let (text, position) = marked(&source);
        let items = complete(&source);
        let item = &items[0];
        assert_eq!(item.label, "$a+b");
        assert_eq!(item.new_text, r"$a\2b b");
        assert_eq!(item.kind, "constant");
        assert_eq!(item.range.start.line, 1);
        assert!(
            item.range.start.character <= position.character
                && position.character <= item.range.end.character
        );
        let file = SourceFile::new(id("main.xcss"), 1, text.clone());
        let start = file.utf16_to_byte(item.range.start).unwrap();
        let end = file.utf16_to_byte(item.range.end).unwrap();
        assert_eq!(&text[start..end], original);
        assert_eq!(
            format!("{}{}{}", &text[..start], item.new_text, &text[end..]),
            source.replacen(reference, &item.new_text, 1)
        );
    }
    let items = complete("$base = 1px; .a { /* 😀 */ width: $pre|fix; }");
    assert_eq!(items[0].range.start.character, 34);
}

#[test]
fn files_revisions_and_retained_snapshots_are_isolated() {
    let (source, position) = marked("$local = 1px; .a { color: $|; }");
    let mut service = LanguageService::new();
    service
        .set_file(id("main.xcss"), 1, source.clone())
        .unwrap();
    service
        .set_file(id("other.xcss"), 1, "$foreign = red;".into())
        .unwrap();
    service
        .set_file(id("theme.global.xcss"), 1, "$global = blue;".into())
        .unwrap();
    let old = service.snapshot();
    assert_eq!(
        old.completion(&id("main.xcss"), position)[0].label,
        "$local"
    );
    assert_eq!(old.completion(&id("main.xcss"), position).len(), 1);
    service
        .set_file(id("main.xcss"), 2, source.replace("$local", "$fresh"))
        .unwrap();
    assert_eq!(
        service.snapshot().completion(&id("main.xcss"), position)[0].label,
        "$fresh"
    );
    assert_eq!(
        old.completion(&id("main.xcss"), position)[0].label,
        "$local"
    );
    service.remove_file(&id("main.xcss"), 3).unwrap();
    assert!(
        service
            .snapshot()
            .completion(&id("main.xcss"), position)
            .is_empty()
    );
    let (global, position) = marked("$own = 1px; .a { width: $|; }");
    service
        .set_file(id("theme.global.xcss"), 2, global)
        .unwrap();
    assert_eq!(
        service
            .snapshot()
            .completion(&id("theme.global.xcss"), position)[0]
            .label,
        "$own"
    );
}
