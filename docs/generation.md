# CSS generation

## Contract

`xcss-codegen::generate(snapshot, entry, options)` emits readable scoped CSS by
default, class dictionaries, declared custom-property names, source maps, and
native and source dependencies. `GenerateOptions` supports minification,
per-module output identities for URL rebasing, and utility bundling.
The `css_vars` artifact dictionary exposes all non-global variables used or
declared in the module. `@vars` names are suffixed; other names remain unchanged.
`ModuleInterface.variables` contains their unified `VariableContract` metadata.
The `state_attributes` dictionary (`stateAttributes` in native Node artifacts)
maps custom state selector labels, including qualified labels such as
`phase--draft`, to generated data attributes. Attributes use the existing
module-identity hash and remain separate across modules. Unsafe attribute-name
characters and uppercase labels are encoded to preserve HTML case sensitivity.
State selectors lower before CSS nesting expansion, retaining source mappings
and attribute-selector specificity. TypeScript input is not required to emit CSS.
`generate_globals` emits discovered global files once in sorted path order.
`include_globals` prepends them to an entry; Vite shares a separate global sheet.
Native hosts can call `Compiler.compileGlobals()` after supplying project files.
`xcss-core` re-exports these APIs and provides project inspection/compilation.

`GeneratedProject.utilities` optionally contains shared composed-utility CSS,
its source map and source dependencies, and independently mapped rules with an
explicit first-use order. `utilities_output_path` sets its destination for asset
rebasing. `merge_utilities` unions artifacts from multiple entries by definition,
resolved arguments, and enclosing runtime conditions. Generated utility classes
are appended to class-export values; they are not additional export keys.

Utility styles use a `utils` sublayer inside the consuming module's cascade
layer. Ordinary rules in that level outrank utilities; utilities from a higher
level can override lower-level component rules. Composed rules live in the shared
artifact; selector-based calls stay in their caller's artifact. Utility identities
include the layer (or unlayered context), preventing cross-level reuse from
affecting other consumers. Nesting selectors resolve before extraction, and
media/supports/container conditions are preserved. Shared artifacts carry the
complete generated layer-order prelude before their rules.
Authored layer-order declarations are copied into that prelude within the caller's
assigned layer, so loading shared utilities first preserves sublayer ordering.

The CLI writes `<output>.utils.css` (for example `out.utils.css`), with an adjacent
source map, and imports it from generated module stylesheets. Bundling includes
the shared rules once and returns no separate utility artifact. Native Node
compilation exposes `utilities`; `Compiler.compileUtilities(entries)` collects a
deduplicated union for hosts delivering several independent entry modules.

Vite serves a single shared virtual CSS module during development and refreshes
it when calls change or files disappear. Production emits one utility CSS asset
after discovering the complete graph, including lazy modules. HTML entries link
that asset; a shared JavaScript loader also handles non-HTML and lazy entry usage.
Inline and URL stylesheet requests include their own bundled utilities.

Class, ID and animation scoping use pinned Lightning CSS with
`xcss_[hash]_[local]` and project-relative filenames. Dashed-identifier scoping is
disabled: only declared XCSS custom properties receive an XCSS module suffix.
Only local classes are included in the default JavaScript dictionary. Global
keyframe exceptions are normalized through private backend placeholders.

Lowering retains source spans for declarations, values, substituted arguments,
and content. Backend rule maps are composed with lowering maps and enriched with
declaration/value-token origins. Serialization may normalize equivalent values
(e.g. calc(10px + 2px) to 12px); such values map to their source expression.

## Component cascade layers

XCSS analyzes the selected TypeScript project's JSX component call sites before
generation. A component that introduces styles starts at level 0. Passing its
classes to a component prop typed as `ClassName` assigns it one level above the
highest destination. All its private XCSS modules receive that component level.
For example, Button, SubmitButton, and Form form levels 0, 1, and 2 when each
passes its own classes to the preceding component. Pass `className` to custom
components declaring that prop; `xClass` normalization applies to intrinsic
elements.

