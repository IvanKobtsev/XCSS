import assert from 'node:assert/strict'
import test from 'node:test'
import { Compiler, LanguageService, inspect } from '../index.js'

const source = '@variants ButtonStatus from "./dto.ts" as Status; .Button { &.selected { color: red; } &.inactive { @not-implemented; } }'

test('inspects variant sources separately from stylesheet imports', () => {
  assert.deepEqual(inspect(source), { imports: [], variantSources: ['./dto.ts'] })
})

test('compiler resolves imported contracts without class planning and clears stale results', () => {
  const c = new Compiler()
  c.setFile('button.xcss', 1, source)
  c.setTypescriptSources(null, [{ path: 'dto.ts', text: "export type ButtonStatus = 'selected' | 'inactive';" }])
  const complete = c.compile('button.xcss')
  assert.equal(complete.success, true)
  assert.equal(complete.diagnostics.length, 0)
  assert(complete.artifacts[0].classes.inactive)
  assert(!complete.artifacts[0].css.includes('@not-implemented'))
  assert(complete.artifacts[0].sourceDependencies.includes('dto.ts'))
  c.setTypescriptSources(null, [{ path: 'dto.ts', text: "export type ButtonStatus = 'selected' | 'missing';" }])
  const missing = c.compile('button.xcss')
  assert.equal(missing.success, true)
  assert.equal(missing.diagnostics[0].code, 'XC-518')
  assert.equal(missing.diagnostics[0].severity, 'warning')
  c.setTypescriptSources(null, [])
  assert.equal(c.compile('button.xcss').diagnostics[0].code, 'XC-515')
  c.setFile('button.xcss', 2, '.a { @not-implemented; }')
  assert.equal(c.compile('button.xcss').diagnostics.length, 0)
})

test('external variants preserve exact types and skip missing classes in runtime mappings', () => {
  const c = new Compiler()
  c.setFile('button.xcss', 1, source)
  const config = { path: 'tsconfig.json', text: JSON.stringify({ compilerOptions: { strict: true, module: 'esnext', moduleResolution: 'bundler', jsx: 'preserve' }, files: ['app.tsx'] }) }
  const app = { path: 'app.tsx', text: `import styles, { type Variants } from './button.xcss';
declare global { namespace JSX { interface IntrinsicElements { div: any } } }
const status: Variants<'Status'> = 'selected'; const element = <div xVariant={status} />;` }
  const dto = { path: 'dto.ts', text: "export type ButtonStatus = 'selected' | 'inactive' | 'missing';" }
  const plan = c.planClassUsage(config.path, [config, app, dto])
  assert(!plan.diagnostics.some(d => d.severity === 'error'), JSON.stringify(plan.diagnostics))
  assert(plan.sites.flatMap(site => site.origins).every(origin => origin.className !== 'missing'))
  const service = new LanguageService()
  service.setFile('button.xcss', 1, source)
  service.setTypescriptProject(config.path)
  for (const file of [config, dto, { ...app, text: app.text.replace("= 'selected'", "= 'wrong'") }]) service.setTypescriptFile(file.path, 1, file.text)
  assert(service.document('app.tsx').diagnostics.some(d => d.code === 'XC-003'))
})
