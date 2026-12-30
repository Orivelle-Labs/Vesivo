import type { AgentAction, AgentApproval, AgentTask, AgentUsage, TaskStatus } from '../shared/agent';
import type { WikiDocumentResolution } from '../shared/ipc';

export const taskLabels: Record<TaskStatus, string> = { queued: '已排队', running: '正在推进', waiting_information: '等待补充信息', waiting_owner: '等待你决定', paused: '已暂停', unknown: '结果待核对', completed: '已完成', failed: '执行未完成', cancelled: '已取消' };
export const actionLabels: Record<AgentAction, string> = { reply: '起草回复', search_documents: '查找指定资料', create_tasks: '建立本地待办', follow_up: '起草跟进消息', calendar_read: '读取指定日历空闲', calendar_create: '创建日程', calendar_invite: '通知并邀请参会人' };
export const toolLabels: Record<string, string> = { documents_search: '查找授权资料', documents_read: '阅读授权文档', messages_reply: '确认后回复', messages_react: '添加表情回应', messages_react_reconcile: '核对表情回应', tasks_create: '建立本地待办', tasks_update: '更新本地任务', tasks_wait: '安排后续跟进', memory_search: '查找相关记忆', memory_remember: '保存有来源的事实', calendar_free_busy: '查看日历空闲', calendar_create: '创建日程与邀请' };
export const stepLabels: Record<string, string> = { queued: '等待执行', running: '执行中', executing: '执行中', completed: '已完成', complete: '已完成', verified: '已回查核对', accepted: '平台已接受，待核对', failed: '未完成', rejected: '已拒绝', unknown: '结果待核对', waiting_owner: '等待你决定', cancelled: '已取消', paused: '已暂停' };
export const isTerminal = (status: TaskStatus) => ['completed', 'cancelled'].includes(status);
export const needsAttention = (status: TaskStatus) => ['waiting_owner', 'unknown', 'failed'].includes(status);
export const dateLabel = (value: number | null | undefined) => typeof value === 'number' && Number.isFinite(value) ? new Date(value).toLocaleString('zh-CN', { hour12: false }) : '未设置';
export const localDateInput = (value: number) => new Date(value - new Date(value).getTimezoneOffset() * 60_000).toISOString().slice(0, 16);
export function parseIds(text: string) { return [...new Set(text.split(/[\s,，;；]+/u).map(s => s.trim()).filter(Boolean))]; }
export const withinTextLimit = (text: string, maxBytes: number) => new TextEncoder().encode(text).byteLength <= maxBytes;
export function tokenUsageLabels(usage: AgentUsage) {
  const incomplete = (usage.unknownTokenReservations ?? 0) > 0 || (usage.unreportedModelCalls ?? 0) > 0;
  const labels = incomplete ? ['用量未完整报告'] : [`已报告 token ${usage.tokens}`];
  if ((usage.unreportedModelCalls ?? 0) > 0) labels.push(`有 ${usage.unreportedModelCalls} 轮用量未报告`);
  if (incomplete && usage.tokens > 0) labels.push(`已报告 token ${usage.tokens}`);
  if (usage.reportedPromptTokens !== undefined) labels.push(`服务已报告输入 ${usage.reportedPromptTokens} token`);
  if (usage.reportedCompletionTokens !== undefined) labels.push(`服务已报告输出 ${usage.reportedCompletionTokens} token`);
  return labels;
}
export function memoryReferenceOptions(selected: {chatId:string;name:string}[], existingIds: string[], discovered: {chatId:string;name:string}[]) {
  const options = selected.map(chat => ({ ...chat, selected: true }));
  for (const chatId of existingIds) if (!options.some(chat => chat.chatId === chatId)) options.push({ chatId, name: discovered.find(chat => chat.chatId === chatId)?.name || `未选会话 · ${chatId}`, selected: false });
  return options;
}
function documentLink(entry: string) {
  let url: URL; try { url = new URL(entry); } catch { throw new Error('请每行填写一个完整的飞书链接。'); }
  const match = url.pathname.match(/^\/(docx|wiki)\/([A-Za-z0-9_-]{1,160})\/?$/);
  if (url.protocol !== 'https:' || !(url.hostname === 'feishu.cn' || url.hostname.endsWith('.feishu.cn')) || url.username || url.password || url.port || !match) throw new Error('仅支持飞书 HTTPS 链接，路径须以 /docx/ 或 /wiki/ 开头。');
  return { type: match[1], id: match[2], sourceUrl: `${url.origin}/${match[1]}/${match[2]}` };
}
function addDocumentSource(sources: Record<string, string>, id: string, sourceUrl: string) {
  if (sources[id] && sources[id] !== sourceUrl) throw new Error('同一文档有不同来源，请保留核对过的链接。');
  sources[id] = sourceUrl;
}
export function parseDocumentLinks(text: string) {
  const sources: Record<string, string> = {};
  let wikiSourceUrl: string | null = null;
  for (const entry of parseIds(text)) {
    const link = documentLink(entry);
    if (link.type === 'wiki') {
      if (wikiSourceUrl && wikiSourceUrl !== link.sourceUrl) throw new Error('每个会话最多选择一个知识库链接。');
      wikiSourceUrl = link.sourceUrl;
    } else addDocumentSource(sources, link.id, link.sourceUrl);
  }
  if (Object.keys(sources).length + (wikiSourceUrl ? 1 : 0) > 10) throw new Error('每个会话最多选择 10 份资料，含至多一个知识库链接。');
  return { sources, wikiSourceUrl };
}
function wikiResolution(value: unknown, sourceUrl: string): WikiDocumentResolution {
  const link = documentLink(sourceUrl);
  const result = value as Partial<WikiDocumentResolution> | null;
  if (link.type !== 'wiki' || !result || result.sourceType !== 'wiki' || result.sourceUrl !== link.sourceUrl || result.nodeToken !== link.id || typeof result.documentId !== 'string' || !/^[A-Za-z0-9_-]{1,160}$/.test(result.documentId) || typeof result.title !== 'string') throw new Error('知识库解析结果与当前链接不一致，请重新核对。');
  return { documentId: result.documentId, sourceUrl: result.sourceUrl, sourceType: 'wiki', nodeToken: result.nodeToken, title: result.title };
}
export function parseDocumentSources(text: string, options: { wikiResolution?: WikiDocumentResolution | null; savedDocumentSources?: Record<string, string> } = {}) {
  const { sources, wikiSourceUrl } = parseDocumentLinks(text);
  if (wikiSourceUrl) {
    let documentId: string;
    if (options.wikiResolution) documentId = wikiResolution(options.wikiResolution, wikiSourceUrl).documentId;
    else {
      const saved = Object.entries(options.savedDocumentSources ?? {}).filter(([, url]) => url === wikiSourceUrl);
      if (saved.length !== 1 || !/^[A-Za-z0-9_-]{1,160}$/.test(saved[0][0])) throw new Error('请先点击「解析知识库链接」。');
      documentId = saved[0][0];
    }
    addDocumentSource(sources, documentId, wikiSourceUrl);
  }
  return sources;
}
export interface WikiSourceDraftContext { open: boolean; accountAlias: string | null | undefined; chatId: string; links: string }
export function createWikiSourceResolver(context: () => WikiSourceDraftContext) {
  let generation = 0;
  return {
    get revision() { return generation; },
    invalidate() { generation++; },
    async resolve(load: (sourceUrl: string, isCurrent: () => boolean) => Promise<unknown>): Promise<WikiDocumentResolution | null> {
      const start = { ...context() };
      if (!start.open || !start.accountAlias) return null;
      const { wikiSourceUrl } = parseDocumentLinks(start.links);
      if (!wikiSourceUrl) return null;
      const request = ++generation;
      const isCurrent = () => {
        const current = context();
        return request === generation && current.open && current.accountAlias === start.accountAlias && current.chatId === start.chatId && current.links === start.links;
      };
      let result: unknown;
      try { result = await load(wikiSourceUrl, isCurrent); }
      catch { if (!isCurrent()) return null; throw new Error('解析失败，请检查连接和权限后重试。'); }
      if (!isCurrent() || result == null) return null;
      const resolved = wikiResolution(result, wikiSourceUrl);
      parseDocumentSources(start.links, { wikiResolution: resolved });
      return resolved;
    },
  };
}
export function taskActivity(task: AgentTask) {
  if (task.status !== 'running') return taskLabels[task.status];
  const current = [...(task.steps ?? [])].reverse().find(step => ['running', 'executing'].includes(step.status));
  if (!current) return '正在准备任务';
  if (['model', 'model_call', 'model.complete', 'model_inference'].includes(current.name)) return '模型正在推理';
  return toolLabels[current.name] ? `正在${toolLabels[current.name]}` : '正在执行任务步骤';
}
// Older pending approvals stored a footer together with the editable body.
export const legacyReplyFooter = '\n\n（由 Vesivo 代回复）';
export function replyBody(text: unknown) {
  if (typeof text !== 'string') return '';
  return text.endsWith(legacyReplyFooter) ? text.slice(0, -legacyReplyFooter.length) : text;
}

