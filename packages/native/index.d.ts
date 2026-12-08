// Generated from napi-rs binding metadata. Do not edit by hand.
export interface NamingConventions {
constants?: 'camelCase' | 'kebab-case'
classes?: 'camelCase' | 'kebab-case'
states?: 'camelCase' | 'kebab-case'
variantGroups?: 'camelCase' | 'kebab-case'
}

export interface EditorPosition {
line: number
character: number
}

export interface EditorRange {
start: EditorPosition
end: EditorPosition
}

export interface EditorLocation {
uri: string
range: EditorRange
}

export interface EditorRenameEdit {
location: EditorLocation
newText: string
}

export interface EditorDiagnostic {
code: string
label: string
legacyCode?: string
messageParts: Array<DiagnosticMessagePart>
severity: string
location: EditorLocation
related: Array<EditorLocation>
}

export interface DiagnosticMessagePart {
kind: 'text' | 'type' | 'code' | 'number'
text?: string
valueType?: HoverType
value?: number
}

export interface SemanticToken {
line: number
character: number
length: number
tokenType: number
declaration: boolean
}

export interface EditorDocument {
revision: number
diagnostics: Array<EditorDiagnostic>
tokens: Array<SemanticToken>
}

export interface EditorWarning {
code: string
category: string
message: string
range: EditorRange
}

export interface CssValuePart {
text?: string
valueType?: string
range: EditorRange
}

export interface CssDeclaration {
property: string
propertyRange: EditorRange
valueRange: EditorRange
context: string
checkable: boolean
parts: Array<CssValuePart>
}

export interface Suppression {
line: number
codes: Array<string>
}

export interface CssDeclarations {
revision: number
declarations: Array<CssDeclaration>
suppressions: Array<Suppression>
}

export interface CssFunction {
name: string
range: EditorRange
}

export interface CssValue {
property?: string
text: string
range: EditorRange
parts: Array<CssValuePart>
checkable: boolean
functions: Array<CssFunction>
}

export interface CssValues {
revision: number
values: Array<CssValue>
}

export interface Specificity {
ids: number
classes: number
types: number
}

export interface SelectorPart {
kind: string
range: EditorRange
}

export interface Selector {
range: EditorRange
parts: Array<SelectorPart>
specificity?: Specificity
reason?: string
}

export interface Selectors {
revision: number
selectors: Array<Selector>
}

export interface EditorHover {
range: EditorRange
kind: 'namespace' | 'keyframe' | 'variable' | 'injection' | 'function' | 'util' | 'parameter' | 'constant' | 'class'
name: string
declaration: EditorLocation
valueType: HoverType
signature?: HoverSignature
variable?: HoverVariable
constantValue?: string
}

export interface HoverType {
kind: 'unknown' | 'named' | 'union'
name?: string
members?: Array<HoverType>
}

export interface HoverParameter {
name: string
valueType: HoverType
defaultValue?: string
}

export interface HoverSignature {
parameters: Array<HoverParameter>
acceptsContent: boolean
}

export interface HoverVariable {
inherits: boolean
initialValue?: string
}

export interface EditorDefinitionDetails {
origin: EditorRange
targets: Array<EditorLocation>
}

export interface EditorCompletion {
label: string
kind: string
range: EditorRange
newText: string
}

export interface EditorExportedSymbol {
module: string
kind: string
name: string
group?: string
}

export interface LanguageServiceCapabilities {
apiVersion: number
tokenTypes: Array<string>
tokenModifiers: Array<string>
}

export declare function languageServiceCapabilities(): LanguageServiceCapabilities

export interface NativeSpan {
start: number
end: number
}

export interface NativeLocation {
moduleId: string
span: NativeSpan
}

export interface NativeDiagnostic {
code: string
message: string
severity: string
moduleId: string
span: NativeSpan
line: number
column: number
related: Array<NativeLocation>
}

export interface NativeArtifact {
moduleId: string
css: string
sourceMap: string
classes: Record<string, string>
customProperties: Record<string, string>
cssVars: Record<string, string>
stateAttributes: Record<string, string>
stateConvention: 'camelCase' | 'kebab-case'
stylesheetDependencies: Array<string>
nativeImports: Array<string>
sourceDependencies: Array<string>
}

