import toolCatalog from '../crates/vesivo-core/src/agent/tools.json' with { type: 'json' };

/** Phase 3 product contract. IDs and decisions originate in trusted local runtime. */
export type AgentAction = 'reply'|'search_documents'|'create_tasks'|'follow_up'|'calendar_read'|'calendar_create'|'calendar_invite';
export type TaskStatus = 'queued'|'running'|'waiting_information'|'waiting_owner'|'paused'|'unknown'|'completed'|'failed'|'cancelled';
export interface AgentUsage {modelCalls:number;toolCalls:number;tokens:number;writes:number;unknownTokenReservations?:number;unreportedModelCalls?:number;reportedPromptTokens?:number;reportedCompletionTokens?:number}
export interface AgentPolicy {autoUntil?:number|null;topicQuietUntil?:Record<string,number>;draftOnly?:boolean;inherited?:boolean;templateId?:string|null;templateVersion?:number|null;readBlocked?:boolean;policyId:string;version:number;accountKey:string;chatId:string;enabled:boolean;revoked:boolean;takenOver:boolean;expiresAtMs:number|null;readGrantId:string;modelConsent:boolean;modelFingerprint:string;actions:AgentAction[];documentIds:string[];documentSources:Record<string,string>;disclosureDocumentIds:string[];calendarId:string|null;attendeeIds:string[];usage:AgentUsage;source:'owner_gui';createdAtMs:number}
export type AgentPolicyInput = {expiresAtMs:number} & Pick<AgentPolicy,'chatId'|'enabled'|'readGrantId'|'modelConsent'|'actions'|'documentIds'|'documentSources'|'disclosureDocumentIds'|'calendarId'|'attendeeIds'>;
export interface TaskStep {stepId:string;name:string;status:string;startedAtMs:number;completedAtMs?:number;result?:unknown}
export type TaskMessage = {
  messageId:string; chatId:string; source:string; senderName?:string; createTimeMs:number;
  threadId?:string; threadTitle?:string;
  text?:string; msgType:string; deleted?:boolean; bodyDeleted?:boolean;
};
export interface CloudSource {
  messageId:string; title?:string; url:string; type:string; status:string;
  characters?:number; note?:string; sameAs?:number;
}
export interface HumanHandling {
  kind: 'physicalAction' | 'ownerVerification' | 'personalAuthority' | 'liveContact' | 'personalExpression' | 'sensitiveJudgment';
  necessity: 'required' | 'recommended';
  summary: string;
  reason: string;
}
export type DelegationStage = 'planning'|'first'|'clarify'|'observe'|'expand'|'follow'|'waiting'|'decision'|'manual'|'sending'|'completed'|'paused'|'unknown'|'failed';
export interface DelegationCandidate { chatId:string; reason:string; threadId?:string; messageId?:string }
export interface DelegationEvent { chatId:string; messageId?:string; threadId?:string; atMs:number; author:string; text:string; clue?:boolean; feedback?:boolean }
export interface DelegationFeedback {
  unread:boolean; canReview:boolean;
  state?:'acknowledged'|'planned'|'reported'|'blocked'|'question'|'update'|'clue';
  atMs?:number; pending?:boolean; more?:boolean; error?:boolean;
  /** Only tasks.get returns a summary backed by currently readable messages. */
  summary?:string;
}
export interface Delegation {
  confirmed?:boolean;
  canRecheck?:boolean;
  needsRefresh?:boolean;
  canSelectContact?:boolean;
  stage:DelegationStage;
  kind?:'notify'|'ask'|'track'|'coordinate';
  plan?:string; draft?:string; candidates?:DelegationCandidate[];
  reminderLimit?:number; reminderIntervalMinutes?:number;
  originalDue?:string; estimate?:string; blocker?:string; summary?:string;
  feedback?:DelegationFeedback;
  events?:DelegationEvent[]; originChatId?:string; contacts?:{chatId:string;threadId?:string}[];
}
export interface DelegationSuggestion {
  suggestionId:string;chatId:string;messageId:string;title:string;reason:string;instruction:string;atMs:number
}
export interface AgentTask {
  delegation?:Delegation;
  participation?:'action'|'confirm'|'waiting'|'watch'|'progress';
  contextMessageIds?:string[];
  threadId?:string;
  rewriting?:boolean;
  humanHandling?:HumanHandling;
  humanReplied?:boolean;
  canReconsiderReply?:boolean;
  cloudDocuments?:CloudSource[];
  localVersion?:string; legacyCandidate?:boolean; note?:string; sourceMessages?:TaskMessage[];
  imageSources?:string[];handledClosed?:string;pendingCalls?:unknown[];pauseSource?:string;incoming?:string;question?:string;questionKind?:'fact';suggestions?:string[];renewedAtMs?:number;ownerReview?:string;mentionsAll?:boolean;informationVersion?:number;localOnly?:boolean;lastProgress?:string;dueDay?:string|null;owner?:string;review?:{incoming?:string;draft:string;actual:string;messageId?:string|null;origin:string};taskId:string;accountKey:string;chatId:string;businessKey:string;title:string;instruction:string;completionCriteria:string;source:{type:'owner_gui'|'message';messageIds:string[]};status:TaskStatus;reason:string|null;dueAtMs:number|null;createdAtMs:number;updatedAtMs:number;steps:TaskStep[];result:unknown;usage:AgentUsage;bodyDeleted?:boolean}
