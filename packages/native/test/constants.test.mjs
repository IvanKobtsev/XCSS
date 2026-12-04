import assert from 'node:assert/strict'
import test from 'node:test'
import { Compiler, LanguageService, formatSource } from '../index.js'

test('constant exports expand separately from styles and XCSS imports do not need markers', () => {
  const c = new Compiler()
  c.setFile('theme.global.xcss', 1, '$base = 4px; @function double($n: length) => $n * 2;')
  c.setFile('lib.xcss', 1, '$private = 3px; @export $header-height = @:double($base); @export $count = 3; .unrelated { color: red; }')
  c.setFile('a.xcss', 1, '@import lib from "./lib.xcss"; @import { $private } from "./lib.xcss"; .a { width: lib.$header-height; height: $private; }')
  c.setResolution('a.xcss', './lib.xcss', 'lib.xcss')
  const values = c.compileConstants('lib.xcss')
  assert.equal(values.success, true, JSON.stringify(values.diagnostics))
  assert.equal(values.values.count, '3')
  assert.match(values.values.headerHeight, /^calc\(\s*4px \* 2\)$/)
  assert.ok(values.sourceDependencies.includes('theme.global.xcss'))
  const result = c.compile('a.xcss')
  assert.equal(result.success, true, JSON.stringify(result.diagnostics))
  assert.match(result.artifacts[0].css, /8px/)
  assert.match(result.artifacts[0].css, /3px/)
  assert.doesNotMatch(result.artifacts[0].css, /unrelated/)
})

test('ordinary callables do not leak and imports/global files resolve them', () => {
  for (const [definition, call] of [
    ['@injection f { color: red; }', '@:f;'],
    ['@util f { color: red; }', '@:f;'],
    ['@function f() => red;', 'color: @:f();'],
  ]) {
    const c = new Compiler()
    c.setFile('lib.xcss', 1, definition)
    c.setFile('a.xcss', 1, `.a { ${call} }`)
    assert.equal(c.compile('a.xcss').success, false)
    c.setFile('a.xcss', 2, `@import { f } from './lib.xcss'; .a { ${call} }`)
    c.setResolution('a.xcss', './lib.xcss', 'lib.xcss')
    assert.equal(c.compile('a.xcss').success, true)
    c.setFile('global.global.xcss', 1, definition)
    c.setFile('a.xcss', 3, `.a { ${call} }`)
    assert.equal(c.compile('a.xcss').success, true)
  }
})

test('marked constants validate placement, keys and cross-file cycles', () => {
  for (const source of ['.a { @export $gap = 2px; }', '@export $foo-bar = 1; @export $fooBar = 2;', '@export @util f {}']) {
    const c = new Compiler()
    c.setFile('a.xcss', 1, source)
    assert.equal(c.compileConstants('a.xcss').success, false, source)
  }
  const c = new Compiler()
  c.setFile('a.xcss', 1, '@import { $b } from "b"; @export $a = $b;')
  c.setFile('b.xcss', 1, '@import { $a } from "a"; $b = $a;')
  c.setResolution('a.xcss', 'b', 'b.xcss')
  c.setResolution('b.xcss', 'a', 'a.xcss')
  assert.ok(c.compileConstants('a.xcss').diagnostics.some(d => /cycl/i.test(d.message)))
})

test('unused marked constants count TS values, aliases, destructuring and escapes', () => {
  for (const [usage, unused] of [
    ['', ['gap', 'color']],
    ['void constants.gap;', ['color']],
    ['const alias = constants; void alias["gap"];', ['color']],
    ['const { gap: renamed } = constants;', ['color']],
    ['type T = typeof constants;', ['gap', 'color']],
    ['declare const key: string; void constants[key];', []],
    ['declare function consume(x: unknown): void; consume(constants);', []],
    ['const copy = { ...constants };', []],
    ['Object.keys(constants);', []],
    ['const alias = constants;', ['gap', 'color']],
    ['const { gap = "fallback" } = constants;', ['color']],
  ]) {
    const c = new Compiler()
    c.setFile('a.xcss', 1, '@export $gap = 2px; @export $color = red; $private = 3;')
    const plan = c.planClassUsage('tsconfig.json', [
      { path: 'tsconfig.json', text: JSON.stringify({ compilerOptions: { strict: true, module: 'esnext', moduleResolution: 'bundler' }, files: ['app.ts'] }) },
      { path: 'app.ts', text: 'import { xConstants as constants } from "./a.xcss"; ' + usage },
    ])
    const warnings = plan.diagnostics.filter(d => d.code === 'XC-520')
    assert.deepEqual(warnings.map(d => d.message.match(/'\$(\w+)'/)[1]).sort(), [...unused].sort(), usage)
  }
})

