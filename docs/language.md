# XCSS language engine

## Naming conventions

Configure each category independently in root `xcss.config.json`:

```json
{
  "namingConventions": {
    "constants": "camelCase",
    "classes": "camelCase",
    "states": "camelCase",
    "variantGroups": "camelCase"
  }
}
```

Each setting defaults to `"camelCase"` and also accepts `"kebab-case"`.
The camelCase option permits PascalCase too, so `.buttonLabel` and
`.ButtonRoot` can coexist. It accepts an ASCII letter followed by ASCII
letters or digits. Kebab-case starts with a lowercase ASCII letter and permits
lowercase letters, digits, and single hyphens between nonempty segments.
Underscores and non-ASCII names do not satisfy either convention. CSS escapes
are checked using their decoded names.

XC-221 reports convention mismatches as errors. Constants are checked without
`$`, including nested and exported declarations; callable parameters are exempt.
Class validation covers local selectors, including unused callable bodies;
`:global` classes and classes in `*.global.xcss` are exempt. Variant groups
use their effective name, including an alias when supplied. An imported
TypeScript name itself is unaffected when an alias is present.

State conventions control XCSS selector spelling: JSX `isSelected` maps to
`$:isSelected` by default, or `$:is-selected` with `"states": "kebab-case"`.
For string states, only the key before `--` is checked; values retain their
spelling. JSX keys receive no additional naming validation. JavaScript constant
exports retain their existing conversion: `$header-height` still exports as
`xConstants.headerHeight`. Class exports preserve authored spelling.

Missing options default independently. Invalid values, non-object settings, and
unknown keys inside `namingConventions` are configuration errors.

## Custom element states

Use `xState` on an intrinsic JSX element to supply component state to its
default-imported XCSS module. Boolean keys become selectors using the configured
state convention (camelCase/PascalCase by default). String states use `<key>--<value>`:

```tsx
import styles from './Button.xcss';

export function Button(props: { selected: boolean; phase: 'draft' | 'published' }) {
  return <button xClass={styles.Button} xState={{ selected: props.selected, phase: props.phase }} />;
}
```

```xcss
.Button {
  $:selected { color: green; }
  $:phase--draft { opacity: .6; }
  $:phase--published:hover { opacity: 1; }
}
```

The state selects the element itself. Multiple atoms, such as
`$:selected$:phase--draft`, require both states. Selector lists, descendants,
explicit nesting, and functions such as `&:not($:selected)` follow CSS rules.
Top-level `$:selected` selects any element with that module's state attribute.
Browser-managed states retain their ordinary syntax, such as `&:disabled`.

`xState` accepts booleans and finite string literals/unions. Missing, null, and
undefined values are inactive. False booleans do not match. Bare string types,
numbers, `any`, `unknown`, mixed boolean/string values, and maps without known
keys are errors. Inline literal maps preserve string literals; previously widened
variables need a literal annotation or `as const`. String values retain their
case and spelling; escape them as CSS identifiers where necessary.

`isSelected` defines `$:isSelected` by default (`$:is-selected` with kebab-case); `selected` defines `$:selected`. String
states always include the key: `phase: 'draft'` and `status: 'draft'` define
different selectors. A boolean `draft` is independent of both. Repeated compatible
uses of a key contribute states across all files connected to the same module.
Conflicting kinds and normalized selector-name collisions are errors.

State availability is inferred from effective intrinsic-element `xState` props,
including spreads. States without CSS rules are valid. With project analysis,
unknown selectors are errors. Standalone stylesheet compilation accepts state
selectors without TypeScript input. States require a default-imported module,
but do not require `xClass` on the same element. React and Solid consume `xState`
on intrinsic HTML/SVG elements; component props can forward it normally.
The optional shared map type is `XState` from `@cross-css/vite/types`.

Generated selectors use module-scoped attributes, for example
`.Button_000[data-phase--draft-xcss-<module-hash>="true"]`. Boolean attributes
serialize as `"true"`/`"false"`; string states activate the attribute for their
current qualified value. Nullish values and previous string states are removed.
Only stylesheet-referenced states generate attributes. Conditional `xClass`
composition remains available.

