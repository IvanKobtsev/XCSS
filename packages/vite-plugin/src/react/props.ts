import type {} from 'react'
import type { ClassName, XVariant } from '../types.js'
import { clsx } from './clsx.js'

type XVars = Readonly<Record<string, string | number | undefined>>

// Extend the application's existing React JSX types.
declare module 'react' {
  interface HTMLAttributes<T> {
    xVars?: XVars | null | undefined
    xState?: import('../xstate.js').XState | null | undefined
    xVariant?: XVariant
    xClass?: ClassName
  }
  interface SVGAttributes<T> {
    xState?: import('../xstate.js').XState | null | undefined
    xVars?: XVars | null | undefined
    xVariant?: XVariant
    xClass?: ClassName
  }
}

export function normalizeProps(type: unknown, props: unknown): unknown {
  if (typeof type === 'string' && props !== null && typeof props === 'object' && Object.hasOwn(props, 'xState')) {
    throw new Error('xState requires a default-imported XCSS module and the XCSS source transform.')
  }
  if (typeof type !== 'string' || props === null || typeof props !== 'object'
    || (!Object.hasOwn(props, 'xVars') && !Object.hasOwn(props, 'xClass') && !Object.hasOwn(props, 'xVariant'))) {
    return props
  }
  const { xVars, xClass, xVariant, ...rest } = props as {
    xVars?: XVars | null
    xVariant?: XVariant
    xClass?: ClassName
    style?: object
    className?: string
  }
  if (Object.hasOwn(props, 'xVars') && xVars != null && Object.keys(xVars).length !== 0) {
    rest.style = { ...rest.style, ...xVars }
  }
  if (Object.hasOwn(props, 'xClass') || Object.hasOwn(props, 'xVariant')) {
    const classes = clsx(xClass, xVariant)
    if (classes) rest.className = clsx(rest.className, classes)
  }
  return rest
}
