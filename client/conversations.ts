import type { AgentApproval, ConversationTask } from '../shared/agent';
import type { Chat } from '../shared/ipc';

export type ConversationTab = '待处理' | '关注' | '已处理';
export type ConversationPanel = { kind: 'directory' | 'agent' | 'inbox' | 'drafts'; chatId?: string };
export type ConversationItem = {
  key: string; chatId: string; time: number; summary: string;
  task?: ConversationTask; approval?: AgentApproval; senderName?: string; mentionedMe?: boolean; mentionsAll?: boolean;
  unread?: number; records?: ConversationTask[]; issues?: ConversationItem[];
};
export type ConversationGroup = { title: string; rows: ConversationItem[]; icon?: string; collapsible?:boolean };
export type ReplyEdit = { body: string; learn: boolean };

export function unreadCount(chat: Chat) {
  if (chat.muted || chat.activity?.kind !== 'message') return 0;
  return chat.activity.unreadCount ?? 0;
}

export function hasNewActivity(chat: Chat) {
  if (chat.muted || !chat.activity) return false;
  return chat.activity.kind === 'discovered' ? chat.activity.unreadCount === undefined : unreadCount(chat) > 0;
}

function handledReason(task: ConversationTask) {
  if (task.reason) return task.reason;
  if (task.pauseSource === 'takeover') return '已接管';
  if (task.status === 'completed' && task.steps?.some(step => step.name === 'messages_reply'
      && (step.result as {status?:string} | undefined)?.status === 'verified')) return '已回复';
  return task.status === 'cancelled' ? '已取消' : '已完成';
}

function conversationTask(task: ConversationTask) {
  return !task.bodyDeleted && (task.businessKey?.startsWith('inbox:') || task.businessKey?.startsWith('focus-reply:'));
}

// Do not retain tool calls, unrelated tasks or full results from older pages.
export function handledTurn(task: ConversationTask): ConversationTask | undefined {
  if (!conversationTask(task) || !(['completed', 'cancelled'].includes(task.status)
      || task.status === 'paused' && task.pauseSource === 'takeover')) return;
  const {taskId,chatId,businessKey,source,updatedAtMs,informationVersion,status,incoming} = task;
  return {taskId,chatId,businessKey,source,updatedAtMs,informationVersion,status,incoming,
    ...(task.handledClosed ? {handledClosed:task.handledClosed} : {}),reason:handledReason(task)};
}

// Only completed turns collapse. Every outstanding approval keeps its own
// edit key, even if the same chat also has a history of handled turns.
export function handledConversations(tasks: ConversationTask[]) {
  const byChat = new Map<string, ConversationTask[]>();
  for (const task of tasks) {
    const records = byChat.get(task.chatId);
    if (records) records.push(task);
    else byChat.set(task.chatId, [task]);
  }
  const rows: ConversationItem[] = [];
  for (const [chatId, records] of byChat) {
    // A new turn brings the chat back with all its earlier records.
    if (records.every(t=>t.handledClosed)) continue;
    records.sort((a,b) => b.updatedAtMs - a.updatedAtMs);
    const task = records[0];
    rows.push({
      key: 'done/' + chatId, chatId, task, records, time: task.updatedAtMs,
      summary: [task.reason, task.incoming].filter(Boolean).join(' · '),
    });
  }
  return rows.sort((a,b) => b.time - a.time);
}

export function imageProgress(t?: ConversationTask) {
  if (!t?.imageSources?.length) return '';
  if (t.status === 'queued') return t.reason || '';
  return t.status === 'running' ? `正在处理 ${t.imageSources.length} 张图片` : '';
}

// Keep the viewer on this turn as its state changes. Editors still use the
// exact decision version or approval digest, never this presentation key.
export function reviewIdentity(item: ConversationItem) {
  const t = item.task;
  if (!t || !conversationTask(t) || item.approval && item.approval.toolName !== 'messages_reply') return item.key;
  return JSON.stringify([item.chatId, t.taskId, t.source?.messageIds?.at(-1)]);
}

export function progressLabel(t?: ConversationTask) {
  if (!t || (t.status !== 'queued' && t.status !== 'running')) return '';
  if (t.renewedAtMs && !t.hasPendingCalls && !t.pendingCalls?.length) {
    return t.status === 'queued' ? '等待起草' : '正在生成草稿';
  }
  return '处理中';
}

export function decisionPrompt(t: ConversationTask) {
  if (t.status === 'unknown') return '结果待核对';
  const progress = progressLabel(t);
  if (progress) {
    const images = imageProgress(t);
    if (progress === '处理中') return images || '正在处理，来信会保留到处理完成。';
    return progress + '，尚未发送。' + images;
  }
  if (t.pauseSource === 'reply_declined') return '已放弃这份草稿，来信仍待处理。';
  return t.question || ((t.hasPendingCalls || t.pendingCalls?.length) && t.status === 'waiting_owner' ? '草稿已过期' : t.reason) || '补充回复要点';
}

// Quoted choices remain available for older decisions.
export function decisionChoices(message = '') {
  const match = message.match(/((?:周|星期)[一二三四五六日天](?:上午|下午|中午|晚上)?|今天|明天|后天)\s*(?:和|还是|或者|或|、)\s*((?:周|星期)[一二三四五六日天](?:上午|下午|中午|晚上)?|今天|明天|后天)/)
    ?? message.match(/(?:^|[，,。？?：:])\s*([^，,。？?：:\n]{1,12}?)\s*还是\s*([^，,。？?：:\n]{1,12})(?=[，,。？?]|$)/);
  if (!match) return [];
  const choices = [...new Set(match.slice(1).map(s => s.trim()))];
  return choices.length === 2 && choices.every(Boolean) ? choices : [];
}

