import { test } from 'node:test'
import assert from 'node:assert/strict'
import { LanguageService, languageServiceCapabilities } from '../index.js'

test('constant and parameter completions preserve sigils, kinds and UTF-16 edits', () => {
  const service = new LanguageService()
  const source = '$base = 1px; @injection paint($amount: length) { /* 😀 */ width: calc($prefix + 1px); }'
  service.setFile('a.xcss', 1, source)
  const character = source.indexOf('$prefix')
  const position = { line: 0, character: character + 3 }
  const range = { start: { line: 0, character }, end: { line: 0, character: character + 7 } }
  assert.deepEqual(service.completion('a.xcss', position), [
    { label: '$amount', kind: 'parameter', newText: '$amount', range },
    { label: '$base', kind: 'constant', newText: '$base', range },
  ])
  service.setFile('a.xcss', 2, source.replace('$base', '$next'))
  assert.deepEqual(service.completion('a.xcss', position).map(item => item.label), ['$amount', '$next'])
  service.setFile('a.xcss', 3, '$base = 1px; @function f($first: length, $current: length = $, $later: length = 1px) => $first;')
  const defaults = service.completion('a.xcss', { line: 0, character: '$base = 1px; @function f($first: length, $current: length = $'.length })
  assert.deepEqual(defaults.map(item => [item.label, item.kind]), [['$base', 'constant'], ['$first', 'parameter']])
})

test('variable completions carry authored CSS names and exported TypeScript keys', () => {
  const service = new LanguageService()
  const css = '@vars { --gap = 1px; } .a { /* 😀 */ custom: var(--pre, red); width: --external; }'
  service.setFile('a.xcss', 1, css)
  service.setFile('theme.global.xcss', 1, ':root { --brand-color: red; }')
  const character = css.indexOf('--pre')
  const items = service.completion('a.xcss', { line: 0, character: character + 3 })
  assert.deepEqual(items.map(item => item.label), ['--brand-color', '--external', '--gap'])
  assert.deepEqual(items[0], {
    label: '--brand-color', kind: 'variable', newText: '--brand-color',
    range: { start: { line: 0, character }, end: { line: 0, character: character + 5 } },
  })
  const ts = 'import styles from "./a.xcss"; /* 😀 */ <div xVars={{ "": 1 }} />;'
  service.setTypescriptProject('tsconfig.json')
  service.setTypescriptFile('tsconfig.json', 1, '{"compilerOptions":{"jsx":"preserve"},"files":["app.tsx"]}')
  service.setTypescriptFile('app.tsx', 1, ts)
  const position = { line: 0, character: ts.indexOf('"":') + 1 }
  const gap = service.completion('app.tsx', position).find(item => item.label === 'gap')
  assert.deepEqual(gap, {
    label: 'gap', kind: 'variable', newText: 'gap',
    range: { start: position, end: position },
  })
  assert.ok(!service.completion('app.tsx', position).some(item => item.label === 'brandColor'))
})

test('definition details and TypeScript token kinds use the same source ranges', () => {
  const service = new LanguageService()
  const uri = 'app.tsx'
  const source = 'import styles from "./theme.xcss"; /* 😀 */ <div xVars={{ buttonWidth: "1px" }} />;'
  service.setFile('theme.xcss', 1, '@vars { --button-width: length; }')
  service.setTypescriptProject('tsconfig.json')
  service.setTypescriptFile('tsconfig.json', 1, '{"compilerOptions":{"jsx":"preserve"},"files":["app.tsx"]}')
  service.setTypescriptFile(uri, 1, source)
  const start = { line: 0, character: source.indexOf('buttonWidth') }
  const details = service.definitionDetails(uri, start)
  assert.deepEqual(details.origin.start, start)
  assert.equal(details.targets[0].uri, 'theme.xcss')
  const { tokenTypes } = languageServiceCapabilities()
  assert.deepEqual(service.document(uri).tokens.map(item => [tokenTypes[item.tokenType], source.slice(item.character, item.character + item.length)]), [
    ['xcssImport', 'styles'], ['xcssProvidedVariable', 'buttonWidth'],
  ])
  assert.deepEqual(service.document(uri, false).tokens, [])
})

test('class, group and member locations and completion cross the native boundary', () => {
  assert.equal(languageServiceCapabilities().apiVersion, 10)
  const service = new LanguageService()
  const css = '.primary {} .secondary {}\n@variants Button: .primary, .secondary;'
  const ts = 'import styles, { type Variants as V } from "./theme.xcss";\n/* 😀 */ styles.primary; const value: V<"Button"> = "primary";'
  service.setFile('theme.xcss', 1, css)
  service.setTypescriptProject('tsconfig.json')
  service.setTypescriptFile('tsconfig.json', 1, '{"compilerOptions":{"jsx":"preserve"},"files":["app.ts"]}')
  service.setTypescriptFile('app.ts', 1, ts)
  const character = ts.split('\n')[1].indexOf('"primary"') + 1
  const position = { line: 1, character }
  const member = { line: 1, character: 19 }
  assert.deepEqual(service.definition('app.ts', position)[0].range.start, member)
  const symbols = service.symbolsAt('theme.xcss', member)
  assert.deepEqual(symbols, [{ module: 'theme.xcss', kind: 'variantMember', group: 'Button', name: 'primary' }])
  assert.deepEqual(service.referencesForSymbols(symbols, false)[0].range.start, position)
  const secondary = service.completion('app.ts', position).find(item => item.label === 'secondary')
  assert.deepEqual(secondary, {
    label: 'secondary', kind: 'variantMember', newText: 'secondary',
    range: { start: position, end: { line: 1, character: character + 'primary'.length } },
  })
})
