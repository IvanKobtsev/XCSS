# xcss-cli

Part of [XCSS](https://github.com/IvanKobtsev/XCSS), a typed styling language.

See the repository documentation for language syntax and API usage.

## CrossFigma import

Run `xcss cross-figma import design.crossfigma.json` to import a CrossFigma v1
snapshot, or `xcss cross-figma receive` to wait for one successful transfer from
the Figma plugin. Both accept `--root <directory>` (default: current directory).
The receiver uses loopback port 38473 and exits after writing the files; Ctrl+C
stops it. Invalid transfers return diagnostics and leave it waiting.

Create `xcss.config.json` in the project root:

```json
{
  "cross-figma": {
    "output": "./src/figma",
    "lowercaseNames": false,
    "fileNames": {
      "tokens": "tokens",
      "themes": "themes",
      "typography": "typography",
      "media": "media"
    },
    "screens": {
      "tablet": {
        "media": "(width >= 768px) and (width < 1024px)",
        "modes": { "Spacing": "Tablet" }
      }
    },
    "themes": {
      "light": { "modes": { "Colors": "Light" } },
      "black": { "modes": { "Colors": "Dark" } }
    },
    "units": {
      "exact": { "opacity": "" },
      "prefix": { "spacing/": "px" }
    }
  }
}
```

Collection and mode names match exactly. Collection defaults populate
`tokens.gen.xcss`; mapped modes generate changed custom properties in
`tablet-media.gen.xcss` and `[data-theme="..."]` selectors in `themes.gen.xcss`.
The theme file is emitted only when the `themes` map is nonempty. Themes and
screens are independent. Unmapped modes produce warnings.
`typography.gen.xcss` contains a utility per text style, separated by a blank line.

The optional `fileNames` object configures base names; the example shows all
defaults. Each omitted field keeps its default. The fixed `.gen.xcss` suffix is
appended to each base, and screen files use `<screen>-<media>.gen.xcss`. For
example, `"media": "responsive"` produces `tablet-responsive.gen.xcss`.
Names preserve their configured case independently of `lowercaseNames`. Dotted
bases are allowed: `"tokens": "tokens.global"` produces `tokens.global.gen.xcss`,
which XCSS discovers automatically as a global file.
Bases must be nonempty filenames without leading/trailing whitespace, directory
separators, control characters, or Windows-invalid characters and reserved device
names. Unknown fields and case-insensitive output filename collisions fail before
any files are written. These settings apply to import, receive, and update.

The default token filename was previously `globals.gen.xcss`. Update application
imports to `tokens.gen.xcss` and remove the old file manually, or set
`"fileNames": { "tokens": "globals" }` to retain the previous filename.

Output paths are relative to the project root. Files are overwritten, but obsolete
files are not deleted. Import the generated files from your application stylesheet
in the desired cascade order; imports are not inserted automatically.
Remove legacy `themes.xcss` files and update their imports to `themes.gen.xcss`
manually. Removing configured themes leaves any previously generated theme file
on disk; remove that file and its imports manually too.

Variable and utility names preserve letter case and replace separators with hyphens
(for example, `Heading/Large` becomes `Heading-Large`); numeric-leading names
receive `n-`. Set `"lowercaseNames": true` to restore lowercase output (default:
`false`). Collisions after normalization fail the import. Screen keys and theme
selector values keep their configured case regardless of this option.
Aliases become `var(--name)` and must resolve locally without cycles. Colors
become lowercase `#rrggbb` when opaque or `#rrggbbaa` otherwise, with channels
rounded to the nearest byte. Strings are quoted; booleans remain true/false.
Numbers default to `px` unless a unit rule matches their original name: exact
rules win, then the longest prefix. An empty unit (`""`) keeps a number unitless,
such as opacity. Units are appended without conversion (a `rem` rule does not
divide pixel values).

Typography includes family, inferred weight/style from the font style name,
size, line height, letter spacing, text case, decoration, and paragraph indent.
Typography lengths use pixels; percentage line height becomes a ratio and
percentage letter spacing becomes em. Font size and paragraph indent variable
bindings are retained. Other bindings, unsupported Figma-only typography
properties, and paint/effect/grid styles produce warnings.

## CrossFigma update

Run `xcss cross-figma update design.crossfigma.json`, or run
`xcss cross-figma update` to receive the snapshot from Figma. Both accept
`--root <directory>`. Imports and updates save `.cross-figma.json` in the
output directory; keep this ID-to-name manifest with the generated files.
For existing projects, import the previous snapshot once before updating.

Update regenerates outputs and renames imported custom properties throughout
project `.xcss` files in two in-memory passes (old names to ID tokens, then
ID tokens to new names). Swaps and rename cycles preserve variable identity.
Comments and strings are preserved. Dependency, build, and version-control
directories and symlinks are skipped. Deleted IDs produce warnings and their
references remain unchanged. Conflicting destination declarations fail before
writing. Source changes, generated files, and metadata are committed together
with rollback on installation failure. Obsolete generated files are not deleted.
The existing manifest also allows update to migrate lowercase variable references
to preserved-case names. Utility call sites are not automatically renamed.


## Shared settings

Root `xcss.config.json` also accepts `"suffixLength": 3` (integer 1–16) and
`"tsconfig": "./tsconfig.json"`. Paths are relative to the project root.
`compile` and `check` read these settings; `--project` overrides the TypeScript path.
Scoped names use sorted per-name base-36 counters and can renumber when definitions
change. Rebuild CSS and consumers together. Increase the length if capacity is exhausted.

## Naming conventions

Root `xcss.config.json` accepts `namingConventions` with independent `constants`,
`classes`, `states`, and `variantGroups` fields. Each defaults to `"camelCase"`
(also allowing PascalCase) or can be set to `"kebab-case"`. Mismatches are errors
(XC-221). Global classes are exempt. State selectors follow the chosen convention;
JavaScript constant keys keep their existing camelCase conversion.
