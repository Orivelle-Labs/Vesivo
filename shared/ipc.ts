/** Product-only IPC v2. A renderer cannot supply a command, path, URL to open, or API route. */
import type { AgentSnapshot, AgentPolicyInput, AgentBudget } from './agent';
export type ErrorKind = 'validation'|'conflict'|'permission'|'auth'|'network'|'protocol'|'process'|'rate_limit'|'storage'|'unsupported'|'unknown';
export type Appearance = 'system'|'light'|'dark';
export interface Chat {chatId:string;chatType:'p2p'|'group';chatMode:string;name:string;selectable:boolean;unsupportedReason?:string;selected:boolean;paused:boolean;takenOver?:boolean;marker:boolean;actions:Record<string,boolean>;permissionRevision:number;decision:'allowed'|'denied'|'revoked'|'expired';expiresAtMs:number|null}
export interface Connection {assetState:'verified'|'blocked';configState:string;oauthState:string;identityState:string;sessionId:string|null;attemptId:string|null;displayName:string|null;accountAlias:string|null;scopeGranted:string[];scopeMissing:string[];refresh:{issued:boolean;expiresAt:string|null;status:string;accessExpiresAt?:string|null;tokenType?:string|null;dpopKeyStatus?:string|null;dpopKeyProvider?:string|null;dpopKeySecurityLevel?:string|null};readReady:boolean;sendAvailable:boolean;reason:string|null;canOpenBrowser:boolean;sharedStorageAccepted:boolean}
export interface ReadGrant {grantId:string;revision:number;accountAlias:string;chatIds:string[];earliestReadSec:number;approvedAtMs:number;expiresAtMs:number;maxWindowsPerChat:number;maxMessagesPerWindow:number;maxRequestsPerWindow:number;minIntervalMs:number;decision:string;usage:{chatId:string;windowsUsed:number;requestsUsed:number;lastStartedAtMs:number|null}[]}
export interface ModelConfig {protocol:'openai-chat-completions';endpoint:string;model:string;keyConfigured:boolean;keyHint:string|null;fingerprint:string}
export interface ClientSnapshot {schemaVersion:2;revision:number;phase:3;autonomousEnabled:boolean;writesEnabled:boolean;runtime:{status:string;paused:boolean;sleeping:boolean;activeReads:number;nodeVersion:string;cliVersion:string};connection:Connection;chats:Chat[];readGrants:ReadGrant[];preferences:{appearance:Appearance;defaultMarker:boolean};data:{messageCount:number;bodyCount:number;operationCount:number;unknownCount:number;taskCount:number;memoryCount:number};model:ModelConfig|null;agent:AgentSnapshot}
export interface MessageView {messageId:string;chatId:string;createTimeMs:number;msgType:string;text?:string;baseline:boolean;source:string;eligibleForReply:boolean;bodyDeleted?:boolean}
export interface MethodMap {
  'snapshot': Record<string,never>;
  'connection.prepare': {acceptSharedStorage:boolean};
  'connection.start': {mode:'create'|'restore'};
  'connection.authorizeTools': {capabilities:('documents'|'reply'|'calendar_read'|'calendar_create'|'calendar_invite')[];confirm:true};
  'connection.openBrowser': Record<string,never>;
  'connection.complete': Record<string,never>;
  'connection.confirmIdentity': Record<string,never>;
  'connection.cancel': Record<string,never>;
  'connection.disconnect': Record<string,never>;
  'chats.discover': {chatType:'p2p'|'group';pageToken?:string};
  'chats.update': {chatId:string;selected:boolean;paused:boolean;marker:boolean;actions:Record<string,boolean>;decision:'allowed'|'denied'|'revoked';expiresAtMs:number|null};
  'reading.grant': {chatIds:string[];earliestReadSec:number;expiresAtMs:number;maxWindowsPerChat:number;maxMessagesPerWindow:number;maxRequestsPerWindow:number;minIntervalMs:number};
  'reading.revoke': {grantId:string};
  'reading.run': {grantId:string;chatId:string};
  'runtime.pause': {paused:boolean};
  'preferences.save': {appearance:Appearance;defaultMarker:boolean};
  'data.messages': {chatId:string;offset?:number;limit?:number};
  'data.operations': {offset?:number;limit?:number};
  'data.deleteBodies': Record<string,never>;
  'data.clearConfiguration': {confirm:'CLEAR_LOCAL_CONFIGURATION'};
  'data.eraseAll': {confirm:'ERASE_ALL_LOCAL_DATA'};
  'model.save': {protocol:'openai-chat-completions';endpoint:string;model:string;apiKey?:string};
  'model.delete': Record<string,never>;
  'model.test': {confirmCost:true};
  'agent.configure': {enabled:boolean};
  'agent.budget.save': {budget:AgentBudget};
  'agent.policy.save': AgentPolicyInput;
  'agent.policy.revoke': {policyId:string};
  'agent.takeover': {chatId:string;takenOver:boolean};
  'tasks.create': {chatId:string;title:string;instruction:string;dueAtMs:number|null;completionCriteria:string};
  'tasks.update': {taskId:string;title:string;dueAtMs:number|null;completionCriteria:string};
  'tasks.control': {taskId:string;action:'pause'|'resume'|'cancel'|'complete'};
  'tasks.get': {taskId:string};
  'tasks.list': {offset?:number;limit?:number};
  'memory.list': {offset?:number;limit?:number};
  'approvals.decide': {approvalId:string;decision:'approve'|'reject'};
  'memory.save': {memoryId?:string;chatId:string;text:string;kind:'owner_preference'|'fact'|'relationship';expiresAtMs:number|null;allowedChatIds:string[]};
  'memory.delete': {memoryId:string};
  'app.quit': Record<string,never>;
}
export type ProductMethod = keyof MethodMap;
export type ProductRequest<M extends ProductMethod = ProductMethod> = {requestId:string;method:M;params:MethodMap[M];expectedRevision?:number};
export type ProductReply = {requestId:string;revision:number;ok:true;data:unknown}|{requestId:string;revision:number;ok:false;error:{kind:ErrorKind;message:string;retryable?:boolean}};
/** Native consumes internal worker effects and never forwards authorization URLs/device codes. */
export const STATE_EVENT = 'vesivo://state';
