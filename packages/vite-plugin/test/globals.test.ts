import { mkdtemp, readFile, rename, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { build, createServer, normalizePath } from 'vite'
import { expect, it } from 'vitest'
import xcss from '../src/index.js'
import { compilerTimeout } from './integration-timeouts.js'

it('loads global files without any XCSS import and emits them before module CSS once', async () => {
  const root = await mkdtemp(join(tmpdir(), 'xcss-globals-'))
  try {
    await writeFile(join(root, 'index.html'), '<html><head></head><body><script type="module" src="/app.ts"></script></body></html>')
    await writeFile(join(root, 'app.ts'), 'document.body.dataset.ready = "yes"')
    await writeFile(join(root, 'a-reset.global.xcss'), ':root { --theme: red; } .reset { margin: 0; }')
    await writeFile(join(root, 'z-theme.global.xcss'), ':root { --theme: blue; }')
    const config = { root, configFile: false as const, logLevel: 'silent' as const, plugins: [xcss()] }
    const server = await createServer({ ...config, server: { middlewareMode: true } })
    try {
      const html = await server.transformIndexHtml('/', await readFile(join(root, 'index.html'), 'utf8'))
      expect(html).toContain('html-proxy')
      const app = await server.transformRequest('/app.ts')
      expect(app?.code).toContain('__xcss_globals__.css')
      const sheet = await server.transformRequest(normalizePath(join(server.config.root, '__xcss_globals__.css')))
      expect(sheet?.code).toContain('--theme: red')
      expect(sheet?.code).toContain('.reset {')
    } finally { await server.close() }
    const result = await build({ ...config, plugins: [xcss()], build: { write: false, minify: false, cssMinify: false } })
    const outputs = (Array.isArray(result) ? result : [result]).flatMap(result => 'output' in result ? result.output : [])
    const css = outputs.flatMap(file => file.type === 'asset' && file.fileName.endsWith('.css') ? [file.source] : []).join('\n')
    expect(css).toContain('.reset {')
    expect(css.indexOf('--theme: red')).toBeLessThan(css.indexOf('--theme: blue'))
    await writeFile(join(root, 'app.ts'), 'import "./a-reset.global.xcss"; import { styles } from "./box.xcss"; document.body.className = styles.box')
    await writeFile(join(root, 'box.xcss'), '.box { color: --theme; }')
    const second = await build({ ...config, plugins: [xcss()], build: { write: false, minify: false, cssMinify: false } })
    const files = (Array.isArray(second) ? second : [second]).flatMap(result => 'output' in result ? result.output : [])
    const styles = files.flatMap(file => file.type === 'asset' && file.fileName.endsWith('.css') ? [file.source] : []).join('\n')
    expect(styles.match(/--theme: red/g)).toHaveLength(1)
    expect(styles.indexOf('.reset')).toBeLessThan(styles.indexOf('.box_'))
  } finally { await rm(root, { recursive: true, force: true }) }
}, compilerTimeout)

it('refreshes automatic globals when files are added, edited, renamed, and removed', async () => {
  const root = await mkdtemp(join(tmpdir(), 'xcss-global-updates-'))
  const plugin = xcss()
  const server = await createServer({ root, configFile: false, logLevel: 'silent', plugins: [plugin], server: { middlewareMode: true } })
  try {
    const app = join(root, 'app.ts')
    const global = join(root, 'theme.global.xcss')
    await writeFile(app, 'export const ready = true')
    expect((await server.transformRequest('/app.ts'))?.code).not.toContain('__xcss_globals__.css')
    const invalidate = (file: string) => (plugin.handleHotUpdate as Function)({ file, modules: [], server })
    await writeFile(global, ':root { --theme: red; }')
    invalidate(global)
    expect((await server.transformRequest('/app.ts'))?.code).toContain('__xcss_globals__.css')
    const sheet = normalizePath(join(server.config.root, '__xcss_globals__.css'))
    expect((await server.transformRequest(sheet))?.code).toContain('--theme: red')
    await writeFile(global, ':root { --theme: blue; }')
    invalidate(global)
    expect((await server.transformRequest(sheet))?.code).toContain('--theme: blue')
    const ordinary = join(root, 'theme.xcss')
    await rename(global, ordinary)
    invalidate(global)
    expect((await server.transformRequest('/app.ts'))?.code).not.toContain('__xcss_globals__.css')
    expect((await server.transformRequest(sheet))?.code).not.toContain('--theme: blue')
    await rename(ordinary, global)
    invalidate(global)
    expect((await server.transformRequest(sheet))?.code).toContain('--theme: blue')
    await rm(global)
    invalidate(global)
    expect((await server.transformRequest(sheet))?.code).not.toContain('--theme: blue')
  } finally {
    await server.close()
    await rm(root, { recursive: true, force: true })
  }
}, compilerTimeout)
