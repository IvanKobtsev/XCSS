import { createElement as reactCreateElement } from 'react'
import { resolveStateProps, type StateAttributes } from '../xstate.js'
import { resolveXVars } from '../xvars.js'
import { normalizeProps } from './props.js'
// Keep the prop augmentation reachable from the published declaration entry.
import './props.js'

// Match automatic JSX key precedence and coercion, while using React's public
// element API. Keep children in props so array children retain their JSX shape.
export function jsx(type: string, props: Record<string, unknown>, key?: unknown) {
  const normalized = normalizeProps(type, props) as Record<string, unknown>
  const explicitKey = key === undefined ? undefined : '' + key
  return reactCreateElement(type, explicitKey !== undefined && normalized.key === undefined
    ? { ...normalized, key: explicitKey } : normalized)
}

// The automatic JSX transform uses createElement when a key follows a spread.
export const createElement = ((...args: Parameters<typeof reactCreateElement>) => {
  const [type, props, ...children] = args
  return reactCreateElement(type, normalizeProps(type, props) as typeof props, ...children)
}) as typeof reactCreateElement

// Used by the source transform to bind each file's connected variable names.
export function createXcssRuntime(names: import('../xvars.js').VariableNames | null, states: StateAttributes | null = null, convention: import('../xstate.js').StateConvention = 'camelCase') {
  return {
    jsx(type: string, props: Record<string, unknown>, key?: unknown) {
      return jsx(type, resolveStateProps(resolveXVars(props, names), states, convention), key)
    },
    createElement: ((...args: Parameters<typeof reactCreateElement>) => {
      const [type, props, ...children] = args
      return createElement(type, props && typeof type === 'string' ? resolveStateProps(resolveXVars(props, names), states, convention) : props, ...children)
    }) as typeof reactCreateElement,
  }
}
