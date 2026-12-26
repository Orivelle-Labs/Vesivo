import assert from 'node:assert/strict';
import test from 'node:test';
import { isWindowsDesktop } from '../../../client/platform.ts';

test('desktop labels follow the Windows host and the local development platform', () => {
  assert.equal(isWindowsDesktop('http://tauri.localhost'), true);
  assert.equal(isWindowsDesktop('http://localhost:1428', 'Win32'), true);
  for (const [origin, platform] of [
    ['tauri://localhost', 'MacIntel'],
    ['http://localhost:1428', 'MacIntel'],
    ['http://tauri.localhost.example.org', 'Win32'],
    ['http://localhost:3000', 'Win32'],
    [undefined, undefined],
  ]) {
    assert.equal(isWindowsDesktop(origin, platform), false);
  }
});
