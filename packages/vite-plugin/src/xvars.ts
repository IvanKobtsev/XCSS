export type VariableNames = Readonly<Record<string, string>>

// Translate only the final effective map, after JSX spread precedence is resolved.
export function resolveXVars(props: Record<string, any>, names: VariableNames | null): Record<string, any> {
  if (names === null && Object.hasOwn(props, 'xVars')) throw new Error('xVars requires a default-imported XCSS module.')
  const values = props.xVars
  if (values == null) return props
  const mapped: Record<string, unknown> = {}
  for (const key of Object.keys(values)) {
    if (!names || !Object.hasOwn(names, key)) throw new Error('Unknown xVars key: ' + key)
    Object.defineProperty(mapped, names[key], { value: values[key], enumerable: true, configurable: true, writable: true })
  }
  return { ...props, xVars: mapped }
}
