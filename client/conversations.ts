import type { AgentApproval, AgentPolicy, ConversationTask } from '../shared/agent';
import type { Chat, ClientSnapshot } from '../shared/ipc';
import { feishuReady, configuredModelReady } from './external-state.ts';
import { messageParagraphs, plainMessageText } from './message-text.ts';
import { editableContact } from './communication.ts';

export type ConversationTab = '待处理' | '关注' | '已处理';
export type ConversationPanel = { kind:'directory'; chatId?:string; section?:'communication' }
  | { kind:'agent' | 'inbox' | 'drafts' | 'review-model'; chatId?: string }
  | {kind:'policy';chatId:string};
type Recovery = {target:'review-model'|'policy'|'settings'|'directory'|'overview'|'connection'; label:string};
type Review = {
  kind: 'progress' | 'unknown' | 'owner' | 'human' | 'check-reply' | 'broadcast' | 'question' | 'recheck' | 'redraft' | 'retry' | 'pending' | 'model';
  label: string;
  prompt: string;
  recovery?: Recovery;
};
export type ConversationItem = {
  key: string; chatId: string; time: number; summary: string;
  review?: Review;
  // For display and an explicit recheck only. Never a sendable approval.
  heldDraft?: AgentApproval;
  task?: ConversationTask; approval?: AgentApproval; senderName?: string; mentionedMe?: boolean; mentionsAll?: boolean;
  unread?: number; records?: ConversationTask[]; issues?: ConversationItem[];
};
export type ConversationGroup = { title: string; rows: ConversationItem[]; icon?: string; collapsible?:boolean };
type DraftText = { body: string; learn: boolean };
export type ReplyEdit = DraftText & { redo?: DraftText; instruction?: string };

export function chatKind(chat: Chat) {
  if (chat.chatType === 'p2p') return '私聊';
  if (chat.chatMode === 'topic') return '话题群';
  return chat.groupMessageType === 'thread' ? '群聊 · 话题模式' : '群聊';
}

// Match the local topic reader's chat/grant boundary. Both the directory
// and the open thread must forget cached text when this boundary changes.
export function topicReadScope(chat:Chat|undefined, state:ClientSnapshot|null, now:number) {
  if (!state || chat?.chatType!=='group' || !chat.selected || !chat.selectable ||
      chat.paused || chat.decision!=='allowed' || chat.readMode==='off' || !chat.actions?.read_context ||
      (chat.expiresAtMs!=null && chat.expiresAtMs<=now)) return '';
  // readReady can remain true with only private-chat access.
  const scopes=state.connection.scopeGranted;
  if (!scopes?.includes('im:message') || !scopes.includes('im:message.group_msg:get_as_user')) return '';
  const grant=state.readGrants?.find(g=>g.decision==='allowed' && g.chatIds.includes(chat.chatId)
    && (g.expiresAtMs==null || g.expiresAtMs>now)
    && (g.scope==='global')===(chat.readMode==='inherit'));
  return grant ? JSON.stringify([state.connection.accountAlias,state.connection.sessionId,chat.chatId,
    chat.permissionRevision,grant.grantId,grant.earliestReadSec,grant.approvedAtMs]) : '';
}

// These are display and history filters only. The renderer never supplies
// a thread or a parent when approving a reply.
export function issueThread(item: ConversationItem, task = item.task) {
  const thread = (item.approval ?? item.heldDraft)?.arguments?.threadId;
  return typeof thread === 'string' && thread ? thread : task?.threadId ?? '';
}

// A stale approval page must not offer a draft from a different topic or
// present a pre-upgrade, unscoped reply as a reply to a topic.
export function matchingTopic(approval: AgentApproval, task?: ConversationTask, chat?: Chat) {
  if (approval.toolName !== 'messages_reply') return true;
  const thread = approval.arguments?.threadId, parent = approval.arguments?.parentMessageId;
  if (!thread && !task?.threadId) return chat?.chatMode!=='topic' && chat?.groupMessageType!=='thread';
  return typeof thread === 'string' && !!thread && typeof parent === 'string' && !!parent
    && (!task || task.threadId===thread && task.source?.messageIds.includes(parent));
}

