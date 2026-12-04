import { mkdtemp, rm, writeFile } from 'node:fs/promises'
import { join } from 'node:path'
import { build, createServer } from 'vite'
import { expect, it } from 'vitest'
import xcss from '../src/index.js'
import { constantsImports } from '../src/connection.js'
import { compilerTimeout } from './integration-timeouts.js'

it('rewrites only constants-only value imports, preserving aliases and mixed imports', () => {
  expect(constantsImports('import { xConstants as c, type Variants } from "@/a.xcss";', 'app.ts'))
    .toContain('"@/a.xcss?xcss-constants"')
  for (const code of ['import styles, { xConstants } from "./a.xcss";', 'import type { xConstants } from "./a.xcss";', 'const text = "import { xConstants } from x.xcss";']) {
    expect(constantsImports(code, 'app.ts')).toBe(code)
  }
})

it('loads values without source-module CSS in dev/build, and retains CSS for mixed imports', async () => {
  // Vite disallows Windows short-name paths, which can occur in os.tmpdir().
  const root = await mkdtemp(join(process.cwd(), 'xcss-constants-'))
  try {
    await writeFile(join(root, 'index.html'), '<html><body><script type="module" src="/app.ts"></script></body></html>')
    await writeFile(join(root, 'theme.xcss'), '@export $header-height = 20px; $private = red; @export $image = url("./image.svg"); .never-loaded { color: red; }')
    await writeFile(join(root, 'image.svg'), '<svg xmlns="http://www.w3.org/2000/svg"/>')
    await writeFile(join(root, 'app.ts'), 'import { xConstants as header } from "./theme.xcss"; document.body.dataset.height = header.headerHeight; document.body.style.backgroundImage = header.image;')
    const config = { root, configFile: false as const, logLevel: 'silent' as const, plugins: [xcss()] }
    const server = await createServer({ ...config, server: { middlewareMode: true } })
    try {
      await server.transformIndexHtml('/', '<html><body></body></html>')
      const app = await server.transformRequest('/app.ts')
      expect(app?.code).toContain('xcss-constants')
      const map = app?.map
      expect(map && 'sourcesContent' in map ? map.sourcesContent?.join('\n') : '').toContain('from "./theme.xcss"')
      const constants = await server.transformRequest('/theme.xcss?xcss-constants')
      expect(constants?.code).toContain('headerHeight')
      expect(constants?.code).not.toContain('never-loaded')
      expect(constants?.code).not.toContain('__xcss_layers')
      expect(constants?.code).toContain('image.svg')
    } finally { await server.close() }
    const run = async () => {
      const result = await build({ ...config, plugins: [xcss()], build: { write: false, minify: false, cssMinify: false, assetsInlineLimit: 0 } })
      return (Array.isArray(result) ? result : [result]).flatMap(result => 'output' in result ? result.output : [])
    }
    const files = await run()
    expect(files.some(file => file.fileName.endsWith('.css'))).toBe(false)
    expect(files.some(file => file.fileName.endsWith('.svg'))).toBe(true)
    expect(files.filter(file => file.type === 'chunk').map(file => file.code).join('\n')).toContain('20px')
    await writeFile(join(root, 'app.ts'), 'import styles, { xConstants } from "./theme.xcss"; document.body.className = styles["never-loaded"]; document.body.dataset.height = xConstants.headerHeight;')
    const mixed = await run()
    expect(mixed.flatMap(file => file.type === 'asset' && file.fileName.endsWith('.css') ? [file.source] : []).join('\n')).toContain('never-loaded')
  } finally { await rm(root, { recursive: true, force: true }) }
}, compilerTimeout)