## Variant groups

`@variants Button: .primary, .secondary;` declares a top-level, module-local,
case-sensitive group. The name is independent of selectors. Members must be
unique exported local classes; forward references are allowed. Empty lists,
duplicate groups, missing classes and nested declarations are errors.
Classes introduced by called injections belong to the calling module. Unused
injection definitions and `:global` classes are not module exports.

The directive emits no CSS. TS consumers import `type Variants` from the same
XCSS module and write `Variants<"Button">`. XCSS analysis checks it as the exact
union `"primary" | "secondary"`, including assignments and JSX props across
files. Other exported classes remain accessible through the named `styles` map
without becoming variants. Arbitrary strings fail union assignment; ordinary TS
assertions and `any` retain their usual behavior.

The project's own TS checker sees a permissive string type through
`@cross-css/vite/client`. Exact checking runs in the native language service
or `xcss check --project tsconfig.json`. Use the stylesheet's default class
export to look up the scoped class for a variant name.

Variant contracts can also come from an exported TypeScript enum or finite string
union:

```xcss
@variants ButtonStatus from "@/services/someDtos.ts" as Status;

.Button {
  &.selected { color: green; }
  &.inactive { @not-implemented; }
}
```

Consumers use `Variants<"Status">`; without `as Status`, the group is named
`ButtonStatus`. String unions and string enums use their string values. Numeric
enum members use their exact names: `Selected, Inactive` requires `.Selected` and
`.Inactive` and produces the strings `"Selected" | "Inactive"`. Numeric runtime
enum values are not translated. Mixed enums follow this rule per member.

Resolution uses the project's tsconfig, including path aliases and re-exports.
Relative imports work without a tsconfig. Each imported value must have an
exported local class somewhere in the module; no parent selector is implied.
Missing files (XC-515), missing exports (XC-516), unsupported types (XC-517), and
missing classes (XC-518) are warnings and do not fail checking or compilation.
The complete resolved union remains available when classes are missing. An
unresolved group temporarily accepts strings until its source can be resolved.

Use `@not-implemented;` directly inside a selector block to record that its styles
are intentionally pending. It suppresses XC-503 for that selector, satisfies
variant coverage, preserves class exports, and emits no CSS directive. It takes
no arguments or block. Empty selectors without the marker still warn.

XCSS extends modern CSS and CSS Modules, not Sass. Native nesting, unknown CSS
properties and extensible at-rules are accepted. The checker warns about unknown
at-rule names with XC-505; compilation still preserves extension rules. Native
CSS imports are distinct from `@import namespace from "file"` and
`@import { name } from "file"`.

Extensions include top-level `@vars { [local] --name[: type] [= initial]; }`,
`@injection name($parameter: type [= default]) { ... }`, `@:name(arguments)`
with an optional content block, and `@content;` inside injections. Parameters
are lexical. Names are case sensitive; hyphens and underscores are distinct.
Local injection definitions take precedence over named imports, then unique
definitions in `*.global.xcss`. Callables in other regular files require an
explicit import. Namespace calls use `@:namespace.member(...)`.

Values support bare custom-property references, arithmetic and transition
property groups. `content: preserve` is a generator directive. Undeclared custom
properties remain global. Dynamic values have unknown types, not type errors.
Mutable Sass variables, interpolation, module directives, mixins and control
flow are rejected. CSS Modules classes are local unless marked `:global`.

Use a leading minus to negate a constant. Wrap a CSS variable in parentheses
so the minus is distinct from the two hyphens in its name.

```xcss
$gap = 5px;
.box {
  right: -$gap;       // -5px
  left: -(--gap);     // calc(var(--gap) * -1)
}
```

XCSS multiplies the operand by `-1` inside `calc()`. The CSS printer can
simplify constant results. Both `---gap` and `- --gap` are errors in value
expressions. Use `var(---gap)` to read a property actually named `---gap`.

## Functions

Functions return one value expression and expand at compile time:

```xcss
@function transparentize($color: color, $opacity: percentage | number): color
    => rgb(from $color r g b / $opacity);

@function equalColumns($columns: integer)
    => repeat($columns, minmax(0, 1fr));

.box {
  background: @:transparentize(#000, 0.5);
  grid-template-columns: @:equalColumns(3);
}
```

Definitions must be top-level and end with a semicolon. Parentheses are required
on definitions and calls, including calls without arguments. The optional return
annotation follows the parameter list and accepts the same type names and unions
as parameters. Without an annotation, XCSS infers the return type from the body
and declared parameter types; dynamic CSS values can retain an unknown type.
Known incompatible annotated returns are errors.

Functions share callable names, imports, namespaces, forward lookup, and resolution
precedence with injections and utils. Duplicate names are errors. Functions are
called in values; injections and utils are called as statements.

Calls can appear in declarations, variable initializers, constants, parameter
defaults, callable arguments, other function bodies, and supported at-rule
conditions. Native CSS functions can contain XCSS calls. For example:

```xcss
@function scale($size: length, $factor: number = 2): length => $size * $factor;
$gap = @:scale(4px);
.card { padding: @:scale($gap, 3); }
```

Explicit arguments use caller scope. Bodies and defaults capture definition-site
constants; defaults can reference earlier parameters. Parameters support the same
type checks, unions, and default ordering as injections. Recursive functions and
cycles through constants or defaults are errors, and expansion is bounded.

Definitions disappear from generated CSS. Returned values use ordinary XCSS
arithmetic lowering, scoping, asset rebasing, and CSS optimization. This can simplify
relative colors or constant math in the final output. Block bodies, `@return`,
control flow, keyword arguments, and variadic parameters are not supported.

## Path aliases

CLI compilation/checking and the Vite plugin use the selected project's
`compilerOptions.paths` for stylesheet imports and `url()` assets:

```json
{
  "compilerOptions": {
    "paths": {
      "@styles/*": ["./src/styles/*"],
      "@assets/*": ["./src/assets/*"]
    }
  }
}
```

```xcss
@import { rounded } from "@styles/recipes.xcss";
.card {
  @:rounded;
  background: url("@assets/card.svg?v=1#image");
}
```

One config applies to the project: root `tsconfig.json` by default, CLI
`--project <config>` for `compile` and `check`, or the Vite plugin's `tsconfig`
option. CLI `compile` also accepts `--root <directory>`; an explicit `--project`
path is relative to the working directory. An absent default config means no
aliases. Missing explicit configs and invalid existing configs are errors.

JSONC comments/trailing commas and extended configs are supported. Paths use
TypeScript's `baseUrl` or the declaring config directory. Exact names take
precedence over wildcards; the longest matching wildcard prefix wins. Target
arrays try existing files in order. Targets must name files including extensions;
there is no extension or directory-index inference. `baseUrl` alone does not
add bare imports.

Aliased assets retain query strings/fragments and are rebased relative to emitted
CSS. Injections, utils, and constants retain their definition-site URL ownership.
CLI compilation references assets without copying them; Vite serves/emits them
through its asset pipeline. A matched alias with no existing target is an error.
Ordinary URLs, external/data URLs, absolute URLs and fragments keep existing
behavior. `@raw` contents remain literal.

**Migration:** the CLI's former implicit `@/` root alias and Vite aliases for
references inside XCSS are removed. Declare `"@/*": ["./*"]` for the old CLI
mapping, or `"@/*": ["./src/*"]` for a source-directory mapping.

## Custom properties and JavaScript injection

Each TS/TSX file may default-import only one XCSS module; that module owns its
classes and `xVars` aliases. Multiple components declared in that file may share
the module; it receives the highest calculated cascade level of those components.
Additional named, type-only, and side-effect imports are allowed. `xVars` accepts
known aliases such as `boxHeight`, including through JSX spreads. It requires a
default import and rejects raw `--...` keys; use
`style` for raw custom properties. `Variants` remains a named type export.

Migration: replace `import { styles, cssVars }` with `import styles`, and
`xVars={{ [cssVars.boxHeight]: px(20) }}` with `xVars={{ boxHeight: px(20) }}`.


