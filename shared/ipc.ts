/** Product-only IPC v2. A renderer cannot supply a command, executable path, URL to open, or API route. */
import type { AgentSnapshot, AgentPolicyInput, MemoryCategory, MemoryOrganizationRun, ReplySettings, FocusAction, FocusSettings } from './agent';
export type ErrorKind = 'validation'|'conflict'|'permission'|'auth'|'network'|'protocol'|'process'|'rate_limit'|'storage'|'unsupported'|'unknown';
export type Appearance = 'system'|'light'|'dark';
export type CloseBehavior = 'keep_running'|'quit';
export interface Preferences {appearance:Appearance;defaultMarker:boolean;automaticUpdates?:boolean;closeBehavior?:CloseBehavior}
export interface CommunicationProfile {
  alias:string; never:boolean; pron:string; role:string; familiar:string; style:string; extra:string; customrole:string;
}
export interface CommunicationMember {key:string;name:string;alias:string}
export interface CommunicationDetails {
  chatId:string; version:string; profile?:CommunicationProfile; members?:CommunicationMember[];
}
export interface CommunicationSuggestion {
  id:string; chatId:string; alias:string; currentAlias:string; proof:{atMs:number;text:string}[];
}
export interface Chat {communicationBinding?:string;communication?:{alias?:string;role?:string;style?:string;never?:boolean};hasTopics?:boolean;muted?:boolean;lastMessageAtMs?:number;activity?:{id:string;kind:'discovered'|'message';atMs:number;unreadCount?:number;preview?:string;messageId?:string;mentionedMe?:boolean;mentionsAll?:boolean;senderName?:string};readMode?:'inherit'|'custom'|'off';chatId:string;chatType:'p2p'|'group';chatMode:string;groupMessageType?:'thread'|'chat';name:string;selectable:boolean;unsupportedReason?:string;selected:boolean;paused:boolean;takenOver?:boolean;marker:boolean;actions:Record<string,boolean>;permissionRevision:number;decision:'allowed'|'denied'|'revoked'|'expired';expiresAtMs:number|null}
export interface Connection {grantedCapabilities?:string[];extensionNotice?:string;canRestoreOriginal?:true;dpopMode?:'preferred'|'required';dpopPinned?:true;diagnosticId?:string;bearerRecovery?:'single'|'same'|'failed'|'multiple';replacingApp?:true;dpopFailure?:'saved'|'issuance'|'readback'|'unknown';canRecheckDpop?:true;assetState:'verified'|'blocked';configState:string;oauthState:string;identityState:string;sessionId:string|null;attemptId:string|null;displayName:string|null;accountAlias:string|null;scopeGranted:string[];scopeMissing:string[];refresh:{issued:boolean;expiresAt:string|null;status:string;accessExpiresAt?:string|null;tokenType?:string|null;dpopKeyStatus?:string|null;dpopKeyProvider?:string|null;dpopKeySecurityLevel?:string|null};readReady:boolean;sendAvailable:boolean;reason:string|null;canOpenBrowser:boolean;sharedStorageAccepted:boolean;profile:'vesivo-owned-v1'|'reconnect-required';independentStorageAccepted:boolean}
export interface ReadGrant {collectionPaused?:boolean;automatic?:boolean;scope?:'global'|'chat';grantId:string;revision:number;accountAlias:string;chatIds:string[];earliestReadSec:number;approvedAtMs:number;expiresAtMs:number|null;maxWindowsPerChat:number|null;maxMessagesPerWindow:number;maxRequestsPerWindow:number;minIntervalMs:number;decision:string;usage:{chatId:string;windowsUsed:number;requestsUsed:number;lastStartedAtMs:number|null}[]}
export type ModelRoutes = Partial<Record<'reply'|'task'|'review'|'learning',string>>;
interface ModelBase {displayNames?:Record<string,string>;models?:ModelRoutes;model:string;fingerprint:string;ready:boolean;hardOutputTokenLimit:boolean;requiresReportedUsage:boolean}
export interface ApiModelConfig extends ModelBase {protocol:'openai-chat-completions'|'openai-responses'|'chatgpt'|'codex-cli';endpoint:string;keyConfigured:boolean;keyHint:string|null}
export interface ModelLoginAttempt {attemptId:string;status:'waiting'|'complete'|'canceled'|'failed'|'expired';expiresAtMs:number;canOpen:boolean;reason:string|null}
export interface ExternalProfileStatus {profile:'vesivo-owned-v1';state:'ready'|'blocked'}
/** Read-only marker for retired configurations. No executable or login details cross IPC. */
export type ModelConfig = ApiModelConfig | (ModelBase & {protocol:'codex-app-server';ready:false});
export type TrafficBucket = {p2p:number; group:number; mentions:number};
export type IncomingTraffic = {
 days: (TrafficBucket & {start:number})[]; hours: TrafficBucket[];
 activeToday:number; activeWeek:number;
};
export type TopicFilter = 'all'|'at'|'pending'|'mine';
export interface TopicRow {
  threadId:string;threadTitle:string;rootCreatedAtMs?:number;lastMessageAtMs:number;messageCount:number;
  mentionedMe:boolean;pending:boolean;participated:boolean;senderName:string;
  snippet:string;hitCount:number;messageId:string;
}
export interface TopicPage {topics:TopicRow[];total:number;offset:number;counts:Record<TopicFilter,number>}
export interface MentionInbox {
  enabled:boolean;granted:boolean;chatIds:string[];lastCheckMs:number|null;
  status:'off'|'needs_authorization'|'paused'|'empty'|'ready'|'collecting'|'error';error?:string|null;
}
export interface DataCounts<T = number> { messageCount:T; bodyCount:T; operationCount:T; unknownCount:T }
// Settings counters may outlive stored records. Preserve exact values above Number.MAX_SAFE_INTEGER.
export interface DataStatistics { total:DataCounts<number|string>; period:DataCounts<number|string>; periodStartMs:number; resetAtMs?:number }
export interface ClientSnapshot {communicationAvailable?:boolean;communicationChange?:{changeId:string};schemaVersion:2;revision:number;phase:3;autonomousEnabled:boolean;writesEnabled:boolean;runtime:{mentionInbox?:MentionInbox;inbox?:{nextPageToken?:string;lastReadMs:number|null;lastDiscoveryMs:number|null;error:string|null;recentIds:string[]};status:string;paused:boolean;sleeping:boolean;activeReads:number;engine:"rust";cliVersion:string;externalProfile:ExternalProfileStatus};connection:Connection;chats:Chat[];readGrants:ReadGrant[];preferences:Preferences;data:DataCounts & {counts?:DataStatistics;traffic?:IncomingTraffic;taskCount:number;workCount?:number;memoryCount:number;proposalCount?:number;memoryVersion?:string;proposalVersion?:string};model:ModelConfig|null;agent:AgentSnapshot;memoryOrganization?:MemoryOrganizationRun;taskChange?:{deletedTaskIds?:string[];taskId?:string;existing?:boolean;changeId?:string}}
export type DelegationRequest =
  | {action:'plan'; instruction:string; chatId?:string;messageId?:string;focusItemId?:string;sourceTaskId?:string;suggestionId?:string;taskId?:string;version?:number}
  | {action:'confirm';taskId:string;version:number;text?:string}
  | {action:'readFeedback'|'reviewFeedback';taskId:string;version:number}
  | {action:'continue';taskId:string;version:number;note:string}
  | {action:'decline'|'pause'|'resume'|'cancel'|'complete'|'recheck'|'personal'|'archive'|'refresh';taskId:string;version:number}
  | {action:'answer';taskId:string;version:number;note:string;chatId?:string}
  | {action:'dismiss';suggestionId:string};
