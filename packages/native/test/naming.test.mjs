import { test } from 'node:test'
import assert from 'node:assert/strict'
import { mkdtempSync, writeFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { Compiler, LanguageService } from '../index.js'

test('xClass positions do not allocate names or change CSS', () => {
  const compiler = new Compiler()
  compiler.setFile('a.xcss', 1, '.a { color: red; } .b { color: blue; }')
  const before = compiler.compile('a.xcss').artifacts[0]
  const plan = tuple => compiler.planClassUsage('tsconfig.json', [
    { path: 'tsconfig.json', text: JSON.stringify({ compilerOptions: { strict: true, jsx: 'preserve', module: 'esnext', moduleResolution: 'bundler' }, files: ['app.tsx'] }) },
    { path: 'app.tsx', text: `import styles from './a.xcss'; const element = <div xClass={${tuple}} />;` },
  ])
  for (const tuple of ['[styles.a, styles.b]', '[styles.b, false, styles.a]']) {
    const result = plan(tuple)
    assert.equal(result.diagnostics.length, 0)
    assert.equal(result.sites.length, 0)
    const after = compiler.compile('a.xcss').artifacts[0]
    assert.deepEqual(after.classes, before.classes)
    assert.equal(after.css, before.css)
  }
})

test('project configuration controls scoped names and invalidates allocations', () => {
  const root = mkdtempSync(join(tmpdir(), 'xcss-names-'))
  try {
    writeFileSync(join(root, 'xcss.config.json'), JSON.stringify({ suffixLength: 4 }))
    const compiler = new Compiler()
    assert.ok(compiler.configureProject(root).some(path => path.endsWith('xcss.config.json')))
    compiler.setFile('z.xcss', 1, '.button { color: red; }')
    assert.equal(compiler.compile('z.xcss').artifacts[0].classes.button, 'button_0000')
    compiler.setFile('a.xcss', 1, '.button { color: blue; }')
    assert.equal(compiler.compile('z.xcss').artifacts[0].classes.button, 'button_0001')
    compiler.removeFile('a.xcss', 2)
    assert.equal(compiler.compile('z.xcss').artifacts[0].classes.button, 'button_0000')
    writeFileSync(join(root, 'xcss.config.json'), JSON.stringify({ suffixLength: 3 }))
    compiler.configureProject(root)
    assert.equal(compiler.compile('z.xcss').artifacts[0].classes.button, 'button_000')
  } finally { rmSync(root, { recursive: true, force: true }) }
})

test('project naming conventions validate all categories and reload without source edits', () => {
  const root = mkdtempSync(join(tmpdir(), 'xcss-conventions-'))
  try {
    const config = join(root, 'xcss.config.json')
    const compiler = new Compiler()
    compiler.configureProject(root)
    compiler.setFile('a.xcss', 1, '@export $header-height = 2px; .ButtonRoot { $:is-selected { color: red; } } @variants button-kind: .ButtonRoot;')
    assert.equal(compiler.compile('a.xcss').success, false)
    writeFileSync(config, JSON.stringify({ namingConventions: { constants: 'kebab-case', states: 'kebab-case', variantGroups: 'kebab-case' } }))
    compiler.configureProject(root)
    assert.equal(compiler.compile('a.xcss').success, true)
    assert.equal(compiler.compileConstants('a.xcss').values.headerHeight, '2px')
    writeFileSync(config, JSON.stringify({ namingConventions: { classes: 'kebab-case' } }))
    compiler.configureProject(root)
    assert.equal(compiler.compile('a.xcss').success, false)
    writeFileSync(config, JSON.stringify({ namingConventions: { classes: 'unknown' } }))
    assert.throws(() => compiler.configureProject(root), /namingConventions.classes/)
  } finally { rmSync(root, { recursive: true, force: true }) }
})

test('language service conventions replace settings and expose stable errors', () => {
  const service = new LanguageService()
  service.setFile('a.xcss', 1, '.ButtonRoot {} .button-label {}')
  const names = () => service.document('a.xcss').diagnostics.filter(d => d.code === 'XC-221')
  assert.equal(names().length, 1)
  assert.equal(names()[0].severity, 'error')
  service.setNamingConventions({ classes: 'kebab-case' })
  assert.equal(names().length, 1)
  assert.equal(names()[0].location.range.start.character, 1)
  service.setNamingConventions({})
  assert.equal(names()[0].location.range.start.character, 16)
  assert.throws(() => service.setNamingConventions({ states: 'unknown' }), /namingConventions.states/)
})

test('state plans and generated attributes follow reconfigured selector spelling', () => {
  const root = mkdtempSync(join(tmpdir(), 'xcss-state-conventions-'))
  try {
    const compiler = new Compiler()
    const config = join(root, 'xcss.config.json')
    const project = [
      { path: 'tsconfig.json', text: JSON.stringify({ compilerOptions: { strict: true, jsx: 'preserve', module: 'esnext', moduleResolution: 'bundler' }, files: ['app.tsx'] }) },
      { path: 'app.tsx', text: "import styles from './a.xcss'; declare global { namespace JSX { interface IntrinsicElements { div: any } } } <div xState={{ isSelected: true, loadPhase: 'in-progress' }} />;" },
    ]
    for (const [convention, key, phase] of [['camelCase', 'isSelected', 'loadPhase'], ['kebab-case', 'is-selected', 'load-phase']]) {
      writeFileSync(config, JSON.stringify({ namingConventions: { states: convention } }))
      compiler.configureProject(root)
      compiler.setFile('a.xcss', convention === 'camelCase' ? 1 : 2, `.Root { $:${key} { color: red; } $:${phase}--in-progress { opacity: .8; } }`)
      const plan = compiler.planClassUsage('tsconfig.json', project)
      assert.deepEqual(plan.diagnostics, [])
      const result = compiler.compile('a.xcss')
      assert.equal(result.success, true, JSON.stringify(result.diagnostics))
      const artifact = result.artifacts[0]
      assert.equal(artifact.stateConvention, convention)
      assert.deepEqual(Object.keys(artifact.stateAttributes).sort(), [key, `${phase}--in-progress`].sort())
      for (const attribute of Object.values(artifact.stateAttributes)) assert(artifact.css.includes(attribute))
    }
  } finally { rmSync(root, { recursive: true, force: true }) }
})