// Manual handoff covers the group. An automatic pause after the owner
// spoke outside a topic must not block reviews inside any topic.
export function ownerHandles(policy: AgentPolicy | undefined, threadId?: string, chatTaken = false) {
  return !!(policy?.takenOver || chatTaken) && (!threadId || policy?.autoUntil == null);
}

export function threadName(id: string, title?: string) {
  return (title && plainMessageText(title,false,true)) || '话题 #' + id.replace(/^omt_/, '').slice(-8);
}

export function threadOptions(messages: {threadId?:string;threadTitle?:string}[]) {
  const topics = new Map<string, string>();
  for (const m of messages) {
    const id = m.threadId ?? '';
    if (!topics.get(id)) topics.set(id, plainMessageText(m.threadTitle ?? '',false,true));
  }
  const counts = new Map<string,number>();
  for (const label of topics.values()) counts.set(label,(counts.get(label) ?? 0)+1);
  return [...topics].map(([value,title]) => {
    const duplicate = title && (counts.get(title) ?? 0)>1;
    const label = duplicate ? threadName(value)+' · '+title : title || threadName(value);
    return {value, label:value ? label : '普通消息'};
  });
}

export function reactionFor(item: ConversationItem) {
  const a = item.approval ?? item.heldDraft;
  return a?.toolName === 'messages_react' ? a : undefined;
}

// Display only. The original Feishu identifier stays bound to the approval.
export function reactionLabel(type: unknown) {
  switch (type) {
    case 'OK': return '👌 OK';
    case 'THUMBSUP': return '👍 点赞';
    case 'SMILE': return '🙂 微笑';
    default: return typeof type === 'string' ? type : '';
  }
}

function replyTool(name: unknown) {
  return name === 'messages_reply' || name === 'messages_react';
}

export function unreadCount(chat: Chat) {
  if (chat.muted || chat.activity?.kind !== 'message') return 0;
  return chat.activity.unreadCount ?? 0;
}

export function hasNewActivity(chat: Chat) {
  if (chat.muted || !chat.activity) return false;
  return chat.activity.kind === 'discovered' ? chat.activity.unreadCount === undefined : unreadCount(chat) > 0;
}

function handledReason(task: ConversationTask) {
  if (task.reason === '已接管') return '本轮由你回复';
  if (task.reason === '本人确认无需处理') return '无需回复';
  if (task.reason) return task.reason;
  if (task.pauseSource === 'takeover') return '已接管';
  if (task.status === 'completed' && task.steps?.some(step => step.status === 'completed'
      && (step.name === 'messages_react' || step.name === 'messages_react_reconcile'))) return '已回应';
  if (task.status === 'completed' && task.steps?.some(step => step.name === 'messages_reply'
      && (step.result as {status?:string} | undefined)?.status === 'verified')) return '已回复';
  return task.status === 'cancelled' ? '已取消' : '已完成';
}

function conversationTask(task: ConversationTask) {
  return !task.bodyDeleted && !task.mergedInto && (task.businessKey?.startsWith('inbox:') || task.businessKey?.startsWith('focus-reply:'));
}

// Do not retain tool calls, unrelated tasks or full results from older pages.
export function handledTurn(task: ConversationTask): ConversationTask | undefined {
  if (!conversationTask(task) || !(['completed', 'cancelled'].includes(task.status)
      || task.status === 'paused' && task.pauseSource === 'takeover')) return;
  const {taskId,chatId,threadId,businessKey,source,updatedAtMs,informationVersion,status,incoming} = task;
  return {taskId,chatId,threadId,businessKey,source,updatedAtMs,informationVersion,status,incoming,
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
      summary: messageParagraphs(task.incoming ?? '', true),
    });
  }
  return rows.sort((a,b) => b.time - a.time);
}