export interface MessageContent {msgType:string;text?:string;richText?:string;deleted?:boolean;bodyDeleted?:boolean}
export type MessageQuote = {unavailable:true;canRestore:boolean} | (MessageContent & {unavailable?:false;source?:string;senderName?:string});
export interface MessageView extends MessageContent {mentionBackfill?:boolean;threadId?:string;rootId?:string;threadTitle?:string;cloudLinks?:string[];senderName?:string;mentionedMe?:boolean;mentionsAll?:boolean;messageId:string;parentId?:string;quote?:MessageQuote;chatId:string;createTimeMs:number;canRestore?:boolean;baseline:boolean;source:string;eligibleForReply:boolean}
type SummaryPeriod = {fromMs:number;toMs:number};
export type SummaryFilter = {mode:'topic';anchorId?:string} | ({mode:'topic';anchorId:string} & SummaryPeriod)
  | {mode:'context';anchorId:string} | ({mode:'range'} & SummaryPeriod)
  | {mode:'search';query:string} | ({mode:'search';query:string} & SummaryPeriod);
export interface SummaryRow {threadId?:string;threadTitle?:string;messageId:string;senderName:string;createTimeMs:number;text:string;hash:string;bytes:number;imageCount?:number;imageHash?:string}
export interface SummaryPreview {chatId:string;grantId:string;scope:string;modelFingerprint:string;messages:SummaryRow[];total:number;maxBytes:number;maxImages?:number}
export interface SummarySelection {id:string;chatId:string;grantId:string;scope:string;samples:{id:string;hash:string;imageCount?:number;imageHash?:string}[]}
export interface WikiDocumentResolution {documentId:string;sourceUrl:string;sourceType:'wiki';nodeToken:string;title:string}
export type TaskReference = { taskId:string; version:string };
export type PersonalTaskFields = { title:string; note:string; dueAtMs:number|null; dueDay:string|null };
export type ReviewDecision = TaskReference & ({choice:'remove'|'keep'} | {choice:'edit'; title:string});
export type LocalTaskChange =
  | ({action:'create'} & PersonalTaskFields)
  | ({action:'edit'} & TaskReference & PersonalTaskFields)
  | ({action:'complete'|'remove'|'reopen'|'pause'|'resume'|'accept'|'dismissProgress'} & TaskReference)
  | {action:'review'; entries:ReviewDecision[]}
  | {action:'undo'; changeId:string};