`ClassName` accepts clsx compositions, including nested arrays, conditional values,
and object maps. Individual `styles.*` exports remain branded strings. The checker
follows the XCSS class marker through type aliases and optional props, tracing
class origins and forwarded props inside compositions.
Plain `string` and untyped destinations do not create dependencies. Forwarding
through a wrapper adds no level and follows the particular prop's destinations.
Hooks and ordinary function calls create no dependency edges. External components
without an inspectable implementation provide a level-0 boundary.

Several components declared in the same TS/TSX file may use the same XCSS module.
The module receives the highest calculated level among its consuming components.
Components remain separate in the dependency graph; the module's combined level
does not feed back into component ranking.

A module whose classes are used by components in different source files is pinned
to level 0 and reports `XC-514`, recommending separate modules or a global
stylesheet. Imports of constants alone do not count as consumption. Outgoing
passes from modules shared across files do not affect ranking. Circular style
passing reports `XC-010` with the modules, components, and related JSX locations,
including when components in one file share a module. Forwarding-only cycles do
not raise levels.

Vite imports one shared virtual stylesheet establishing the complete project
order, such as `@layer layer-0, layer-1, layer-2;`, before ordinary module styles.
It uses the full project plan, including lazy components, and refreshes on project
changes. Individual module styles contain only their layer blocks. Standalone
compilation, inline/URL exports, and independently delivered shared utility
artifacts retain their own ordering preludes. Hosts providing a shared ordering
sheet can set `GenerateOptions.omit_layer_order` (the fourth argument of native
`Compiler.compile`) to omit module preludes. Bundles deduplicate preludes.
User-authored layers in ordinary modules become sublayers of the
module's level. Global stylesheets remain unlayered.

`ClassUsagePlan.cascade_levels` and native `planClassUsage().cascadeLevels` expose
the module-level map. Native compilation retains it until project inputs change
or `clearClassUsage()` is called. Rust hosts pass the map through
`GenerateOptions.cascade_levels`; standalone compilation without a component
project assigns level 0. Class names and source maps retain their existing
contracts. CSS layer precedence applies normally, including reversed layer order
for `!important`; XCSS does not rewrite importance.

Use `@unlayered` to opt individual rules out while retaining class scoping:

```xcss
.Button { color: blue; }
@unlayered {
  .Button { color: red; }
}
```

The wrapper disappears from CSS. It can also occur inside selectors and
conditional groups; enclosing selectors and conditions survive extraction.
Only selector rules, declarations within selectors, and conditional groups are
allowed. Imports, layer directives, descriptor rules such as `@font-face`,
keyframes, and opaque `@raw` blocks are rejected inside it. Expanded injection
contents are checked too. Utilities called inside it inherit the opt-out.

## Lowering

Compile-time constant declarations are removed. References substitute initializer
values using definition-site bindings and source spans; parameter-dependent
constants resolve separately for each injection expansion. Substituted arithmetic
retains grouping, URLs retain definition-file origins, and runtime CSS expressions
remain dynamic. Constant expansion is limited to 128 nested substitutions and
100,000 substitutions per entry.

Bare custom-property values become var() calls; names remain names in declarations,
registrations and transition property positions. Arithmetic emits calc() while
respecting CSS slash separators and existing math functions. Parentheses resolve
mixed-value ambiguity. Transition groups expand shared timing values, with
allow-discrete for display/content-visibility/overlay unless normal is explicit.

Injections expand in statement order. Classes introduced by expansion belong to
the caller; definition-owned variables and URL origins remain in their defining
module. Arguments and content retain caller bindings and source spans. Content
can be substituted multiple times. Recursive cycles fail analysis; expansion has
limits of 128 nested calls and 100,000 visited expansion statements per entry.
Eligible pseudo-element rules receive empty content after expansion. Existing
content wins; content: preserve suppresses insertion and is removed.

