import { createHash } from 'node:crypto';

/**
 * @typedef {{platform:'feishu',tenantId:string,appId:string,userOpenId:string,configInstance:string}} AccountBinding
 * @typedef {{chatId:string,chatType:'p2p'|'group',chatMode:'p2p'|'group'|'topic',name?:string,p2pTargetType?:string,p2pTargetId?:string}} Chat
 * @typedef {{messageId:string,chatId:string,sender:{id:string|null,type:string},createTimeMs:number,updateTimeMs?:number,msgType:string,text?:string,parentId?:string,rootId?:string,threadId?:string,deleted?:boolean}} Message
 * @typedef {{items:Chat[]|Message[],hasMore:boolean,nextPageToken:string|null}} Page
 * @typedef {'business'|'permission'|'auth'|'rate_limit'|'network'|'process'|'protocol'|'validation'|'unknown'} ErrorKind
 * @typedef {{ok:true,kind:'success',identity:'user',data:any,meta?:object}|{ok:false,kind:ErrorKind,message:string,code?:string|number,retryAfterMs?:number,resultUnknown?:boolean,platformMessageId?:string}} Result
 *
 * Adapter (all network calls explicitly use user identity; no bot fallback):
 * identify() -> Result<{userOpenId,tenantId,appId,...}>
 * authStatus() -> Result (never return tokens)
 * listChats({chatType,pageSize?,pageToken?,recent?}) -> Result<Page<Chat>>
 * groupMuteStatus({chatIds}) -> Result<Map<string,boolean>>
 * listMessages({chatId,startTimeSec,endTimeSec,pageSize?,pageToken?}) -> Result<Page<Message>>
 * getMessage({messageId}) -> Result<{message:Message}>
 * sendText({chatId,text,uuid,dryRun?}) -> Result<{message:Message}> (dry-run data is a preview)
 * replyText({messageId,text,uuid,dryRun?,replyInThread?:false}) -> Result<{message:Message}>
 *
 * Store/poller must bind state to all AccountBinding fields. Message timestamps are integer
 * milliseconds; CLI range parameters are integer Unix seconds. Poll windows are bounded,
 * use overlap, page fully before committing messages AND cursor atomically. Initial history
 * is baseline context (eligibleForReply=false). Errors never advance the cursor.
 * Logical sends are immutable by operationId; states prepared/sending/accepted/verified/
 * rejected/unknown. Never automatically retry a dispatched/unknown write. Compare platform
 * sender, chat, content and reply relation before verified. Known agent IDs identify echo;
 * other self messages remain self_unattributed, not proof of manual speech.
 * Failure.platformMessageId is a privately retained ID from a trusted successful CLI
 * envelope whose remaining message fields failed validation; it is not verified evidence
 * and must not appear in public logs. Reconcile that exact ID before changing status.
 * Discovery retains actual chatMode and optional p2p target metadata privately. Phase-one
 * history/send selection requires an ordinary group and a p2p user target with a stable
 * open_id; a request filter or caller-supplied label cannot prove the returned chat mode.
 * Only platform msgType='system' may have sender.id=null; never invent a sender ID.
 * System events retain message identity/time and use source='system', remain in the
 * durable dedup/cursor stream, and are never eligibleForReply or manual-user speech.
 */

export function bindingKey(binding) {
  const fields = ['platform', 'tenantId', 'appId', 'userOpenId', 'configInstance'];
  if (!binding || binding.platform !== 'feishu' || fields.some(k => typeof binding[k] !== 'string' || !binding[k].trim())) {
    throw new TypeError('Complete stable Feishu account binding required');
  }
  return createHash('sha256').update(JSON.stringify(fields.map(k => binding[k]))).digest('hex');
}
