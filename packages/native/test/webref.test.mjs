import { test } from 'node:test'
import assert from 'node:assert/strict'
import * as css from 'css-tree'
import webref from '@webref/css'
import { patchGrammar } from '../../../npm/webref-patches.mjs'
import grammar from '../css-grammar.json' with { type: 'json' }

test('all WebRef properties have a resolved grammar', async () => {
  const { lexer } = css.fork(grammar.extension)
  assert.equal(lexer.validate(), null)
  const { properties } = await webref.index()
  assert.deepEqual(Object.keys(properties).filter(name => !lexer.getProperty(name)), [])
})

test('upstream replacements warn and take precedence over local patches', () => {
  const types = {
    id: '<hash-token>',
    'target-name': '<custom-ident>',
    'timeline-range-center-subject': 'source | target | new-keyword',
    'css-type': '<syntax-component> | <type()>',
    'type()': 'type( <syntax> )',
  }
  const upstream = {
    types: Object.fromEntries(Object.entries(types).map(([name, syntax]) => [name, { syntax }])),
    functions: { 'type()': { syntax: types['type()'] } },
  }
  const properties = { 'bookmark-label': '<string> | <content()>' }
  const warnings = []
  const patched = { ...types }
  patchGrammar(upstream, css.lexer, properties, patched, message => warnings.push(message))
  assert.deepEqual(patched, types)
  assert.equal(properties['bookmark-label'], '<string> | <content()>')
  for (const name of ['id', 'target-name', 'timeline-range-center-subject', 'type()', 'bookmark-label']) {
    assert.ok(warnings.some(message => message.includes(`Review the ${name} patch`)), name)
  }
})
