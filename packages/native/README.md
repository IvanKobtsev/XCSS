# @cross-css/native

Native Node.js bindings for XCSS parsing, analysis, and scoped CSS generation.
Consumers do not need Rust or Sass installed; platform packages provide binaries.

The language service can also check TypeScript consumers against XCSS classes
and variant groups. Enable it with `setTypescriptProject('tsconfig.json')` and
supply project-relative TS/config/dependency sources with `setTypescriptFile`.
Read diagnostics with `document(path)`. See the
[project input contract](../../docs/language-service.md#typescript-projects-api-v4).
The embedded tsrs checker and TypeScript standard libraries are covered by the
included `TSRS-LICENSE` and `TSRS-NOTICE` files.

```js
import { Compiler, inspect } from '@cross-css/native'
const compiler = new Compiler()
compiler.setFile('button.xcss', 1, '.button { padding: --space * 2; }')
const result = compiler.compile('button.xcss')
if (!result.success) throw new Error(JSON.stringify(result.diagnostics))
const artifact = result.artifacts.find(item => item.moduleId === 'button.xcss')
console.log(artifact.css, artifact.classes, artifact.sourceMap)
```

Use normalized, project-relative module IDs and increasing revisions. File updates
reuse other parse trees. `removeFile(id, revision)` retains the deletion revision
so stale updates cannot resurrect files. Host adapters load files and resolve
imports; the native compiler performs no filesystem access.

`inspect(source).imports` returns injection/composition specifiers. Supply
`setResolution(importer, specifier, targetOrNull)` for each. All project files
should be loaded to support globally unique injection resolution.

`compile(entry, minify?, bundle?)` returns success, artifacts, and diagnostics.
Default artifacts are per-module scoped CSS with class mappings, custom-property
names, original-source maps, native imports, composition stylesheet dependencies,
and source dependencies. Bundling combines only composition dependencies and
rebases their assets to the entry. Injection dependencies contribute definitions
only. Diagnostics carry stable codes, severity, module ID, byte span, related
locations, and one-based UTF-16 line/column positions. Errors return no artifacts.

`index.d.ts` is generated from napi-rs binding metadata during the native build.
# Editor queries

API v9 adds `warnings(uri)` to return combined class and unknown at-rule warnings
in source order. Editor hosts should use it instead of `classWarnings(uri)`,
which remains class-only, and render results with warning severity. Warnings
include `code`, `category`, `message`, and an original UTF-16 `range`. XC-505
(`unknown-at-rule`) covers only the at-sign and name and supports
`// @xcss-ignore xc-505`. CSS property/value warnings still come from `validateCss`.

Checker errors and warnings in `.xcss` files support
[`// @xcss-ignore`](../../docs/language.md#diagnostic-suppression) on the preceding
line. `classWarnings` and `validateCss` warnings now include stable XC codes.
`cssDeclarations` includes suppression metadata, which `validateCss` applies
automatically. Compiler validation is unchanged. See the
[checker contract](../../docs/language-service.md#checker-suppression-and-warning-codes)
for host integration details.

Version 0.3.0 also exports `LanguageService` and `languageServiceCapabilities()`.
The service accepts the same versioned in-memory updates as `Compiler`, with file
URIs supported as identities. `document(uri)` returns diagnostics and semantic
tokens; `definition`, `references`, and `hover` accept zero-based UTF-16 positions.
These APIs do not compile CSS or read files. See the repository's
[language-service contract](https://github.com/IvanKobtsev/XCSS/blob/main/docs/language-service.md).

### Structured diagnostics (API v8)

Breaking: `document(uri).diagnostics` replaces `message` strings with
`messageParts`. Parts distinguish prose (`text`), raw code or symbol spelling
(`code`), recursive types (`type`, with `valueType`), and argument counts
(`number`, with `value`). Hosts such as CrossBreeze choose their own type and code
formatting. Labels remain metadata; render the parts as the diagnostic sentence.
There is no compatibility message field. Native compiler diagnostics and separate
warning APIs retain their string contracts.

XC-303 now includes both passed and parameter types. XC-302 reports an exact
count or a hyphenated range followed by the supplied count. CLI text uses the
same message definitions. See the
[schema and migration example](../../docs/language-service.md#structured-diagnostic-messages-api-v8).

### Structured hovers (API v7)

`hover(uri, position)` returns `null` or a data object with `range`, `kind`,
`name`, `declaration`, and structured `valueType`. Callable `signature` data
contains ordered parameters (names, types, optional source defaults) and
`acceptsContent`. Registered `variable` data contains `inherits` and optional
`initialValue`; constants expose their initializer source as `constantValue`.
Types distinguish `unknown`, `named`, and `union` with ordered members.

Breaking: `text` was removed. Consumers such as CrossBreeze must format these
fields themselves; XCSS provides no hover prose or markup. See the
[schema and formatting example](../../docs/language-service.md#structured-hover-data-api-v7).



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

## CSS value contexts

`LanguageService.cssValues(uri)` returns `{ revision, values }` in original-source
order. Each value has `text`, a UTF-16 `range`, an optional CSS `property`,
validation `parts` and `checkable` status, and function names with their exact
source ranges. Values include declarations, constant and variable initializers,
and parameter defaults. Raw bodies are excluded; strings and URL contents do not
produce function occurrences. Typed representatives describe only XCSS symbols
and arithmetic subexpressions, preserving surrounding CSS for host validation.

The semantic legend appends `cssFunction`, `cssKeyword`, and `cssColor`. Editor
adapters classify CSS values using their CSS grammar and merge those tokens with
the native symbol tokens, which take precedence. All earlier indices are stable.

## Shared utilities

`Compiler.compile(entry)` returns an optional `utilities` artifact alongside
module artifacts. It contains `css`, `sourceMap`, `sourceDependencies`, and mapped
`rules`. Hosts should deliver that CSS once alongside consuming modules.
`Compiler.compileUtilities(entries)` returns the deduplicated utility union for
several entry modules. Recompute the union after source updates or removals.
Bundled compilation includes utility CSS directly in the module artifact.

## Source formatting

`formatSource(source, options?)` formats XCSS without compiling CSS, resolving
imports, or reading files. It returns `{ text, diagnostics }`: `text` is absent
when syntax is invalid, and the original source must be left unchanged. Semantic
errors such as unresolved references do not prevent formatting. Diagnostic ranges
are zero-based UTF-16 positions in the original input.

Options are `tabWidth` (1–16, default 2), `useTabs` (default false),
`printWidth` (1–1000, default 80), and `endOfLine` (`lf` or `crlf`, default
`lf`). Formatting adds a final newline to nonempty output. `@raw` bodies and
nodes preceded by `/* prettier-ignore */` remain verbatim, even when their line
endings differ from the requested layout. Unknown at-rules remain opaque.

The Rust API is `xcss_format::format(source, &FormatOptions)`. The formatter
uses Malva's Raffia-based CSS printer and an XCSS document printer. CSS golden
fixtures are pinned to Prettier 3.6.2; exhaustive Prettier equivalence is not
guaranteed. XCSS headers and expressions use compatible layout conventions.
Opaque fragments deliberately retain their original spelling; comments are
preserved byte-for-byte. There is no CLI formatting command in this release.

## Class usage planning

`Compiler.planClassUsage(config, sources)` plans typed variant resolution and
injected variables from project sources. Sites identify source ranges and traced
class origins; variant-prop sites translate only the consumed xClass property.
`clearClassUsage()` clears the active plan.

## Naming conventions

Root `xcss.config.json` accepts `namingConventions` with independent `constants`,
`classes`, `states`, and `variantGroups` fields. Each defaults to `"camelCase"`
(also allowing PascalCase) or can be set to `"kebab-case"`. Mismatches are errors
(XC-221). Global classes are exempt. State selectors follow the chosen convention;
JavaScript constant keys keep their existing camelCase conversion.

`LanguageService.setNamingConventions(options)` replaces the settings; omitted
fields reset to camelCase. Compiler artifacts expose `stateConvention` alongside
`stateAttributes` so consumers can use the same JSX-to-selector mapping.
