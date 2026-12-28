// CSS UI 4 and Pointer-driven Animations 1 describe these types only in prose.
const proseTypes = {
  id: '<id-selector>',
  'target-name': '<string>',
  'timeline-range-center-subject': 'source | target',
}

export function patchGrammar(data, lexer, properties, types, warn = console.warn) {
  function review(name, reason) {
    warn(`[WebRef] ${reason}. Review the ${name} patch in npm/webref-patches.mjs`)
  }
  for (const [name, syntax] of Object.entries(proseTypes)) {
    if (data.types[name]?.syntax) review(name, `WebRef now defines <${name}>`)
    else if (lexer.types[name]) review(name, `CSS Tree now defines <${name}>`)
    else types[name] = syntax
  }

  // WebRef disambiguates type() by scope. CSS types use the @function grammar,
  // whereas image-set() takes a string. Keep the choice local to <css-type>.
  if (data.functions['type()']?.syntax || data.types['type()']?.syntax) {
    review('type()', 'WebRef now defines unscoped <type()>')
  } else if (lexer.types['type()'] || !types['css-type']?.includes('<type()>')) {
    review('type()', 'The scoped type() fallback is no longer needed')
  } else {
    const scoped = data.functions['type() for @function']?.syntax
    if (!scoped) throw new Error('Review WebRef type() scopes for <css-type>')
    types['css-type'] = types['css-type'].replace('<type()>', '[ ' + scoped + ' ]')
  }

  // Use WebRef's list only here, preserving CSS Tree's other content consumers.
  if (properties['bookmark-label'] !== '<content-list>') {
    review('bookmark-label', 'The upstream bookmark-label grammar changed')
  } else if (!lexer.matchType('content-list', 'content(text)').error) {
    review('bookmark-label', 'CSS Tree now accepts content(text) in <content-list>')
  } else {
    properties['bookmark-label'] = data.types['content-list'].syntax
  }
}
