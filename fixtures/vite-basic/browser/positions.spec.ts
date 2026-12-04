import { test, expect } from '@playwright/test'
import { fileURLToPath } from 'node:url'
import { build } from 'vite'
import xcss from '@cross-css/vite/react-plugin'
import { Compiler } from '../../../packages/native/index.js'

test('component cascade layers override specificity in either stylesheet order', async ({ page }) => {
  const c = new Compiler()
  c.setFile('button.xcss', 1, '@util fill($color: color) { background-color: $color; } .root.root { color: red; @:fill(red); }')
  c.setFile('submit.xcss', 1, '@import { fill } from "./button.xcss"; .root { color: blue; @:fill(blue); }')
  c.setFile('form.xcss', 1, '@import { fill } from "./button.xcss"; .root { color: green; @:fill(green); } @unlayered { .escape { color: purple; } }')
  for (const file of ['submit.xcss', 'form.xcss']) c.setResolution(file, './button.xcss', 'button.xcss')
  const plan = c.planClassUsage('tsconfig.json', [
    { path: 'tsconfig.json', text: '{"compilerOptions":{"strict":true,"jsx":"preserve","module":"esnext","moduleResolution":"bundler"},"files":["app.tsx"]}' },
    ...[['button', 'b'], ['submit', 's'], ['form', 'f']].map(([name, binding]) => ({ path: name + '-styles.ts', text: `import styles from './${name}.xcss'; export const ${binding} = styles;` })),
    { path: 'app.tsx', text: `
      import { b } from './button-styles';
      import { s } from './submit-styles';
      import { f } from './form-styles';
      type ClassName = string & { readonly __xcssClassName__: true };
      declare global { namespace JSX { interface IntrinsicElements { div: any } } }
      function Button(props: { className?: ClassName }) { return <div xClass={[b.root, props.className]}/>; }
      function Submit(props: { className?: ClassName }) { return <Button className={s.root}/>; }
      function Form() { return <Submit className={f.root}/>; }
    ` },
  ])
  expect(plan.diagnostics).toEqual([])
  expect(plan.cascadeLevels).toEqual({ 'button.xcss': 0, 'submit.xcss': 1, 'form.xcss': 2 })
  const modules = ['button.xcss', 'submit.xcss', 'form.xcss'].map(id => {
    const result = c.compile(id)
    expect(result.success).toBe(true)
    return result.artifacts[0]
  })
  const shared = c.compileUtilities(['button.xcss', 'submit.xcss', 'form.xcss']).utilities!.css
  const classes = modules.map(m => m.classes.root).join(' ')
  for (const stylesheets of [[shared, ...modules.map(m => m.css)], [...modules.map(m => m.css).reverse(), shared]]) {
    await page.setContent(stylesheets.map(css => `<style>${css}</style>`).join('') + `
      <div id="layered" class="${classes}">Layered</div>
      <div id="escaped" class="${classes} ${modules[2].classes.escape}">Unlayered</div>`)
    await expect(page.locator('#layered')).toHaveCSS('color', 'rgb(0, 128, 0)')
    await expect(page.locator('#layered')).toHaveCSS('background-color', 'rgb(0, 128, 0)')
    await expect(page.locator('#escaped')).toHaveCSS('color', 'rgb(128, 0, 128)')
  }
})

test('flattened parent lists keep independent specificity and declaration order', async ({ page }) => {
  const compiler = new Compiler()
  compiler.setFile('nesting.xcss', 1, `
    .primary, .override:is(*, #boost) { &.secondary { color: red; } }
    .secondary.competitor { color: green; }
    .ordered { color: red; & { color: blue; } color: green; }
  `)
  const result = compiler.compile('nesting.xcss')
  expect(result.success).toBe(true)
  const { css, classes: c } = result.artifacts[0]
  expect(css).not.toContain('&')
  await page.setContent(`<style>${css}</style>
    <div id="normal" class="${c.primary} ${c.secondary} ${c.competitor}">Normal</div>
    <div id="override" class="${c.override} ${c.secondary} ${c.competitor}">Override</div>
    <div id="ordered" class="${c.ordered}">Ordered</div>`)
  await expect(page.locator('#normal')).toHaveCSS('color', 'rgb(0, 128, 0)')
  await expect(page.locator('#override')).toHaveCSS('color', 'rgb(255, 0, 0)')
  await expect(page.locator('#ordered')).toHaveCSS('color', 'rgb(0, 128, 0)')
})

test('xVariant overrides base styles while preserving component cascade layers', async ({ page }) => {
  const root = fileURLToPath(new URL('../../../packages/vite-plugin/test/fixtures/react/', import.meta.url))
  const result = await build({
    root,
    configFile: false,
    plugins: [xcss()],
    logLevel: 'silent',
    build: { write: false },
  })
  const outputs = (Array.isArray(result) ? result : [result]).flatMap(output => 'output' in output ? output.output : [])
  await page.route('http://xcss.test/**', async route => {
    const path = new URL(route.request().url()).pathname.slice(1) || 'index.html'
    const output = outputs.find(output => output.fileName === path)
    if (!output) return route.fulfill({ status: 404 })
    const contentType = path.endsWith('.html') ? 'text/html' : path.endsWith('.css') ? 'text/css' : 'text/javascript'
    await route.fulfill({ contentType, body: output.type === 'chunk' ? output.code : Buffer.from(output.source) })
  })
  await page.goto('http://xcss.test/')
  await expect(page.locator('#first')).toHaveCount(0)
  await page.locator('#load').click()
  await expect(page.locator('#first')).toHaveCSS('color', 'rgb(0, 0, 255)')
  await expect(page.locator('#second')).toHaveCSS('color', 'rgb(0, 0, 255)')
  await expect(page.locator('#second')).toHaveCSS('text-decoration-line', 'underline')
  await expect(page.locator('#second span')).toHaveCSS('font-weight', '700')
  await expect(page.locator('#base')).toHaveCSS('color', 'rgb(0, 128, 0)')
})
