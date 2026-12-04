import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import { Compiler } from '../index.js'

const config = { path: 'tsconfig.json', text: '{"compilerOptions":{"strict":true,"jsx":"preserve","module":"esnext","moduleResolution":"bundler"},"files":["app.tsx"]}' }
const prelude = `
import { b } from './button-styles';
import { f } from './form-styles';
${readFileSync(new URL('../../vite-plugin/src/types.ts', import.meta.url), 'utf8')}
declare global { namespace JSX { interface IntrinsicElements { div: any } } }
`
test('native plans drive every compilation path and stale levels are cleared', () => {
  const c = new Compiler()
  c.setFile('button.xcss', 1, '@util paint { color: red; } .root { @:paint; }')
  c.setFile('form.xcss', 1, '@import { paint } from "button"; .root { @:paint; }')
  c.setResolution('form.xcss', 'button', 'button.xcss')
  const plan = c.planClassUsage(config.path, [config, { path: 'button-styles.ts', text: "import styles from './button.xcss'; export const b = styles;" }, { path: 'form-styles.ts', text: "import styles from './form.xcss'; export const f = styles;" }, { path: 'app.tsx', text: prelude + `
function Button(props: { className?: ClassName }) { return <div xClass={[b.root, props.className]}/>; }
function Form() { return <Button className={[[f.root], false, 'global']}/>; }
` }])
  assert.deepEqual(plan.diagnostics, [])
  assert.deepEqual(plan.cascadeLevels, { 'button.xcss': 0, 'form.xcss': 1 })
  for (const bundle of [false, true]) {
    const result = c.compile('form.xcss', false, bundle)
    assert.equal(result.success, true)
    assert.match(result.artifacts[0].css, /@layer layer-0, layer-1;/)
    assert.match(result.artifacts[0].css, /@layer layer-1\s*\{/)
  }
  const utilities = c.compileUtilities(['button.xcss', 'form.xcss'])
  const sharedOrder = c.compile('form.xcss', false, false, true)
  assert.equal(sharedOrder.success, true)
  assert.doesNotMatch(sharedOrder.artifacts[0].css, /@layer layer-0, layer-1;/)
  assert.match(sharedOrder.artifacts[0].css, /@layer layer-1\s*\{/)
  assert.match(utilities.utilities.css, /@layer layer-1/)
  c.clearClassUsage()
  assert.doesNotMatch(c.compile('form.xcss').artifacts[0].css, /layer-1/)
})

test('native rejects style cycles without producing artifacts', () => {
  const c = new Compiler()
  c.setFile('button.xcss', 1, '.root { color: red; }')
  c.setFile('form.xcss', 1, '.root { color: blue; }')
  const plan = c.planClassUsage(config.path, [config, { path: 'button-styles.ts', text: "import styles from './button.xcss'; export const b = styles;" }, { path: 'form-styles.ts', text: "import styles from './form.xcss'; export const f = styles;" }, { path: 'app.tsx', text: prelude + `
function Button(props: { className?: ClassName }) { return <Form className={[b.root, props.className]}/>; }
function Form(props: { className?: ClassName }) { return <Button className={[[f.root], props.className]}/>; }
` }])
  assert.equal(plan.diagnostics.filter(d => d.code === 'XC-010').length, 2)
  for (const result of [c.compile('form.xcss'), c.compileUtilities(['form.xcss']), c.compileGlobals()]) {
    assert.equal(result.success, false)
    assert.deepEqual(result.artifacts, [])
    assert(result.diagnostics.some(d => d.code === 'XC-010'))
  }
})
