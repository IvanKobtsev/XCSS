import { expect, test } from 'vitest'
import { resolveVariants, resolveVariantProps } from '../src/variants.js'
import { normalizeProps } from '../src/react/props.js'

test('xClass accepts nested and dynamic clsx inputs without metadata', () => {
  const props = normalizeProps('div', { className: 'global', xClass: ['a', 0, 3, [null, false, { b: true, c: false }]] })
  expect(props).toEqual({ className: 'global a 3 b' })
  expect(resolveVariants(['primary', false, null], [['primary', 'primary_000']])).toEqual(['primary_000', false, null])
  for (const value of ['unknown', { primary: true }, [['primary']], 1, true]) expect(() => resolveVariants(value, [['primary', 'primary_000']])).toThrow('Invalid xVariant')
})

test('variant props merge after xClass and preserve shared sources', () => {
  const source = { xClass: ['base', 'global'], xVariant: ['primary', false] as const }
  const resolved = resolveVariantProps(source, [['primary', 'primary_000']])
  expect(normalizeProps('button', { className: 'existing', ...resolved })).toEqual({ className: 'existing base global primary_000' })
  expect(source.xVariant).toEqual(['primary', false])
  expect(resolved.xClass).toBe(source.xClass)
  expect(normalizeProps(() => null, source)).toBe(source)
})
