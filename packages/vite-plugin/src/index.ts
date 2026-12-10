import ts from 'typescript'
import { readFile, readdir, stat } from 'node:fs/promises'
import { basename, dirname, join, posix, relative, resolve as resolvePath } from 'node:path'
import { Compiler, inspect } from '@cross-css/native'
import type { NativeArtifact, NativeClassUsagePlan, NativeCompilation } from '@cross-css/native'
import { normalizePath, type Plugin, type ModuleNode, type ViteDevServer } from 'vite'
import { createCssId, createVirtualId, cssAssetUrls, isCrossCssId, isGlobalXcssId, parseVirtualId } from './internal.js'
import { constantsImports, constantsImportTransform, defaultXcssImports, hasIntrinsicXVars } from './connection.js'
import { classProject } from './class-project.js'
import { transformSolid } from './solid-transform.js'
import { transformReact } from './react-transform.js'

const projectSource = /\.(?:xcss|[jt]sx?|[cm][jt]s|json)$/i

export default function xcss(framework: 'react' | 'solid' = 'react'): Plugin {
  const compiler = new Compiler()
  const sources = new Map<string, { source: string; revision: number }>()
  const activeIds = new Set<string>()
  const utilityEntries = new Set<string>()
  const utilityModuleId = '\0xcss-shared-utilities'
  let utilityAsset: string | undefined
  let utilityFile: string | undefined
  let devServer: ViteDevServer | undefined
  let root = process.cwd()
  let build = false
  let base = '/'
  let assetsDir = 'assets'
  let outDir = 'dist'
  let configFiles = new Set<string>()
  let revision = 0
  let projectVersion = 0
  let sync: Promise<void> | undefined
  let classPlan: NativeClassUsagePlan | undefined
  let classError: Error | undefined
  const reportedClassWarnings = new Set<string>()
  const jsxModules = new Set<string>()
  const idFor = (path: string) => normalizePath(relative(root, path))
  const fileFor = (id: string) => normalizePath(resolvePath(root, id))
  const globalCssId = () => normalizePath(join(root, '__xcss_globals__.css'))
  const globalImport = () => [...sources.keys()].some(isGlobalXcssId) ? 'import ' + JSON.stringify(globalCssId()) + ';\n' : ''
  const utilityCssId = () => normalizePath(join(root, '__xcss_utils.css'))
  const layerCssId = () => normalizePath(join(root, '__xcss_layers.css'))
  const invalidate = (server: ViteDevServer) => {
    projectVersion++
    sync = undefined
    for (const id of [...activeIds, ...jsxModules]) { const module = server.moduleGraph.getModuleById(id); if (module) server.moduleGraph.invalidateModule(module) }
    const globals = server.moduleGraph.getModuleById(globalCssId())
    if (globals) server.moduleGraph.invalidateModule(globals)
    const shared = server.moduleGraph.getModuleById(utilityCssId())
    if (shared) server.moduleGraph.invalidateModule(shared)
    const layers = server.moduleGraph.getModuleById(layerCssId())
    if (layers) server.moduleGraph.invalidateModule(layers)
  }
  async function synchronize(version: number) {
    configFiles = new Set(compiler.configureProject(root))
    configFiles.add(normalizePath(join(root, "xcss.config.json")))
    if (devServer) devServer.watcher.add([...configFiles])
    const filenames = await findXcssFiles(root)
    const loaded = await Promise.all(filenames.map(async filename => ({ filename, source: await readFile(filename, 'utf8') })))
    const resolutions: Array<{ importer: string; specifier: string; target: string | null }> = []
    for (const file of loaded) for (const specifier of inspect(file.source).imports) {
      let resolved: string | null
      try { resolved = compiler.resolveImport(file.filename, specifier) }
      catch (error) {
        const line = file.source.slice(0, file.source.indexOf(specifier)).split('\n').length
        throw new Error(file.filename + ':' + line + ': ' + (error instanceof Error ? error.message : String(error)))
      }
      resolutions.push({ importer: idFor(file.filename), specifier, target: resolved ? idFor(resolved.split('?')[0]) : null })
    }
    if (version !== projectVersion) return
    const current = new Set(loaded.map(file => idFor(file.filename)))
    for (const id of sources.keys()) if (!current.has(id)) { compiler.removeFile(id, ++revision); sources.delete(id) }
    for (const id of utilityEntries) if (!current.has(id)) utilityEntries.delete(id)
    for (const file of loaded) {
      const id = idFor(file.filename)
      compiler.setFile(id, ++revision, file.source); sources.set(id, { source: file.source, revision })
    }
    for (const resolution of resolutions) compiler.setResolution(resolution.importer, resolution.specifier, resolution.target)
    classPlan = undefined
    classError = undefined
    reportedClassWarnings.clear()
    compiler.clearClassUsage()
    compiler.setTypescriptSources(null, [])
    const classConfig = compiler.projectTsconfig()
    try {
      if (version !== projectVersion) return
      const prefix = '_/'.repeat(normalizePath(root).split('/').length) + '__xcss_project_root__'
      const projectId = (file: string) => posix.join(prefix, idFor(file))
      const variantImports = loaded.flatMap(file => inspect(file.source).variantSources.map(specifier => ({ importer: file.filename, specifier })))
      const project = classProject(classConfig, projectId, variantImports)
      for (const path of project.watchFiles) configFiles.add(normalizePath(path))
      if (devServer) devServer.watcher.add(project.watchFiles)
      compiler.setTypescriptSources(project.hasConfig ? projectId(classConfig) : null, project.sources)
      if (project.hasConfig && project.hasSources) classPlan = compiler.planClassUsage(projectId(classConfig), project.sources)
    } catch (error) {
      if (version === projectVersion && (error as NodeJS.ErrnoException).code !== 'ENOENT') classError = error instanceof Error ? error : new Error(String(error))
    }
  }
  async function ensureSynchronized() {
    for (;;) {
      const version = projectVersion
      await (sync ??= synchronize(version).catch(error => { sync = undefined; throw error }))
      if (version === projectVersion) {
        if (classError) throw classError
        const cycle = classPlan?.diagnostics.find(item => item.code === 'XC-010')
        if (cycle) throw new Error(fileFor(cycle.moduleId) + ': ' + cycle.message)
        return
      }
      sync = undefined
    }
  }
  function reportSharedWarnings(warn: (warning: { message: string; id: string }) => void) {
    for (const diagnostic of classPlan?.diagnostics ?? []) {
      const key = diagnostic.code + ':' + diagnostic.moduleId + ':' + diagnostic.span.start
      if (!['XC-514', 'XC-520'].includes(diagnostic.code) || reportedClassWarnings.has(key)) continue
      reportedClassWarnings.add(key)
      warn({ message: diagnostic.message, id: fileFor(diagnostic.moduleId) })
    }
  }
  function resultFor(result: NativeCompilation, fail: (error: { message: string; id?: string; loc?: { file: string; line: number; column: number } }) => never): Map<string, NativeArtifact> {
    if (!result.success) {
      const diagnostic = result.diagnostics.find(d => d.severity === 'error')
      fail({ message: diagnostic?.message ?? 'XCSS compilation failed', id: diagnostic ? fileFor(diagnostic.moduleId) : undefined, loc: diagnostic ? { file: fileFor(diagnostic.moduleId), line: diagnostic.line, column: diagnostic.column - 1 } : undefined })
    }
    return new Map(result.artifacts.map(artifact => [artifact.moduleId, artifact]))
  }
  return {
    name: 'cross-css', enforce: 'pre',
    buildStart() { sync = undefined; projectVersion++; utilityEntries.clear(); utilityAsset = undefined; utilityFile = undefined; this.addWatchFile(root) },
    configResolved(config) { root = config.root; build = config.command === 'build'; base = config.base; assetsDir = config.build.assetsDir; outDir = config.build.outDir },
    configureServer(server) {
      devServer = server
      server.watcher.add(join(root, "xcss.config.json"))
      const changed = (file: string) => {
        if (normalizePath(file) === normalizePath(join(root, "xcss.config.json"))) { void server.restart(); return }
        if (projectSource.test(file) || configFiles.has(normalizePath(file))) {
          invalidate(server)
          server.ws.send({ type: 'full-reload' })
        }
      }
      const edited = changed
      server.watcher.on('add', changed)
      server.watcher.on('unlink', changed)
      server.watcher.on('change', edited)
      server.httpServer?.once('close', () => { server.watcher.off('add', changed); server.watcher.off('unlink', changed); server.watcher.off('change', edited) })
    },
    async transform(code, id) {
      if (!/\.[cm]?[jt]sx?$/i.test(id)) return
      // Runtime modules must not import project CSS: Vite's CSS modules import
      // its HMR client, so injecting globals into that client creates a cycle.
      const path = normalizePath(id)
      if (path.startsWith('\0') || path.startsWith('/@vite/') || path.includes('/node_modules/')) return
      jsxModules.add(id)
      await ensureSynchronized()
      reportSharedWarnings(warning => this.warn(warning))
      // Vite turns load/transform watch dependencies into client imports. Missing
      // optional configs belong only to the server watcher (for creation events).
      for (const config of configFiles) {
        try { if ((await stat(config)).isFile()) this.addWatchFile(config) }
        catch (error) { if ((error as NodeJS.ErrnoException).code !== 'ENOENT') throw error }
      }
      const file = idFor(id)
      for (const warning of classPlan?.diagnostics.filter(item => item.severity === 'warning' && item.moduleId === file) ?? []) {
        this.warn({ message: warning.message, id, loc: { file: id, line: warning.line, column: warning.column - 1 } })
      }
      const diagnostic = classPlan?.diagnostics.find(item => ['XC-001', 'XC-002', 'XC-003', 'XC-007', 'XC-008', 'XC-009', 'XC-011', 'XC-012', 'XC-013', 'XC-014', 'XC-015', 'XC-016', 'XC-017', 'XC-018', 'XC-019', 'XC-020'].includes(item.code) && item.moduleId === file)
      if (diagnostic) this.error({ message: diagnostic.message, id, loc: { file: id, line: diagnostic.line, column: diagnostic.column - 1 } })
      let owner = classPlan?.connections[file]
      if (!owner) {
        const owners = new Set<string>()
        for (const specifier of defaultXcssImports(code, id)) {
          const resolved = await this.resolve(specifier, id, { skipSelf: true })
          if (resolved && !resolved.external) owners.add(idFor((parseVirtualId(resolved.id)?.sourcePath ?? resolved.id).split('?')[0]))
        }
        if (owners.size > 1) this.error('A source file can connect to only one default-imported XCSS module.')
        owner = owners.values().next().value
      }
      if (!owner && hasIntrinsicXVars(code, id)) this.error('xVars requires a default-imported XCSS module.')
      if (hasIntrinsicXVars(code, id, 'xVariant') && !classPlan?.connections[file]) this.error('xVariant requires a connected XCSS module and inclusion in the configured TypeScript project.')
      if (!owner && hasIntrinsicXVars(code, id, 'xState')) this.error('xState requires a default-imported XCSS module.')
      let stateConvention: import('./xstate.js').StateConvention = 'camelCase'
      let stateAttributes: Record<string, string> | null = null
      let variableNames: Record<string, string> | null = null
      if (owner) {
        const artifact = resultFor(compiler.compile(owner), error => this.error(error)).get(owner)
        if (!artifact) this.error('Missing connected XCSS module ' + owner)
        variableNames = artifact.cssVars
        stateAttributes = artifact.stateAttributes
        stateConvention = artifact.stateConvention
      }
      const sites = classPlan?.sites.filter(site => site.moduleId === file) ?? []
      if (!sites.length) {
        const transformed = /\.[jt]sx$/i.test(id) ? (framework === 'solid' ? transformSolid(code, id, variableNames, stateAttributes, stateConvention) : transformReact(code, id, variableNames, stateAttributes, stateConvention)) : undefined
        const prelude = globalImport()
        const output = constantsImportTransform(transformed?.code ?? code, id, prelude)
        return prelude || output.code !== code ? { code: output.code, map: transformed ? null : output.map } : transformed
      }
      const literalStarts = new Set<number>()
      const source = ts.createSourceFile(id, code, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX)
      function literals(node: ts.Node) {
        if (ts.isJsxAttribute(node) && node.name.getText(source) === 'xVariant' && node.initializer && ts.isStringLiteral(node.initializer)) literalStarts.add(node.initializer.getStart(source))
        ts.forEachChild(node, literals)
      }
      literals(source)
      const imports = new Set<string>()
      const modules = new Map<string, NativeArtifact>()
      let variants = '__xcssResolveVariants'
      let variantProps = '__xcssResolveVariantProps'
      while (code.includes(variants)) variants += '_'
      while (code.includes(variantProps)) variantProps += '_'
      const edits = sites.map(site => {
        const entries = site.origins.map(origin => {
          let module = modules.get(origin.moduleId)
          if (!module) {
            module = resultFor(compiler.compile(origin.moduleId), error => this.error(error)).get(origin.moduleId)
            if (!module) this.error('Missing XCSS class module ' + origin.moduleId)
            modules.set(origin.moduleId, module)
          }
          let specifier = normalizePath(relative(dirname(id), fileFor(origin.moduleId)))
          if (!specifier.startsWith('.')) specifier = './' + specifier
          imports.add(specifier)
          const output = module.classes[origin.className]
          if (output === undefined) this.error('Missing XCSS class output for ' + origin.className)
          return [origin.variantLabel ?? output, output]
        })
        return { ...site, entries }
      })
      const render = (start: number, end: number, skipped?: typeof edits[number]): string => {
        const candidates = edits.filter(edit => edit !== skipped && edit.start >= start && edit.end <= end)
        const outer = candidates.filter(edit => !candidates.some(parent => parent !== edit && parent.start <= edit.start && parent.end >= edit.end))
        let result = code.slice(start, end)
        for (const edit of outer.sort((a,b) => b.start - a.start)) {
          const value = render(edit.start, edit.end, edit)
          const call = (edit.props ? variantProps : variants) + '(' + value + ', ' + JSON.stringify(edit.entries) + ')'
          const replacement = literalStarts.has(edit.start) ? '{' + call + '}' : call
          result = result.slice(0, edit.start - start) + replacement + result.slice(edit.end - start)
        }
        return result
      }
      let output = render(0, code.length)
      if (/\.[jt]sx$/i.test(id)) output = (framework === 'solid' ? transformSolid(output, id, variableNames, stateAttributes, stateConvention) : transformReact(output, id, variableNames, stateAttributes, stateConvention))?.code ?? output
      const helperImport = 'import { resolveVariants as ' + variants + ', resolveVariantProps as ' + variantProps + ' } from "@cross-css/vite";'
      return { code: globalImport() + constantsImports(output, id) + '\n' + helperImport + '\n' + [...imports].map(path => 'import ' + JSON.stringify(path) + ';').join('\n'), map: null }
    },
    async resolveId(source, importer, options) {
      if (source === globalCssId() || source === utilityModuleId || source === utilityCssId() || source === layerCssId()) return source
      if (parseVirtualId(source)) return source
      if (!isCrossCssId(source)) return null
      const resolved = await this.resolve(source, importer, { ...options, skipSelf: true })
      if (!resolved || resolved.external) return null
      const virtual = parseVirtualId(resolved.id) ?? createVirtualId(resolved.id)
      if (virtual) activeIds.add(virtual.id)
      return virtual?.id ?? null
    },
    async load(id) {
      if (id === layerCssId()) {
        await ensureSynchronized()
        const max = Math.max(0, ...Object.values(classPlan?.cascadeLevels ?? {}))
        const order = Array.from({ length: max + 1 }, (_, level) => 'layer-' + level)
        return { code: '@layer ' + order.join(', ') + ';\n', map: null, moduleSideEffects: true }
      }
      if (id === globalCssId()) {
        await ensureSynchronized()
        reportSharedWarnings(warning => this.warn(warning))
        for (const module of sources.keys()) this.addWatchFile(fileFor(module))
        const result = compiler.compileGlobals()
        resultFor(result, error => this.error(error))
        for (const diagnostic of result.diagnostics) if (diagnostic.severity === 'warning') this.warn({ message: diagnostic.message, id: fileFor(diagnostic.moduleId) })
        const artifact = result.artifacts[0]
        if (!artifact) return { code: '', map: null, moduleSideEffects: true }
        const map = JSON.parse(artifact.sourceMap)
        map.sources = map.sources.map((source: string) => fileFor(source)); map.sourceRoot = ''
        return { code: artifact.css, map, moduleSideEffects: true }
      }
      if (id === utilityModuleId) {
        utilityAsset = 'pending'
        return { code: `if (typeof document !== 'undefined') { const href = new URL("__XCSS_SHARED_UTILITIES_URL__", document.baseURI).href; if (![...document.querySelectorAll('link[rel="stylesheet"]')].some(link => link.href === href)) { const link = document.createElement('link'); link.rel = 'stylesheet'; link.href = href; document.head.append(link); } }`, moduleSideEffects: true }
      }
      if (id === utilityCssId()) {
        // Refresh from source on every shared-sheet request, including HMR removals.
        await ensureSynchronized()
        reportSharedWarnings(warning => this.warn(warning))
        const result = compiler.compileUtilities([...utilityEntries].sort())
        resultFor(result, error => this.error(error))
        const shared = result.utilities
        if (!shared) return { code: '', map: null, moduleSideEffects: true }
        const map = JSON.parse(shared.sourceMap)
        map.sources = map.sources.map((source: string) => fileFor(source)); map.sourceRoot = ''
        return { code: shared.css, map, moduleSideEffects: true }
      }
      const virtual = parseVirtualId(id)
      if (!virtual) return null
      // Vite's native CSS ?url loader emits and rewrites the stylesheet asset.
      if (virtual.kind !== 'module' && virtual.mode === 'url') return null
      activeIds.add(id)
      await ensureSynchronized()
      reportSharedWarnings(warning => this.warn(warning))
      // Vite turns load/transform watch dependencies into client imports. Missing
      // optional configs belong only to the server watcher (for creation events).
      for (const config of configFiles) {
        try { if ((await stat(config)).isFile()) this.addWatchFile(config) }
        catch (error) { if ((error as NodeJS.ErrnoException).code !== 'ENOENT') throw error }
      }
      for (const module of sources.keys()) this.addWatchFile(fileFor(module))
      const entry = idFor(virtual.sourcePath)
      if (virtual.kind === 'constants') {
        const result = compiler.compileConstants(entry)
        if (!result.success) this.error(result.diagnostics[0]?.message ?? 'Could not compile XCSS constants')
        for (const dependency of result.sourceDependencies) this.addWatchFile(fileFor(dependency))
        const imports: string[] = []
        const entries = Object.entries(result.values).map(([key, value]) => {
          let expression = JSON.stringify(value)
          const urls = cssAssetUrls(value)
          if (urls.length) {
            const parts: string[] = []
            let cursor = 0
            for (const match of urls) {
              if (/^(?:[a-z][a-z\d+.-]*:|\/\/|#)/i.test(match.url)) continue
              const suffixStart = match.url.search(/[?#]/)
              const path = suffixStart < 0 ? match.url : match.url.slice(0, suffixStart)
              const suffix = suffixStart < 0 ? '' : match.url.slice(suffixStart)
              const binding = '__xcssAsset' + imports.length
              imports.push('import ' + binding + ' from ' + JSON.stringify(path + '?url') + ';')
              parts.push(JSON.stringify(value.slice(cursor, match.start) + 'url("'), binding, JSON.stringify(suffix + '")'))
              cursor = match.end
            }
            if (parts.length) { parts.push(JSON.stringify(value.slice(cursor))); expression = parts.join(' + ') }
          }
          return '[' + JSON.stringify(key) + ', ' + expression + ']'
        })
        return { code: imports.join('\n') + '\nexport const xConstants = Object.fromEntries([' + entries.join(',') + ']);', map: null, moduleSideEffects: false }
      }
      const result = compiler.compile(entry, false, virtual.kind === 'bundle', virtual.kind !== 'bundle' && virtual.mode === 'module')
      const artifacts = resultFor(result, error => this.error(error))
      for (const diagnostic of result.diagnostics) if (diagnostic.severity === 'warning') this.warn({ message: diagnostic.message, id: fileFor(diagnostic.moduleId) })
      const artifact = artifacts.get(entry)
      if (!artifact) this.error('XCSS did not produce the requested module')
      if (virtual.kind !== 'module') {
        const map = JSON.parse(artifact.sourceMap)
        // Engine maps use project-relative identities, while Vite resolves map
        // sources relative to the virtual stylesheet's directory.
        map.sources = map.sources.map((source: string) => fileFor(source))
        map.sourceRoot = ''
        return { code: artifact.css, map, moduleSideEffects: true }
      }
      if (virtual.mode === 'url' && !build) {
        const direct = createCssId(virtual.sourcePath, true, 'direct')
        const path = virtual.sourcePath.startsWith(normalizePath(root) + '/')
          ? direct.slice(normalizePath(root).length + 1)
          : '@fs/' + direct
        return { code: 'export default ' + JSON.stringify(base + path) + ';', map: null }
      }
      if (virtual.mode !== 'module') return { code: 'export { default } from ' + JSON.stringify(createCssId(virtual.sourcePath, true, virtual.mode)) + ';', map: null }
      const imports: string[] = ['import ' + JSON.stringify(layerCssId()) + ';']
      if (virtual.kind === 'module') {
        const added = !utilityEntries.has(entry)
        utilityEntries.add(entry)
        // Keep the shared sheet imported even when empty, so adding the first util works through HMR.
        if (!build || result.utilities) imports.push('import ' + JSON.stringify(build ? utilityModuleId : utilityCssId()) + ';')
        if (added && devServer) {
          const shared = devServer.moduleGraph.getModuleById(utilityCssId())
          if (shared) {
            devServer.moduleGraph.invalidateModule(shared)
            devServer.ws.send({ type: 'update', updates: [{ type: 'js-update', path: shared.url, acceptedPath: shared.url, timestamp: Date.now() }] })
          }
        }
      }
      const seen = new Set<string>()
      const visit = (moduleId: string) => {
        if (seen.has(moduleId)) return
        seen.add(moduleId)
        const module = artifacts.get(moduleId)
        if (!module) this.error('Missing composition artifact: ' + moduleId)
        for (const dependency of module.stylesheetDependencies) visit(dependency)
        imports.push('import ' + JSON.stringify(createCssId(fileFor(moduleId))) + ';')
      }
      if (!isGlobalXcssId(entry)) visit(entry)
      else imports.push(globalImport())
      const dictionary = (values: Record<string, string>) => 'JSON.parse(' + JSON.stringify(JSON.stringify(values)) + ')'
      return {
        code: [...imports, 'export { xConstants } from ' + JSON.stringify(virtual.sourcePath + '?xcss-constants') + ';', 'export default ' + dictionary(artifact.classes) + ';'].join('\n'),
        map: null,
        moduleSideEffects: true,
      }
    },
    async renderStart() {
      if (!utilityAsset) return
      const result = compiler.compileUtilities([...utilityEntries].sort())
      resultFor(result, error => this.error(error))
      let css = result.utilities?.css ?? ''
      // The shared artifact is emitted after graph discovery, so lazy modules participate too.
      const urls = cssAssetUrls(css)
      for (const match of urls.reverse()) {
        const url = match.url
        if (/^(?:[a-z][a-z\d+.-]*:|\/|#)/i.test(url)) continue
        const suffixStart = url.search(/[?#]/)
        const path = suffixStart === -1 ? url : url.slice(0, suffixStart)
        const suffix = suffixStart === -1 ? '' : url.slice(suffixStart)
        let decoded = path
        try { decoded = decodeURIComponent(path) } catch { /* Retain literal percent signs. */ }
        const filename = fileFor(decoded)
        const reference = this.emitFile({ type: 'asset', name: basename(filename), source: await readFile(filename) })
        const assetPath = this.getFileName(reference)
        const target = base === './' || base === '' ? relative(assetsDir, assetPath).replaceAll('\\', '/') : base + assetPath
        css = css.slice(0, match.start) + 'url(' + JSON.stringify(target + suffix) + ')' + css.slice(match.end)
      }
      if (result.utilities) {
        const map = JSON.parse(result.utilities.sourceMap)
        map.sources = map.sources.map((source: string) => normalizePath(relative(resolvePath(root, outDir, assetsDir), fileFor(source))))
        map.sourceRoot = ''
        const reference = this.emitFile({ type: 'asset', name: 'xcss-utils.css.map', source: JSON.stringify(map) })
        css += '\n/*# sourceMappingURL=' + normalizePath(relative(assetsDir, this.getFileName(reference))) + ' */\n'
      }
      utilityAsset = this.emitFile({ type: 'asset', name: 'xcss-utils.css', source: css })
      utilityFile = this.getFileName(utilityAsset)
    },
    renderChunk(code, chunk) {
      if (!utilityFile || !code.includes('__XCSS_SHARED_UTILITIES_URL__')) return null
      const href = base === './' || base === ''
        ? `new URL(${JSON.stringify(relative(dirname(chunk.fileName), utilityFile).replaceAll('\\', '/'))}, import.meta.url).href`
        : JSON.stringify(base + utilityFile)
      return { code: code.replace(/(["'])__XCSS_SHARED_UTILITIES_URL__\1/g, href), map: null }
    },
    transformIndexHtml: { order: 'pre', async handler() {
      await ensureSynchronized()
      if (!globalImport()) return
      return [{ tag: 'script', attrs: { type: 'module' }, children: globalImport(), injectTo: 'head-prepend' }]
    } },
    generateBundle: { order: 'post', handler(_options, bundle) {
      if (!utilityFile) return
      for (const asset of Object.values(bundle)) {
        if (asset.type === 'asset' && asset.fileName.endsWith('.html') && typeof asset.source === 'string') {
          const link = '<link rel="stylesheet" href="' + (base + utilityFile).replaceAll('&', '&amp;').replaceAll('"', '&quot;') + '">'
          asset.source = /<\/head>/i.test(asset.source)
            ? asset.source.replace(/<\/head>/i, match => link + match)
            : link + asset.source
        }
      }
    } },
    handleHotUpdate(context) {
      if (!projectSource.test(context.file) && !configFiles.has(normalizePath(context.file))) return
      invalidate(context.server)
      const affected = new Set<ModuleNode>(context.modules)
      for (const id of activeIds) { const module = context.server.moduleGraph.getModuleById(id); if (module) affected.add(module) }
      for (const id of jsxModules) { const module = context.server.moduleGraph.getModuleById(id); if (module) affected.add(module) }
      const globals = context.server.moduleGraph.getModuleById(globalCssId())
      if (globals) affected.add(globals)
      const shared = context.server.moduleGraph.getModuleById(utilityCssId())
      if (shared) affected.add(shared)
      const layers = context.server.moduleGraph.getModuleById(layerCssId())
      if (layers) affected.add(layers)
      return [...affected]
    },
  }
}
async function findXcssFiles(root: string): Promise<string[]> {
  const result: string[] = []
  async function visit(directory: string): Promise<void> {
    for (const entry of await readdir(directory, { withFileTypes: true })) {
      if (entry.isSymbolicLink()) continue
      if (entry.isDirectory() && ['node_modules', '.git', 'dist', 'target', 'coverage', '.xcss'].includes(entry.name)) continue
      const path = join(directory, entry.name)
      if (entry.isDirectory()) await visit(path)
      else if (entry.isFile() && path.toLowerCase().endsWith('.xcss')) result.push(normalizePath(path))
    }
  }
  await visit(root)
  return result.sort()
}
export { xcss }
