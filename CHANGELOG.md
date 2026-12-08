# Changelog

## Unreleased

- Breaking: add independent `namingConventions` for constants, local classes, custom states, and variant groups in `xcss.config.json`. Each defaults to `"camelCase"` (also accepting PascalCase) and accepts `"kebab-case"`; mismatches are errors (XC-221). State selectors now preserve camelCase by default; set `states` to `"kebab-case"` for the previous mapping. JavaScript constant export keys retain their existing conversion. Language-service API v10 adds `setNamingConventions`.

- Breaking: injections, utils, functions, and constants in regular XCSS modules require explicit imports for cross-module access. Top-level definitions in `*.global.xcss` remain implicitly available. Add constant named imports and namespace values such as `theme.$gap`.
- Add `@export $name = value;` and the named TS/TSX `xConstants` dictionary with camel-cased, readonly string properties. Constants-only imports load values without loading module CSS or creating a default-export connection. The marker is not required for XCSS imports.
- Add suppressible XC-520 warnings for marked constants without TS/TSX value usage, plus constant navigation, completion, hover, references, and `renameConstant` edits across XCSS and TypeScript.

- Breaking: move variant application from `xClass` to `xVariant` in React and Solid. `xVariant` accepts a variant label or flat array with conditional false/null/undefined entries, resolves literals against the connected module, and emits scoped classes. Import `Variants` only from the file's default-imported XCSS module, including type-only files. XC-017 reports invalid variant inputs and XC-018 reports foreign `Variants` imports; typed variants remaining in `xClass` report XC-009.

- Add custom element states through `xState` in React and Solid. Boolean keys use `$:selected`; string union values use qualified selectors such as `$:phase--draft`. Emit module-scoped data attributes, infer state contracts from JSX, and support diagnostics, completion, hover, navigation, references, formatting, and selector specificity.

- Breaking: make module styles the default export and remove `cssVars`. A TS/TSX file connects to one default-imported XCSS module; additional named, type-only, and side-effect imports remain allowed. Use `xVars={{ boxHeight: px(20) }}` with aliases from the connected module. XC-011 reports multiple connections and XC-012 reports `xVars` without a connection. React/Solid mapping and editor completion/navigation use that module.

- Breaking: merge `XClass` into `ClassName` and remove the `XClass` export. `ClassName` now accepts all clsx inputs, including nested arrays, and preserves component cascade tracking. Replace `XClass` imports with `ClassName`; individual `styles.*` exports remain branded strings, but a general `ClassName` value is no longer necessarily a string.

- Breaking: remove `@provided`; `xVars` aliases cover every non-global variable used or declared in the connected module. `@vars` names remain suffixed and other names stay unchanged.
- Automatically include `*.global.xcss` files before module CSS, preserving global class and keyframe names. Root custom properties in these files establish project-wide variables.
- Infer undeclared variable contracts from CSS use sites, support module-wide `(--name as type)` annotations, and add suppressible variable warnings XC-506 through XC-510. Recognize `xVars` injections from any TSX file default-importing the module.

- Add suppressible XC-505 warnings for unknown CSS and XCSS at-rule names in checker output. Language-service API v9 adds `warnings` to combine class and at-rule warnings; `classWarnings` remains class-only. Compilation is unchanged.

- Add standalone `// @xcss-ignore xc-303, xc-302` comments to suppress listed checker errors and warnings on the next physical line of an `.xcss` file. Assign stable warning codes XC-500 through XC-504, expose CSS suppression metadata to hosts, and print warning codes in the CLI. Compiler validation is unchanged.

- Breaking: language-service API v8 replaces diagnostic `message` strings with typed `messageParts`. CLI and compiler text render from the same definitions. XC-303 now reports passed and parameter types; XC-302 uses a single expected count or hyphenated range. CLI checking omits the label prefix for these two codes.

- Breaking: remove the `override()` specificity helper, its diagnostics, and generated specificity markers.
- Expand `xClass` to full clsx inputs while preserving typed variant-label resolution; remove fixed-slot metadata and restrictions.
- Breaking: native `planClassUsage`/`clearClassUsage` and Rust `class_usage` replace slot planning. The planner resolves typed variants and injected variables.

- Breaking: flatten nested XCSS rules with independent parent-list specificity and preserve declaration order. Existing selector syntax is unchanged; Sass suffix syntax is not added.
- Breaking: remove positional specificity and generated aliases from `xClass`. Tuple order no longer changes CSS precedence or scoped-name allocation. Rebuild CSS and JavaScript together.
- Remove `GenerateOptions.class_positions`, `positional_class`, and native class-origin `alias`. Editor specificity is unavailable with an explanatory reason when flattened branches have different scores.

- Breaking: language-service API v7 replaces hover `text` with structured symbol, type, signature, variable, constant-value, and declaration data. Consumers must format their own hover hints; diagnostic messages are unchanged.

## 0.12.0

- Resolve XCSS recipe imports and `url()` asset aliases from project `tsconfig.paths` in both CLI and Vite; CLI compile now accepts `--project`.
- Breaking: remove implicit CLI `@/` resolution and Vite aliases for references inside XCSS. Declare mappings explicitly in `compilerOptions.paths`.

## 0.11.1

- Suppress redundant xClass and xVars container diagnostics for missing XCSS exports while preserving specific member errors.

## 0.11.0

- Add native editor API v6 for TypeScript navigation and highlighting of named XCSS imports, class names, and provided variable names.

## 0.10.1

- Accept a single class in React's `xClass` prop. `xClass={styles.button}` uses slot zero, just like `xClass={[styles.button]}`.

## 0.10.0

- Add `@provided` custom properties, the named `cssVars` export, and React's `xVars` prop for inline style overrides.
- Add order-based specificity to React's `xClass` prop. XCSS checks fixed slots and resolves scoped classes and variant groups across components.
- Replace the default class map export with the named `styles` export. Keep default imports for `?inline` and `?url`.
- Reject `composes` declarations in XCSS. Use `@util` to share styles or `@raw` to pass CSS through.

## 0.9.0

- Add native editor API v5 for class, variant group, and variant member navigation, references, and completion in XCSS and TypeScript.

## 0.7.2

- Rename the Vite package to `@cross-css/vite`. Update the Vite config import and any declaration references to `@cross-css/vite/client`.
- Include the `xcss` command with the Vite package. The platform dependency supplies the precompiled checker, so CI can run `xcss check --project tsconfig.app.json` from a package script after installing dependencies.
- Load declarations from dependency build directories and avoid a tsrs file-loading crash on large projects.

## 0.7.1

Version 0.7.0 was not published because native target setup failed. This release
also aligns the cross-platform build action with the pinned Rust toolchain.

- Add module-local `@variants` groups with validation and formatting support.
- Embed tsrs to check exact XCSS class exports and variant values across TypeScript and JSX files.
- Bundle permissive TypeScript declarations at `@cross-css/vite-plugin/client`.
- Add `xcss check --project tsconfig.json` and native language-service API v4 for revisioned TS project inputs.
- Share static class-export contracts between analysis and CSS generation, including injection content.
- Support silent line comments and infer unannotated literal zero as a length while retaining explicit numeric annotations.
- Require Rust 1.99 when building from source. Published native packages include the checker and standard libraries.

Variant checking does not add runtime `xClass` support or convert variant strings to scoped class names.