Every non-global custom property used or declared in a module is available through
`xVars` on intrinsic elements in files default-importing that module. Keys remove the leading dashes and camel-case hyphenated names.
Different names producing the same key are an error. Repeated declarations of
the same property share one alias.

`@vars` declarations retain their unique suffix and registration behavior.
Ordinary CSS declarations and undeclared references keep their original names:

```xcss
@vars { --offset = 8px; }
.box {
  --border-color: red;
  margin: --offset;
  width: --box-width;
  border-color: --border-color;
  transition: width (--duration as time) linear;
}
```

The `offset` alias maps to the suffixed name; `borderColor`, `boxWidth`,
and `duration` map to `--border-color`, `--box-width`, and `--duration`.

An undeclared variable receives its type from its CSS use sites: `boxWidth`
accepts `length | percentage`. All uses must agree. Ordinary declarations infer
types from their initializer values; repeated declarations contribute a union.
When inference is unavailable, annotate a use with `(--name as type)` or a union
such as `(--size as length | percentage)`. The annotation establishes a contract
throughout the module and disappears from emitted CSS. It does not declare a
CSS value or generate an `@property` registration.

```tsx
import styles from './Box.xcss'
import { px, ms } from '@cross-css/vite/units'

<div className={styles.box}
  xVars={{ boxWidth: px(200), duration: ms(150) }} />
```

XCSS warns when a reference has no module declaration, global declaration, or
statically recognized `xVars` injection in any importing TSX file. This also
applies to `var(--name, fallback)`. Only `xVars` establishes injection evidence;
`style` assignments do not. Literal keys such as `'--box-width'` work too.
Resolvable object aliases and spreads are supported. Keep reusable literal maps
narrow with `as const`, or use the unit helpers. Dynamic keys cannot establish
injection evidence. This check does not prove that an injected element is an
ancestor of every use.

Unknown types, conflicting inferred contracts, and injected values that violate
an inferred contract produce warnings. Explicit `@vars` type mismatches retain
their existing errors. Exporting a variable name alone does not supply a value.

**Migration:** `@provided` has been removed. Remove the inline marker and unwrap
its grouped form, leaving declarations directly inside `@vars`. All variables
are now exported automatically, including formerly private declarations.

## Global files and variables

Name application-wide styles `reset.global.xcss` or `theme.global.xcss`.
The `.global.` marker can appear anywhere in an XCSS filename, including
`vars.global.gen.xcss`; matching is case-insensitive and ignores directory names.
Vite and CLI compilation discover these files within the project scan, without
TSX imports. Files are emitted once in normalized project-relative path order,
before module styles. Use filename prefixes or CSS layers to control precedence.
Global files preserve class and keyframe names; explicit `@vars` declarations
still receive unique suffixes.
Top-level injections, utils, functions, and constants in global files are implicitly
available to other XCSS files. Duplicate global names require an explicit import
to disambiguate them. Regular-file definitions do not enter this global lookup.

```xcss
// theme.global.xcss
:root { --brand-color: rebeccapurple; }
@media (prefers-color-scheme: dark) {
  :root { --brand-color: lavender; }
}
```

Ordinary custom properties declared on `:root` in global files are available
throughout the project and excluded from other modules' `xVars` aliases.
A module's own declaration takes precedence in its contract. Declarations on
`:root .child` belong to the child and do not establish global variables.

A `:root` declaration in a regular `.xcss` file remains visible to that module's
analysis, but warns because it does not establish a project-wide variable.
Move it to a global file to make it globally discoverable.

## Injection and util parameter unions

Parameters of `@injection` and `@util` can accept multiple CSS types separated by
`|`:

```xcss
@injection fade($opacity: percentage | number) {
  opacity: $opacity;
}

@util faded($opacity: percentage | number = 50%) {
  @:fade($opacity);
}

.card { @:faded(0.5); }
.overlay { @:fade(75%); }
```

Arguments and defaults must match at least one member. Existing compatibility
rules still apply, so `number` also accepts integers. Numbers are not converted
to percentages or restricted to the range 0–1. Supplied values are emitted as
written.

