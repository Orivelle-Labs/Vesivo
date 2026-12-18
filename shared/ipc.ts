/** Product-only IPC v2. A renderer cannot supply a command, executable path, URL to open, or API route. */
import type { AgentSnapshot, AgentPolicyInput, AgentBudget } from './agent';
export type ErrorKind = 'validation'|'conflict'|'permission'|'auth'|'network'|'protocol'|'process'|'rate_limit'|'storage'|'unsupported'|'unknown';
export type Appearance = 'system'|'light'|'dark';
export interface Chat {activity?:{id:string;kind:'discovered'|'message';atMs:number;preview?:string;mentionedMe?:boolean;senderName?:string};readMode?:'inherit'|'custom'|'off';chatId:string;chatType:'p2p'|'group';chatMode:string;name:string;selectable:boolean;unsupportedReason?:string;selected:boolean;paused:boolean;takenOver?:boolean;marker:boolean;actions:Record<string,boolean>;permissionRevision:number;decision:'allowed'|'denied'|'revoked'|'expired';expiresAtMs:number|null}
export interface Connection {assetState:'verified'|'blocked';configState:string;oauthState:string;identityState:string;sessionId:string|null;attemptId:string|null;displayName:string|null;accountAlias:string|null;scopeGranted:string[];scopeMissing:string[];refresh:{issued:boolean;expiresAt:string|null;status:string;accessExpiresAt?:string|null;tokenType?:string|null;dpopKeyStatus?:string|null;dpopKeyProvider?:string|null;dpopKeySecurityLevel?:string|null};readReady:boolean;sendAvailable:boolean;reason:string|null;canOpenBrowser:boolean;sharedStorageAccepted:boolean;profile:'vesivo-owned-v1'|'reconnect-required';independentStorageAccepted:boolean}
export interface ReadGrant {automatic?:boolean;scope?:'global'|'chat';grantId:string;revision:number;accountAlias:string;chatIds:string[];earliestReadSec:number;approvedAtMs:number;expiresAtMs:number;maxWindowsPerChat:number;maxMessagesPerWindow:number;maxRequestsPerWindow:number;minIntervalMs:number;decision:string;usage:{chatId:string;windowsUsed:number;requestsUsed:number;lastStartedAtMs:number|null}[]}
export type ModelRoutes = Partial<Record<'reply'|'task'|'review'|'learning',string>>;
interface ModelBase {models?:ModelRoutes;model:string;fingerprint:string;ready:boolean;hardOutputTokenLimit:boolean;requiresReportedUsage:boolean}
export interface ApiModelConfig extends ModelBase {protocol:'openai-chat-completions'|'codex-cli';endpoint:string;keyConfigured:boolean;keyHint:string|null}
export type ApiCredentialCheckReason = 'timeout'|'stopped'|'item_not_found'|'user_cancelled'|'interaction_not_allowed'|'auth_failed'|'unavailable'|'configuration_changed'|'job_failed';
/** Local readability only; never carries a credential or proves service authentication. */
export type ApiCredentialCheckResult = {status:'readable'}|{status:'unconfirmed';reason:ApiCredentialCheckReason};
export type ApiCredentialCancelResult = {status:'stopping'|'not_active'};
export interface CodexInstructionSource {path:string;sha256:string}
export type CodexProfile = 'vesivo-cli-oauth-v1'|'reconnect-required';
export interface CodexLoginAttempt {attemptId:string;status:'waiting'|'complete'|'canceled'|'failed'|'expired';expiresAtMs:number;canOpen:boolean;reason:string|null}
export interface ExternalProfileStatus {profile:'vesivo-owned-v1';state:'ready'|'blocked'}
export interface CodexModelConfig extends ModelBase {protocol:'codex-app-server';installationId:string;executablePath:string;version:string;authState:'chatgpt'|'needs_check';profile:CodexProfile;instructionSources:CodexInstructionSource[]}
export type ModelConfig = ApiModelConfig | CodexModelConfig;
export interface CodexInstallation {installationId:string;displayName:string;executablePath:string}
export interface CodexInspection {installationId:string;executablePath:string;version:string;authState:'chatgpt'|'api_key'|'signed_out';compatible:boolean;profile:CodexProfile;models:{id:string;name:string;isDefault:boolean}[];inspectionId:string|null;expiresAtMs:number;reason:string|null;instructionSources:CodexInstructionSource[]}
export interface ClientSnapshot {schemaVersion:2;revision:number;phase:3;autonomousEnabled:boolean;writesEnabled:boolean;runtime:{inbox?:{lastReadMs:number|null;lastDiscoveryMs:number|null;error:string|null;recentIds:{p2p:string[];group:string[]}};status:string;paused:boolean;sleeping:boolean;activeReads:number;nodeVersion:string;cliVersion:string;externalProfile:ExternalProfileStatus};connection:Connection;chats:Chat[];readGrants:ReadGrant[];preferences:{appearance:Appearance;defaultMarker:boolean};data:{messageCount:number;bodyCount:number;operationCount:number;unknownCount:number;taskCount:number;workCount?:number;memoryCount:number};model:ModelConfig|null;agent:AgentSnapshot}
export interface MessageView {senderName?:string;mentionedMe?:boolean;deleted?:boolean;messageId:string;chatId:string;createTimeMs:number;msgType:string;text?:string;baseline:boolean;source:string;eligibleForReply:boolean;bodyDeleted?:boolean}
export interface WikiDocumentResolution {documentId:string;sourceUrl:string;sourceType:'wiki';nodeToken:string;title:string}
/** Native memory only; never contains an authorization URL, path, code or attempt identifier. */
export interface AuthNavigationRejection {
  schemeClass:'https'|'http'|'about_blank'|'about_other'|'data'|'blob'|'file'|'other';
  hostClass:'open_feishu'|'accounts_feishu'|'passport_feishu'|'login_feishu'|'accounts_doubao'|'other'|'none';
  /** Only a normalized host is hashed, and only when hostClass is other. */
  hostSha256:string|null;
  reason:'scheme'|'credentials'|'port'|'host';
  frame:'not_exposed';
}
export interface AuthNavigationDiagnostics {
  schemaVersion:1;
  purpose:'feishu';
  rejectedCount:number;
  countSaturated:boolean;
  first:AuthNavigationRejection|null;
  latest:AuthNavigationRejection|null;
}
export interface MethodMap {
  'snapshot': Record<string,never>;
  'connection.prepare': {acceptIndependentStorage:true};
  'connection.start': {mode:'create'|'restore'};
  /** Local-only retirement of this stopped, incomplete preparation; never starts another attempt. */
  'connection.archivePreparation': {attemptId:string;confirm:true};
  'connection.authorizeTools': {capabilities:('documents'|'wiki_nodes'|'reply'|'calendar_read'|'calendar_create'|'calendar_invite')[];confirm:true};
  'connection.openBrowser': Record<string,never>;
  /** Read the current Feishu attempt's native in-memory rejection classifications; no SDK or network call. */
  'connection.authDiagnostics': Record<string,never>;
  'connection.complete': Record<string,never>;
  'connection.confirmIdentity': Record<string,never>;
  'connection.cancel': Record<string,never>;
  'connection.disconnect': Record<string,never>;
  'chats.discover': {chatType:'p2p'|'group';pageToken?:string;recent?:true};
  'chats.seen': {chatId:string;activityId:string};
  'chats.update': {processing?:'inherit'|'off';readMode?:'inherit'|'off';chatId:string;selected:boolean;paused:boolean;marker:boolean;actions:Record<string,boolean>;decision:'allowed'|'denied'|'revoked';expiresAtMs:number|null};
  'documents.resolveWiki': {sourceUrl:string;confirm:true};
  'reading.inbox': {confirm:true;drafts:boolean;modelFingerprint:string|null};
  'reading.grant': {scope?:'global'|'chat';chatIds:string[];earliestReadSec:number;expiresAtMs:number;maxWindowsPerChat:number;maxMessagesPerWindow:number;maxRequestsPerWindow:number;minIntervalMs:number};
  'reading.revoke': {grantId:string};
  'reading.run': {grantId:string;chatId:string};
  'runtime.pause': {paused:boolean};
  'preferences.save': {appearance:Appearance;defaultMarker:boolean};
  'data.messages': {chatId:string;offset?:number;limit?:number};
  'data.operations': {offset?:number;limit?:number};
  'data.deleteBodies': Record<string,never>;
  'data.clearConfiguration': {confirm:'CLEAR_LOCAL_CONFIGURATION'};
  'data.eraseAll': {confirm:'ERASE_ALL_LOCAL_DATA'};
  'model.save': {protocol:'openai-chat-completions'|'codex-cli';endpoint:string;model:string;apiKey?:string;models?:ModelRoutes};
  'model.credential.check': {modelFingerprint:string;confirmLocalAccess:true};
  'model.credential.cancel': {checkRequestId:string};
  'model.codex.detect': Record<string,never>;
  'model.codex.login.start': {installationId:string;confirmIndependentLogin:true};
  'model.codex.login.status': {attemptId:string};
  'model.codex.login.open': {attemptId:string};
  'model.codex.login.cancel': {attemptId:string};
  'model.codex.inspect': {installationId:string;confirmLocalAccess:true};
  'model.saveCodex': {inspectionId:string;model:string;acceptLocalInstructions:true;models?:ModelRoutes};
  'model.delete': Record<string,never>;
  'model.test': {confirmCost:true};
  'agent.learnNow': {modelFingerprint:string};
  'agent.learning': {enabled:boolean;hour:number;weekDay:number;monthDay:number;limit:number;modelFingerprint:string|null};
  'memory.samples': {sampleIds:string[];confirm:boolean};
  'memory.manage': {memoryId:string;action:'confirm'|'enable'|'disable'|'global'|'chat'};
  'agent.configure': {enabled:boolean};
  'agent.budget.save': {budget:AgentBudget};
  'agent.policy.save': AgentPolicyInput;
  'agent.policy.default': Omit<AgentPolicyInput,'chatId'>;
  'agent.policy.inherit': {chatId:string};
  'agent.policy.revoke': {policyId:string};
  'agent.takeover': {chatId:string;takenOver:boolean};
  'tasks.create': {chatId:string;title:string;instruction:string;dueAtMs:number|null;completionCriteria:string};
  'tasks.update': {taskId:string;title:string;dueAtMs:number|null;completionCriteria:string};
  'tasks.control': {taskId:string;action:'pause'|'resume'|'cancel'|'complete'};
  'tasks.get': {taskId:string};
  'tasks.capture': {title?:string;chatId:string;messageId:string};
  'tasks.inbox': {taskId:string;version:number;action:'answer'|'redraft'|'dismiss'|'save';note:string};
  'tasks.work': {offset?:number;limit?:number};
  'tasks.list': {offset?:number;limit?:number};
  'memory.list': {offset?:number;limit?:number};
  'approvals.decide': {approvalId:string;decision:'approve'|'reject';replyText?:string;review?:boolean};
  'tasks.review': {taskId:string;confirm:true};
  'memory.save': {memoryId?:string;chatId:string;text:string;kind:'owner_preference'|'fact'|'relationship';expiresAtMs:number|null;allowedChatIds:string[]};
  'memory.delete': {memoryId:string};
  'app.quit': Record<string,never>;
}
export type ProductMethod = keyof MethodMap;
export type ProductRequest<M extends ProductMethod = ProductMethod> = {requestId:string;method:M;params:MethodMap[M];expectedRevision?:number};
export type ProductReply = {requestId:string;revision:number;ok:true;data:unknown}|{requestId:string;revision:number;ok:false;error:{kind:ErrorKind;message:string;retryable?:boolean}};
/** Native consumes internal worker effects and never forwards authorization URLs/device codes. */
export const STATE_EVENT = 'vesivo://state';
/** Static native-only exit feedback; no task, URL, credential or provider error. */
export const QUIT_UNCONFIRMED_EVENT = 'vesivo://quit-unconfirmed';
