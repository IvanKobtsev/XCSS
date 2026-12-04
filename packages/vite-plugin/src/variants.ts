/** @internal Resolve labels from the connected module before class normalization. */
export function resolveVariants(value: unknown, entries: readonly (readonly [string, string])[]): any {
  const leaf = (item: unknown): string | false | null | undefined => {
    if (item === false || item == null) return item
    if (typeof item === 'string') {
      const output = entries.find(([input]) => input === item)?.[1]
      if (output !== undefined) return output
    }
    throw new Error('Invalid xVariant value: ' + String(item))
  }
  return Array.isArray(value) ? value.map(leaf) : leaf(value)
}

/** @internal Translate only the consumed prop; preserve shared source objects. */
export function resolveVariantProps(value: any, entries: readonly (readonly [string, string])[]): any {
  const props = { ...value }
  if (Object.hasOwn(props, 'xVariant')) props.xVariant = resolveVariants(props.xVariant, entries)
  return props
}