function attachmentProgress(t?: ConversationTask) {
  if (t?.cloudDocuments && !t.pendingCalls?.length && !t.hasPendingCalls) {
    if (t.status === 'queued') return t.reason || '等待读取云文档';
    if (t.status === 'running') {
      const count = t.cloudDocuments.filter(source => !source.sameAs).length;
      return count ? '已核对 ' + count + ' 份云文档，正在分析。' : '正在读取云文档';
    }
  }
  if (!t?.imageSources?.length) return '';
  if (t.status === 'queued') return t.reason || '';
  return t.status === 'running' ? `正在处理 ${t.imageSources.length} 张图片` : '';
}

// Keep the viewer on this turn as its state changes. Editors still use the
// exact decision version or approval digest, never this presentation key.
export function reviewIdentity(item: ConversationItem) {
  const t = item.task;
  if (!t || !conversationTask(t) || item.approval && !replyTool(item.approval.toolName)) return item.key;
  return JSON.stringify([item.chatId, issueThread(item), t.taskId, t.source?.messageIds?.at(-1)]);
}

// Select by the exact approval or decision key. If the turn changes state,
// follow that turn. If it is finished, prefer its old next neighbour over
// a new arrival that has just moved to the top of the queue.
export function nextIssueKey(items:ConversationItem[], selected:string, previous:ConversationItem[] = []) {
  if (items.some(item=>item.key===selected)) return selected;
  const index = previous.findIndex(item=>item.key===selected);
  if (index >= 0 && items.length && items[0].chatId===previous[index].chatId) {
    const live = new Map(items.map(item=>[reviewIdentity(item),item.key]));
    for (const old of [...previous.slice(index), ...previous.slice(0,index).reverse()]) {
      const key = live.get(reviewIdentity(old));
      if (key) return key;
    }
  }
  return items[0]?.key ?? '';
}

export function progressLabel(t?: ConversationTask) {
  if (!t || (t.status !== 'queued' && t.status !== 'running')) return '';
  if (t.rewriting) return t.status === 'queued' ? '等待改写' : '正在按要求改写草稿';
  if (t.renewedAtMs && !t.hasPendingCalls && !t.pendingCalls?.length) {
    if (t.canReconsiderReply) return t.status === 'queued' ? '等待判断是否需要回复' : '正在判断是否需要回复';
    return t.status === 'queued' ? '等待起草' : '正在生成草稿';
  }
  return '处理中';
}

export function canRequestDraft(t?: ConversationTask, policy?: AgentPolicy) {
  if (!t || !conversationTask(t) || t.humanReplied || !['waiting_owner','waiting_information','failed'].includes(t.status) && t.pauseSource!=='reply_declined'
    || t.pendingCalls?.some(call=>!replyTool((call as {name?:string})?.name))) return false;
  return !!policy?.draftOnly || t.businessKey.startsWith('focus-reply:')
    || !!policy?.actions?.includes('reply');
}

export function turnSize(t?: ConversationTask) {
  return t?.businessKey.startsWith('inbox:') ? t.source?.messageIds.length ?? 0 : 0;
}

// A generic pending item can also be an aged message or an unfinished draft.
// Both views require the explicit suggestion and an untouched decision.
export function noReplyDecision(item?: ConversationItem, note?:string) {
  const task = item?.task;
  if (note?.trim() || item?.review?.kind !== 'pending' || item.approval || item.heldDraft || task?.status !== 'waiting_owner'
      || task.question?.trim() || task.hasPendingCalls || task.pendingCalls?.length
      || task.ownerReview !== 'skip' || task.informationVersion == null) return;
  return { action:'dismiss', taskId:task.taskId, version:task.informationVersion, note:'' } as const;
}

export function needsGlobalModelReview(s:ClientSnapshot | null, now:number) {
  const p=s?.agent.defaultPolicy;
  if (!s || !p?.draftOnly || !p.enabled || p.revoked || p.expiresAtMs!=null && p.expiresAtMs<=now
      || !configuredModelReady(s) || !s.model?.fingerprint || !feishuReady(s)
      || p.modelConsent && p.modelFingerprint===s.model.fingerprint) return false;
  return !!s.readGrants?.some(g=>g.grantId===p.readGrantId && g.scope==='global' && g.automatic
    && g.decision==='allowed' && !g.collectionPaused && (g.expiresAtMs==null || g.expiresAtMs>now));
}

