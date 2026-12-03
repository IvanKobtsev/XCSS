import styles from './styles.xcss'
import { theme } from './theme-styles'
import inlineCss from './inline.xcss?inline'
import { varsA } from './vars-a-styles'
import { varsB } from './vars-b-styles'

document.querySelector<HTMLDivElement>('#app')!.className = `${styles.card} ${theme.theme}`
document.querySelector<HTMLDivElement>('#app')!.dataset.inline = inlineCss
document.querySelector<HTMLDivElement>('#app')!.dataset.vars = `${varsA.toneA} ${varsB.toneB}`

import stylesheetUrl from './inline.xcss?url'
document.querySelector<HTMLDivElement>('#app')!.dataset.stylesheet = stylesheetUrl

import { browser } from './browser-styles'
const parent=document.createElement('div'); parent.id='parent';parent.className=browser.parent
const child=document.createElement('div');child.id='child';child.className=browser.child;child.textContent='child';parent.append(child);document.body.append(parent)
const composed=document.createElement('div');composed.id='composed';composed.className=browser.composed;document.body.append(composed)
const animated=document.createElement('div');animated.id='animated';animated.className=browser.animated;document.body.append(animated)

import { utilities } from './browser-utils-styles'
for (const name of ['utility', 'override']) {
  const element = document.createElement('div'); element.id = 'util-' + name; element.className = utilities[name]; document.body.append(element)
}
const injectedUtility = document.createElement('div'); injectedUtility.id = 'injected-util'; document.body.append(injectedUtility)
