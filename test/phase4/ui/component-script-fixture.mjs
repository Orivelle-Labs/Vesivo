import assert from 'node:assert/strict';
import { compileScript } from 'vue/compiler-sfc';
import ts from 'typescript';

/** Unit-only evaluator: dependencies are explicit in-memory ports, never native imports. */
export function componentScript(descriptor, modules, inlineTemplate = false) {
  const compiled = compileScript(descriptor, { id: 'owned-component-fixture', inlineTemplate });
  let js = ts.transpileModule(compiled.content, { compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext } }).outputText;
  js = js.replace(/^import\s+(.+?)\s+from\s+['"]([^'"]+)['"];?$/gm, (_line, specifier, name) => {
    assert.ok(modules[name], 'unexpected script dependency ' + name);
    const binding = specifier.startsWith('{') ? specifier.replace(/\bas\b/g, ':') : '{default: ' + specifier + '}';
    return 'const ' + binding + ' = modules[' + JSON.stringify(name) + '];';
  }).replace('export default', 'return');
  return new Function('modules', js)(modules);
}

// Expose all popover actions to the non-DOM renderer. Browser acceptance
// separately exercises the real Reka trigger, focus and dismissal.
const menu = { inheritAttrs:false, setup: (_, { slots }) => () => slots.default?.() };
export const menuStubs = { DropdownMenuRoot:menu, DropdownMenuTrigger:menu, DropdownMenuContent:menu, DropdownMenuItem:menu };
