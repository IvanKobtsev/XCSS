import { createRequire } from 'node:module'
import { patchGrammar } from './webref-patches.mjs'

const require = createRequire(new URL('../packages/native/package.json', import.meta.url))
const css = require('css-tree')
const webref = require('@webref/css')

export async function buildGrammar() {
  const data = await webref.index()
  // Parse every supplied syntax, including categories outside property validation.
  for (const entries of Object.values(data)) {
    for (const { syntax } of Object.values(entries)) {
      if (syntax) css.definitionSyntax.parse(syntax)
    }
  }
  const definitions = entries => Object.fromEntries(Object.entries(entries)
    .filter(([, entry]) => entry.syntax)
    .map(([name, entry]) => [name, entry.syntax]))
  const properties = definitions(data.properties)
  const types = definitions({ ...data.types, ...data.functions })
  const full = css.fork({ properties, types }).lexer.validate()
  console.log('Unresolved properties with full WebRef overrides:', full?.properties ?? [])

  // Preserve CSS Tree's compatibility patches and built-in token matchers.
  // The new rule shorthands reference column-rule and its list-valued longhands.
  for (const name of Object.keys(properties)) {
    if (css.lexer.getProperty(name) && !/^column-rule(?:-color|-style|-width)?$/.test(name)) delete properties[name]
  }
  for (const name of Object.keys(types)) {
    if (css.lexer.types[name]) delete types[name]
  }

  patchGrammar(data, css.lexer, properties, types)
  const candidate = css.fork({ properties, types }).lexer
  const broken = candidate.validate()
  for (const name of broken?.properties ?? []) delete properties[name]
  // A resolved reference may still mean something different in CSS Tree.
  // For example, its <content-list> rejects bookmark-label's content(text).
  for (const name of Object.keys(properties)) {
    const { initial } = data.properties[name]
    if (initial && !/^(see individual properties|TBD)$/i.test(initial) &&
        candidate.matchProperty(name, initial).error) delete properties[name]
  }

  // Ship only the additional types reachable from the selected properties.
  const used = {}
  function collect(syntax) {
    css.definitionSyntax.walk(syntax, node => {
      if (node.type !== 'Type' || !Object.hasOwn(types, node.name) || Object.hasOwn(used, node.name)) return
      used[node.name] = types[node.name]
      collect(candidate.types[node.name].syntax)
    })
  }
  for (const name of Object.keys(properties)) collect(candidate.properties[name].syntax)
  const extension = { properties, types: used }
  const { lexer } = css.fork(extension)
  const errors = lexer.validate()
  if (errors) throw new Error(errors.errors.join('\n'))
  const namesOnly = Object.keys(data.properties).filter(name => !lexer.getProperty(name))
  console.log('WebRef properties without value checks:', namesOnly)
  // Exercise lazy matcher compilation and flag unexpected compatibility changes.
  const samples = ['0', 'none', 'auto', 'normal', '1px', 'red', '50%', '1', 'solid', 'center',
    '1px solid red', '30deg', '10px 20px', 'block', 'left', 'cover', 'transparent',
    'currentColor', 'calc(1px + 1%)', 'xcss-invalid']
  for (const [name, { initial }] of Object.entries(data.properties)) {
    if (namesOnly.includes(name)) continue
    for (const value of [...samples, initial].filter(Boolean)) {
      const { error } = lexer.matchProperty(name, value)
      if (!error) continue
      if (error.name !== 'SyntaxMatchError') throw error
      // CSS Tree previously treated column-rule-width like four-sided border-width.
      if (value === '10px 20px' && ['column-rule', 'column-rule-width'].includes(name)) continue
      if (!css.lexer.matchProperty(name, value).error) throw new Error(`Lost support for ${name}: ${value}`)
    }
  }
  return { lexer, extension, namesOnly }
}