// This reason is persisted on older tasks. It may outlive the failure.
// Use the current snapshot to choose a screen, never to grant permission.
function modelReview(s:ClientSnapshot, now:number, chat?:Chat, p?:AgentPolicy):Review {
  const blocked=(label:string,prompt:string,target:Recovery['target'],action:string):Review=>
    ({kind:'model',label,prompt,recovery:{target,label:action}});
  if (!feishuReady(s)) return blocked('待连接','请先核对飞书账号。','connection','查看飞书账号');
  if (!configuredModelReady(s) || !s.model?.fingerprint)
    return blocked('模型未就绪','请先检查模型连接，来信已保留。','settings','检查模型');
  const grant=s.readGrants?.find(g=>g.grantId===p?.readGrantId);
  if (s.runtime.paused || s.runtime.sleeping || grant?.collectionPaused || !s.agent.enabled)
    return blocked('已暂停','请先在概览恢复收集和自主代理。','overview','查看概览');
  const settings=blocked('待核对授权','请检查此会话的收信许可和代理策略。','directory','会话设置');
  if (!chat?.selected || !chat.selectable || chat.paused || chat.decision!=='allowed'
      || chat.expiresAtMs!=null && chat.expiresAtMs<=now || !p?.enabled || p.revoked || p.readBlocked
      || !p.actions.includes('reply') || p.expiresAtMs!=null && p.expiresAtMs<=now
      || grant?.decision!=='allowed' || grant.expiresAtMs!=null && grant.expiresAtMs<=now
      || !grant.chatIds.includes(chat.chatId)) return settings;
  if (p.modelConsent && p.modelFingerprint===s.model.fingerprint)
    return {kind:'retry',label:'待起草',prompt:'当前模型已获授权，可以重试起草。'};
  const reason=p.modelConsent?'模型配置已变化':'当前模型尚未获得授权';
  if (!p.inherited) return blocked('待授权',reason+'，请确认此会话的模型授权。','policy','审阅会话策略');
  const global=s.agent.defaultPolicy;
  if (!needsGlobalModelReview(s,now) || !global || p.templateId!==global.policyId
      || p.templateVersion!==global.version || p.readGrantId!==global.readGrantId) return settings;
  return blocked('待授权',reason+'，请重新确认全局模型授权。','review-model','审阅授权');
}

// Assistance can pass through a question or a draft with the original
// recommendation still attached. Only these two states replace that UI.
function handlingReview(t:ConversationTask) {
  return t.status==='waiting_owner' && (t.ownerReview==='human' || t.ownerReview==='handling');
}

