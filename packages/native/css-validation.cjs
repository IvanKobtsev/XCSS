"use strict";
Object.defineProperty(exports, "__esModule", { value: true });
exports.representatives = exports.defaultCssValidation = void 0;
exports.advance = advance;
exports.project = project;
exports.validateCss = validateCss;
const { extension, namesOnly } = require("./css-grammar.json");
const { lexer, parse, walk } = require("css-tree").fork(extension);
exports.defaultCssValidation = { checkCssProperties: true, checkCssValues: true };
exports.representatives = Object.freeze({
    number: '1', integer: '1', length: '1px', 'length-percentage': '1px', percentage: '1%',
    angle: '1deg', time: '1s', frequency: '1Hz', resolution: '1dppx', flex: '1fr', color: 'red',
    image: 'linear-gradient(red, blue)', url: 'url("data:,")',
    'transform-function': 'matrix(1, 0, 0, 1, 0, 0)', 'transform-list': 'matrix(1, 0, 0, 1, 0, 0)',
});
function advance(start, text) {
    // Match XCSS SourceFile's line model; offsets/columns count UTF-16 units.
    const lines = text.split('\n');
    return { line: start.line + lines.length - 1, character: lines.length === 1 ? start.character + text.length : lines.at(-1).length };
}
function project(parts) {
    let text = '';
    const spans = [];
    for (const part of parts) {
        const replacement = part.valueType ? (Object.hasOwn(exports.representatives, part.valueType) ? exports.representatives[part.valueType] : undefined) : part.text;
        if (replacement == null)
            return null;
        const start = text.length;
        text += replacement;
        spans.push({ start, end: text.length, part });
    }
    return { text, spans };
}
function warning(code, message, range) {
    return { code, source: 'CSS', severity: 2, message, range };
}
function validateCss(input, options = exports.defaultCssValidation, log = () => { }) {
    const diagnostics = [];
    for (const declaration of input.declarations) {
        try {
            const { property } = declaration;
            if (property.startsWith('--'))
                continue;
            if (lexer.checkPropertyName(property)) {
                if (options.checkCssProperties && !namesOnly.includes(property.toLowerCase()))
                    diagnostics.push(warning('XC-500', `Unknown CSS property “${property}”.`, declaration.propertyRange));
                continue;
            }
            if (!options.checkCssValues || !declaration.checkable)
                continue;
            if (!declaration.parts.length || declaration.parts.every(part => !part.valueType && !(part.text ?? '').replace(/\/\*[\s\S]*?\*\//g, '').trim())) {
                diagnostics.push(warning('XC-502', "Empty CSS value for property " + property + ".", declaration.valueRange));
                continue;
            }
            const projection = project(declaration.parts);
            if (!projection)
                continue;
            // Strip !important structurally and compensate for the synthetic "x:" prefix.
            // param() permits colons and type(<...>) outside the normal value parser.
            // Let the lexer tokenize those arguments directly from a Raw node.
            const raw = property.toLowerCase() === 'link-parameters';
            let parsed;
            try {
                parsed = parse(`x:${projection.text}`, { context: 'declaration', positions: true, offset: -2, parseValue: !raw });
            }
            catch (error) {
                if (!(error instanceof SyntaxError))
                    throw error;
                diagnostics.push(warning('XC-501', `Invalid CSS value for “${property}”.`, declaration.valueRange));
                continue;
            }
            const value = parsed.value;
            if (value.type !== (raw ? 'Raw' : 'Value') || !value.loc) {
                diagnostics.push(warning('XC-501', `Invalid CSS value for “${property}”.`, declaration.valueRange));
                continue;
            }
            const begin = value.loc.start.offset;
            const end = value.loc.end.offset;
            let unresolved = false;
            walk(value, node => { if (node.type === 'Function' && node.name.toLowerCase() === 'var')
                unresolved = true; });
            if (unresolved)
                continue;
            const match = lexer.matchProperty(property, value);
            if (!match.error) {
                // CSS UI forbids a leading underscore in a quoted navigation target.
                if (/^nav-(up|down|left|right)$/i.test(property) && value.children.last?.type === 'String' &&
                    value.children.last.value.startsWith('_'))
                    diagnostics.push(warning('XC-501', `Invalid CSS value for “${property}”.`, declaration.valueRange));
                continue;
            }
            if (match.error.name !== 'SyntaxMatchError') {
                log(`CSS validator could not check property ${property}: ${match.error.name}`);
                continue;
            }
            const typed = declaration.parts.filter(part => part.valueType);
            const literal = projection.spans.filter(span => !span.part.valueType && span.start < end && span.end > begin)
                .map(span => projection.text.slice(Math.max(begin, span.start), Math.min(end, span.end))).join('');
            // Only examine the parsed value; its terminal !important is already excluded.
            const standalone = typed.length === 1 && !literal.replace(/\/\*[\s\S]*?\*\//g, '').trim();
            if (standalone) {
                diagnostics.push(warning('XC-501', `A value of type “${typed[0].valueType}” is not valid for CSS property “${property}”.`, typed[0].range));
                continue;
            }
            const error = match.error;
            const start = error.loc?.start.offset;
            const finish = error.loc?.end.offset;
            let range = declaration.valueRange;
            if (start !== undefined && finish !== undefined && finish > start) {
                const first = projection.spans.find(span => span.start <= start && span.end > start);
                const last = projection.spans.find(span => span.start < finish && span.end >= finish);
                if (first && last)
                    range = {
                        start: first.part.valueType ? first.part.range.start : advance(first.part.range.start, (first.part.text ?? '').slice(0, start - first.start)),
                        end: last.part.valueType ? last.part.range.end : advance(last.part.range.start, (last.part.text ?? '').slice(0, finish - last.start)),
                    };
            }
            diagnostics.push(warning('XC-501', `Invalid CSS value for “${property}”.`, range));
        }
        catch {
            // Do not leak synthetic values through library exception messages.
            log(`CSS validator failed for property ${declaration.property}; native XCSS diagnostics remain available.`);
        }
    }
    return diagnostics.filter(diagnostic => !(input.suppressions ?? []).some(suppression =>
        suppression.line === diagnostic.range.start.line && suppression.codes.includes(diagnostic.code)));
}
