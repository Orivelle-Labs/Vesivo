import test from 'node:test';
import assert from 'node:assert/strict';
import { taskActivity, needsAttention, isTerminal, approvalFields, withinTextLimit, tokenUsageLabels, memoryReferenceOptions } from '../../../client/agent.ts';

test('unknown and accepted execution never present a task as completed', () => {
  assert.equal(taskActivity({ status: 'unknown', steps: [{ name: 'messages_reply', status: 'accepted' }] }), '结果待核对');
  assert.equal(isTerminal('unknown'), false);
  assert.equal(needsAttention('unknown'), true);
  assert.equal(taskActivity({ status: 'running', steps: [{ name: 'model', status: 'running' }] }), '模型正在推理');
  assert.equal(taskActivity({ status: 'running', steps: [{ name: 'calendar_create', status: 'executing' }] }), '正在创建日程与邀请');
});

test('approval review displays exact final body, receiving conversation and disclosure references', () => {
  const body = '有据可查的回答。\nhttps://team.feishu.cn/docx/doc_alpha\n由 Vesivo 代为回复';
  const fields = approvalFields({ chatId: 'oc_review', toolName: 'messages_reply', arguments: { chatId: 'oc_review', text: body, parentMessageId: 'om_parent', sourceDocumentIds: ['doc_alpha'] } }, id => id === 'oc_review' ? '受控会话' : '未知目标');
  assert.equal(fields.find(f => f.label === '最终发送正文').value, body);
  assert.equal(fields.find(f => f.label === '目标会话').value, '受控会话 · oc_review');
  assert.equal(fields.find(f => f.label === '将引用的资料').value, 'doc_alpha');
  assert.match(fields.find(f => f.label === '回复关系').value, /回复原会话/);
});

test('meeting approval exposes actual calendar, timezone and every notified participant', () => {
  const fields = approvalFields({ chatId: 'oc_meeting', toolName: 'calendar_create', arguments: { calendarId: 'calendar_chosen', summary: '项目核对', startTime: '2026-11-24T10:00:00+08:00', endTime: '2026-11-24T10:30:00+08:00', timeZone: 'Asia/Shanghai', attendeeIds: ['ou_one', 'ou_two'] } }, () => '受控群');
  assert.equal(fields.find(f => f.label === '目标日历').value, 'calendar_chosen');
  assert.equal(fields.find(f => f.label === '时区').value, 'Asia/Shanghai');
  assert.equal(fields.find(f => f.label === '将通知的参会人').value, 'ou_one、ou_two');
  assert.equal(fields.find(f => f.label === '开始时间').value, '2026-11-24T10:00:00+08:00');
});

test('GUI length checks count UTF-8 bytes, including Chinese text and emoji', () => {
  assert.equal(withinTextLimit('会'.repeat(80), 240), true);
  assert.equal(withinTextLimit('会'.repeat(81), 240), false);
  assert.equal(withinTextLimit('🗓️'.repeat(40), 240), false);
  assert.equal(withinTextLimit('a'.repeat(2000), 2000), true);
});

test('usage labels distinguish incomplete, partially reported and known totals', () => {
  assert.deepEqual(tokenUsageLabels({ modelCalls: 2, tokens: 0, unreportedModelCalls: 2 }),
    ['用量未完整报告', '有 2 轮用量未报告']);
  assert.deepEqual(tokenUsageLabels({ modelCalls: 1, tokens: 0, unknownTokenReservations: 2048,
    reportedPromptTokens: 48, reportedCompletionTokens: 12 }),
    ['用量未完整报告', '服务已报告输入 48 token', '服务已报告输出 12 token']);
  assert.deepEqual(tokenUsageLabels({ modelCalls: 1, tokens: 320 }), ['已报告 token 320']);
});

test('memory editor retains inactive existing references as removable options', () => {
  const options = memoryReferenceOptions([{ chatId: 'oc_active', name: '已选会话' }], ['oc_inactive', 'oc_missing', 'oc_active'], [{ chatId: 'oc_inactive', name: '旧会话' }]);
  assert.equal(options.length, 3);
  assert.deepEqual(options.find(option => option.chatId === 'oc_inactive'), { chatId: 'oc_inactive', name: '旧会话', selected: false });
  assert.match(options.find(option => option.chatId === 'oc_missing').name, /oc_missing/);
  assert.equal(options.find(option => option.chatId === 'oc_active').selected, true);
});

 test('owner commitment approval includes exact completion condition and follow-up time', () => {
  const dueAtMs = new Date('2026-11-24T12:00:00+08:00').getTime();
  const fields = approvalFields({ chatId: 'oc_commitment', toolName: 'tasks_create', arguments: { title: '交付资料', instruction: '本人确认后跟进资料交付', completionCriteria: '收到可核对的最终版本或本人确认', dueAtMs, businessKey: 'delivery' } }, () => '原会话');
  assert.equal(fields.find(f => f.label === '完成条件').value, '收到可核对的最终版本或本人确认');
  assert.notEqual(fields.find(f => f.label === '下次跟进时间').value, '未设置');
  assert.equal(fields.find(f => f.label === '具体要求').value, '本人确认后跟进资料交付');
});
