import test from 'node:test';
import assert from 'node:assert/strict';
import { messageBody, messageRuns } from '../../../client/message-text.ts';

test('only balanced Feishu styles and Markdown emphasis become formatted text', () => {
  const runs = messageRuns('普通<b>加粗<i>嵌套</i></b> **周二** 或 __周三__<br/>结束');
  assert.deepEqual(runs.filter(r=>r.bold).map(r=>r.text),['加粗','嵌套','周二','周三']);
  assert.deepEqual(runs.filter(r=>r.italic).map(r=>r.text),['嵌套']);
  assert.equal(runs.map(r=>r.text).join(''),'普通加粗嵌套 周二 或 周三\n结束');
  for (const literal of ['a__b__c','<b>未闭合','**未闭合','<img src=x>','<strong onclick="test">字</strong>']) {
    assert.equal(messageRuns(literal).map(r=>r.text).join(''),literal);
    assert.ok(messageRuns(literal).every(r=>!r.bold));
  }
});

test('mentions preserve text and exclude email addresses, deleted bodies always take precedence', () => {
  const text = '请 @小李 @所有人 联系 a@example.org，@我';
  const runs = messageRuns(text);
  assert.deepEqual(runs.filter(r=>r.mention).map(r=>r.text),['@小李','@所有人','@我']);
  assert.equal(runs.map(r=>r.text).join(''),text);
  const card = {msgType:'interactive',richText:'通知'};
  assert.equal(messageBody(card),'通知');
  assert.equal(messageBody({...card,deleted:true}),'消息已撤回');
  assert.equal(messageBody({...card,bodyDeleted:true}),'正文已删除');
  assert.equal(messageBody({msgType:'interactive'}),'消息卡片 · 本机暂无正文');
});
