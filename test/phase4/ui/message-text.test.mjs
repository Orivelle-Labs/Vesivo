import test from 'node:test';
import assert from 'node:assert/strict';
import { messageBody, messageRuns, plainMessageText } from '../../../client/message-text.ts';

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

test('Feishu bold survives escaped delimiters, Markdown fragments and mentions', () => {
  for (const value of ['<B>发布范围</B>', '&lt;b&gt;发布范围&lt;/b&gt;', '\\<b\\>发布范围\\</b\\>', '<strong>发布范围<\\/strong>']) {
    assert.deepEqual(messageRuns(value).map(r=>[r.text,r.bold]),[['发布范围',true]]);
  }
  const runs = messageRuns('请<b>核对 ** @小许</b> 的 __备注__');
  assert.equal(runs.map(r=>r.text).join(''),'请核对 ** @小许 的 备注');
  assert.deepEqual(runs.filter(r=>r.bold).map(r=>r.text),['核对 ** ','@小许','备注']);
  assert.ok(runs.find(r=>r.text==='@小许').mention);
  for (const literal of ['&lt;b onclick=x&gt;保留&lt;/b&gt;','&lt;img src=x&gt;', '\\<b>未闭合']) {
    assert.equal(messageRuns(literal).map(r=>r.text).join(''),literal);
  }
});

test('clipped bold stays readable in excerpts, while full messages preserve unfinished tags', () => {
  const cases = [
    ['📅'+'会'.repeat(84),'<b>周五'],
    ['会'.repeat(592),'<b>周五</b'],
    ['会'.repeat(404),'<strong>周五</stro…'],
  ];
  for (const [prefix,tail] of cases) {
    const text=prefix+tail;
    assert.equal(plainMessageText(text),text);
    assert.equal(plainMessageText(text,true),prefix+(text.endsWith('…')?'周五…':'周五'));
    assert.equal(messageRuns(text,true).find(r=>r.text.startsWith('周五')).bold,true);
  }
  for (const literal of ['金额 < 50，<img src=x>','这里的 <b> 是什么意思？','<b>']) {
    assert.equal(plainMessageText(literal,true),literal);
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
