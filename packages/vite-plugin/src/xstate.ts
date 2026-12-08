export type XState = Readonly<Record<string, boolean | string | null | undefined>>
export type StateConvention = 'camelCase' | 'kebab-case'
export type StateAttributes = Readonly<Record<string, string>>

export function stateKey(key: string): string {
  return key.replace(/([A-Z]+)([A-Z][a-z])/g, '$1-$2').replace(/([a-z0-9])([A-Z])/g, '$1-$2').replace(/[A-Z]/g, c => c.toLowerCase())
}

// Compute every known binding so reactive frameworks can remove inactive states.
export function resolveXState(values: XState | null | undefined, names: StateAttributes | null, convention: StateConvention = 'camelCase'): Record<string, string | undefined> {
  if (names === null) throw new Error('xState requires a default-imported XCSS module.')
  const result: Record<string, string | undefined> = Object.fromEntries(Object.values(names).map(name => [name, undefined]))
  if (values == null) return result
  if (typeof values !== 'object' || Array.isArray(values)) throw new Error('xState requires an object map.')
  for (const [key, value] of Object.entries(values)) {
    if (value == null) continue
    if (typeof value !== 'boolean' && typeof value !== 'string') throw new Error('Invalid xState value for ' + key)
    const name = convention === 'kebab-case' ? stateKey(key) : key
    const label = typeof value === 'boolean' ? name : name + '--' + value
    if (Object.hasOwn(names, label)) Object.defineProperty(result, names[label], {
      value: String(typeof value === 'boolean' ? value : true), enumerable: true, configurable: true, writable: true,
    })
  }
  return result
}

export function resolveStateProps(props: Record<string, any>, names: StateAttributes | null, convention: StateConvention = 'camelCase'): Record<string, any> {
  if (!Object.hasOwn(props, 'xState')) return props
  const { xState, ...rest } = props
  return { ...rest, ...resolveXState(xState, names, convention) }
}