export type DiagnosticSettings = { enabled:boolean; days:1|3|7 };
export type DiagnosticRecord = {
  id:string; number:string; module:'飞书连接'|'记忆'|'学习'|'任务'|'关注'; task:string; title:string;
  lead:string; text:string; result:string; warn:boolean; temporary?:true;
  code:string; date:string; at:string; zone:string; cost:string;
  fields:[string,string][]; trail:[string,string,string,'ok'|'warn'|'off'][]; summary:string;
};
export type DiagnosticView = {records:DiagnosticRecord[]} & (
  {settings:DiagnosticSettings; version:string; unavailable?:false} |
  {settings?:never; version?:never; unavailable:true}
);
// Scoped to the local diagnostic history, independent of business revisions.
export interface DiagnosticMethods {
  'diagnostics.list': Record<string,never>;
  'diagnostics.configure': DiagnosticSettings & { version:string };
  'diagnostics.clear': { version:string; confirm:true };
  'diagnostics.export': { id:string; confirm:true };
}
export interface MethodMap {
  'update.check': Record<string,never>;
  'update.openNotes': {version:string; confirm:true};
  'update.download': {version:string; confirm:true};
  'update.cancel': {downloadId:string};
  'update.install': {version:string; confirm:true};
  'snapshot': Record<string,never>;
  'connection.prepare': {acceptIndependentStorage:true};
  'connection.start': {mode:'create'|'restore'|'reauthorize'|'replaceApp';requireDpop?:true};
  /** Local-only retirement of this stopped, incomplete preparation; never starts another attempt. */
  'connection.archivePreparation': {attemptId:string;confirm:true};
  'connection.authorizeTools': {capabilities:('message_search'|'reactions'|'documents'|'document_media'|'legacy_docs'|'spreadsheets'|'bases'|'cloud_files'|'presentations'|'presentation_images'|'wiki_nodes'|'reply'|'calendar_read'|'calendar_create'|'calendar_invite')[];confirm:true};
  'connection.openBrowser': Record<string,never>;
  'connection.complete': Record<string,never>;
  'connection.confirmIdentity': Record<string,never>;
  'connection.cancel': Record<string,never>;
  'connection.disconnect': Record<string,never>;
  'chats.discover': {chatType:'p2p'|'group';pageToken?:string;recent?:true} | {chatType:'all';pageToken?:string;recent:true};
  'chats.markRead': {chatId:string;activityId:string};
  'chats.update': {processing?:'inherit'|'off';readMode?:'inherit'|'off';chatId:string;selected:boolean;paused:boolean;marker:boolean;actions:Record<string,boolean>;decision:'allowed'|'denied'|'revoked';expiresAtMs:number|null};
  'documents.resolveWiki': {sourceUrl:string;confirm:true};
  'reading.inbox': {confirm:true;drafts:boolean;modelFingerprint:string|null;extendGrantId?:string};
  'reading.mentions': {enabled:boolean};
  'reading.pause': {grantId:string;paused:boolean};
  'reading.grant': {scope:'chat';chatIds:string[];earliestReadSec:number;expiresAtMs:number;maxWindowsPerChat:number;maxMessagesPerWindow:number;maxRequestsPerWindow:number;minIntervalMs:number};
  'reading.revoke': {grantId:string};
  'reading.run': {grantId:string;chatId:string;restoreMessageId?:string};
  'runtime.pause': {paused:boolean};
  'preferences.save': Preferences;
  'data.topics': {chatId:string;filter?:TopicFilter;query?:string;limit?:number} & ({threadId?:string;offset?:never}|{threadId?:never;offset?:number});
  'data.messages': {chatId:string;threadId?:string;offset?:number;limit?:number}
    | {chatId:string;threadId:string;query:string;hitIndex?:number;limit?:number}
    | {chatId:string;threadId:string;anchorMessageId:string;limit?:number}
    | {chatId:string;summary:SummaryFilter};
  'data.operations': {offset?:number;limit?:number};
  'data.resetCounts': {confirm:'RESET_DATA_COUNTS'};
  'data.deleteBodies': Record<string,never>;
  'data.clearConfiguration': {confirm:'CLEAR_LOCAL_CONFIGURATION'};
  'data.eraseAll': {confirm:'ERASE_ALL_LOCAL_DATA'};
  'model.save': {protocol:'openai-responses';endpoint:string;model:string;apiKey?:string;models?:ModelRoutes};
  'model.list': {endpoint:string;apiKey:string} | {endpoint?:string;modelFingerprint:string;background?:true} | {attemptId:string};
  'model.login.start': {confirmIndependentLogin:true;newAccount?:boolean};
  'model.login.status': {attemptId:string};
  'model.login.open': {attemptId:string};
  'model.login.cancel': {attemptId:string};
  'model.saveChatGPT': {catalogId:string;model:string;models:ModelRoutes};
  'model.delete': Record<string,never>;
  'model.test': {confirmCost:true};
  'agent.focusSave': FocusSettings;
  'agent.focusManage': {chatId:string;action:'remove'|'retry'};
  'agent.focusAction': {itemId:string;version:number;action:FocusAction};
  'agent.focusList': {day:string;offset:number;chatId?:string};
  'agent.focusSource': {itemId:string;day:string};
  'agent.learnNow': {modelFingerprint:string;confirmation?:string;selection?:never} | {modelFingerprint:string;selection:SummarySelection;confirmation?:never};
  'agent.learning': {enabled:boolean;includeImages?:boolean;scheduled?:boolean;hour:number;weekly?:boolean;weekDay:number;weeklyHour?:number;modelFingerprint:string|null};
  'communication.get': {chatId:string};
  'communication.save': {chatId:string;version:string} & (
    {profile:CommunicationProfile;members?:never;clearMembers?:never}
    | {members:Pick<CommunicationMember,'key'|'alias'>[];profile?:never;clearMembers?:never}
    | {clearMembers:true;profile?:never;members?:never}
  );
  'communication.suggestions': Record<string,never>;
  'communication.resolve': {action:'confirm';id:string;alias:string} | {action:'dismiss';id:string} | {action:'undo';changeId:string};
  'memory.organize': {modelFingerprint:string;memoryVersion:string};
  'memory.resolve': {groupId:string;action:'merge';text:string}
    | {groupId:string;action:'choose';memoryId:string}
    | {groupId:string;action:'keep'}
    | {action:'undo';changeId:string};
  'memory.manage': {memoryId:string;memoryVersion?:string;action:'confirm'|'dismiss'|'enable'|'disable'|'global'|'chat';text?:string;category?:MemoryCategory;scope?:'chat'|'global';allowedChatIds?:string[]};
  'agent.configure': {enabled:boolean};
  'agent.policy.save': AgentPolicyInput;
  'agent.replies': ReplySettings;
  'agent.drafts': {grantId:string;modelFingerprint:string;confirm:true};
  'agent.policy.inherit': {chatId:string};
  'agent.policy.revoke': {policyId:string};
  'agent.takeover': {chatId:string;takenOver:true;draft?:never} | {chatId:string;takenOver:false;draft?:{taskId:string;version:number}};
  'tasks.local': LocalTaskChange;
  'tasks.deleteCompleted': {workVersion:number} & ({taskIds:string[]} | {selection:string;selectionDigest:string});
  'tasks.delegate': DelegationRequest;
  'tasks.create': {chatId:string;title:string;instruction:string;dueAtMs:number|null;completionCriteria:string};
  'tasks.update': {taskId:string;title:string;dueAtMs:number|null;completionCriteria:string};
  'tasks.control': {taskId:string;action:'pause'|'resume'|'cancel'|'complete'};
  'tasks.get': {taskId:string};
  'tasks.capture': {title?:string;chatId:string;messageId:string};
  'tasks.handled': {action:'close';chatId:string} | {action:'clear'} | {action:'undo';changeId:string};
  'tasks.inbox': {taskId:string;version:number;action:'answer'|'redraft'|'replied'|'dismiss'|'takeover'|'save'|'track'|'handled';note:string};
  'tasks.work': {offset?:number;limit?:number};
  'tasks.list': {offset?:number;limit?:number};
  'memory.list': {offset?:number;limit?:number;section?:'proposals'|'samples'} | {section:'source'|'proposal';memoryId:string};
  'approvals.decide': {approvalId:string;decision:'approve'|'reject'|'recheck';replyText?:string;review?:boolean}
    | {approvalId:string;decision:'rewrite';replyText:string;instruction:string};
  'memory.save': {memoryId?:string;scope?:'chat'|'global';chatId:string;text:string;category:MemoryCategory;expiresAtMs:number|null;allowedChatIds:string[]};
  'memory.delete': {memoryId:string};
}
export type ProductMethod = keyof MethodMap;
export type ProductRequest<M extends ProductMethod = ProductMethod> = {requestId:string;method:M;params:MethodMap[M];expectedRevision?:number};
export type ProductReply = {requestId:string;revision:number;ok:true;data:unknown}|{requestId:string;revision:number;ok:false;error:{kind:ErrorKind;message:string;retryable?:boolean;code?:'stale_revision'|'memory_changed'}};
/** Native consumes internal worker effects and never forwards authorization URLs/device codes. */
export const STATE_EVENT = 'vesivo://state';
/** Static native-only exit feedback; no task, URL, credential or provider error. */
export const QUIT_UNCONFIRMED_EVENT = 'vesivo://quit-unconfirmed';
/** Main window only. The boolean denotes the requested state, never success. */
export const PAUSE_UNCONFIRMED_EVENT = 'vesivo://pause-unconfirmed';