A parameter retains its declared union even when it has a default. Forwarding
it to another parameter requires that every possible member be accepted.
Arithmetic must work for every combination of member types: multiplying
`percentage | number` by a number works, but adding a number does not.

Union annotations are supported on callable parameters and function returns, not on
constants, custom properties, or provided variables. Local constants can infer
a union from a parameter. Unions contain existing type names; type aliases,
parenthesized types, literal types, and numeric ranges are not supported.

## Zero inference and comments

An unannotated literal `0` defaults to `length`, so `@vars { --gap = 0; }`
registers a length variable. Explicit `number` and `integer` annotations and
parameters still accept literal zero. Other spellings, such as `0.0`, `-0`,
`+0`, and `0e0`, retain their numeric inference. Zero used as an arithmetic
operand retains its numeric role.

XCSS supports block comments (`/* ... */`) and single-line comments (`// ...`).
A line comment ends at the next LF, CRLF, CR, or end of file. Comments do not
replace required semicolons. The formatter preserves line comments; generated
CSS omits them. Both `// prettier-ignore` and `/* prettier-ignore */` preserve
the next statement's formatting.

```xcss
// Default to a length without writing 0px
@vars { --gap = 0; }
.card {
  margin: --gap; // This comment is omitted from generated CSS
}
```

Comment markers inside quoted strings and unquoted `url(...)` values remain
literal, including `url(https://example.com/image.png)` and
`url(//cdn.example.com/image.png)`. Raw CSS blocks retain their existing
verbatim behavior; `//` is not interpreted as an XCSS comment inside them.

## Diagnostic suppression

Use a standalone line comment to suppress selected checker errors or warnings
on the immediately following physical line of an `.xcss` file:

```xcss
@function sum($a: number, $b: number): number => $a + $b;
.example {
  // @xcss-ignore xc-303, xc-302
  background: @:sum(black, white);
}
```

Codes are comma-separated and case-insensitive; surrounding whitespace is
allowed. Only listed codes are suppressed, including repeated occurrences on
the target line. The diagnostic's primary start line determines its target,
even if its range spans multiple lines. Blank lines and other comments consume
the target line; suppression does not skip ahead to the next statement.

An empty list suppresses nothing. Unknown and malformed entries are ignored;
valid entries in the same list still apply. There are no wildcards or warnings
for unused suppression entries. Trailing comments, block comments, strings,
URLs, and `@raw` contents do not activate suppression.

These warning codes are stable and never make a check fail:

| Code | Warning |
| --- | --- |
| XC-500 | Unknown CSS property |
| XC-501 | Invalid CSS value, including incompatible typed values |
| XC-502 | Empty CSS value |
| XC-503 | Empty class |
| XC-504 | Unused class |
| XC-505 | Unknown at-rule |
| XC-511 | Unused module variable |
| XC-512 | Unused XCSS constant |
| XC-513 | Unused XCSS parameter |
| XC-515 | Unresolved variant source |
| XC-516 | Missing variant export |
| XC-517 | Unsupported imported variant type |
| XC-518 | Missing imported variant class |
| XC-519 | Duplicate CSS property in the same block |

XC-519 warns on each repeated property name within a single declaration block,
including nested rules and conditional blocks. Separate blocks are checked
independently. Standard property names are case-insensitive; custom property
names are case-sensitive. Values and `!important` do not affect this check.
Intentional fallback declarations can be suppressed with
`// @xcss-ignore xc-519` immediately before the repeated property's line.

XC-511 warns on each `@vars` or vanilla custom property declaration whose
variable has no reads anywhere in the declaring module. Reads include shorthand
references, `var()` references and fallbacks, and references in nested rules,
initializers, functions and injections, even if those functions or injections are
never called. Any read prevents warnings on all declarations of that variable;
this does not check whether individual assignments are used. TypeScript exports,
`xVars` assignments and reads in other modules do not count. Comments, strings
and `@raw` contents do not count. All `*.global.xcss` files are exempt. This
warning is available without TypeScript configuration and can be suppressed with
`// @xcss-ignore xc-511` immediately before a declaration.