export interface NativeCompilation {
success: boolean
artifacts: Array<NativeArtifact>
diagnostics: Array<NativeDiagnostic>
utilities?: NativeUtilities
}

export interface NativeConstants {
success: boolean
values: Record<string, string>
sourceDependencies: Array<string>
diagnostics: Array<NativeDiagnostic>
}

export interface NativeUtilities {
css: string
sourceMap: string
sourceDependencies: Array<string>
rules: Array<NativeUtilityRule>
}

export interface NativeUtilityRule {
key: string
css: string
sourceMap: string
}

export interface NativeInspection {
imports: Array<string>
variantSources: Array<string>
}

export interface NativeProjectSource {
path: string
text: string
}

export interface NativeClassOrigin {
moduleId: string
className: string
variantLabel?: string
}

export interface NativeClassSite {
props: boolean
moduleId: string
start: number
end: number
origins: Array<NativeClassOrigin>
}

export interface NativeClassUsagePlan {
connections: Record<string, string>
cascadeLevels: Record<string, number>
sites: Array<NativeClassSite>
diagnostics: Array<NativeDiagnostic>
}

export declare function inspect(source: string): NativeInspection

export interface SourceFormatOptions {
tabWidth?: number
useTabs?: boolean
printWidth?: number
endOfLine?: string
}

export interface FormatDiagnostic {
code: string
message: string
/** UTF-16 positions in the original source, not Rust byte offsets. */
range: EditorRange
}

export interface SourceFormatResult {
text?: string
diagnostics: Array<FormatDiagnostic>
}

export declare function formatSource(source: string, options?: SourceFormatOptions | undefined | null): SourceFormatResult

export declare class LanguageService {

 cssValues(uri: string): CssValues
 selectors(uri: string): Selectors
 warnings(uri: string): Array<EditorWarning>
 classWarnings(uri: string): Array<EditorWarning>
 cssDeclarations(uri: string): CssDeclarations
 constructor()
 setSuffixLength(length: number): void
 setNamingConventions(options: NamingConventions): void
 setTypescriptProject(config?: string | undefined | null): void
 typescriptProjectWarning(): string | null
 setTypescriptFile(path: string, revision: number, source: string): void
 removeTypescriptFile(path: string, revision: number): void
 setFile(uri: string, revision: number, source: string): void
 removeFile(uri: string, revision: number): void
 setResolution(importer: string, specifier: string, target?: string | undefined | null): void
 document(uri: string, includeTokens?: boolean | undefined | null): EditorDocument
 definition(uri: string, position: EditorPosition): Array<EditorLocation>
 definitionDetails(uri: string, position: EditorPosition): EditorDefinitionDetails | null
 references(uri: string, position: EditorPosition, includeDeclaration: boolean): Array<EditorLocation>
 renameConstant(uri: string, position: EditorPosition, newName: string): Array<EditorRenameEdit> | null
 symbolsAt(uri: string, position: EditorPosition): Array<EditorExportedSymbol>
 referencesForSymbols(symbols: Array<EditorExportedSymbol>, includeDeclaration: boolean): Array<EditorLocation>
 completion(uri: string, position: EditorPosition): Array<EditorCompletion>
 hover(uri: string, position: EditorPosition): EditorHover | null
}

export declare class Compiler {

 constructor()
 configureProject(root: string, config?: string | undefined | null): Array<string>
 projectTsconfig(): string
 resolveImport(importer: string, specifier: string): string | null
 clearClassUsage(): void
/** Replace the immutable TS project inputs independently of class-usage planning. */
 setTypescriptSources(config: string | undefined | null, sources: Array<NativeProjectSource>): void
 planClassUsage(config: string, sources: Array<NativeProjectSource>): NativeClassUsagePlan
 setFile(moduleId: string, revision: number, source: string): void
 removeFile(moduleId: string, revision: number): void
 setResolution(importer: string, specifier: string, target?: string | undefined | null): void
 compileUtilities(entries: Array<string>): NativeCompilation
 compileGlobals(): NativeCompilation
 compileConstants(entry: string): NativeConstants
 compile(entry: string, minify?: boolean | undefined | null, bundle?: boolean | undefined | null, omitLayerOrder?: boolean | undefined | null): NativeCompilation
}
