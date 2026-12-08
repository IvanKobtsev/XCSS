# Language service

## Naming conventions (API v10)

`LanguageService.setNamingConventions({ constants, classes, states, variantGroups })`
replaces the conventions, defaulting omitted fields to `"camelCase"` (which also
allows PascalCase). Each field also accepts `"kebab-case"`. Rust hosts use
`set_naming_conventions(NamingConventions)`. Changes refresh diagnostics, state
completion and navigation without source edits. CLI and compiler hosts read these
settings from root `xcss.config.json`. XC-221 reports naming mismatches as errors.
See [naming conventions](language.md#naming-conventions) for the full rules.

## Constants across modules and TypeScript

Callable and constant completion follows local bindings, explicit imports, then
unique global-file definitions. Namespace constants use `theme.$gap` in XCSS.
Only `@export` constants appear in TypeScript's `xConstants`; their camel-cased
keys support completion, hover, definitions, and references without a default
module connection.

`renameConstant(uri, position, newName)` returns edits across XCSS and the configured
TS project. It updates authored `$` names and camel-cased TypeScript keys, preserving
local destructuring bindings. Invalid names or conflicting keys return `null`.
Rust callers use `ServiceSnapshot::rename_constant`. Hosts apply the returned
edits together; this query does not change sources.

XC-520 appears in document diagnostics for marked constants without TS/TSX value
usage. Project analysis must be enabled and successful. Imports and type queries
do not count; dynamic dictionary usage counts conservatively. Source-line
suppression follows the existing `// @xcss-ignore xc-520` convention. XC-019 reports
unknown `xConstants` keys and XC-020 reports writes to readonly properties.

## Combined checker warnings (API v9)

`LanguageService.warnings(uri)` (Rust `ServiceSnapshot::warnings(file)`) returns
class, unused variable/constant/parameter and unknown at-rule warnings in source
order. Each warning has
`code`, `category`, `message`, and its original zero-based UTF-16 `range`.
Editor hosts should replace calls to `classWarnings` with `warnings` and display
the results with warning severity. `classWarnings` remains available with its
existing class-only behavior. CSS property/value warnings still come from
`validateCss(cssDeclarations(uri))` and can be combined with these results.

XC-505 (`unknown-at-rule`) identifies unrecognized CSS or XCSS at-rule names,
covering only the at-sign and name. CSS names are case-insensitive and support
identifier escapes; XCSS directives retain their existing case-sensitive syntax.
Known CSS names include draft and nested rules, explicit vendor rules, and legacy
document rules. Other vendor-prefixed names also warn. Name recognition does not
validate placement, grammar, or browser support. Raw contents remain opaque.

The combined query applies the same code/start-line suppression as class
warnings. CLI checking uses this query; compilation and Vite are unchanged.

XC-511 (`unused-variable`) covers the name of each `@vars` or vanilla custom
property declaration with no reads in the declaring module. It is enabled
without TypeScript configuration; TypeScript consumers and `xVars` assignments
do not count as reads. All `*.global.xcss` files are exempt. Any parsed read in
the module counts, including in initializers and uncalled functions/injections;
comments, strings and `@raw` contents remain opaque. The message is
`Variable '--name' is unused in this module.`, preserving source spelling.

XC-512 (`unused-constant`) and XC-513 (`unused-parameter`) identify unread XCSS
constants and parameters on functions, injections and utilities. They use bound
references, including defaults and uncalled callable bodies, and apply in global
files too. Messages are `Constant '$name' is unused in this module.` and
`Parameter '$name' is unused in this callable.` with source spelling and name-only
ranges. They follow the same suppression and advisory behavior as XC-511.

## Checker suppression and warning codes

[`// @xcss-ignore`](language.md#diagnostic-suppression) filters `.xcss` checker
diagnostics by public XC code and primary start line. Both `diagnostics` and
`plain_diagnostics` apply it; underlying analysis and compiler diagnostics remain
unchanged. Combined and class warning queries also filter suppressed warnings.

Class warnings now include `code` (`XC-503` for empty classes and `XC-504` for
unused classes), alongside their existing category, message, and range. CSS
warnings from `validateCss` include `code` as well; see the language reference
for the full warning-code table. Warnings retain their advisory severity.

`cssDeclarations(uri)` additionally returns `suppressions`, an array of
`{ line, codes }` objects with zero-based target lines and uppercase XC codes.
Rust exposes the same data as `Suppression { line, codes }`. This metadata comes
from parsed comment tokens, excluding strings, URLs, and raw content. The native
CLI warning JSON carries the same array. The shared JavaScript `validateCss`
helper uses it to filter warnings after calculating their source ranges; missing
metadata is treated as an empty array for older callers. Hosts validating CSS
independently must apply this metadata to each warning's primary start line and
code. Suppression does not remove declarations or change validation inputs.

## Structured diagnostic messages (API v8)

Breaking: `document(uri).diagnostics` replaces `message` with ordered
`messageParts`. There is no compatibility message string. CrossBreeze and other
editor hosts must render the parts themselves, choosing their own code styling,
type notation, quoting, and escaping. XCSS still supplies the wording and part
order from the same message definition used by CLI and compiler text output.

| Part | Fields | Meaning |
| --- | --- | --- |
| `text` | `text` | Prose, spacing, and sentence punctuation. |
| `type` | `valueType` | Recursive `{ kind: 'unknown' }`, `{ kind: 'named', name }`, or `{ kind: 'union', members }`, in analyzer order. |
| `code` | `text` | Raw symbol spelling, directive, operator, path, or source snippet, without presentation quotes or markup. |
| `number` | `value` | An argument count. |

Only the fields applicable to a part are present. Type names, sigils, and source
spelling are preserved. Code, label, legacy code, severity, location, and related
locations retain their meanings. Labels are metadata: render `messageParts` as
the sentence rather than automatically prepending the label.

For example, XC-303 contains text `Argument of type `, the passed type, text
` is not assignable to parameter of type `, and the parameter type. XC-302 reads
`Expected 1-2 arguments, but got 0`, or `Expected 1 arguments, but got 0` when
the bounds match. Counts are number parts; the optional hyphen is text. The CLI
omits the label prefix for these two codes and preserves its other output layouts.

A minimal plain renderer can use the hover example's `formatType`:

```js
function formatDiagnostic(diagnostic) {
  return diagnostic.messageParts.map(part => {
    switch (part.kind) {
      case 'text': return part.text
      case 'code': return part.text // A rich UI can style and quote this separately.
      case 'type': return formatType(part.valueType)
      case 'number': return String(part.value)
    }
  }).join('')
}
```

Rust `ServiceSnapshot::diagnostics` returns `EditorDiagnostic` with `code`,
`severity`, `message_parts`, `label`, `legacy_code`, `location`, and `related`.
`DiagnosticPart` is an enum (`Text`, `Type`, `Code`, `Number`), and
`DiagnosticType` is recursive (`Unknown`, `Named`, `Union`). The previous nested
`diagnostic` field is removed. Text-based Rust hosts can use `plain_diagnostics`,
whose `PlainDiagnostic::diagnostic.message` is a `DiagnosticMessage` implementing
`Display`; call `to_string()` when an owned string is needed. Its CLI quoting
metadata never crosses the editor interface.

The internal `xcss_source::Diagnostic::message` is now `DiagnosticMessage`, not
`String`. Native compiler diagnostics and formatter results still return their
existing strings, rendered from that model. Separate editor warning APIs retain
their existing contracts. This change does not alter diagnostic locations,
validation rules, snapshot semantics, or CSS generation.

## Structured hover data (API v7)

Breaking change: `hover(uri, position)` returns semantic data instead of `text`.
Consumers of API v6, including CrossBreeze's Rust renderer, must replace access
to `hover.text` with their own formatting when adopting API v7. There is no
compatibility text field. API v8 also structures diagnostic messages, as above.

The result is `null` (Rust `None`) when no supported symbol resolves. Otherwise:

| Field | Meaning |
| --- | --- |
| `range` | Hovered occurrence's original zero-based UTF-16 range in the queried file; qualified references include the namespace prefix. |
| `kind` | `namespace`, `keyframe`, `variable`, `injection`, `function`, `util`, `parameter`, `constant`, or `class`. |
| `name` | Analyzer spelling, retaining sigils such as `$` and `--`. |
| `declaration` | Resolved declaration's location (`uri` and UTF-16 `range`), possibly in another file. |
| `valueType` | Structured analyzed type; for a function, its return type. |
| `signature` | For callables, ordered `parameters` and boolean `acceptsContent`; present even with zero parameters. |
| `variable` | For registered variables, boolean `inherits` and optional `initialValue`. |
| `constantValue` | For constants, the trimmed initializer source, without evaluation. |

A type is `{ kind: 'unknown' }`, `{ kind: 'named', name }`, or
`{ kind: 'union', members }`, with recursively structured members in analyzer
order. Unknown types are explicit, not missing. Each parameter has `name`,
`valueType`, and optional `defaultValue`. Defaults and initial values are XCSS
source strings without presentation labels. Inapplicable optional fields are
absent in Node results and `None` in Rust.

Rust exposes owned `Hover`, `HoverSymbolKind`, `HoverType`, `HoverSignature`,
`HoverParameter`, and `HoverVariable` types. Rust kinds and types are enums;
fields use snake_case and declaration locations use `file` instead of `uri`.
Internal analyzer symbol IDs do not cross the interface.

Hosts control all presentation. For example, a Node consumer can build a plain
signature from the data, then choose its own markup and escaping:

```js
function formatType(type) {
  switch (type.kind) {
    case 'unknown': return 'unknown'
    case 'named': return type.name
    case 'union': return type.members.map(formatType).join(' | ')
  }
}

function formatHover(hover) {
  if (!hover) return null
  if (hover.signature) {
    const parameters = hover.signature.parameters.map(parameter =>
      `${parameter.name}: ${formatType(parameter.valueType)}` +
      (parameter.defaultValue === undefined ? '' : ` = ${parameter.defaultValue}`))
    const content = hover.signature.acceptsContent ? ' { @content }' : ''
    const result = hover.kind === 'function' ? `: ${formatType(hover.valueType)}` : ''
    return `@${hover.kind} ${hover.name}(${parameters.join(', ')})${content}${result}`
  }
  return `${hover.name}: ${formatType(hover.valueType)}`
}
```

The hover target coverage and snapshot semantics are unchanged. This API does
not compile CSS, evaluate initializers, or add TypeScript hover targets.

## TypeScript editor integration (API v6)

The editor resolves default and named type XCSS imports through the TypeScript project.
`definitionDetails(uri, position)` returns the original UTF-16 `origin`
range and all `targets`. `definition` continues to return just the targets.
Class accesses return every source selector that contributes to the export.
`xVars` keys resolve to their declarations or first reference in the connected
module. Default imports navigate to the module, and `Variants` imports navigate
to variant directives.

`document(uri)` also returns TypeScript tokens for XCSS imports, class members,
and variable members. Their kinds are `xcssImport`,
`xcssClassMember`, and `xcssProvidedVariable`. Pass `false` as the optional
second argument when requesting diagnostics without tokens.

## Classes and variants (API v5)

`definition(uri, position)` and `references(uri, position, includeDeclaration)`
cover exported classes, variant groups, and variant members in stylesheets and
configured TypeScript projects. A class is keyed by stylesheet and name. A
variant member is also keyed by its group. A contextual TypeScript string
navigates to the member in its `@variants` list, and a member in the list
navigates to the class selector. Contextual values shared by multiple groups
can have multiple definitions.

`completion(uri, position)` returns `{ label, kind, range, newText }` entries
for supported stylesheet and TypeScript contexts. Apply each edit to its
original UTF-16 range. The kinds are `class`, `variantGroup`, `variantMember`,
`function`, `util`, `injection`, `variable`, `constant`, and `parameter`.
Dot access offers valid TypeScript identifiers, and bracket access also offers
names that need quoting.

### Constant and parameter completion (additive, API v9)

In stylesheets, typing `$` or a partial `$name` in a supported value expression
offers all visible constants and callable parameters. Items have kind `constant`
or `parameter`, and labels retain the `$` sigil. Names are deduplicated and sorted;
the typed prefix and inferred types do not filter candidates. The edit replaces
the whole reference, including the sigil and any suffix after the cursor, with
`$` followed by the CSS-escaped identifier. Lone `$` and unfinished expressions
are supported, with original zero-based UTF-16 ranges.

Candidates follow lexical binding: constants are visible after their initializer,
through enclosing scopes, and only in their own file (including global files).
Callable bodies can use their parameters and definition-site constants; supplied
content uses caller scope. A parameter default offers only earlier parameters
and visible enclosing constants, excluding itself and later parameters. No new
constant import/export behavior is introduced.

Contexts include declaration values, initializers, defaults, call arguments,
function bodies, and supported at-rule conditions. Empty value positions and
empty call arguments require an explicit `$` before suggestions appear.
Declaration names, parameter declarations, annotations, selectors, property
names, import paths, comments, strings, raw content, and URLs are excluded.
CrossBreeze and other hosts must request completion on `$` and handle both new
kinds; the API shape and version remain unchanged. This does not add call
signature help, argument-value suggestions, or TypeScript exports.

### Variable completion (additive, API v9)

Stylesheet completion offers `variable` items after `--` in supported value
expressions and in the first argument of `var()`, including empty and unfinished
calls. Candidates include the current module's `@vars` declarations, ordinary
custom-property declarations, existing undeclared references (including externally
injected variables), and recognized `:root` globals from supplied `*.global.xcss`
files. A partial reference occurring only at the completion site is excluded.
Names are deduplicated and sorted; neither the typed prefix nor inferred types
filter the list, leaving matching and ranking to the host.

Labels use authored names such as `--border-color`, without generated suffixes.
`newText` contains a CSS-escaped variable name, without a `var()` wrapper. The edit
replaces the whole name or inserts at an empty `var()` argument, preserving
surrounding punctuation and fallbacks. Empty general value positions, declaration
names, selectors, comments, strings, raw content, URLs, and type annotations do
not offer variables. A fallback expression requires its own `--` trigger.

Configured TypeScript projects also complete `xVars` object keys using the
file’s single default-imported module. Labels use aliases such as `borderColor`,
with quotes inserted for keys that are not identifiers. Project-wide globals
remain excluded. Variable
navigation and tokens retain their existing behavior.

Hosts must request completion at these contexts and handle the new `variable`
kind. The request and result shapes and API version are unchanged. Updates use
the existing revisioned inputs; the service does not discover files itself.

Hosts with multiple TypeScript configurations can call `symbolsAt(uri, position)`
to get the export keys and pass them to `referencesForSymbols(keys, includeDeclaration)`
in each relevant project. Remap each key's `module` from the source snapshot's
file identity to the receiving snapshot's file identity. Each key contains
`module`, `kind`, `name`, and `group` for variant members.

## TypeScript projects (API v4)

Call `setTypescriptProject("tsconfig.json")` to enable XCSS-specific TS checking.
Supply TS/TSX sources, tsconfig files (including extended configs), package.json
files and dependency sources/declarations with `setTypescriptFile(path, revision,
source)`. Call `removeTypescriptFile(path, revision)` for deletion. Revisions must
increase, including across deletion and recreation. Pass `null` to
`setTypescriptProject` to disable checking. Config and dependency updates use the
same revisioned source API.

When enabled, use consistent project-relative forward-slash paths for both XCSS
and TS inputs. TS module resolution follows the supplied tsconfig, including
paths aliases. Host inputs must include all required dependencies; the engine
never reads the filesystem. Existing `setResolution` continues to resolve XCSS
injection imports.

`document(path)` and `xcss check` report XCSS diagnostics at their original source
locations. TypeScript diagnostics for other imports and type errors are omitted.

| Code | Error |
| --- | --- |
| `XC-001` | Unknown class on an XCSS styles export |
| `XC-002` | Invalid group argument to an XCSS `Variants` type |
| `XC-003` | Invalid value for an XCSS variant group |
| `XC-004` | Unresolved XCSS module import |

An unusable TypeScript project produces a standalone warning with the setup
error. Hosts can read it with `typescriptProjectWarning()`, which returns
`null` when TypeScript checking is disabled or setup succeeds. The CLI prints
it once and a warning alone does not fail the command. Run `xcss check` without
`--project` to check stylesheets alone.

Literal bracket access is checked even when the project disables
`noImplicitAny`. Normal TypeScript escape hatches remain available.
The service caches checking within an immutable project snapshot. Changes to
either language or project configuration invalidate it; retained snapshots keep
their previous diagnostics. TS checking currently rebuilds the checker after an
edit rather than reusing tsrs programs incrementally.

`xcss-language-service` provides editor queries without generation, filesystem
access, or a protocol dependency. Hosts provide normalized file identities, text,
monotonically increasing revisions, and explicit import resolutions.

`LanguageService::snapshot()` retains an immutable project view. Queries return
owned diagnostics, definitions, references, hover data, and semantic tokens. Symbol
IDs never cross this interface. All editor ranges use zero-based UTF-16 positions;
the parser and analyzer continue using original UTF-8 byte ranges.

The published `@cross-css/native` package exposes `LanguageService` with `setFile`,
`removeFile`, `setResolution`, `document`, `definition`, `references`, and `hover`.
`languageServiceCapabilities()` supplies the API version and the ordered token legend.
`document()` returns a project revision, structured diagnostics, and absolute
token positions. Adapters encode tokens for their protocol and format structured
hover data for their UI.

Diagnostics include a stable numeric `code`, a readable `label`, and the
ordered `messageParts`. Stylesheet codes use `XC-1xx` for syntax, `XC-2xx` for
binding, `XC-3xx` for types, and `XC-4xx` for variants. For example, `XC-105`
has the label “Invalid XCSS statement”. Hosts that previously matched
`syntax.invalid-statement` or another stylesheet identifier can use
`legacyCode` during migration. The complete mapping is in the
[diagnostic catalog](../crates/xcss-language-service/src/diagnostic_catalog.rs).

The service reports syntax and language diagnostics. Backend-specific emission
errors still belong to compilation. Lint policy, rename, and code fixes
are separate capabilities. Existing `Compiler` APIs remain available.


## CSS declaration validation inputs (API v2, native 0.3.2)

`LanguageService.cssDeclarations(uri)` returns `{ revision, declarations, suppressions }` from
the same analysis snapshot as other editor queries, without compiling CSS.
Each declaration contains `property`, `propertyRange`, `valueRange`, `context`,
`checkable`, and ordered `parts`. Ranges are zero-based UTF-16 positions in the
original source. Context is stylesheet, rule, injection, keyframes, or at-rule.
Each part contains a `range` and either literal `text` or a resolved `valueType`;
the other field is absent. Literal gaps, whitespace, comments, and CSS function
syntax are retained. Resolved parameters and declared custom-property references
use the existing analyzer's types, never their initializer or call-site argument.
Arithmetic with a known analysis result type is exposed as a single typed part.

Unknown references, native var(), recovery regions, transition groups and other
unsupported transformations make values uncheckable; property names remain
available. Parts on uncheckable declarations are incomplete and must not be
validated. XCSS directives, variable registrations, and direct declarations in
descriptor at-rule bodies are excluded. Conditional blocks nested in rules inherit their declaration context. Rules nested inside at-rules remain
eligible. Consumers may substitute representative CSS values for typed parts;
this is a broad compatibility check, not proof for all values of that type.
Changes to any file or resolution invalidate the snapshot revision.

## Selector analysis and specificity (API v3)

`LanguageService.selectors(uri)` returns `{ revision, selectors }` without
compiling CSS. Each selector-list member has its original UTF-16 `range`,
non-overlapping `parts` (`kind`, `range`), and either `specificity`
(`ids`, `classes`, `types`) or an explanatory `reason` when an exact
score is unavailable. Compare specificity tuples lexicographically, never as
decimal numbers. This is selector specificity, not full cascade priority.

Classification covers classes, IDs, tags, attribute names, pseudo-classes,
pseudo-elements, universal selectors, nesting, combinators, and namespace prefixes.
Attribute strings and numbers keep lexical highlighting. Functional pseudo names
include colon prefixes, while their selector arguments have independent parts.
The existing eight semantic token indices are stable; API v3 appends
`selectorId`, `selectorTag`, `selectorAttribute`, `pseudoClass`,
`pseudoElement`, `selectorUniversal`, `selectorNesting`,
`selectorCombinator`, and `selectorNamespace`. IDs no longer use `variable`.

Specificity follows [MDN](https://developer.mozilla.org/en-US/docs/Web/CSS/Guides/Cascade/Specificity/)
and the linked CSS specifications: zero-weight `:where()`, maximum arguments
for `:is()`, `:not()`, and `:has()`, nth-child selector filters,
shadow DOM selectors, legacy pseudo-elements, and implicit/explicit nesting.
Nested selectors use the same branch expansion as compiled CSS. An exact score
is returned only when every expansion of that source selector has the same tuple;
otherwise the score is unavailable with a reason explaining the varying branches.
Explicit `:is()`, `:not()`, and similar functions still use CSS specificity rules.
XCSS `:local` and `:global` wrappers are transparent. Scoped renaming does
not change specificity. At-rule boundaries add no specificity; an explicit
`:scope` counts as a pseudo-class. Keyframe steps are excluded.

Invalid/recovered selectors, unsupported functional selectors, unresolved parents,
and selectors in injection definitions whose call-site context is unknown have
no exact score. Other valid selector-list members remain queryable. This API does
not expand injection calls or provide lint thresholds or editor hover UI.

## Class usage planning

Custom element states are inferred from effective `xState` maps using the same
module connections and TypeScript project. Rust `ClassUsagePlan.states` exposes
keys, boolean/string kinds, qualified selector labels, and supplying locations.
Diagnostics use XC-013 for invalid maps, XC-014 for unsupported value types,
XC-015 for conflicting states, and XC-016 for unknown selectors; XC-012 also
covers `xState` without a module connection. Native plans return these diagnostics,
and connected stylesheet compilation rejects unknown selectors.

Completion after `$:` offers boolean keys and qualified string labels. Hover
describes the supplying key/value, definition navigation targets supplying
properties, and references connect TS properties with their state selectors.
State atoms use the existing `pseudoClass` semantic token and have attribute
specificity. Queries retain source offsets and invalidate with TS/XCSS revisions.
Without available project inference, stylesheet compilation and selector tooling
continue to work without unknown-state diagnostics.

`xVariant` reports invalid values with XC-017. XC-018 rejects `Variants` from
a non-connected module; XC-012 rejects `Variants` imports without a connection.
Typed variant values in `xClass` report XC-009 and should move to `xVariant`.

`class_usage` (Rust) and `Compiler.planClassUsage(config, sources)` (native) plan
connected-module variant resolution and injected variables from project sources. Sites identify
source ranges and traced class origins; variant-prop sites translate only the
consumed xVariant property. `clearClassUsage()` clears the active plan.

Variable diagnostics use XC-506 (unavailable variable), XC-507 (root declaration
in a non-global file), XC-508 (unknown type), XC-509 (conflicting type constraints),
and XC-510 (injected value violates an inferred contract). These are advisory and
support the existing next-line suppression directives in XCSS. The legacy
`xcssProvidedVariable` token name remains stable for editor adapters.
