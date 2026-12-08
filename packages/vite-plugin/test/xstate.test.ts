import ts from 'typescript'
import { expect, it } from 'vitest'
import { renderToStaticMarkup } from 'react-dom/server'
import * as jsxRuntime from 'react/jsx-runtime'
import * as runtime from '../src/react/index.js'
import { transformReact } from '../src/react-transform.js'
import { transformSolid } from '../src/solid-transform.js'
import { solidProps } from '../src/solidjs.js'
import { resolveXState, stateKey, type XState } from '../src/xstate.js'

const names = {
  selected: 'data-selected-xcss-test',
  'is-hidden': 'data-is-hidden-xcss-test',
  'phase--draft': 'data-phase--draft-xcss-test',
  'phase--published': 'data-phase--published-xcss-test',
  'status--draft': 'data-status--draft-xcss-test',
}

it('keeps boolean names and qualified values separate, with inactive and unused states', () => {
  expect(resolveXState({ selected: false, phase: 'draft', status: 'draft', isHidden: null, unused: true }, names)).toEqual({
    [names.selected]: 'false', [names['phase--draft']]: 'true', [names['status--draft']]: 'true',
    [names['phase--published']]: undefined, [names['is-hidden']]: undefined,
  })
  expect(stateKey('isHTMLSelected')).toBe('is-html-selected')
  expect(() => resolveXState(null, null)).toThrow(/default-imported/)
  expect(() => resolveXState({ selected: 1 } as unknown as XState, names)).toThrow(/Invalid xState/)
})

it.each(['camelCase', 'kebab-case'] as const)('uses %s state labels in React, Solid and transforms', convention => {
  const key = convention === 'camelCase' ? 'isSelected' : 'is-selected'
  const phase = convention === 'camelCase' ? 'LoadPhase' : 'load-phase'
  const names = { [key]: 'data-selected-test', [`${phase}--In-progress`]: 'data-phase-test' }
  const values = { isSelected: true, LoadPhase: 'In-progress' }
  expect(resolveXState(values, names, convention)).toEqual({ 'data-selected-test': 'true', 'data-phase-test': 'true' })
  const react = runtime.createXcssRuntime({}, names, convention)
  expect(renderToStaticMarkup(react.jsx('div', { xState: values }))).toContain('data-selected-test="true"')
  let state: XState = values
  const props = solidProps([{ get xState() { return state } }], {}, names, convention)
  expect(props['data-selected-test']).toBe('true')
  expect(props['data-phase-test']).toBe('true')
  state = { isSelected: false, LoadPhase: null }
  expect(props['data-selected-test']).toBe('false')
  expect(props['data-phase-test']).toBeUndefined()
  for (const transform of [transformReact, transformSolid]) {
    expect(transform('<div xState={{ isSelected: true }} />', 'app.tsx', {}, names, convention)?.code).toContain(JSON.stringify(convention))
  }
})

it('transforms React states after spreads, preserves evaluation order and supports fallback keys and SSR', () => {
  const source = `
    export const log = [];
    const read = value => (log.push(value), value);
    export const input = { xState: { selected: true, phase: 'draft' } };
    export const element = <button {...input} xState={{ selected: read(false), phase: read('published') }} />;
    export const fallback = <button {...input} key="after" />;
    export const cleared = <button {...input} xState={null} />;
    function Component(props) { return null; }
    export const custom = <Component {...input} />;
  `
  const code = transformReact(source, 'app.tsx', {}, names)!.code
  const js = ts.transpileModule(code, { compilerOptions: {
    module: ts.ModuleKind.CommonJS, jsx: ts.JsxEmit.ReactJSX, target: ts.ScriptTarget.ESNext,
  } }).outputText
  const exports: Record<string, any> = {}
  new Function('require', 'exports', js)((id: string) => {
    if (id === '@cross-css/vite/react') return runtime
    if (id === 'react/jsx-runtime') return jsxRuntime
    throw new Error(id)
  }, exports)
  expect(exports.log).toEqual([false, 'published'])
  expect(exports.element.props[names.selected]).toBe('false')
  expect(exports.element.props[names['phase--published']]).toBe('true')
  expect(exports.element.props[names['phase--draft']]).toBeUndefined()
  expect(exports.element.props).not.toHaveProperty('xState')
  expect(exports.fallback.key).toBe('after')
  expect(exports.fallback.props[names.selected]).toBe('true')
  expect(exports.custom.props.xState).toBe(exports.input.xState)
  const html = renderToStaticMarkup(exports.element)
  expect(html).toContain(`${names['phase--published']}="true"`)
  expect(html.toLowerCase()).not.toContain('xstate')
  expect(renderToStaticMarkup(exports.cleared)).not.toContain('data-')
})

it('updates and removes Solid bindings without changing their enumerable shape', () => {
  let state: XState | null = { selected: true, phase: 'draft', status: 'draft' }
  const original = { xState: { selected: false } }
  const props = solidProps([original, { get xState() { return state } }], {}, names)
  const keys = Object.keys(props)
  expect(keys).not.toContain('xState')
  expect(props[names.selected]).toBe('true')
  expect(props[names['phase--draft']]).toBe('true')
  state = { selected: false, phase: 'published' }
  expect(props[names.selected]).toBe('false')
  expect(props[names['phase--draft']]).toBeUndefined()
  expect(props[names['phase--published']]).toBe('true')
  expect(props[names['status--draft']]).toBeUndefined()
  state = null
  expect(props[names.selected]).toBeUndefined()
  expect(Object.keys(props)).toEqual(keys)
  expect(original.xState.selected).toBe(false)
  expect(() => solidProps([{ xState: {} }], null)).toThrow(/default-imported/)
})

it('passes module metadata to Solid and preserves tracked expressions and component forwarding', () => {
  const result = transformSolid('<><button xState={{ selected: active(), phase: phase() }} /><Button xState={state} /></>', 'app.tsx', {}, names)!
  expect(result.code).toContain('get "xState"() { return ({ selected: active(), phase: phase() }); }')
  expect(result.code).toContain(names['phase--draft'])
  expect(result.code).toContain('<Button xState={state} />')
})
