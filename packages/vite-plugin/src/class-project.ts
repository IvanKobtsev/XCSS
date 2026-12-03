import ts from 'typescript'

export function classProject(config: string, idFor: (file: string) => string,
  variantImports: readonly { importer: string; specifier: string }[] = []) {
  const sources = new Map<string, string>()
  const watchFiles = new Set<string>()
  const readFile = (file: string) => {
    watchFiles.add(file)
    const text = ts.sys.readFile(file)
    if (text !== undefined) sources.set(idFor(file), text)
    return text
  }
  const host: ts.ParseConfigFileHost = {
    ...ts.sys,
    readFile,
    onUnRecoverableConfigFileDiagnostic: diagnostic => {
      throw new Error(ts.flattenDiagnosticMessageText(diagnostic.messageText, '\n'))
    },
  }
  const hasConfig = ts.sys.fileExists(config)
  const parsed = hasConfig ? ts.getParsedCommandLineOfConfigFile(config, {}, host) : {
    options: { target: ts.ScriptTarget.ESNext, module: ts.ModuleKind.ESNext, moduleResolution: ts.ModuleResolutionKind.Bundler },
    fileNames: [], errors: [], projectReferences: undefined,
  }
  if (!parsed) throw new Error('Cannot load XCSS TypeScript project ' + config)
  // A stylesheet-only project may use tsconfig solely for aliases.
  const errors = parsed.errors.filter(error => error.code !== 18003)
  if (errors.length) throw new Error(errors.map(error =>
    ts.flattenDiagnosticMessageText(error.messageText, '\n')).join('\n'))
  const compilerHost = ts.createCompilerHost(parsed.options)
  compilerHost.readFile = readFile
  compilerHost.fileExists = file => {
    watchFiles.add(file)
    return ts.sys.fileExists(file)
  }
  // The native project's memory filesystem has no symlinks. Keep dependencies
  // at their importable paths rather than pnpm's real .pnpm store paths.
  compilerHost.realpath = file => file
  const rootNames = new Set(parsed.fileNames)
  for (const { importer, specifier } of variantImports) {
    const resolved = ts.resolveModuleName(specifier, importer, parsed.options, compilerHost).resolvedModule
    if (resolved) rootNames.add(resolved.resolvedFileName)
  }
  const program = ts.createProgram({
    rootNames: [...rootNames],
    options: parsed.options,
    host: compilerHost,
    projectReferences: parsed.projectReferences,
  })
  return {
    hasConfig,
    watchFiles: [...watchFiles],
    hasSources: program.getSourceFiles().some(file => !file.isDeclarationFile && /\.[cm]?[jt]sx?$/i.test(file.fileName)),
    sources: [...sources].map(([path, text]) => ({ path, text })),
  }
}
