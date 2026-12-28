// Codes are assigned once. Append new codes within each family without renumbering.
const ENTRIES: &[(&str, &str, &str)] = &[
    ("XC-001", "XC-001", "Unknown XCSS class"),
    ("XC-002", "XC-002", "Unknown XCSS variant group"),
    ("XC-003", "XC-003", "Invalid XCSS variant value"),
    ("XC-004", "XC-004", "Unresolved XCSS module"),
    ("XC-006", "XC-006", "Unknown variable export"),
    ("XC-007", "XC-007", "Unknown xVars key"),
    ("XC-008", "XC-008", "Invalid xVars value"),
    ("XC-009", "XC-009", "Invalid xClass value"),
    ("XC-010", "XC-010", "Circular style passing"),
    ("XC-011", "XC-011", "Multiple XCSS connections"),
    ("XC-012", "XC-012", "Missing XCSS connection"),
    ("XC-013", "XC-013", "Invalid xState map"),
    ("XC-014", "XC-014", "Invalid xState value"),
    ("XC-015", "XC-015", "Conflicting custom states"),
    ("XC-016", "XC-016", "Unknown custom state"),
    ("XC-017", "XC-017", "Invalid xVariant value"),
    ("XC-018", "XC-018", "Variants from a non-connected module"),
    ("XC-019", "XC-019", "Unknown constant export"),
    ("XC-020", "XC-020", "Readonly constant export"),
    ("XC-506", "XC-506", "Undeclared variable"),
    ("XC-507", "XC-507", "Non-global root variable"),
    ("XC-508", "XC-508", "Unknown variable type"),
    ("XC-509", "XC-509", "Conflicting variable types"),
    ("XC-510", "XC-510", "Invalid inferred variable value"),
    ("XC-514", "XC-514", "Shared XCSS module"),
    ("XC-515", "XC-515", "Unresolved variant source"),
    ("XC-516", "XC-516", "Missing variant export"),
    ("XC-517", "XC-517", "Unsupported variant type"),
    ("XC-518", "XC-518", "Missing variant class"),
    ("XC-520", "XC-520", "Unused constant export"),
    ("binding.ambiguous-constant", "XC-218", "Ambiguous constant"),
    ("binding.ambiguous-function", "XC-216", "Ambiguous function"),
    (
        "binding.ambiguous-injection",
        "XC-200",
        "Ambiguous injection",
    ),
    ("binding.callable-kind", "XC-214", "Invalid callable kind"),
    (
        "binding.constant-export-conflict",
        "XC-219",
        "Conflicting constant export",
    ),
    (
        "binding.constant-position",
        "XC-204",
        "Invalid constant reference position",
    ),
    (
        "binding.constant-redeclaration",
        "XC-205",
        "Constant redeclaration",
    ),
    ("binding.content-scope", "XC-206", "Invalid content scope"),
    ("binding.duplicate", "XC-207", "Duplicate declaration"),
    (
        "binding.export-placement",
        "XC-220",
        "Invalid constant export placement",
    ),
    (
        "binding.function-cycle",
        "XC-215",
        "Cyclic value expression",
    ),
    ("binding.import-conflict", "XC-208", "Conflicting import"),
    ("binding.injection-cycle", "XC-209", "Injection cycle"),
    ("binding.missing-export", "XC-210", "Missing export"),
    (
        "binding.naming-convention",
        "XC-221",
        "Invalid naming convention",
    ),
    (
        "binding.parameter-scope",
        "XC-211",
        "Invalid parameter scope",
    ),
    ("binding.unknown-function", "XC-217", "Unknown function"),
    ("binding.unknown-injection", "XC-212", "Unknown injection"),
    (
        "binding.unresolved-import",
        "XC-213",
        "Unresolved stylesheet import",
    ),
    ("syntax.css", "XC-100", "Invalid CSS syntax"),
    (
        "syntax.depth",
        "XC-101",
        "Stylesheet nesting limit exceeded",
    ),
    (
        "syntax.function-placement",
        "XC-123",
        "Invalid function placement",
    ),
    (
        "syntax.injection-placement",
        "XC-102",
        "Invalid injection placement",
    ),
    (
        "syntax.interpolation",
        "XC-103",
        "Unsupported interpolation",
    ),
    (
        "syntax.invalid-construct",
        "XC-104",
        "Invalid XCSS construct",
    ),
    (
        "syntax.invalid-statement",
        "XC-105",
        "Invalid XCSS statement",
    ),
    ("syntax.missing-token", "XC-106", "Missing token"),
    (
        "syntax.parameter",
        "XC-107",
        "Invalid parameter declaration",
    ),
    (
        "syntax.removed-provided",
        "XC-124",
        "Removed @provided syntax",
    ),
    ("syntax.sass", "XC-108", "Unsupported Sass syntax"),
    ("syntax.unclosed-comment", "XC-109", "Unclosed comment"),
    ("syntax.unclosed-string", "XC-110", "Unclosed string"),
    (
        "syntax.unexpected-close",
        "XC-111",
        "Unexpected closing token",
    ),
    ("syntax.unlayered", "XC-125", "Invalid unlayered block"),
    (
        "syntax.unsupported-composes",
        "XC-122",
        "Unsupported composes declaration",
    ),
    ("syntax.util-content", "XC-112", "Invalid utility content"),
    (
        "syntax.util-local-class",
        "XC-113",
        "Local class in utility",
    ),
    ("syntax.util-modifier", "XC-114", "Invalid utility modifier"),
    ("syntax.util-order", "XC-115", "Invalid utility order"),
    (
        "syntax.util-placement",
        "XC-116",
        "Invalid utility placement",
    ),
    ("syntax.util-selector", "XC-117", "Invalid utility selector"),
    ("syntax.variable", "XC-118", "Invalid variable declaration"),
    (
        "syntax.variable-negation",
        "XC-126",
        "Invalid CSS variable negation",
    ),
    (
        "syntax.vars-placement",
        "XC-119",
        "Invalid variable block placement",
    ),
    (
        "type.ambiguous-arithmetic",
        "XC-300",
        "Ambiguous arithmetic",
    ),
    (
        "type.ambiguous-transition",
        "XC-301",
        "Ambiguous transition",
    ),
    ("type.argument-count", "XC-302", "Wrong number of arguments"),
    ("type.argument-mismatch", "XC-303", "Argument type mismatch"),
    ("type.arithmetic", "XC-304", "Invalid arithmetic"),
    ("type.cannot-infer", "XC-305", "Cannot infer type"),
    ("type.mismatch", "XC-306", "Type mismatch"),
    ("type.parameter-order", "XC-307", "Invalid parameter order"),
    (
        "type.property-initial",
        "XC-308",
        "Invalid property initial value",
    ),
    ("type.return-mismatch", "XC-313", "Return type mismatch"),
    (
        "type.transition-group",
        "XC-309",
        "Invalid transition group",
    ),
    ("type.unexpected-content", "XC-310", "Unexpected content"),
    ("type.unknown-type", "XC-311", "Unknown type"),
    (
        "variants.duplicate-group",
        "XC-400",
        "Duplicate variant group",
    ),
    (
        "variants.duplicate-member",
        "XC-401",
        "Duplicate variant member",
    ),
    (
        "variants.placement",
        "XC-402",
        "Invalid variant group placement",
    ),
    ("variants.unknown-class", "XC-403", "Unknown variant class"),
    (
        "vars.duplicate-export",
        "XC-404",
        "Duplicate variable export",
    ),
];

pub(super) fn metadata(code: &'static str) -> (&'static str, &'static str, Option<&'static str>) {
    let Ok(index) = ENTRIES.binary_search_by_key(&code, |&(key, _, _)| key) else {
        return (code, "XCSS diagnostic", None);
    };
    let (key, code, label) = ENTRIES[index];
    (code, label, (key != code).then_some(key))
}

#[cfg(test)]
mod tests {
    use super::ENTRIES;
    use std::collections::BTreeSet;

    #[test]
    fn entries_are_sorted_and_codes_are_unique() {
        assert!(ENTRIES.windows(2).all(|pair| pair[0].0 < pair[1].0));
        let codes: BTreeSet<_> = ENTRIES.iter().map(|&(_, code, _)| code).collect();
        assert_eq!(codes.len(), ENTRIES.len());
        assert!(!codes.contains("XC-005"));
    }
}
