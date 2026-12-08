import { resolveXState, type StateAttributes } from './xstate.js'
import { resolveXVars, type VariableNames } from './xvars.js'
import type { JSX } from '@solidjs/web'
import { normalizeProps } from './react/props.js'
import type { ClassName, XVariant } from './types.js'

declare module '@solidjs/web/jsx-runtime' {
  namespace JSX {
    interface HTMLAttributes<T> {
      xState?: import('./xstate.js').XState | null | undefined
      xVariant?: XVariant
      xClass?: ClassName
      xVars?: Readonly<Record<string, string | number | undefined>> | null
    }
    interface SVGAttributes<T> {
      xState?: import('./xstate.js').XState | null | undefined
      xVariant?: XVariant
      xClass?: ClassName
      xVars?: Readonly<Record<string, string | number | undefined>> | null
    }
  }
}

export function solidProps(sources: readonly (Record<string, any> | (() => Record<string, any>))[], variableNames?: VariableNames | null, stateAttributes: StateAttributes | null = null, convention: import('./xstate.js').StateConvention = 'camelCase'): Record<string, any> {
  const objects = () => sources.map(source => typeof source === 'function' ? source() : source)
  const props = new Proxy({} as Record<string, any>, {
    get: (_, key) => { for (const object of objects().reverse()) if (object != null && key in object) return object[key as string] },
    ownKeys: () => [...new Set(objects().flatMap(object => object == null ? [] : Reflect.ownKeys(object)))],
    getOwnPropertyDescriptor: () => ({ enumerable: true, configurable: true }),
    has: (_, key) => objects().some(object => object != null && key in object),
  })
  if (stateAttributes === null && 'xState' in props) resolveXState(props.xState, null)
  const rest = new Proxy(props, {
    ownKeys: target => Reflect.ownKeys(target).filter(key => !['xClass', 'xVariant', 'xVars', 'xState', 'class', 'style'].includes(String(key))),
    getOwnPropertyDescriptor: (target, key) => Object.getOwnPropertyDescriptor(target, key),
  })
  const bindings = {
    get class() {
      const resolved = normalizeProps('div', { xClass: props.xClass, xVariant: props.xVariant }) as { className?: string }
      return [props.class, resolved.className] as JSX.HTMLAttributes<HTMLElement>['class']
    },
    get style() {
      const style = props.style
      if (variableNames === null && 'xVars' in props) resolveXVars({ xVars: props.xVars }, null)
      if (props.xVars == null) return style
      const base = typeof style === 'string'
        ? Object.fromEntries(style.split(';').filter(Boolean).map(item => { const i = item.indexOf(':'); return [item.slice(0, i).trim(), item.slice(i + 1).trim()] }))
        : style
      const values = variableNames === undefined ? props.xVars : resolveXVars({ xVars: props.xVars }, variableNames).xVars
      return { ...base, ...values }
    },
  }
  const states = () => 'xState' in props ? resolveXState(props.xState, stateAttributes, convention) : {}
  const stateNames = new Set(Object.values(stateAttributes ?? {}))
  return new Proxy(rest, {
    get: (target, key) => key === 'class' || key === 'style' ? bindings[key] : stateNames.has(String(key)) && 'xState' in props ? states()[String(key)] : Reflect.get(target, key),
    ownKeys: target => [...new Set([...Reflect.ownKeys(target), ...stateNames, 'class', 'style'])],
    getOwnPropertyDescriptor: (target, key) => key === 'class' || key === 'style' || stateNames.has(String(key))
      ? { enumerable: true, configurable: true } : Object.getOwnPropertyDescriptor(target, key),
    has: (target, key) => key === 'class' || key === 'style' || stateNames.has(String(key)) || Reflect.has(target, key),
  })
}
