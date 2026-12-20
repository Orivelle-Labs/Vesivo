import { test } from 'node:test';
import { strict as assert } from 'node:assert';
import { checkModelRuntime } from '../../tools/transition/model-runtime.mjs';

test('model diagnostics use the selected production build and reject the old CLI', () => {
  const modules = ['model_login', 'model', 'agent_model', 'responses'];
  const stage = '/project with spaces/T/source';
  const info = 'vesivo: ' + modules.map(name => stage.replaceAll(' ', '\\ ') + '/src-tauri/src/' + name + '.rs').join(' ');
  const host = Buffer.from('chatgpt.tokens.use.direct');
  assert.equal(checkModelRuntime(info, stage, host).legacyCli, false);
  assert.throws(() => checkModelRuntime(info, '/other', host), /Missing staged/);
  assert.throws(() => checkModelRuntime(info + ' /project/src-tauri/src/codex_owned.rs', stage, host), /test-only/);
  assert.throws(() => checkModelRuntime(info, stage, Buffer.from('CodexCLI.app/Contents/MacOS/codex')), /Legacy/);
  assert.throws(() => checkModelRuntime(info, stage, Buffer.from('')), /scope missing/);
});