export function replyDirections(t?: ConversationTask) {
  if (!t || t.bodyDeleted || ['unknown','cancelled','completed'].includes(t.status) || progressLabel(t)) return [];
  const options = t.question && t.suggestions?.map(s => s.trim()).filter(Boolean);
  if (options && options.length) return [...new Set(options)].slice(0, 3);
  if (t.ownerReview === 'skip') return ['简单确认收到，不作额外承诺'];
  const quoted = decisionChoices(t.incoming);
  if (quoted.length) return quoted;
  // Older messages and expired drafts may not have model suggestions.
  const context = [t.question, t.incoming].join(' ');
  if (/开会|会议|约个时间|哪天方便|什么时候方便/.test(context))
    return ['先确认议题和预计用时，再核对日程', '请对方提供几个可选时段'];
  if (/交付|上线|排期|截止|进度/.test(context))
    return ['先核对剩余工作和依赖，再确认时间', '说明已完成的部分和当前阻碍，暂不承诺日期'];
  return ['先说明能确认的部分，列出还需要核实的内容', '请对方补充关键信息，暂不承诺结果'];
}

export function conversationQueue(tasks: ConversationTask[], pending: AgentApproval[], chats: Chat[] = []) {
  const replies: ConversationItem[] = [], decisions: ConversationItem[] = [], finished: ConversationTask[] = [];
  const byId = new Map(tasks.map(t => [t.taskId, t]));
  const reviewing = new Set(pending.map(a => a.taskId));
  for (const approval of pending) {
    const task = byId.get(approval.taskId);
    if (task?.bodyDeleted) continue;
    const reply = approval.toolName === 'messages_reply';
    (reply ? replies : decisions).push({
      key: [approval.approvalId, approval.digest, approval.policyVersion].join('/'),
      chatId: approval.chatId, task, approval, time: task?.updatedAtMs || 0,
      summary: approval.incoming || task?.incoming || task?.title || (reply ? '待确认回复' : '待审阅操作'),
    });
  }
  for (const task of tasks) {
    if (reviewing.has(task.taskId)) continue;
    const record = handledTurn(task);
    if (record) {
      finished.push(record);
      continue;
    }
    if (!conversationTask(task) || task.handledClosed) continue;
    decisions.push({
      key: task.taskId + '/' + (task.informationVersion ?? 0), chatId: task.chatId, task, time: task.updatedAtMs,
      summary: decisionPrompt(task),
    });
  }
  for (const rows of [replies, decisions]) rows.sort((a,b) => b.time - a.time);
  const all = [...replies, ...decisions].sort((a,b)=>b.time-a.time);
  const byChat = new Map<string,ConversationItem[]>();
  for (const item of all) {
    const issues = byChat.get(item.chatId);
    if (issues) issues.push(item);
    else byChat.set(item.chatId,[item]);
  }
  const unread = new Map(chats.map(c=>[c.chatId,unreadCount(c)]));
  const conversations = [...byChat].map(([chatId,issues])=>({
    ...issues[0], key:'chat/'+chatId, unread:unread.get(chatId), issues,
    summary:issues[0].approval || imageProgress(issues[0].task) ? issues[0].summary : issues[0].task?.incoming || issues[0].summary,
  }));
  return { replies, decisions, all, conversations, done: handledConversations(finished), count: byChat.size };
}

export function inboxSections(queue:ReturnType<typeof conversationQueue>, chats:Chat[], recent:Chat[], search:boolean, openedKey=''):ConversationGroup[] {
  const pending = new Set(queue.conversations.map(r=>r.chatId));
  const activity = activityGroups(chats,recent,search,openedKey)[0];
  const others = activity.rows.filter(r=>!pending.has(r.chatId));
  return [
    {title:'待处理会话',icon:'reply',rows:queue.conversations},
    {title:search?'其他会话':activity.title || '其他未读与新会话',icon:'messages',rows:others,collapsible:!search},
  ];
}

export function activityRow(c: Chat): ConversationItem {
  return {
    key: 'chat/' + c.chatId, chatId: c.chatId, unread: unreadCount(c),
    time: c.lastMessageAtMs ?? (c.activity?.kind === 'message' ? c.activity.atMs : 0),
    senderName: c.activity?.senderName, mentionedMe: c.activity?.mentionedMe, mentionsAll: c.activity?.mentionsAll,
    summary: c.activity?.preview || (c.activity?.kind === 'message' ? '消息' : c.activity ? '新发现' : c.paused ? '已暂停' : ''),
  };
}

export function activityGroups(chats: Chat[], recent: Chat[], search: boolean, openedKey = ''): ConversationGroup[] {
  // Only preview the directory before the first activity. An empty unread
  // list must not bring the last acknowledged conversation back.
  const fallback = !search && !chats.some(c => !c.muted && c.activity);
  // Keep only the deliberately opened conversation in its normal sort position.
  // Use the current snapshot, so the badge clears and exclusions still apply.
  const visible = fallback ? recent.filter(c => !c.muted && !c.activity)
    : chats.filter(c => !c.muted && (search || hasNewActivity(c)
      || (c.activity?.unreadCount === 0 && openedKey === 'chat/' + c.chatId)));
  const ranks = new Map(recent.map((chat, i) => [chat.chatId, i]));
  const rank = (id: string) => ranks.get(id) ?? recent.length;
  const rows = visible.map(activityRow).sort((a,b) => b.time - a.time || rank(a.chatId) - rank(b.chatId));
  return [{ title: fallback ? '最近活跃' : '', rows: fallback ? rows.slice(0, 10) : rows }];
}
