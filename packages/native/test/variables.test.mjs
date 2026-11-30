import { test } from 'node:test'
import assert from 'node:assert/strict'
import { Compiler, LanguageService, formatSource } from '../index.js'

test('compiler exports raw contracts and respects importing-file injection evidence', () => {
  const compiler = new Compiler()
  compiler.setFile('box.xcss', 1, '.box { width: --width; }')
  assert.deepEqual(compiler.compile('box.xcss').diagnostics.map(d => d.code), ['XC-506'])
  const plan = compiler.planClassUsage('tsconfig.json', [
    { path: 'tsconfig.json', text: '{"compilerOptions":{"jsx":"preserve","moduleResolution":"bundler","module":"esnext"},"files":["app.tsx"]}' },
    { path: 'app.tsx', text: 'import { cssVars } from "./box.xcss"; declare global { namespace JSX { interface IntrinsicElements { div: any } } } <div xVars={{ [cssVars.width]: "10px" }} />' },
  ])
  assert.deepEqual(plan.diagnostics, [])
  assert.deepEqual(compiler.compile('box.xcss').diagnostics, [])
  assert.deepEqual(compiler.compile('box.xcss').artifacts[0].cssVars, { width: '--width' })
  compiler.clearClassUsage()
  assert.deepEqual(compiler.compile('box.xcss').diagnostics.map(d => d.code), ['XC-506'])
})

test('global compiler output updates after edits and removal', () => {
  const compiler = new Compiler()
  compiler.setFile('reset.global.xcss', 1, ':root { --theme: red; } .reset { color: --theme; }')
  compiler.setFile('box.xcss', 1, '.box { color: --theme; }')
  assert.deepEqual(compiler.compile('box.xcss').artifacts[0].cssVars, {})
  assert.match(compiler.compileGlobals().artifacts[0].css, /\.reset/)
  compiler.setFile('reset.global.xcss', 2, ':root { --theme: blue; }')
  assert.match(compiler.compileGlobals().artifacts[0].css, /blue/)
  compiler.removeFile('reset.global.xcss', 3)
  assert.deepEqual(compiler.compileGlobals().artifacts, [])
  assert.deepEqual(compiler.compile('box.xcss').diagnostics.map(d => d.code), ['XC-506'])
})

test('raw variable hover, annotations, suppressions, and removed syntax use original ranges', () => {
  const service = new LanguageService()
  service.setFile('box.xcss', 1, '// @xcss-ignore XC-506\n.box { width: (--width as length); }')
  assert.deepEqual(service.document('box.xcss').diagnostics, [])
  const hover = service.hover('box.xcss', { line: 1, character: 16 })
  assert.equal(hover.name, '--width')
  assert.deepEqual(hover.valueType, { kind: 'named', name: 'length' })
  const formatted = formatSource('.box{transition:width (--duration as time) linear;}')
  assert(formatted.text.includes('--duration as time'))
  service.setFile('box.xcss', 2, '@vars { @provided --width = 1px; }')
  assert(service.document('box.xcss').diagnostics.some(d => d.code === 'XC-124'))
})