function reviewFor(t: ConversationTask, policy:AgentPolicy|undefined, chat:Chat|undefined, now:number, snapshot?:ClientSnapshot): Review {
  if (t.status === 'unknown') return {kind:'unknown',label:'待核对',prompt:'上次操作的结果还不确定。'};
  const progress = progressLabel(t);
  if (progress) {
    const details = attachmentProgress(t);
    const suffix = progress === '正在生成草稿' ? '。' : '，尚未发送。';
    return {kind:'progress',label:progress,prompt:progress === '处理中'
      ? details || '正在处理，来信会保留到处理完成。' : progress + suffix + details};
  }
  if (handlingReview(t) && t.humanHandling) {
    if (t.ownerReview==='handling') return {kind:'human',label:'你在处理',prompt:t.humanReplied?'已回复，事项仍待处理':'你已接手，事项仍待处理'};
    const required=t.humanHandling.necessity==='required';
    return {kind:'human',label:required?'需你处理':'建议你处理',prompt:required?'需要你亲自处理':'建议你亲自处理'};
  }
  // Two old clients used the same marker for a new private follow-up
  // and a prior turn that the owner's unquoted message might have answered.
  const followUp = t.reason==='本人正在会话中，请核对这条新来信。'
    || t.reason==='你在飞书发言后，青雀暂停了自动起草。';
  if (t.status==='waiting_owner' && t.ownerReview==='owner_speaking' && !followUp) {
    const count = turnSize(t);
    return {kind:'check-reply',label:'待确认',prompt:count>1?'这 '+count+' 条消息还需要回复吗？':'这条消息还需要回复吗？'};
  }
  if (ownerHandles(policy,t.threadId,chat?.takenOver)) {
    return policy?.autoUntil
      ? {kind:'owner',label:'待起草',prompt:'这条消息还没有草稿。'}
      : {kind:'owner',label:'由你回复',prompt:'此会话由你回复，青雀不会起草或发送消息。'};
  }
  if (t.status === 'waiting_owner' && t.ownerReview === 'broadcast') {
    return {kind:'broadcast',label:'待处理',prompt:'群里 @了所有人，需要回复吗？'};
  }
  if (t.question?.trim()) {
    const label = t.questionKind === 'fact' ? '待你补充' : canRequestDraft(t,policy) ? '待你决定' : '待补充';
    return {kind:'question',label,prompt:t.question.trim()};
  }
  if (t.ownerReview === 'declined' || t.pauseSource === 'reply_declined') {
    return {kind:'redraft',label:'已放弃草稿',prompt:'已放弃这份草稿，来信仍待处理。'};
  }
  if (t.ownerReview === 'draft_failed') return {kind:'retry',label:'起草未完成',prompt:t.reason || '没有生成回复，来信已保留。'};
  if (t.status === 'waiting_owner' && (t.hasPendingCalls || t.pendingCalls?.length)) {
    if (t.pendingCalls?.some(c => !replyTool((c as {name?:string})?.name)))
      return {kind:'pending',label:'待处理',prompt:'来信仍待处理，请查看详情。'};
    return {kind:'redraft',label:'待处理',prompt:'暂无可用草稿，来信仍待处理。'};
  }
  if (t.ownerReview === 'skip') return {kind:'pending',label:'待确认',prompt:'青雀建议无需回复。'};
  if (snapshot && t.status==='waiting_owner' && !t.ownerReview
      && t.reason==='模型传输许可或模型配置已变化，请重新审阅策略。')
    return modelReview(snapshot,now,chat,policy);
  const prompt = t.ownerReview === 'aged' ? '这条消息已超过 6 小时，请先查看原文。'
    : t.ownerReview === 'owner_speaking' ? '这条消息还没有草稿。' : t.reason;
  return {kind:'pending',label:'待处理',prompt:prompt || '这条消息还没有草稿。'};
}

export function reviewLabel(item: ConversationItem) {
  if (reactionFor(item)) return '待回应';
  if (item.approval) return item.approval.toolName === 'messages_reply' ? '待回复' : '待审批';
  return item.review?.label || '待处理';
}

// Never infer choices from dates, keywords or quoted peer messages.
// A question with no model options is answered in the free-text field.
export function replyDirections(t?: ConversationTask) {
  if (!t?.question?.trim() || t.bodyDeleted || t.ownerReview || !['waiting_owner','waiting_information'].includes(t.status)) return [];
  return [...new Set(t.suggestions?.map(s => s.trim()).filter(Boolean))].slice(0, 3);
}

export function sameReplyDraft(old:AgentApproval, fresh:AgentApproval) {
  return old.approvalId!==fresh.approvalId && old.toolName==='messages_reply' && fresh.toolName===old.toolName
    && !!old.callId && fresh.callId===old.callId && fresh.taskId===old.taskId && fresh.chatId===old.chatId
    && fresh.arguments?.threadId===old.arguments?.threadId && fresh.arguments?.parentMessageId===old.arguments?.parentMessageId
    && fresh.digest===old.digest && fresh.informationVersion===old.informationVersion
    && fresh.policyId===old.policyId && fresh.policyVersion===old.policyVersion;
}

export function pendingApproval(a:AgentApproval, now:number) {
  return a.status === 'pending' && a.expiresAtMs > now;
}