test('constant exports format and cross-language editor operations retain their identities', () => {
  const service = new LanguageService()
  const css = '@export $header-height: length = 20px; $private = red;'
  const caller = '@import header from "header"; .a { width: header.$header-height; }'
  const ts = 'import { xConstants as c } from "./header.xcss"; void c.headerHeight; const { headerHeight } = c;'
  service.setFile('header.xcss', 1, css)
  service.setFile('caller.xcss', 1, caller)
  service.setResolution('caller.xcss', 'header', 'header.xcss')
  service.setTypescriptProject('tsconfig.json')
  service.setTypescriptFile('tsconfig.json', 1, JSON.stringify({ compilerOptions: { strict: true, module: 'esnext', moduleResolution: 'bundler' }, files: ['app.ts'] }))
  service.setTypescriptFile('app.ts', 1, ts)
  const position = { line: 0, character: ts.indexOf('c.headerHeight') + 3 }
  assert.equal(service.definition('app.ts', position)[0].uri, 'header.xcss')
  assert.equal(service.hover('app.ts', position).name, '$header-height')
  assert.ok(service.completion('app.ts', position).some(item => item.label === 'headerHeight'))
  const cssPosition = { line: 0, character: css.indexOf('$header-height') + 1 }
  assert.equal(service.references('header.xcss', cssPosition, false).filter(item => item.uri === 'app.ts').length, 2)
  const edits = service.renameConstant('header.xcss', cssPosition, 'bar-height')
  assert.ok(edits.some(edit => edit.newText === '$bar-height'))
  assert.ok(edits.some(edit => edit.newText === 'header.$bar-height'))
  assert.ok(edits.some(edit => edit.newText === 'barHeight'))
  assert.ok(edits.some(edit => edit.newText === 'barHeight: headerHeight'))
  const items = service.completion('caller.xcss', { line: 0, character: caller.indexOf('$header-height') + 4 })
  assert.ok(items.some(item => item.newText === 'header.$header-height'))
  assert.ok(!service.document('header.xcss').diagnostics.some(d => d.code === 'XC-520'))
  const formatted = formatSource('@export   $header-height: length=20px;')
  assert.deepEqual(formatted.diagnostics, [])
  assert.match(formatted.text, /@export \$header-height/)
  service.setTypescriptFile('app.ts', 2, 'import type { xConstants as c } from "./header.xcss"; type T = typeof c;')
  assert.ok(service.document('header.xcss').diagnostics.some(d => d.code === 'XC-520'))
  service.setTypescriptProject(null)
  assert.ok(!service.document('header.xcss').diagnostics.some(d => d.code === 'XC-520'))
})

test('TS constant exports reject private keys and writes without requiring a connection', () => {
  const c = new Compiler()
  c.setFile('a.xcss', 1, '@export $gap = 2px; $private = red;')
  const plan = c.planClassUsage('tsconfig.json', [
    { path: 'tsconfig.json', text: JSON.stringify({ compilerOptions: { strict: true, module: 'esnext', moduleResolution: 'bundler' }, files: ['app.ts'] }) },
    { path: 'app.ts', text: 'import { xConstants as c } from "./a.xcss"; c.gap = "5px"; void c.private;' },
  ])
  assert.ok(plan.diagnostics.some(d => d.code === 'XC-019'), JSON.stringify(plan.diagnostics))
  assert.ok(plan.diagnostics.some(d => d.code === 'XC-020'), JSON.stringify(plan.diagnostics))
  assert.ok(!plan.diagnostics.some(d => d.code === 'XC-011' || d.code === 'XC-012'))
})
