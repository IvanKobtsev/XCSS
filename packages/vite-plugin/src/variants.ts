/** @internal Resolve typed variant leaves before ordinary clsx normalization. */
export function resolveVariants(value: any, entries: readonly (readonly [string, string])[]): any {
  if (typeof value === 'string') return entries.find(([input]) => input === value)?.[1] ?? value
  if (Array.isArray(value)) return value.map(item => resolveVariants(item, entries))
  if (value !== null && typeof value === 'object') {
    return Object.fromEntries(Object.entries(value).map(([key, item]) => [resolveVariants(key, entries), item]))
  }
  return value
}

/** @internal Translate only the consumed prop; preserve shared source objects. */
export function resolveVariantProps(value: any, entries: readonly (readonly [string, string])[]): any {
  const props = { ...value }
  if (Object.hasOwn(props, 'xClass')) props.xClass = resolveVariants(props.xClass, entries)
  return props
}