function boundReply(a:AgentApproval, t:ConversationTask, chat:Chat | undefined, policy:AgentPolicy | undefined, now:number) {
  if (!replyTool(a.toolName) || !a.callId || !a.digest || !a.approvalId
    || t.status!=='waiting_owner' || t.ownerReview || t.source?.type!=='message'
    || t.informationVersion==null || a.informationVersion!==t.informationVersion
    || a.chatId!==t.chatId || a.arguments?.chatId!==t.chatId
    || !chat?.selected || !chat.selectable || chat.paused || chat.decision!=='allowed'
    || chat.expiresAtMs!=null && chat.expiresAtMs<=now
    || !policy?.enabled || ownerHandles(policy,t.threadId,chat.takenOver) || policy.readBlocked || policy.policyId!==a.policyId
    || policy.version!==a.policyVersion || policy.expiresAtMs!=null && policy.expiresAtMs<=now) return false;
  const target = a.arguments.parentMessageId ?? t.source.messageIds.at(-1);
  if (typeof target!=='string' || !t.source.messageIds.includes(target)) return false;
  const call = t.pendingCalls?.[0] as {id?:string; name?:string; arguments?:Record<string,unknown>} | undefined;
  if (a.toolName === 'messages_react') {
    const args = a.arguments;
    if (!t.businessKey?.startsWith('inbox:') || !policy.actions?.includes('reply') || t.source.messageIds.length!==1
      || !target || args.parentMessageId!==target || !(a.incoming || t.incoming)?.trim()
      || Object.keys(args).length!==3 || typeof args.emojiType!=='string' || !/^[A-Za-z0-9_-]{1,64}$/.test(args.emojiType)) return false;
    if (call?.arguments && (call.arguments.chatId!==args.chatId || call.arguments.parentMessageId!==target
      || call.arguments.emojiType!==args.emojiType)) return false;
  } else if (typeof a.arguments.text!=='string') return false;
  return t.pendingCalls ? t.pendingCalls.length===1 && call?.name===a.toolName && call.id===a.callId
    : !!t.hasPendingCalls;
}

function approvalKey(a:AgentApproval) {
  return [a.approvalId, a.digest, a.policyVersion].join('/');
}

