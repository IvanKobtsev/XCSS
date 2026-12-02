import { expect, test } from 'vitest'
import { resolveVariants } from '../src/variants.js'
import { normalizeProps } from '../src/react/props.js'

test('xClass accepts nested and dynamic clsx inputs without metadata', () => {
  const props = normalizeProps('div', { className: 'global', xClass: ['a', 0, 3, [null, false, { b: true, c: false }]] })
  expect(props).toEqual({ className: 'global a 3 b' })
  expect(resolveVariants(['primary', { secondary: true }], [['primary', 'primary_000'], ['secondary', 'secondary_000']])).toEqual(['primary_000', { secondary_000: true }])
})
