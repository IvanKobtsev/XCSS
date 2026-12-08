import { copyFile, mkdir, mkdtemp, symlink, writeFile } from 'node:fs/promises'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { build, createServer } from 'vite'
import { expect, it } from 'vitest'
import xcss from '../src/index.js'
import { createCssId } from '../src/internal.js'
import { compilerTimeout } from './integration-timeouts.js'

async function fixture(linked = false) {
  const parent = fileURLToPath(new URL('../../../target/vite-cascade-tests/', import.meta.url))
  await mkdir(parent, { recursive: true })
  const root = await mkdtemp(join(parent, 'project-'))
  const packageLink = join(root, 'node_modules/@cross-css/vite')
  const packageRoot = linked ? join(root, '.pnpm-store/vite') : packageLink
  await mkdir(join(packageRoot, 'dist'), { recursive: true })
  await copyFile(fileURLToPath(new URL('../package.json', import.meta.url)), join(packageRoot, 'package.json'))
  await copyFile(fileURLToPath(new URL('../src/types.ts', import.meta.url)), join(packageRoot, 'dist/types.d.ts'))
  if (linked) {
    await mkdir(join(root, 'node_modules/@cross-css'), { recursive: true })
    await symlink(packageRoot, packageLink, process.platform === 'win32' ? 'junction' : 'dir')
  }
  await writeFile(join(root, 'tsconfig.json'), '{"compilerOptions":{"strict":true,"jsx":"react","module":"esnext","moduleResolution":"bundler"},"include":["*.tsx"]}')
  await writeFile(join(root, 'entry.js'), 'import("./app.tsx")')
  await writeFile(join(root, 'button.xcss'), '.root.root { color: red; }')
  await writeFile(join(root, 'form.xcss'), '.root { color: blue; }')
  for (const [name, binding] of [['button', 'b'], ['form', 'f'], ['submit', 's']]) {
    await writeFile(join(root, name + '-styles.ts'), `import styles from './${name}.xcss'; export const ${binding} = styles;`)
  }
  await writeFile(join(root, 'app.tsx'), source())
  return root
}
function source(cycle = false) { return `
import { b } from './button-styles';
import { f } from './form-styles';
import type { ClassName } from '@cross-css/vite/types';
declare global { namespace JSX { interface IntrinsicElements { div: any } } }
export function Button(props: { className?: ClassName }) { return ${cycle ? '<Form className={b.root}/>' : '<div xClass={[b.root, props.className]}/>'}; }
export function Form(props: { className?: ClassName }) { return <Button className={f.root}/>; }
` }
it('plans lazy production styles before either module is emitted', async () => {
  const root = await fixture()
  const result = await build({ root, configFile: false, logLevel: 'silent', plugins: [xcss()], resolve: { alias: { '@cross-css/vite/react': fileURLToPath(new URL('../src/react/index.ts', import.meta.url)) } }, build: { write: false, minify: false, cssMinify: false, rollupOptions: { input: join(root, 'entry.js') } } })
  const outputs = (Array.isArray(result) ? result : [result]).flatMap(result => 'output' in result ? result.output : [])
  const css = outputs.flatMap(o => o.type === 'asset' && o.fileName.endsWith('.css') ? [String(o.source)] : []).join('\n')
  expect(css).toContain('@layer layer-0, layer-1;')
  expect(css.match(/@layer layer-0, layer-1;/g)).toHaveLength(1)
  expect(css.indexOf('@layer layer-0, layer-1;')).toBeLessThan(css.search(/@layer layer-[01]\s*\{/))
  expect(css).toMatch(/@layer layer-1\s*\{/)
}, compilerTimeout)
it('shares the ordering sheet between separate lazy CSS chunks', async () => {
  const root = await fixture()
  await writeFile(join(root, 'entry.js'), 'import("./button-entry.js"); import("./form-entry.js");')
  await writeFile(join(root, 'button-entry.js'), 'import "./button.xcss";')
  await writeFile(join(root, 'form-entry.js'), 'import "./form.xcss";')
  const result = await build({ root, configFile: false, logLevel: 'silent', plugins: [xcss()], build: { write: false, minify: false, cssMinify: false, rollupOptions: { input: join(root, 'entry.js') } } })
  const outputs = (Array.isArray(result) ? result : [result]).flatMap(result => 'output' in result ? result.output : [])
  const sheets = outputs.flatMap(o => o.type === 'asset' && o.fileName.endsWith('.css') ? [{ file: o.fileName, css: String(o.source) }] : [])
  const order = sheets.filter(sheet => sheet.css.includes('@layer layer-0, layer-1;'))
  expect(order).toHaveLength(1)
  expect(order[0].css.trim()).toBe('@layer layer-0, layer-1;')
  expect(sheets.filter(sheet => /@layer layer-[01]\s*\{/.test(sheet.css))).toHaveLength(2)
  const entry = outputs.find(o => o.type === 'chunk' && o.isEntry)
  expect(entry?.type === 'chunk' ? entry.code : '').toContain(order[0].file)
}, compilerTimeout)
// Initial planning, cycle detection, and recovery each analyze the TS project.
it('replans dev CSS after TSX changes and rejects cycles', async () => {
  const root = await fixture()
  const server = await createServer({ root, configFile: false, logLevel: 'silent', plugins: [xcss()], server: { middlewareMode: true } })
  const cssId = createCssId(join(root, 'form.xcss').replaceAll('\\', '/'))
  try {
    const layerId = join(root, '__xcss_layers.css').replaceAll('\\', '/')
    const module = await server.pluginContainer.load((await server.pluginContainer.resolveId(join(root, 'form.xcss')))?.id!)
    const moduleCode = typeof module === 'string' ? module : module?.code ?? ''
    expect(moduleCode.split('\n')[0]).toBe('import ' + JSON.stringify(layerId) + ';')
    const layers = await server.pluginContainer.load(layerId)
    expect(typeof layers === 'string' ? layers : layers?.code).toBe('@layer layer-0, layer-1;\n')
    const css = await server.pluginContainer.load(cssId)
    expect(typeof css === 'string' ? css : css?.code).toMatch(/@layer layer-1\s*\{/)
    expect(typeof css === 'string' ? css : css?.code).not.toContain('@layer layer-0, layer-1;')
    await writeFile(join(root, 'app.tsx'), source(true))
    const plugin = server.config.plugins.find(p => p.name === 'cross-css')!
    ;(plugin.handleHotUpdate as Function)({ file: join(root, 'app.tsx'), modules: [], server })
    await expect(server.pluginContainer.load(cssId)).rejects.toThrow(/Circular style passing/)
    await writeFile(join(root, 'app.tsx'), source().replace('<Button className={f.root}/>', '<div xClass={f.root}/>'))
    ;(plugin.handleHotUpdate as Function)({ file: join(root, 'app.tsx'), modules: [], server })
    const updated = await server.pluginContainer.load(cssId)
    expect(typeof updated === 'string' ? updated : updated?.code).not.toContain('layer-1')
    const updatedLayers = await server.pluginContainer.load(layerId)
    expect(typeof updatedLayers === 'string' ? updatedLayers : updatedLayers?.code).toBe('@layer layer-0;\n')
  } finally { await server.close() }
}, 3 * compilerTimeout)

it('resolves typed component passes through path aliases and barrel exports', async () => {
  const root = await fixture()
  await writeFile(join(root, 'tsconfig.json'), '{"compilerOptions":{"strict":true,"jsx":"react","module":"esnext","moduleResolution":"bundler","paths":{"@ui":["./barrel.ts"]}},"include":["*.tsx"]}')
  await writeFile(join(root, 'button.tsx'), `import styles from './button.xcss'; import type { ClassName } from '@cross-css/vite/types'; export function Button(props: { className?: ClassName }) { return <div xClass={[styles.root, props.className]}/>; }`)
  await writeFile(join(root, 'barrel.ts'), 'export { Button as Wrapped } from "./button";')
  await writeFile(join(root, 'app.tsx'), `import { Wrapped } from '@ui'; import styles from './form.xcss'; export function Form() { return <Wrapped className={styles.root}/>; }`)
  const server = await createServer({ root, configFile: false, logLevel: 'silent', plugins: [xcss()], server: { middlewareMode: true } })
  try {
    const result = await server.pluginContainer.load(createCssId(join(root, 'form.xcss').replaceAll('\\', '/')))
    expect(typeof result === 'string' ? result : result?.code).toMatch(/@layer layer-1\s*\{/)
  } finally { await server.close() }
}, compilerTimeout)

it('tracks composed ClassName props from linked packages in development and production', async () => {
  const root = await fixture(true)
  await writeFile(join(root, 'submit.xcss'), '.root { color: green; }')
  await writeFile(join(root, 'app.tsx'), `
import type { ClassName } from '@cross-css/vite/types';
import { b } from './button-styles';
import { s } from './submit-styles';
import { f } from './form-styles';
export function Button(props: { class?: ClassName }) { return <button xClass={[b.root, props.class]}/>; }
export function SubmitButton(props: { class?: ClassName }) { return <Button class={[s.root, [props.class, false]]}/>; }
export function Wrapper(props: { class?: ClassName }) { return <SubmitButton {...props}/>; }
export function Form() { const classes: ClassName = [[f.root], 'global', null]; return <Wrapper class={classes}/>; }
`)
  const config = { root, configFile: false as const, logLevel: 'silent' as const, plugins: [xcss()] }
  const server = await createServer({ ...config, server: { middlewareMode: true } })
  try {
    for (const [file, level] of [['button', 0], ['submit', 1], ['form', 2]] as const) {
      const css = await server.pluginContainer.load(createCssId(join(root, `${file}.xcss`).replaceAll('\\', '/')))
      expect(typeof css === 'string' ? css : css?.code).toMatch(new RegExp(`@layer layer-${level}\\s*\\{`))
    }
  } finally { await server.close() }
  const result = await build({ ...config, plugins: [xcss()], resolve: { alias: { '@cross-css/vite/react': fileURLToPath(new URL('../src/react/index.ts', import.meta.url)) } }, build: { write: false, minify: false, cssMinify: false, rollupOptions: { input: join(root, 'entry.js') } } })
  const outputs = (Array.isArray(result) ? result : [result]).flatMap(result => 'output' in result ? result.output : [])
  const css = outputs.flatMap(o => o.type === 'asset' && o.fileName.endsWith('.css') ? [String(o.source)] : []).join('\n')
  expect(css).toContain('@layer layer-0, layer-1, layer-2;')
  for (const level of [0, 1, 2]) expect(css).toMatch(new RegExp(`@layer layer-${level}\\s*\\{`))
}, compilerTimeout)
