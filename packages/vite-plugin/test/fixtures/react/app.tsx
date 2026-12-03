import { createRef } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { px } from '@cross-css/vite/units'
import styles from './box.xcss'
import './empty.xcss'
import { ButtonGroup } from './button-group.js'

export { styles }
export const ref = createRef<HTMLDivElement>()
const style = { height: '200px' }
const provided = { xVars: { providedWidth: px(24) }, xClass: [styles.box, false, styles.box] as const }

export const element = <div {...provided} xState={{ selected: true, phase: 'draft' }} key="box" ref={ref} className="global" style={style}><b>A</b><i>B</i></div>
export const withoutStyle = <div xVars={provided.xVars} xClass={styles.box}><b>C</b><i>D</i></div>
export const empty = <div style={style} xVars={{}} xClass={[false, null, undefined]} />
export const unchanged = <div style={style} className=" kept " xClass={[]} />

function Component({ xVars }: { xVars: typeof provided.xVars }) {
  return <span>{xVars.providedWidth}</span>
}

function ForwardedButtons(props: Parameters<typeof ButtonGroup>[0]) {
  return <ButtonGroup {...props} />
}

export const html = renderToStaticMarkup(<>{element}{withoutStyle}<Component {...provided} />
  <ForwardedButtons className={styles.override} variant="secondary" />
</>)

const sharedVariants: readonly import('./button-variants.xcss').Variants<'Button'>[] = ['secondary']
const variantProps = { xClass: sharedVariants }
export const variantHtml = renderToStaticMarkup(<div {...variantProps} />)
export const originalVariant = sharedVariants[0]