Nested rules are flattened after injection expansion and before CSS scoping.
Parent/child selector lists expand independently, including repeated `&` references;
explicit selector functions retain their own specificity semantics. Declarations
before and after nested rules keep their source order in separate rule blocks.
Grouping at-rules retain their conditions, layers, and scope. Raw contents and
keyframe steps are excluded. Selector expansion shares the 100,000-item generation
budget and rejects excessive depth or output size with a diagnostic. Sass suffix
syntax such as `&--modifier` is not supported.

`xVariant` maps declared variant labels from the connected module to scoped
classes, then merges them after `xClass`. It accepts a label or flat array, with
`false`, `null`, and `undefined` as no-ops. It never interprets labels as global
classes. Importing `Variants` requires a connection to that same module.

`xClass` composes ordinary class exports without positional aliases or specificity
boosts. Moving a class within a tuple does not change CSS or name allocation.
`GenerateOptions.class_positions` and `positional_class` have been removed.

License comments survive; exact formatting and
ordinary comments are not guaranteed. Browser targets/prefixing are downstream
responsibilities. Unknown declarations/at-rules are retained when supported by
the backend; backend failures produce diagnostics rather than silent omission.

`@raw` bodies bypass lowering and the CSS backend. Their wrappers are removed,
and their exact bytes survive minification, injection/utility expansion and
bundling. Raw imports stay in place and are not dependencies. Source maps retain
raw definition locations and positions after each inserted body. An internal
`x_xcss_raw` source-map extension preserves opaque boundaries when artifacts are
subsequently merged; hosts should retain it when passing artifacts back to XCSS.

## Variable registration

- Initial value only: infer type, or report inference failure.
- Type and initial value: validate both CSS type and computational independence.
- Type only: use the default below.
- Neither: syntax "*", no initial value.
- Local means inherits:false; other registrations inherit.

| Type | Default |
| --- | --- |
| number, integer | 0 |
| percentage | 0% |
| length, length-percentage | 0px |
| angle | 0deg |
| time | 0s |
| resolution | 1dppx |
| color | transparent |
| image | linear-gradient(transparent, transparent) |
| url | url("data:,") |
| transform-function, transform-list | matrix(1, 0, 0, 1, 0, 0) |
| frequency | 0Hz |
| flex | 0fr |

Frequency/flex use browser wildcard syntax with warnings and retain static XCSS
types. Other typed registrations reject dependent values such as var(), em/rem,
container-relative units, and currentColor. Registrations required by imported
injections are included without importing unrelated library styles.

## Integration limits

Use `@util` to share rules between classes. XCSS rejects `composes` declarations
and passes `@raw` contents through as written.
No Sass variables, loops or functions are supported. Compilation errors do not
replace CLI output. CLI names are plain .css, with adjacent .css.map and
.exports.json artifacts. Native CSS imports and assets remain downstream inputs;
the generator rebases them according to their origin and output location.

CSS value validation and contextual variable inference share a grammar based on
css-tree 3.2.1. The generator adds missing properties from @webref/css 8.8.4
and updates column-rule and its width, style and color longhands for gap lists.
It preserves other existing grammars. All 842 WebRef properties currently resolve.
`npm/webref-patches.mjs` supplies prose-only definitions for navigation and
animation subjects, selects the scoped `type()` grammar for link parameters,
and uses WebRef's content list for bookmark labels. When upstream definitions
replace a patch, the generator warns and gives the upstream grammar precedence.
Review the patch and rerun the tests before removing it.

Properties with unresolved references or incompatible initial values fall back
to name recognition only. The native WebRef test flags any such regression.

Run `node npm/generate-variable-grammar.mjs` after installing workspace dependencies
to regenerate the native package's css-grammar.json and Rust's variable_grammar.rs.
The `--check` flag verifies both outputs. Generation parses the WebRef syntax,
checks the merged references and compares sample values against css-tree.
Upstream licenses are included in `CSS-GRAMMAR-LICENSE` in the analysis crate
and native packages. Grammar matching is bounded; unsupported or ambiguous
positions request an explicit inline type annotation.
