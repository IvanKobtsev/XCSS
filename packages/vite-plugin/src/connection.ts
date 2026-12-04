import ts from 'typescript'

/** Keep named value imports independent of the stylesheet/default connection. */
export function constantsImports(code: string, id: string): string {
  return constantsImportTransform(code, id).code
}

export function constantsImportTransform(code: string, id: string, prefix = '') {
  const original = code
  const source = ts.createSourceFile(id, code, ts.ScriptTarget.Latest, true, /x$/.test(id) ? ts.ScriptKind.TSX : ts.ScriptKind.TS)
  const edits: Array<{ start: number; end: number; text: string }> = []
  for (const statement of source.statements) {
    if (!ts.isImportDeclaration(statement) || !ts.isStringLiteral(statement.moduleSpecifier)) continue
    const clause = statement.importClause
    if (!clause || clause.isTypeOnly || clause.name || !/\.xcss$/i.test(statement.moduleSpecifier.text)) continue
    if (!clause.namedBindings || !ts.isNamedImports(clause.namedBindings)) continue
    const values = clause.namedBindings.elements.filter(item => !item.isTypeOnly)
    if (!values.length || values.some(item => (item.propertyName ?? item.name).text !== 'xConstants')) continue
    edits.push({ start: statement.moduleSpecifier.getStart(source), end: statement.moduleSpecifier.end,
      text: JSON.stringify(statement.moduleSpecifier.text + '?xcss-constants') })
  }
  if (!edits.length && !prefix) return { code, map: null }
  const origins: number[] = Array(prefix.length).fill(0)
  let output = prefix
  let cursor = 0
  for (const edit of edits) {
    output += code.slice(cursor, edit.start) + edit.text
    for (let i = cursor; i < edit.start; i++) origins.push(i)
    for (let i = 0; i < edit.text.length; i++) origins.push(Math.min(edit.start + i, edit.end - 1))
    cursor = edit.end
  }
  output += code.slice(cursor)
  for (let i = cursor; i < code.length; i++) origins.push(i)
  const lines: number[] = [], columns: number[] = []
  let line = 0, column = 0
  for (let i = 0; i <= original.length; i++) {
    lines.push(line); columns.push(column)
    if (original[i] === '\n') { line++; column = 0 } else column++
  }
  const alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/'
  const vlq = (value: number) => {
    let remaining = value < 0 ? -value * 2 + 1 : value * 2
    let encoded = ''
    do { let digit = remaining & 31; remaining >>>= 5; if (remaining) digit |= 32; encoded += alphabet[digit] } while (remaining)
    return encoded
  }
  let previousLine = 0, previousColumn = 0, generatedColumn = 0, previousGenerated = 0, first = true
  let mappings = ''
  for (let i = 0; i < output.length; i++) {
    if (output[i] === '\n') { mappings += ';'; generatedColumn = previousGenerated = 0; first = true; continue }
    const origin = origins[i]
    if (!first) mappings += ','
    mappings += vlq(generatedColumn - previousGenerated) + 'A' + vlq(lines[origin] - previousLine) + vlq(columns[origin] - previousColumn)
    previousGenerated = generatedColumn++; previousLine = lines[origin]; previousColumn = columns[origin]; first = false
  }
  return { code: output, map: { version: 3 as const, file: id, sources: [id], sourcesContent: [original], names: [], mappings } }
}
export function defaultXcssImports(code: string, id: string): string[] {
  const source = ts.createSourceFile(id, code, ts.ScriptTarget.Latest, true, /x$/.test(id) ? ts.ScriptKind.TSX : ts.ScriptKind.TS)
  const imports: string[] = []
  for (const statement of source.statements) {
    if (!ts.isImportDeclaration(statement) || !ts.isStringLiteral(statement.moduleSpecifier)) continue
    const clause = statement.importClause
    if (!clause || clause.isTypeOnly || !/\.xcss$/i.test(statement.moduleSpecifier.text)) continue
    const named = clause.namedBindings
    if (clause.name || named && ts.isNamedImports(named) && named.elements.some(e => !e.isTypeOnly && (e.propertyName ?? e.name).text === 'default')) imports.push(statement.moduleSpecifier.text)
  }
  return imports
}

// Catch explicit and locally resolvable spread props even without a project plan.
export function hasIntrinsicXVars(code: string, id: string, prop = 'xVars'): boolean {
  const source = ts.createSourceFile(id, code, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX)
  const locals = new Map<string, ts.Expression>()
  function collect(node: ts.Node) {
    if (ts.isVariableDeclaration(node) && ts.isIdentifier(node.name) && node.initializer) locals.set(node.name.text, node.initializer)
    ts.forEachChild(node, collect)
  }
  collect(source)
  function hasKey(node: ts.Expression, depth = 0): boolean {
    if (depth > 32) return false
    if (ts.isIdentifier(node)) { const value = locals.get(node.text); return !!value && hasKey(value, depth + 1) }
    if (ts.isAsExpression(node) || ts.isSatisfiesExpression(node) || ts.isParenthesizedExpression(node)) return hasKey(node.expression, depth + 1)
    if (ts.isObjectLiteralExpression(node)) return node.properties.some(p => ts.isSpreadAssignment(p) ? hasKey(p.expression, depth + 1) : p.name && (ts.isIdentifier(p.name) || ts.isStringLiteral(p.name)) && p.name.text === prop)
    return false
  }
  function visit(node: ts.Node): boolean {
    if ((ts.isJsxOpeningElement(node) || ts.isJsxSelfClosingElement(node)) && ts.isIdentifier(node.tagName) && /^[a-z]/.test(node.tagName.text) && node.attributes.properties.some(a => ts.isJsxAttribute(a) ? a.name.getText(source) === prop : hasKey(a.expression))) return true
    return ts.forEachChild(node, visit) ?? false
  }
  return visit(source)
}
