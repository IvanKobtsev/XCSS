import { mkdir, mkdtemp, writeFile, unlink } from 'node:fs/promises'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { normalizePath } from 'vite'
import { expect, test } from 'vitest'
import xcss from '../src/index.js'
import { createCssId } from '../src/internal.js'
import { compilerTimeout } from './integration-timeouts.js'

async function fixture(configured: boolean) {
  const parent = fileURLToPath(new URL('../../../target/vite-imported-variants/', import.meta.url))
  await mkdir(parent, { recursive: true })
  const root = await mkdtemp(join(parent, 'project-'))
  await mkdir(join(root, 'src'))
  const dto = join(root, 'src/dto.ts')
  const css = join(root, 'button.xcss')
  await writeFile(dto, "export type Status = 'selected' | 'inactive';")
  const source = `@variants Status from '${configured ? '@/dto.ts' : './src/dto.ts'}' as State; .Button { &.selected { color: red; } &.inactive { @not-implemented; } }`
  await writeFile(css, source)
  const code = `import styles, { type Variants } from './button.xcss';
declare global { namespace JSX { interface IntrinsicElements { div: any } } }
declare const state: Variants<'State'>; export const view = <div xVariant={state} />;`
  await writeFile(join(root, 'app.tsx'), code)
  if (configured) await writeFile(join(root, 'tsconfig.json'), JSON.stringify({ compilerOptions: {
    strict: true, module: 'esnext', moduleResolution: 'bundler', jsx: 'preserve', paths: { '@/*': ['./src/*'] },
  }, files: ['app.tsx'] }))
  return { root, dto, css, code }
}

for (const framework of ['react', 'solid'] as const) test(`${framework} maps imported variant strings and refreshes source dependencies`, async () => {
  const { root, dto, css, code } = await fixture(true)
  const plugin = xcss(framework)
  ;(plugin.configResolved as Function)({ root, command: 'serve', base: '/', build: { assetsDir: 'assets', outDir: 'dist' } })
  const watched: string[] = []
  const warnings: string[] = []
  const context = { addWatchFile(file: string) { watched.push(normalizePath(file)) }, warn(warning: { message: string }) { warnings.push(warning.message) }, error(error: { message: string }) { throw new Error(error.message) } }
  const transform = () => (plugin.transform as Function).call(context, code, normalizePath(join(root, 'app.tsx')))
  const first = await transform()
  expect(first.code).toContain('__xcssResolveVariants')
  expect(first.code).toContain('["inactive","inactive_')
  expect(first.code).toContain('["selected","selected_')
  expect(watched).toContain(normalizePath(dto))
  await writeFile(dto, "export type Status = 'selected' | 'pending';")
  ;(plugin.buildStart as Function).call(context)
  const updated = await transform()
  expect(updated.code).not.toContain('["inactive","inactive_')
  expect(updated.code).not.toContain('["pending",')
  await (plugin.load as Function).call(context, createCssId(normalizePath(css)))
  expect(warnings.some(warning => warning.includes("'pending'"))).toBe(true)
}, compilerTimeout)

test('relative imports without tsconfig and missing sources remain advisory', async () => {
  const { root, dto, css } = await fixture(false)
  const plugin = xcss()
  ;(plugin.configResolved as Function)({ root, command: 'serve', base: '/', build: { assetsDir: 'assets', outDir: 'dist' } })
  const warnings: string[] = []
  const context = { addWatchFile() {}, warn(warning: { message: string }) { warnings.push(warning.message) }, error(error: { message: string }) { throw new Error(error.message) } }
  const load = () => (plugin.load as Function).call(context, createCssId(normalizePath(css)))
  const output = await load()
  expect(output.code).not.toContain('@not-implemented')
  expect(warnings).toEqual([])
  await unlink(dto)
  ;(plugin.buildStart as Function).call(context)
  await load()
  expect(warnings.some(warning => warning.includes('Cannot resolve variant source'))).toBe(true)
  await writeFile(dto, "export type Status = 'selected' | 'inactive';")
  warnings.length = 0
  ;(plugin.buildStart as Function).call(context)
  await load()
  expect(warnings).toEqual([])
}, compilerTimeout)
