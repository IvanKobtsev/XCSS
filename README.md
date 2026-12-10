# XCSS (CrossCSS)

XCSS compiles modern CSS with shorthand values, typed constants, typed custom properties, functions, and
injections into **scoped CSS and class-export mappings**. It preserves native
CSS nesting and runs without Sass.

```xcss
@vars {
  --spacing = 8px;
  --accent: color;
  local --rotation: angle;
  --custom;
}

@injection outlined($width: length = 1px) {
  border: $width solid currentColor;
  @content;
}

.button {
  color: --accent;
  padding: --spacing * 2;
  margin: (10px + 2px) 20px;
  transition: (display, opacity) .3s ease;
  @:outlined(2px) { border-radius: 4px; }
  &:hover { color: blue; }
}
```

Value references become `var()` and arithmetic becomes CSS math. Group arithmetic
when mixing it with whitespace-separated values. Transition property groups are
expanded, and discrete properties receive `allow-discrete` unless `normal` is
specified. Eligible `::before`/`::after` rules receive empty content; use
`content: preserve` to suppress insertion.

## Installation

In an existing Vite 8 project, install the XCSS plugin. Use Node.js 20.19 or later in the 20.x line, or Node.js 22.12 or later.

```console
pnpm add -D @cross-css/vite
```

For npm, use `npm install -D @cross-css/vite`.

Add the plugin to `vite.config.ts` (or `vite.config.js`).

```ts
import { defineConfig } from 'vite'
import xcss from '@cross-css/vite/react-plugin'
export default defineConfig({ plugins: [xcss()] })
```

```ts
import styles from './button.xcss'
import inlineCss from './button.xcss?inline'
import stylesheetUrl from './button.xcss?url'
```

The default `styles` export maps local class names to generated class strings.
Each TS/TSX file connects to one default-imported XCSS module. Additional named,
type-only, and side-effect imports are allowed. `xVars` uses aliases from the
connected module, for example `xVars={{ boxHeight: px(20) }}`.
Side-effect imports also work. Inline imports return processed CSS
without injecting it; URL imports return a stylesheet URL. XCSS owns scoping;
Vite handles plain CSS delivery, extraction, assets, and native CSS imports.

### TypeScript

Add `@cross-css/vite/client` to the `compilerOptions.types` array in the config
that includes your app files. Keep existing entries such as `vite/client`.
You can also put the following reference in an environment declaration file
such as `src/vite-env.d.ts`.

```ts
/// <reference types="vite/client" />
/// <reference types="@cross-css/vite/client" />
```

The XCSS declarations cover ordinary `.xcss` imports. If your project
type-checks `?inline` and `?url` imports, add these declarations to that same
environment file.

```ts
declare module '*.xcss?inline' {
  const css: string
  export default css
}

declare module '*.xcss?url' {
  const url: string
  export default url
}
```

### React JSX with `xClass` and `xVars`

These props use the XCSS automatic JSX runtime and work on intrinsic elements
such as `<button>`. The runtime supports React 18.3 and React 19. In a project
using `@vitejs/plugin-react`, configure the same JSX import source in Vite and
TypeScript. Keep XCSS before plugins that rewrite JSX.

```ts
import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import xcss from '@cross-css/vite/react-plugin'

export default defineConfig({
  plugins: [
    xcss(),
    react({ jsxImportSource: '@cross-css/vite/react' }),
  ],
})
```

Create `xcss.config.json` in the project root with shared settings:

```json
{ "suffixLength": 3, "tsconfig": "./tsconfig.app.json" }
```