export interface ApprovalField { label: string; value: string; multiline?: boolean }
export function approvalFields(approval: AgentApproval, chatName: (id: string) => string, documentSources: Record<string, string> = {}): ApprovalField[] {
  const a = approval.arguments;
  const string = (key: string) => typeof a[key] === 'string' ? a[key] as string : '';
  const strings = (key: string) => Array.isArray(a[key]) ? (a[key] as unknown[]).filter((v): v is string => typeof v === 'string') : [];
  const target = string('chatId') || approval.chatId;
  const fields: ApprovalField[] = [{ label: '目标会话', value: `${chatName(target)} · ${target}` }];
  if (approval.toolName === 'messages_reply') {
    if (string('threadId')) fields.push({label:'目标话题',value:string('threadId')});
    fields.push({ label: '最终发送正文', value: replyBody(a.text), multiline: true });
    fields.push({ label: '回复关系', value: string('threadId') ? `在原话题内回复消息 ${string('parentMessageId')}`
      : string('parentMessageId') ? `回复原会话消息 ${string('parentMessageId')}` : '在原会话发送新消息' });
    if (strings('sourceDocumentIds').length) fields.push({ label: '将引用的资料', value: strings('sourceDocumentIds').map(id => documentSources[id] || id).join('\n'), multiline: true });
  } else if (approval.toolName === 'calendar_create') {
    fields.push({ label: '日程主题', value: string('summary') }, { label: '开始时间', value: string('startTime') }, { label: '结束时间', value: string('endTime') }, { label: '时区', value: string('timeZone') }, { label: '目标日历', value: string('calendarId') });
    fields.push({ label: '将通知的参会人', value: strings('attendeeIds').join('、') || '无额外参会人' });
  } else if (['tasks_create', 'tasks_update'].includes(approval.toolName)) {
    fields.push({ label: '任务名称', value: string('title') });
    if (string('instruction')) fields.push({ label: '具体要求', value: string('instruction'), multiline: true });
    fields.push({ label: '完成条件', value: string('completionCriteria'), multiline: true }, { label: '下次跟进时间', value: typeof a.dueAtMs === 'number' ? dateLabel(a.dueAtMs) : '未设置' });
    if (string('status')) fields.push({ label: '变更状态', value: string('status') === 'completed' ? '按关联交付证据完成' : '等待后续信息' });
    if (strings('completionMessageIds').length) fields.push({ label: '完成依据消息', value: strings('completionMessageIds').join('、') });
  } else if (approval.toolName === 'documents_read') {
    fields.push({ label: '读取文档', value: documentSources[string('documentId')] || string('documentId') });
  } else if (approval.toolName === 'documents_search') {
    fields.push({ label: '查找问题', value: string('query') }, { label: '资料范围', value: strings('documentIds').map(id => documentSources[id] || id).join('\n'), multiline: true });
  } else {
    for (const key of ['title', 'instruction', 'text', 'summary']) if (string(key)) fields.push({ label: ({ title: '任务名称', instruction: '具体要求', text: '内容', summary: '事项' })[key] ?? '内容', value: string(key), multiline: true });
  }
  return fields;
}
