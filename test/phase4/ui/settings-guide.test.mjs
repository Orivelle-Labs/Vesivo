import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
const read = file => readFileSync(new URL('../../../'+file, import.meta.url), 'utf8');

test('the offline installation guide retains signing and recovery disclosures after settings simplification', () => {
  const guide = read('docs/phase4/user/guide.md');
  for(const text of ['自签名','未经过 Apple 公证','macOS15尚未实测','不要绕过','签名信息.txt','备份','退出 Vesivo'])assert.ok(guide.includes(text),text);
  assert.doesNotMatch(guide,/设置 → 关于 Vesivo|标为已看|提高新额度|默认预算/);
  assert.match(guide,/左下角的飞书账号/);
  assert.match(guide,/确认学习模型/);
});
