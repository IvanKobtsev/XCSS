import ts from 'typescript'
import { mkdir, mkdtemp, writeFile } from 'node:fs/promises'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { createServer } from 'vite'
import { expect, it } from 'vitest'
import xcss from '../src/index.js'
import * as runtime from '../src/react/index.js'
import { transformReact } from '../src/react-transform.js'
import { solidProps } from '../src/solidjs.js'
import { defaultXcssImports } from '../src/connection.js'
import { compilerTimeout } from './integration-timeouts.js'

it('maps the final React spread value and preserves expression evaluation and custom components', () => {
  const source = `
    export const log = [];
    const value = (name, result) => (log.push(name), result);
    export const original = { boxHeight: '1px' };
    export const element = <div xVars={original} {...value('spread', { xVars: { boxHeight: '20px' } })}
      style={value('style', { '--height_abc': '2px', color: 'red' })} />;
    export const fallback = <div {...{ xVars: original }} key="after" />;
    function Component(props) { return props; }
    export const component = <Component xVars={original} />;
  `
  const code = transformReact(source, 'app.tsx', { boxHeight: '--height_abc' })!.code
  const js = ts.transpileModule(code, { compilerOptions: { module: ts.ModuleKind.CommonJS, jsx: ts.JsxEmit.ReactJSX, target: ts.ScriptTarget.ESNext } }).outputText
  const exports: Record<string, any> = {}
  new Function('require', 'exports', js)((id: string) => {
    if (id === '@cross-css/vite/react') return runtime
    if (id === 'react/jsx-runtime') return { jsx: (type: unknown, props: unknown) => ({ type, props }) }
    throw new Error(id)
  }, exports)
  expect(exports.log).toEqual(['spread', 'style'])
  expect(exports.element.props.style).toEqual({ '--height_abc': '20px', color: 'red' })
  expect(exports.element.props).not.toHaveProperty('xVars')
  expect(exports.fallback.props.style).toEqual({ '--height_abc': '1px' })
  expect(exports.fallback.key).toBe('after')
  expect(exports.original).toEqual({ boxHeight: '1px' })
  expect(exports.component.props.xVars).toBe(exports.original)
})

it('maps Solid aliases reactively after spread precedence and keeps raw style properties', () => {
  let values = { boxHeight: '2px' }
  const original = { xVars: { boxHeight: '1px' }, style: { '--height_abc': '0px', color: 'red' } }
  const props = solidProps([original, () => ({ xVars: values })], { boxHeight: '--height_abc' })
  expect(props.style).toEqual({ '--height_abc': '2px', color: 'red' })
  values = { boxHeight: '3px' }
  expect(props.style).toEqual({ '--height_abc': '3px', color: 'red' })
  expect(original.xVars).toEqual({ boxHeight: '1px' })
  expect(Object.keys(props)).not.toContain('xVars')
})

it('distinguishes default value bindings from named, type-only and query imports', () => {
  expect(defaultXcssImports(`
    import styles, { type Variants } from './a.xcss';
    import { default as alias } from './a.xcss';
    import type other from './b.xcss';
    import { xConstants } from './b.xcss';
    import './c.xcss';
    import css from './c.xcss?inline';
  `, 'app.tsx')).toEqual(['./a.xcss', './a.xcss'])
})

it('enforces connections without a tsconfig and updates alias names through HMR', async () => {
  const parent = fileURLToPath(new URL('../../../target/vite-connection-tests/', import.meta.url))
  await mkdir(parent, { recursive: true })
  const root = await mkdtemp(join(parent, 'project-'))
  await writeFile(join(root, 'a.xcss'), '@vars { --box-height: length; } .box { height: --box-height; }')
  await writeFile(join(root, 'b.xcss'), '.box {}')
  const path = join(root, 'app.tsx')
  const source = "import styles from './a.xcss'; export const element = <div xVars={{ boxHeight: '20px' }} />"
  await writeFile(path, source)
  const server = await createServer({ root, configFile: false, plugins: [xcss()], logLevel: 'silent', server: { middlewareMode: true } })
  try {
    const plugin = server.config.plugins.find(p => p.name === 'cross-css')!
    const refresh = (file: string) => (plugin.handleHotUpdate as Function)({ file, modules: [], server })
    const context = {
      addWatchFile() {}, warn() {},
      error(error: string | { message: string }): never { throw new Error(typeof error === 'string' ? error : error.message) },
      resolve: (specifier: string, importer: string, options: object) => server.pluginContainer.resolveId(specifier, importer, options),
    }
    const transform = (code: string) => (plugin.transform as Function).call(context, code, path)
    const first = await transform(source)
    expect(first?.code).toContain('boxHeight')
    expect(first?.code).toMatch(/--box-height_[a-z0-9]{3}/)
    expect(first?.code).toContain('createXcssRuntime')
    await expect(transform("import a from './a.xcss'; import b from './b.xcss'; export const x = 1")).rejects.toThrow(/only one/)
    await expect(transform('export const element = <div xVars={null} />')).rejects.toThrow(/default-imported/)
    await expect(transform('export const element = <div xState={null} />')).rejects.toThrow(/default-imported/)
    await expect(transform('const props = { xState: { selected: true } }; export const element = <div {...props} />')).rejects.toThrow(/default-imported/)
    await expect(transform('const props = { xVars: {} }; export const element = <div {...props} />')).rejects.toThrow(/default-imported/)
    const cssPath = join(root, 'a.xcss')
    await writeFile(cssPath, '@vars { --panel-height: length; } .box { height: --panel-height; }')
    refresh(cssPath)
    const changed = await transform(source.replace('boxHeight', 'panelHeight'))
    expect(changed?.code).toContain('panelHeight')
    expect(changed?.code).not.toContain('boxHeight')
    await writeFile(join(root, 'b.xcss'), '@vars { --other-height: length; } .box {}')
    refresh(join(root, 'b.xcss'))
    const newOwner = await transform(source.replace('./a.xcss', './b.xcss').replace('boxHeight', 'otherHeight'))
    expect(newOwner?.code).toContain('otherHeight')
    expect(newOwner?.code).not.toContain('panelHeight')
    const resolved = await server.pluginContainer.resolveId(join(root, 'a.xcss'))
    const module = await server.pluginContainer.load(resolved!.id)
    const code = typeof module === 'string' ? module : module!.code
    expect(code).toContain('export default')
    expect(code).not.toContain('export const styles')
    expect(code).not.toContain('cssVars')
  } finally { await server.close() }
}, compilerTimeout)
