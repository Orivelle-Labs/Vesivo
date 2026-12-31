import test from 'node:test';
import assert from 'node:assert/strict';
import examples from '../../fixtures/feishu-paragraphs.json' with { type:'json' };
import { messageBody, messageParagraphs, messageRuns, plainMessageText } from '../../../client/message-text.ts';

test('legacy Feishu snapshots and already normalized native messages use the same paragraphs', () => {
  for (const {text,expected} of examples) {
    assert.equal(messageParagraphs(text),expected,text);
    assert.equal(messageParagraphs(expected),expected,text);
    assert.equal(messageParagraphs(text,true),expected,text);
    assert.deepEqual(messageRuns(text,true,true),messageRuns(expected,true,true),text);
  }
});

test('message and quote bodies keep paragraphs, mentions, styled text and the complete URL', () => {
  const url = 'https://team.feishu.cn/wiki/Example123?from=from_copylink&lang=zh';
  const text = '<p>[撒花] @所有人 </p><p><b>二</b><br/>补充</p><p>三 '+url+'</p>';
  const body = '[撒花] @所有人\n二\n补充\n三 '+url;
  for (const source of [messageBody({msgType:'text',text}),messageBody({msgType:'post',richText:text}),body]) {
    assert.equal(plainMessageText(source),body);
    assert.equal(plainMessageText(source,true),body);
    const runs = messageRuns(source,true,true);
    assert.equal(runs.map(r=>r.text).join(''),body.replaceAll('\n',' '));
    assert.deepEqual(runs.filter(r=>r.mention).map(r=>r.text),['@所有人']);
    if (source !== body) assert.deepEqual(runs.filter(r=>r.bold).map(r=>r.text),['二']);
  }
  assert.equal(plainMessageText('第一行\r\n\r\n第二行',false,true),'第一行 第二行');
});

test('only known excerpt boundaries can repair clipped paragraph delimiters', () => {
  const start = '<p>📅</p><p>';
  for (const suffix of ['', '</', '</p', '<b', '<br/', '</p><p']) {
    const body = '周'.repeat(90-Array.from(start+suffix).length);
    const text = start+body+suffix;
    assert.equal(plainMessageText(text),text);
    assert.equal(plainMessageText(text,true),'📅\n'+body);
  }
  const approval = '<p>一</p><p>'+'二'.repeat(406)+'</p…';
  assert.equal(approval.length,421);
  assert.equal(plainMessageText(approval,true),'一\n'+'二'.repeat(406)+'…');
  for (const [length,suffix] of [[128,'…'],[599,''],[600,''],[2400,'']]) {
    const body = '周'.repeat(length-3);
    assert.equal(plainMessageText('<p>'+body+suffix,true),body+suffix);
  }
  assert.equal(plainMessageText('<p>一</p><p>二…',true),'<p>一</p><p>二…');
  const unfinished = '<p>'+'未闭合'.repeat(300);
  assert.equal(plainMessageText(unfinished,true),unfinished);
});

test('code, unrelated tags and malformed markup stay literal in incoming text', () => {
  for (const text of ['这里的 <p> 是什么意思？','<code>一<br>二</code>','<pre><p>例子</p></pre>',
    '`一<br>二`','一\\<br>二','<p>一</p> 文本 <p>二</p>','<p>一</p><p onclick="action()">二</p>',
    '请看 &lt;p&gt;示例&lt;/p&gt;','<p>未闭合<br>保留']) {
    assert.equal(plainMessageText(text,true),text);
  }
  const example = '`<p><b>加粗</b><br>换行</p>`';
  assert.equal(plainMessageText(example+' 和 <b>正文</b>'),example+' 和 正文');
  assert.equal(plainMessageText('<p>一<img src=x onerror=alert(1)></p><p>二</p>'),'一<img src=x onerror=alert(1)>\n二');
});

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

test('Feishu color spans in old previews leave only readable text, including at a known cut', () => {
  const colored='<font color="gray">已收到，<b>正在评估</b></font>';
  const runs=messageRuns(colored,true,true);
  assert.deepEqual(runs.map(r=>[r.text,r.bold]),[['已收到，',false],['正在评估',true]]);
  for (const suffix of ['<font c','<font color="gr','<font color=gray>补充','<font color="#888">补充</fon']) {
    const before='字'.repeat(90-suffix.length);
    assert.equal(plainMessageText(before+suffix,true),before+(suffix.includes('补充')?'补充':''));
    assert.equal(plainMessageText(before+suffix),before+suffix);
  }
  for (const literal of ['请保留 <font color=red>', '<font size=3>字</font>', '<font color=gray onclick=x>字</font>',
    '<code>'+colored+'</code>', '<pre>'+colored+'</pre>', '`'+colored+'`']) {
    assert.equal(plainMessageText(literal,true),literal);
  }
});

test('topic hits cross style and paragraph boundaries without changing the displayed message', () => {
  const body='版本\n正式<b>上线</b> K3.2，正式上线 K3X2。';
  const runs=messageRuns(body,false,false,'版本 正式上线 K3.2');
  assert.equal(runs.map(run=>run.text).join(''),'版本\n正式上线 K3.2，正式上线 K3X2。');
  assert.equal(runs.filter(run=>run.hit).map(run=>run.text).join(''),'版本\n正式上线 K3.2');
  assert.deepEqual(runs.filter(run=>run.bold && run.hit).map(run=>run.text),['上线']);
  const multiple=messageRuns('再<b>次</b>再次',false,false,'再次');
  assert.equal(multiple.filter(run=>run.hit).map(run=>run.text).join(''),'再次再次');
  assert.equal(messageRuns('K3X2',false,false,'K3.2').some(run=>run.hit),false);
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