export type MemoryCategory='knowledge'|'preference';
export type KnowledgeType='troubleshooting'|'rule'|'procedure'|'fact'|'decision'|'investigation';
export type Verification='pending'|'executed'|'verified'|'invalidated';
export interface KnowledgeDetails { knowledgeType?:KnowledgeType; verification?:Verification }
export interface RelatedMemory { memoryId:string; relation:'complement'|'conflict'; evidenceOnly?:boolean }
export interface MemorySuggestion {
  groupId:string;
  kind:'duplicate'|'complement'|'conflict';
  memoryIds:[string,string];
  title:string;
  suggestedText?:string;
  evidenceOnly?:boolean;
}
export interface MemoryOrganizationRun {
  runId:string;
  running:boolean;
  manual:boolean;
  batchCount?:number;
  currentBatch?:number;
  groups?:number;
  error?:string;
}
export interface MemoryOrigin {chatId:string;type:string;messageIds:string[];taskId?:string;updatedAtMs?:number|null}
export interface AgentMemory extends KnowledgeDetails {category:MemoryCategory;relatedMemory?:RelatedMemory;scope?:'chat'|'global';disabled?:boolean;pending?:boolean;observations?:number;conflict?:boolean;memoryId:string;accountKey:string;chatId:string;text:string;kind:'owner_preference'|'fact';trust:'owner'|'third_party';source:{type:string;messageIds:string[];taskId?:string;origins?:MemoryOrigin[]};allowedChatIds:string[];createdAtMs:number;updatedAtMs:number;expiresAtMs:number|null}
export interface AgentApproval {callId?:string;canRecheck?:boolean;previousDraft?:string;rewriteFailed?:boolean;incoming?:string;informationVersion?:number;approvalId:string;taskId:string;chatId:string;toolName:string;arguments:Record<string,unknown>;digest:string;policyId:string;policyVersion:number;expiresAtMs:number;status:'pending'|'approved'|'rejected'|'expired';reason:string}
/** Zero-based, strictly increasing indices into the submitted selection. */
export interface SummaryProposal {memoryId:string; category:MemoryCategory; indices:number[]}
export interface SummaryResult {id:string; chatId:string; status:TaskStatus; reason:string|null; proposals:SummaryProposal[]}
export interface LearningConfig {conversation?:SummaryResult;generation?:string;includeImages?:boolean;scheduled?:boolean;weekly?:boolean;weeklyNeedsConfirmation?:boolean;weeklyHour?:number;confirmation?:string;manualChatId?:string;manualChatIds?:string[];manualCount?:number;deferredImageSamples?:number;running?:boolean;error?:string;enabled:boolean;hour:number;weekDay:number;modelFingerprint:string|null;messages:number;outcomes:number;ready:number;last?:{at:number;count:number}|null}
export type UpcomingTask = Pick<AgentTask,'taskId'|'chatId'|'title'|'dueAtMs'|'dueDay'|'status'|'updatedAtMs'|'participation'> & {delegated?:true};
export type LearnedNote = Pick<AgentMemory,'memoryId'|'category'|'text'|'knowledgeType'|'expiresAtMs'>;
export type AgentOverview = {openCount:number; dueToday:number; participationPending?:number; upcoming:UpcomingTask[]; notes:LearnedNote[]};
export type ReplySettings = { scope: 'both' | 'direct' | 'mentioned'; delivery: 'review' | 'auto'; cloudDocuments?: boolean };
export type FocusSettings = {chatId:string;instruction:string;role:string;notify:boolean;link:boolean;until:number|null;modelFingerprint:string};
export type FocusRule = FocusSettings & {
  ruleId:string;since:number;active:boolean;count:number;pending:number;failed:number;
  /** The latest failed batch. Older records may have only the message count. */
  failure?:{reason:string;diagnosticId?:string};
};
export type FocusItem = {
  itemId:string;chatId:string;version:number;title:string;at:number;level:'urgent'|'important'|'info';status:'open'|'resolved';
  reason:string;summary:string;suggestion:string;sources:string[];tracking:boolean;ignored:boolean;seen:boolean;feedback:'useful'|'irrelevant'|null;
  related?:Pick<FocusItem,'chatId'|'itemId'|'title'|'status'>[];
};
export type FocusAction = 'seen'|'track'|'ignore'|'restore'|'useful'|'irrelevant'|'draft'|'delete';
export type FocusPage = { items:FocusItem[];more:boolean;days:string[] };
export type FocusSource = {item:FocusItem;messages:{messageId:string;createTimeMs:number;sender:string;text:string;truncated:boolean}[]};
export type ConversationTask = Pick<AgentTask, 'taskId' | 'chatId' | 'threadId' | 'businessKey' | 'source' | 'updatedAtMs'
  | 'humanHandling' | 'humanReplied'
  | 'canReconsiderReply'
  | 'informationVersion' | 'status' | 'reason' | 'incoming' | 'question' | 'questionKind' | 'suggestions' | 'renewedAtMs' | 'ownerReview' | 'mentionsAll'
  | 'pendingCalls' | 'pauseSource' | 'bodyDeleted' | 'handledClosed' | 'imageSources' | 'cloudDocuments' | 'rewriting'>
  & {hasPendingCalls?:boolean; mergedInto?:string; title?:string; steps?:TaskStep[]};