XC-512 warns on unmarked `$` constants without reads in XCSS, including reads from
other modules. XC-513 warns on
unused parameters declared by `@function`, `@injection` and `@util`. Reads bind
to the specific declaration, so using a parameter in one callable does not mark
a same-named parameter in another as used. References in defaults, initializers,
nested rules and uncalled callables count; supplying an argument to a call does
not count as reading the parameter. Comments, strings and `@raw` contents do not
count. These warnings also apply in `*.global.xcss` files. Parameters and nested
constants retain lexical scope. Suppress them with `// @xcss-ignore xc-512` or
`// @xcss-ignore xc-513` immediately before the declaration's name line.

For an intentional extension at-rule, suppress XC-505 on its starting line:

```xcss
// @xcss-ignore xc-505
@custom-extension foo;
```

Suppression applies to editor and CLI checker output for the current `.xcss`
file. It does not apply to TypeScript files or compiler validation, and does not
guarantee successful compilation. Use [`@raw`](#raw-css) for literal CSS output
that bypasses XCSS processing.

## Raw CSS

`@raw { ... }` is an escape hatch for CSS that XCSS cannot handle. It is allowed
wherever statements are allowed, including inside rules, injections and utilities.
The wrapper is removed and everything between its braces is emitted byte for byte,
including whitespace and comments, even with minification enabled.

```xcss
@raw {
  .unscoped { color: var(--global-color); }
}
```

Raw contents receive no CSS or XCSS validation, scoping, substitutions, URL rebasing,
dependency discovery, exports or editor intelligence. Names and URLs must already
be correct for the output. Injections copy raw bodies literally; parameter names
inside them are not substituted. A nested `@raw` inside a raw body remains literal.
Only balanced braces, strings, comments and escapes are scanned to find the end.
The `@raw` header accepts no arguments and requires a block.

## Utilities

`@util` declares a reusable, typed style recipe:

```xcss
@util truncate-multiline($lines: integer = 3) {
  display: -webkit-box;
  -webkit-line-clamp: $lines;
  -webkit-box-orient: vertical;
  overflow: hidden;
  max-height: $lines * 1lh;
}

.someText {
  @:truncate-multiline(2);
  color: white;
}

span[data-truncate] {
  @:truncate-multiline;
  color: black;
}
```

For a single local class, or a list consisting entirely of single local classes
(`.a, :local(.b)`), the exported class strings include a generated utility class,
such as `_util_truncate-multiline_2`. Its styles are deduplicated in a shared
stylesheet, inside the top-level `@layer utils`. Compound classes, descendants,
pseudo-classes, and mixed/global selector lists instead receive separate rules in
their own stylesheet. These pair the caller selector with a readable, escaped
DevTools marker such as `_util_inj_\[truncate-multiline_3\]`.

`@:truncate-multiline(3) as injection;` forces that selector-based output for any
selector. It still uses the top-level `utils` layer and does not insert declarations
into the caller's ordinary rule. The marker element names are reserved for XCSS.
Declare an explicit layer order, for example `@layer utils, components;`, when
utility precedence matters; normal unlayered declarations outrank layered styles.

Util calls may form a prefix group, a suffix group, or both. A call between two
ordinary properties is an error. Comments and compile-time constants do not count
as properties. Calls require a selector, including when expanded through an
injection; calling a util directly at stylesheet root is invalid.

Utils share injection parameters, defaults, lexical constants, imports, namespaces,
type checking, and lookup precedence. Equally visible callable names are ambiguous;
use imports and namespaces to disambiguate definitions in different files. Utils
can nest rules and call other utils or injections; inner calls expand into the
outer recipe. Local class selectors, `@content`, and supplied content blocks are
forbidden, including when introduced through another call. Class selectors inside
a util must be explicitly `:global`. Ordinary injections retain their existing
expansion and content behavior.

Resolved default and explicit arguments share a utility rule. Insignificant
formatting is normalized, but mathematically equivalent expressions are not
evaluated for deduplication. Different runtime conditions retain separate rules.
Complex argument labels and conflicting definition names receive stable suffixes.
Bare words remain CSS literals: use `$lines`, not `lines`, to substitute a parameter.

## Compile-time constants

Declare constants with `$name = value;` or `$name: type = value;`. An initializer
is required. Names follow the same case-sensitive, escape-normalized identity as
injection parameters; hyphens and underscores are distinct. Constants use the
existing XCSS type names and compatibility rules. Inference follows references
to constants, parameters, and typed custom properties, including dimensional
arithmetic such as length divided by number. An unknown inferred type requires
an explicit annotation; annotated dynamic CSS expressions remain permitted.

```xcss
@vars { --my-height: length = 4px; }
$base = 56px;
$height = $base + --my-height / 2;
$gradient = linear-gradient(to right, #000 --start, #fff (--end + --offset));

.header {
  $padding: length = 8px;
  height: $height;
  padding: $padding;
  background: $gradient;
  &:hover { padding: $padding * 2; }
}
```

Constants may be declared at stylesheet level or inside statement blocks. Each
selector, at-rule block, injection body, and supplied content block has lexical
scope. A declaration becomes visible after its initializer and remains visible
to descendant blocks. Siblings and separate blocks with the same selector do not
share local declarations. Top-level constants in regular files require explicit
imports for cross-module access; top-level global-file constants are implicitly
available. Referencing an
undeclared, later, or self-referencing constant is an error. Redeclaration and
shadowing of visible constants or parameters are always errors, even if the new
value is identical. Local bindings take precedence over imported/global constants.
There is no reassignment.

Named imports can mix constants and callables; namespace values use `namespace.$name`:

```xcss
@import { $gap, rounded } from "./recipes.xcss";
@import theme from "./theme.xcss";
.card { padding: $gap; color: theme.$brand; @:rounded; }
```

All top-level constants are importable within XCSS without an export marker.
Imported bindings and nested constants are not re-exported.

Use `@export` to expose a top-level constant through `xConstants` in TS/TSX:

```xcss
@export $headerHeight: length = 20px;
$privateColor = #123;
```

```tsx
import { xConstants as headerConstants } from "@/components/Header/Header.xcss";
import styles, { xConstants } from "./Button.xcss";
const height = headerConstants.headerHeight; // "20px", typed as string
```

Keys remove `$` and camel-case hyphenated names, matching `xVars`; conflicting
keys are errors. Values are expanded CSS strings, including unitless numbers.
Properties are readonly in TypeScript. Only marked constants from that module
appear in its dictionary, including for global files. Marking a constant does
not affect its visibility within XCSS.

Constants-only imports load no source-module CSS and establish no default-export
connection. They may come from any number of modules. Mixed default/constant
imports retain normal stylesheet loading.

XC-520 warns when a marked constant has no TS/TSX value usage in the configured
project, even if XCSS uses it. Property reads and destructuring count; imports
alone and type-only references do not. Dynamic access, enumeration, spreading,
and passing the dictionary count conservatively as potential use of all its
properties. This warning replaces XC-512 for marked constants and is skipped
when TypeScript project analysis is unavailable. Suppress it with
`// @xcss-ignore xc-520` immediately before the declaration.

References work in CSS declaration values, other constant initializers, injection
arguments/defaults, and `@media`, `@supports`, and `@container` conditions. They
do not interpolate selectors, property names, import paths, URL contents, or
declaration names. Injection bodies capture definition-site constants; supplied
content uses caller scope. Injection-local constants may depend on parameters
and resolve independently for each expansion.

Compilation substitutes values and removes constant declarations. It does not
create CSS custom properties or registrations for constants. Bare custom-property
references and arithmetic retain normal XCSS lowering, for example
`$height` above emits `calc(56px + var(--my-height) / 2)` (with the registered
property's scoped name). Arithmetic substitutions preserve grouping. CSS runtime
expressions, relative units, and custom properties may still change the computed
value in the browser; the constant binding itself cannot change.

Parsing always retains original text and byte locations, including erroneous
regions. Missing delimiters produce diagnostics and recovery markers. Analysis
never generates code or reads files. Future emission targets pure CSS Modules.

Generation emits scoped CSS and class-export dictionaries. Typed variables without
initial values use documented defaults; untyped variables without values use
wildcard registration. See [generation](generation.md).
