import { fileURLToPath } from 'node:url'
import ts from 'typescript'
import { expect, it } from 'vitest'
import { compilerTimeout } from './integration-timeouts.js'

function consumer(source: string, moduleResolution = ts.ModuleResolutionKind.NodeNext) {
  const file = fileURLToPath(new URL('./types-consumer.tsx', import.meta.url))
  const options: ts.CompilerOptions = {
    noEmit: true,
    strict: true,
    jsx: ts.JsxEmit.Preserve,
    target: ts.ScriptTarget.ESNext,
    module: moduleResolution === ts.ModuleResolutionKind.NodeNext ? ts.ModuleKind.NodeNext : ts.ModuleKind.ESNext,
    moduleResolution,
    types: [],
  }
  const host = ts.createCompilerHost(options)
  const same = (path: string) => path.replaceAll('\\', '/') === file.replaceAll('\\', '/')
  const exists = host.fileExists.bind(host)
  const read = host.readFile.bind(host)
  const getSourceFile = host.getSourceFile.bind(host)
  host.fileExists = path => same(path) || exists(path)
  host.readFile = path => same(path) ? source : read(path)
  host.getSourceFile = (path, languageVersion, onError, shouldCreateNewSourceFile) => same(path)
    ? ts.createSourceFile(path, source, languageVersion)
    : getSourceFile(path, languageVersion, onError, shouldCreateNewSourceFile)
  const client = fileURLToPath(new URL('../client.d.ts', import.meta.url))
  return ts.createProgram([client, file], options, host)
}

it.each([
  ['NodeNext', ts.ModuleResolutionKind.NodeNext],
  ['Bundler', ts.ModuleResolutionKind.Bundler],
] as const)('resolves shared class types without framework declarations under %s', (_, resolution) => {
  const program = consumer(`
    import type { ClassName, XState, XVariant } from '@cross-css/vite/types';
    const variants: XVariant = ['primary', false, null, undefined] as const;
    // @ts-expect-error Variants accept only flat arrays.
    const nestedVariants: XVariant = [['primary']];
    // @ts-expect-error Object maps are class composition, not variant inputs.
    const variantMap: XVariant = { primary: true };
    const states: XState = { selected: true, phase: 'draft', hidden: undefined };
    // @ts-expect-error States accept booleans and strings.
    const invalidStates: XState = { selected: 1 };
    import styles from './Button.xcss';
    const name: ClassName = styles.button;
    declare const external: string;
    declare const condition: boolean;
    declare const number: number;
    const classes: ClassName = [name, [external, condition && name], false, null, undefined] as const;
    const mutable: ClassName[] = [external, number, condition, { [styles.button]: condition }];
    const composition: ClassName = mutable;
    const text: string = styles.button;
    // @ts-expect-error Compositions are not necessarily strings.
    const invalid: string = classes;
    declare global { namespace JSX { interface IntrinsicElements { button: { xClass?: ClassName } } } }
    export function Button(props: { class?: ClassName }) {
      return <button xClass={[styles.Button, props.class]} />;
    }
    export function SubmitButton(props: { class?: ClassName }) {
      return <Button class={[styles.SubmitButton, props.class]} />;
    }
  `, resolution)
  expect(ts.getPreEmitDiagnostics(program).map(d => ts.flattenDiagnosticMessageText(d.messageText, '\n'))).toEqual([])
  expect(program.getSourceFiles().map(file => file.fileName.replaceAll('\\', '/'))
    .filter(path => /\/(?:@types\/react|react|solid-js|@solidjs)\//.test(path))).toEqual([])
}, compilerTimeout)

it('removes the former XClass export', () => {
  const program = consumer(`import type { XClass } from '@cross-css/vite/types';`)
  const diagnostics = ts.getPreEmitDiagnostics(program)
  expect(diagnostics.map(d => d.code)).toEqual([2305])
  expect(ts.flattenDiagnosticMessageText(diagnostics[0].messageText, '\n')).toContain('XClass')
}, compilerTimeout)

it('requires shared class type imports to use the neutral entry point', () => {
  const program = consumer(`
    import type { ClassName as ReactClassName } from '@cross-css/vite/react';
    import type { ClassName as SolidClassName } from '@cross-css/vite/solidjs';
  `)
  const diagnostics = ts.getPreEmitDiagnostics(program)
  expect(diagnostics.map(d => d.code)).toEqual([2305, 2459])
  expect(diagnostics.every(d => ts.flattenDiagnosticMessageText(d.messageText, '\n').includes('ClassName'))).toBe(true)
}, compilerTimeout)

it.each(['react', 'solidjs'] as const)('types HTML and SVG xState props in %s', framework => {
  const prelude = framework === 'react'
    ? "import * as React from 'react';"
    : '/** @jsxImportSource @solidjs/web */'
  const program = consumer(`
    ${prelude}
    import '@cross-css/vite/${framework}';
    <div xState={{ selected: true, phase: 'draft' }} />;
    <svg xState={{ selected: false }}><path xState={null} /></svg>;
    // @ts-expect-error State values cannot be numbers.
    <path xState={{ selected: 1 }} />;
  `)
  expect(ts.getPreEmitDiagnostics(program).map(d => ts.flattenDiagnosticMessageText(d.messageText, '\n'))).toEqual([])
}, compilerTimeout)
