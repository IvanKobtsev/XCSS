import assert from 'node:assert/strict'
import test from 'node:test'
import { Compiler } from '../index.js'

test('custom state metadata agrees with readable, minified and bundled CSS', () => {
  const compiler = new Compiler()
  const source = '.Button { $:selected:hover { color: red; } $:phase--draft { opacity: .8; } }'
  compiler.setFile('a.xcss', 1, source)
  compiler.setFile('b.xcss', 1, source)
  for (const [minify, bundle] of [[false, false], [true, false], [false, true]]) {
    const result = compiler.compile('a.xcss', minify, bundle)
    assert.equal(result.success, true, JSON.stringify(result.diagnostics))
    const artifact = result.artifacts[0]
    assert.deepEqual(Object.keys(artifact.stateAttributes).sort(), ['phase--draft', 'selected'])
    assert(artifact.css.includes('.Button_000[' + artifact.stateAttributes.selected))
    assert(artifact.css.includes('[' + artifact.stateAttributes['phase--draft']))
    assert(JSON.parse(artifact.sourceMap).sources.includes('a.xcss'))
    assert(!artifact.css.includes('$:'))
  }
  assert.notEqual(compiler.compile('a.xcss').artifacts[0].stateAttributes.selected,
    compiler.compile('b.xcss').artifacts[0].stateAttributes.selected)
})

test('unknown states fail planned compilation and edits clear stale contracts', () => {
  const compiler = new Compiler()
  compiler.setFile('a.xcss', 1, '.Button { $:phase--draft { color: red; } }')
  const config = { path: 'tsconfig.json', text: '{"compilerOptions":{"strict":true,"jsx":"preserve","module":"esnext","moduleResolution":"bundler"},"files":["app.tsx"]}' }
  const source = { path: 'app.tsx', text: "import styles from './a.xcss'; declare global { namespace JSX { interface IntrinsicElements { div: any } } } <div xState={{ phase: 'published' }} />;" }
  const plan = compiler.planClassUsage(config.path, [config, source])
  assert(plan.diagnostics.some(d => d.code === 'XC-016'))
  assert.equal(compiler.compile('a.xcss').success, false)
  const good = compiler.planClassUsage(config.path, [config, { ...source, text: source.text.replace('published', 'draft') }])
  assert.deepEqual(good.diagnostics, [])
  assert.equal(compiler.compile('a.xcss').success, true)
  compiler.clearClassUsage()
  assert.equal(compiler.compile('a.xcss').success, true)
})
