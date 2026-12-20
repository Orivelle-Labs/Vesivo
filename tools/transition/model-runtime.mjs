import { strict as assert } from 'node:assert';

// Inspect the actual non-test Cargo target. The retired startup probe was
// bound to a different implementation and must never run on current builds.
export function checkModelRuntime(depInfo, stage, binary) {
  const inputs = depInfo.replaceAll('\\ ', ' ').split(/\r?\n/)[0];
  const native = ['model_login.rs', 'model.rs', 'agent_model.rs', 'responses.rs'];
  for (const file of native) {
    assert(inputs.includes(' ' + stage + '/src-tauri/src/' + file + ' ') ||
      inputs.endsWith(' ' + stage + '/src-tauri/src/' + file), 'Missing staged native model input ' + file);
  }
  assert(!/\/src-tauri\/src\/codex(?:[_.\/])|\/tools\/phase4\/codex-observation-native\//.test(inputs),
    'A test-only Codex component was compiled into the desktop target');
  assert(!binary.includes('CodexCLI.app/Contents/MacOS/codex'), 'Legacy executable path in host');
  assert(binary.includes('chatgpt.tokens.use.direct'), 'Native ChatGPT login scope missing');
  return { native, legacyCli: false };
}