Naming conventions default to camelCase (also accepting PascalCase). Configure
`namingConventions` with independent `constants`, `classes`, `states`, and
`variantGroups` settings, each accepting `"camelCase"` or `"kebab-case"`. Mismatches
are errors (XC-221); global classes are exempt. See [naming conventions](docs/language.md#naming-conventions)
for state spelling and constant export behavior.

Scoped names use deterministic per-name base-36 counters (`button_000`). Adding or
removing definitions can renumber names, so rebuild CSS and its consumers together.

In `tsconfig.app.json`, merge these options into your existing configuration.

```json
{
  "compilerOptions": {
    "jsx": "react-jsx",
    "jsxImportSource": "@cross-css/vite/react",
    "types": ["vite/client", "@cross-css/vite/client"]
  }
}
```

Vite uses `tsconfig.json` for XCSS analysis when you call `xcss()`. If your
root config only references other configs, pass the app config as shown above.
It must include the JSX files that use `xClass` and the component call sites
XCSS needs to trace. For JavaScript JSX files, set `allowJs: true` and include
the `.jsx` files in that config. If you use Vite without the React plugin,
set `oxc.jsx` to
`{ runtime: 'automatic', importSource: '@cross-css/vite/react' }` in the Vite config.

Create `Button.xcss` and import its named exports.

```xcss
@vars {
  --button-width: length = 0px;
}

@variants Tone: .primary, .secondary;
.button { width: --button-width; }
.primary { color: navy; }
.secondary { color: gray; }
```

```tsx
import styles, { type Variants } from './Button.xcss'
import { px } from '@cross-css/vite/units'

export function Button({ tone, width }: { tone: Variants<'Tone'>; width: number }) {
  return (
    <button
      className="global-button"
      xClass={styles.button}
      xVariant={tone}
      xVars={{ buttonWidth: px(width) }}
    >
      Continue
    </button>
  )
}
```

Use `xClass` with clsx inputs: strings, conditional values, object maps, and
nested or dynamic arrays. Array order never changes specificity. Strings in
`xClass` are global classes; pass variant labels through `xVariant` instead.

`xVariant` accepts a label or flat array of labels, including `false`, `null`,
and `undefined` for conditional entries. For example, `xVariant={['primary', active && 'secondary']}`
resolves declared variant members from the connected module. Literal labels such
as `xVariant="primary"` work without a `Variants` annotation. Other classes,
unknown labels, and broad `string` values are rejected by the XCSS checker.
Import `Variants` only from the file's default-imported XCSS module, including
in type-only files. Aliases do not change this restriction. Typed variants in
`xClass` produce a migration error; move them to `xVariant`.

XCSS assigns module cascade layers from JSX passes to `ClassName`-typed component
props. A component's own styles sit above the components receiving them; wrappers
that only forward props add no level. Shared modules stay at level 0 with a warning,
and circular style passing is an error. Use `@unlayered { .rule { ... } }` for scoped
rules outside the generated layers. See [component cascade layers](docs/generation.md#component-cascade-layers)
for the rules, utility behavior, and native APIs.

`xVars` keys are aliases from the connected module, so no computed keys or
non-null assertions are needed. `xcss check` verifies each alias and value.

Use `xState={{ selected, phase }}` for custom element states. In the connected
stylesheet, `$:selected` matches a true boolean and `$:phase--draft` matches
`phase === 'draft'`. Keys such as `isSelected` become `$:isSelected` by default. States
use module-scoped data attributes and work in React and Solid, including spreads.
Values may be booleans or finite string unions; nullish values are inactive.
See [custom element states](docs/language.md#custom-element-states) for syntax,
composition, and type checking.

### Check your setup

Add an npm script that points to the same app config used by the plugin.

```json
{
  "scripts": {
    "check:xcss": "xcss check --project tsconfig.app.json"
  }
}
```

Run `pnpm check:xcss` alongside your normal TypeScript check. The bundled
TypeScript declarations make stylesheet imports and JSX props available.
`xcss check` validates actual exported names, variant values,
and `xVars` keys and values against your stylesheets.

The Node CLI also prints a separate list of coded warnings for invalid CSS
properties or values, unknown at-rule names (XC-505), and empty class declarations. With a usable TypeScript
project, it warns about classes with no TS/TSX references or `@variants` membership;
repeating a class selector in a stylesheet does not count as usage. Warnings alone
do not fail the check. CrossBreeze uses the same CSS validation and class analysis.

To suppress specific checker errors or warnings on the next line of an `.xcss`
file, add `// @xcss-ignore xc-303, xc-302` on its own line. Codes are
case-insensitive. See [diagnostic suppression](docs/language.md#diagnostic-suppression)
for examples and warning codes. Compilation still enforces its existing checks.

## Variables and injections

An initial value infers the registration type. An explicit annotation validates
it. A typed declaration without an initial value gets a documented type default
(for example transparent for color and 0px for length). An untyped declaration
without an initial value uses wildcard syntax. `local` means `inherits: false`.
Registration values must meet CSS computational-independence requirements.
Frequency and flex use wildcard browser registration with static XCSS checking.
Generated custom-property names are available in Rust/Node artifact metadata.

Injection imports use `@import ns from "./library.xcss"` or
`@import { outlined } from "./library.xcss"`. They import definitions, never the
library's unrelated selectors. Local definitions win over named imports, then
unique definitions in `*.global.xcss`. Regular-file callables require imports.
Expansion-generated classes belong to
the caller. Definition-owned variables and asset URLs retain their origins.

Compile-time constants use `$name = value;` or `$name: type = value;`. They are
immutable, visible after declaration, and scoped to their source block and its
descendants. Redeclaration and shadowing are errors. Values are substituted into
CSS; runtime expressions such as `var()` remain dynamic:

```xcss
$headerHeight = 56px;
$height: length = $headerHeight + --my-height / 2;
$gradient = linear-gradient(to right, #000 --start, #fff (--end + --offset));

.header {
  height: $height;
  background: $gradient;
}
```

Types are inferred from values and typed references. Supply an annotation when
the type is unknown. Constants work in values, injection arguments/defaults,
and media/supports/container conditions. Injection-local constants may depend on
parameters. Import top-level constants with `@import { $name } from "./tokens.xcss"`
or access namespace constants as `tokens.$name`. Top-level global-file constants
are implicitly available across XCSS; nested constants remain lexical.

Mark a top-level constant with `@export` to expose it to TS/TSX:

```xcss
@export $headerHeight = 20px;
```

```tsx
import { xConstants as headerConstants } from "./Header.xcss";
import styles, { xConstants } from "./Button.xcss";
console.log(headerConstants.headerHeight); // "20px"
```

`xConstants` has camel-cased keys and readonly string properties. Constants-only
imports load values without loading module CSS or creating a default-export
connection. `@export` is not needed for XCSS imports. XC-520 warns when a marked
constant has no TS/TSX value usage in the configured project.

Classes, IDs, and animation names are scoped. Functional and nonfunctional
`:local`/`:global` switches are supported. Use `@util` to share styles between
classes. XCSS rejects `composes` declarations and passes `@raw` CSS through.
XCSS does not support mutable Sass variables, loops, interpolation, custom
compile-time functions, or ICSS value import/export syntax.

## CLI and Rust/Node APIs

Run `xcss check` from the project directory to check stylesheets. See
[Check your setup](#check-your-setup) for project-aware checks.
If TypeScript setup fails, the command prints a warning and still checks the
stylesheets.

```console
cargo run -p xcss-cli -- compile styles/button.xcss --output dist/button.css --root .
```

The CLI writes scoped `.css`, adjacent `.css.map` and `.exports.json`.
Do not name output `.module.css`: names are
already scoped. Compilation errors preserve previous artifacts.

The Rust `xcss-core` facade exposes project inspection, compilation and the
snapshot-based engine. `@cross-css/native` exposes a reusable `Compiler` class;
see its [API examples](packages/native/README.md).

## Development

`corepack pnpm build` runs `cargo clean` before building the native binding and
CLI. Direct native package builds and `corepack pnpm test` use the same cleanup.
This removes accumulated Rust build artifacts, so each native build recompiles
from scratch. Direct `cargo build` and `cargo test` commands retain Cargo's normal
caching; run `cargo clean` first when using those commands to reclaim space.

```console
corepack pnpm install
corepack pnpm test:engine
corepack pnpm check:architecture
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
corepack pnpm check
corepack pnpm test
corepack pnpm --filter xcss-vite-fixture exec playwright install chromium
corepack pnpm --filter xcss-vite-fixture test:browser
```

See [architecture](docs/architecture.md), [language](docs/language.md),
[generation](docs/generation.md), and [release instructions](RELEASING.md).
The compiler is early-stage; generated formatting and public APIs are evolving.

### SolidJS 2

Use Node.js 22.12 or later and install solid-js 2, @solidjs/web 2, and
@solidjs/vite-plugin 3 alongside Vite 8. Configure XCSS before Solid:

```ts
import { defineConfig } from 'vite'
import solid from '@solidjs/vite-plugin'
import xcss from '@cross-css/vite/solidjs-plugin'
export default defineConfig({ plugins: [xcss(), solid()] })
```

Keep TypeScript JSX preserved with jsxImportSource set to @solidjs/web.
Add @cross-css/vite/solidjs to compilerOptions.types (alongside vite/client
and @cross-css/vite/client) for xClass and xVars declarations.
Intrinsic elements accept reactive xClass and xVars expressions with the same
clsx composition and typed variants as React. Existing class bindings are
preserved; xVars overrides matching style properties. Component props are
passed through for forwarding to intrinsic elements.

The package root no longer exports a Vite plugin. React applications should
import their plugin from @cross-css/vite/react-plugin.
