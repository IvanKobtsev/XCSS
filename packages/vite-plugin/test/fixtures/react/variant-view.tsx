import styles, { type Variants } from './button-variants.xcss'
import { renderToStaticMarkup } from 'react-dom/server'
const sharedVariants: readonly Variants<'Button'>[] = ['secondary']
const variantProps = { xVariant: sharedVariants }
export const variantHtml = renderToStaticMarkup(<div {...variantProps} />)
export const originalVariant = sharedVariants[0]
export const literalHtml = renderToStaticMarkup(<div className="global" xClass={styles.firstButton} xVariant={['primary', false, null]} />)
export const quotedHtml = renderToStaticMarkup(<div xVariant="secondary" />)
