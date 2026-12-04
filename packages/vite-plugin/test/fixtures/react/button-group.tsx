import type { ClassName } from '@cross-css/vite/types'
import styles from './button-variants.xcss'
import type { Variants } from './button-variants.xcss'

export function ButtonGroup(props: { className: ClassName; variant: Variants<'Button'> }) {
  const { className, variant } = props
  return <>
    <button id="first" xClass={[styles.firstButton, className]} xVariant={variant} />
    <button id="second" xClass={[styles.secondButton, className]} xVariant={variant}>
      <span className="nested-child">Nested selector</span>
    </button>
  </>
}