export function conversationQueue(tasks: ConversationTask[], approvals: AgentApproval[], chats: Chat[] = [], policies: AgentPolicy[] = [], now = Date.now(), snapshot?:ClientSnapshot) {
  const replies: ConversationItem[] = [], decisions: ConversationItem[] = [], finished: ConversationTask[] = [];
  const byId = new Map(tasks.map(t => [t.taskId, t]));
  const byChatPolicy = new Map(policies.filter(p => !p.revoked).map(p => [p.chatId,p]));
  const byChatId = new Map(chats.map(c => [c.chatId,c]));
  const reviewing = new Set<string>();
  const held = new Map<string,AgentApproval>();
  for (const approval of approvals) {
    const task = byId.get(approval.taskId);
    // Approval and task pages can refresh in different frames. A retired
    // turn must not regain an editable draft from an older approval page.
    if (!matchingTopic(approval,task,byChatId.get(approval.chatId)) || (task?.question?.trim() && replyTool(approval.toolName))
        || task && (handlingReview(task) || task.humanReplied)
        || task?.bodyDeleted || task?.mergedInto || task?.handledClosed || task?.pauseSource==='takeover'
        || task && (['cancelled','completed','unknown'].includes(task.status)
          || task.chatId !== approval.chatId
          || approval.informationVersion != null && task.informationVersion != null
            && approval.informationVersion !== task.informationVersion)) continue;
    const pending = pendingApproval(approval, now);
    if ((!pending || approval.toolName === 'messages_react') && (!task ||
        !boundReply(approval, task, byChatId.get(task.chatId), byChatPolicy.get(task.chatId), now))) continue;
    if (!pending) {
      if (task && (approval.status==='pending' || approval.status==='expired' && approval.canRecheck)
          && approval.expiresAtMs > 0 && approval.expiresAtMs <= now)
        held.set(task.taskId,approval);
      continue;
    }
    reviewing.add(approval.taskId);
    const reply = replyTool(approval.toolName);
    (reply ? replies : decisions).push({
      key: approvalKey(approval),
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
    const draft = held.get(task.taskId);
    if (draft) {
      decisions.push({
        key: approvalKey(draft), chatId:task.chatId, task, time:task.updatedAtMs, heldDraft:draft,
        summary:draft.incoming || task.incoming || '待核对回复',
        review:draft.toolName === 'messages_react'
          ? {kind:'recheck',label:'待回应',prompt:'表情建议已过期，请重新核对。'}
          : {kind:'recheck',label:'待回复',prompt:'已保留草稿，发送前请重新核对。'},
      });
      continue;
    }
    const review = reviewFor(task, byChatPolicy.get(task.chatId), byChatId.get(task.chatId), now, snapshot);
    decisions.push({
      key: task.taskId + '/' + (task.informationVersion ?? 0), chatId: task.chatId, task, time: task.updatedAtMs,
      summary: review.prompt, review,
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
    summary:issues[0].approval || attachmentProgress(issues[0].task) ? issues[0].summary : issues[0].task?.incoming || issues[0].summary,
  }));
  // Each focus rule represents one chat. An outstanding reply can belong to that same chat.
  const focusOnly = snapshot?.agent?.focus?.rules.filter(r => r.count > 0 && !byChat.has(r.chatId)).length ?? 0;
  return { replies, decisions, all, conversations, done: handledConversations(finished),
    count: byChat.size, badgeCount: byChat.size + focusOnly };
}

export function pinnedGroup(chat:Chat, now:number) {
  return chat.chatType==='group' && (chat.pinnedUntilMs ?? 0)>now && editableContact(chat,now);
}

const pinTime = new Intl.DateTimeFormat('zh-CN',{month:'long',day:'numeric',hour:'2-digit',minute:'2-digit',hour12:false});
export function pinExpiry(chat:Chat) {
  return chat.pinnedUntilMs ? '置顶至 '+pinTime.format(chat.pinnedUntilMs) : '';
}

function pinnedRow(chat:Chat) {
  const row=activityRow(chat);
  if (!chat.activity?.preview) row.summary=(chat.muted?'免打扰 · ':'')+pinExpiry(chat);
  return row;
}

export function inboxSections(queue:ReturnType<typeof conversationQueue>, chats:Chat[], recent:Chat[], search:boolean, openedKey='', now=Date.now()):ConversationGroup[] {
  const pending = new Map(queue.conversations.map(r=>[r.chatId,r]));
  const activity = activityGroups(chats,recent,search,openedKey)[0];
  // Keep a pending turn, including its review identity and all related issues,
  // on the pinned row. Pinning is only a display choice, never a new task.
  const pins = search ? [] : chats.filter(c=>pinnedGroup(c,now))
    .map(c=>pending.get(c.chatId) ?? pinnedRow(c)).sort((a,b)=>b.time-a.time);
  const pinned = new Set(pins.map(r=>r.chatId));
  const others = activity.rows.filter(r=>!pending.has(r.chatId) && !pinned.has(r.chatId));
  const sections:ConversationGroup[] = pins.length
    ? [{title:'临时置顶',icon:'pin',rows:pins},{title:'待处理',rows:queue.conversations.filter(r=>!pinned.has(r.chatId))}]
    : [{title:'',rows:queue.conversations}];
  sections.push({title:search?'其他会话':activity.title || '其他未读与新会话',icon:'messages',rows:others,collapsible:!search});
  return sections;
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
    : chats.filter(c => {
      if (c.muted) return search && c.chatType === 'group' && c.selectable && c.selected;
      return search || hasNewActivity(c) || (c.activity?.unreadCount === 0 && openedKey === 'chat/' + c.chatId);
    });
  const ranks = new Map(recent.map((chat, i) => [chat.chatId, i]));
  const rank = (id: string) => ranks.get(id) ?? recent.length;
  const rows = visible.map(activityRow).sort((a,b) => b.time - a.time || rank(a.chatId) - rank(b.chatId));
  return [{ title: fallback ? '最近活跃' : '', rows: fallback ? rows.slice(0, 10) : rows }];
}