export interface AgentSnapshot {
  delegationSuggestions?:DelegationSuggestion[];
  delegationAlert?:{taskId:string;kind:'progress'|'attention'|'done';feedback?:boolean};
  memoryOrganization?:MemoryOrganizationRun;memorySuggestions?:MemorySuggestion[];workVersion?:number;taskExtraction?:{generation:string;grantId:string;modelFingerprint:string;afterMs:number;warning?:string};broadcastNeedsDecision?:boolean;handledRevision?:string;focus?:{rules:FocusRule[];version:string;count:number};replySettings:ReplySettings;overview?:AgentOverview;learning?:LearningConfig;defaultPolicy?:Omit<AgentPolicy,'chatId'|'takenOver'|'usage'>|null;enabled:boolean;status:string;modelFingerprint:string|null;policies:AgentPolicy[];tasks:AgentTask[];extraDecisions?:ConversationTask[];memories:AgentMemory[];approvals:AgentApproval[]}
/** Only the provider-facing names. Internal actions and receipts remain private. */
export type ModelToolName = keyof typeof toolCatalog.model;
export const AGENT_TOOL_NAMES = Object.freeze(Object.keys(toolCatalog.model) as ModelToolName[]);
export interface ModelToolCall {id:string;name:ModelToolName;arguments:Record<string,unknown>}
export interface ModelMessage {role:'system'|'user'|'assistant'|'tool';content:string|null;toolCalls?:ModelToolCall[];toolCallId?:string}
export interface ModelTool {name:ModelToolName;description:string;parameters:Record<string,unknown>}
/** Private worker -> native. Endpoint/model/key cannot be overridden by this payload. */
export interface AgentModelRequest {callId:string;taskId:string;accountKey:string;chatId:string;policyId:string;policyVersion:number;modelFingerprint:string;messages:ModelMessage[];tools:ModelTool[];timeoutMs:number}
export type AgentModelReply = {callId:string;ok:true;modelFingerprint:string;message:ModelMessage;usage:{promptTokens?:number;completionTokens?:number;totalTokens?:number}}|{callId:string;ok:false;error:{kind:string;message:string}};
