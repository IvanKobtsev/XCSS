import ts from 'typescript'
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
