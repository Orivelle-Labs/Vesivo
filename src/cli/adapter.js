import { spawn } from 'node:child_process';
import { isAbsolute,dirname,join,resolve } from 'node:path';

const KINDS = {
  validation: 'validation', authentication: 'auth', authorization: 'permission',
  config: 'auth', network: 'network', api: 'business', policy: 'permission',
  internal: 'process', confirmation: 'permission',
};
const SAFE_MESSAGES = {
  validation: 'CLI rejected the operation parameters', auth: 'User authorization or configuration is unavailable',
  permission: 'The user identity lacks permission or a platform policy denied access',
  network: 'CLI network request failed', business: 'Platform rejected the request',
  rate_limit: 'Platform rate limit reached', process: 'CLI process failed',
  protocol: 'CLI returned an unexpected output contract', unknown: 'Write result needs reconciliation',
  unsupported: 'Vesivo independent runtime protection is unavailable',
};
const ok = (data, meta) => ({ ok: true, kind: 'success', identity: 'user', data, ...(meta ? { meta } : {}) });
const fail = (kind, extra = {}) => ({ ok: false, kind, message: SAFE_MESSAGES[kind], ...extra });
const positiveInt = (x, max = Number.MAX_SAFE_INTEGER) => Number.isSafeInteger(x) && x >= 0 && x <= max;
const id = (x, prefix) => typeof x === 'string' && new RegExp(`^${prefix}[A-Za-z0-9_-]+$`).test(x);
const ownObject = x => !!x && typeof x === 'object' && !Array.isArray(x);

export const EXTERNAL_PROFILE = 'vesivo-owned-v1';
const EXTERNAL_MARKER = 'owned-seatbelt-v1';
export function externalRuntimePaths(dataDir, runtime) {
  if (!isAbsolute(dataDir ?? '') || !['node','feishu'].includes(runtime)) throw new TypeError('Owned runtime root required');
  const root=join(resolve(dataDir),'external','v1',runtime);
  return Object.fromEntries([['root',root],...['home','cwd','tmp','config','cache','data','state','logs'].map(name=>[name,join(root,name)])]);
}
export function externalRuntimeState(dataDir, source = process.env) {
  const node=externalRuntimePaths(dataDir,'node');
  const matches=source.VESIVO_EXTERNAL_PROFILE===EXTERNAL_MARKER&&source.VESIVO_DATA_DIR===resolve(dataDir)&&source.HOME===node.home&&source.OPENSSL_CONF===join(node.config,'openssl.cnf')&&source.OPENSSL_CONF_INCLUDE===node.config&&source.OPENSSL_MODULES===join(node.config,'openssl-modules')&&source.OPENSSL_ENGINES===join(node.config,'openssl-engines')&&['TMPDIR','TMP','TEMP'].every(key=>source[key]===node.tmp)&&[['XDG_CONFIG_HOME','config'],['XDG_CACHE_HOME','cache'],['XDG_DATA_HOME','data'],['XDG_STATE_HOME','state']].every(([key,name])=>source[key]===node[name]);
  return {profile:EXTERNAL_PROFILE,state:matches?'ready':'blocked'};
}
const isolationError=()=>Object.assign(new Error('Vesivo independent external runtime is unavailable'),{kind:'unsupported'});
// The native parent applies the inherited OS sandbox before supplying this
// marker. It is an internal capability, never a renderer-selected environment.
export function cliEnvironment(configDir, source = process.env) {
  if (!isAbsolute(configDir ?? '')) throw isolationError();
  const dataDir=dirname(dirname(dirname(dirname(configDir)))),paths=externalRuntimePaths(dataDir,'feishu');
  if(configDir!==paths.config||externalRuntimeState(dataDir,source).state!=='ready')throw isolationError();
  return {HOME:paths.home,PATH:'/usr/bin:/bin',TMPDIR:paths.tmp,TMP:paths.tmp,TEMP:paths.tmp,XDG_CONFIG_HOME:paths.config,XDG_CACHE_HOME:paths.cache,XDG_DATA_HOME:paths.data,XDG_STATE_HOME:paths.state,LANG:'en_US.UTF-8',LC_ALL:'en_US.UTF-8',LARKSUITE_CLI_CONFIG_DIR:paths.config,LARKSUITE_CLI_LOG_DIR:paths.logs,LARKSUITE_CLI_NO_UPDATE_NOTIFIER:'1',LARKSUITE_CLI_NO_SKILLS_NOTIFIER:'1',NO_COLOR:'1',VESIVO_EXTERNAL_PROFILE:EXTERNAL_MARKER,VESIVO_DATA_DIR:resolve(dataDir)};
}

/** Bounded argv-only process execution. Input never goes through a shell or @file expansion. */
export function runProcess({ binaryPath, args, env, cwd, input, timeoutMs, maxOutputBytes, signal }) {
  return new Promise(resolve => {
    let child, stdout = '', stderr = '', bytes = 0, timedOut = false, outputLimit = false, spawnError, killTimer;
    let settled = false;
    const finish = (exitCode, processSignal) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer); clearTimeout(killTimer);
      signal?.removeEventListener('abort', abort);
      resolve({ stdout, stderr, exitCode, signal: processSignal, timedOut, outputLimit, spawnError, aborted: !!signal?.aborted });
    };
    const stop = () => {
      child?.kill('SIGTERM');
      killTimer ??= setTimeout(() => child?.kill('SIGKILL'), 250);
    };
    const abort = () => stop();
    const timer = setTimeout(() => { timedOut = true; stop(); }, timeoutMs);
    if (signal?.aborted) { finish(null, 'ABORT'); return; }
    signal?.addEventListener('abort', abort, { once: true });
    try {
      child = spawn(binaryPath, args, { shell: false, env, cwd, stdio: ['pipe', 'pipe', 'pipe'] });
      for (const [stream, name] of [[child.stdout, 'stdout'], [child.stderr, 'stderr']]) {
        stream.setEncoding('utf8');
        stream.on('data', chunk => {
          bytes += Buffer.byteLength(chunk);
          if (bytes > maxOutputBytes) { outputLimit = true; stop(); return; }
          if (name === 'stdout') stdout += chunk; else stderr += chunk;
        });
      }
      child.on('error', e => { spawnError = { code: e.code }; });
      child.on('close', finish);
      child.stdin.on('error', () => {}); // EPIPE is classified by close/output; no plaintext logging.
      child.stdin.end(input ?? '');
    } catch (e) { spawnError = { code: e.code }; finish(null, null); }
  });
}

export function parseEnvelope(processResult, { write = false, dryRun = false } = {}) {
  const p = processResult;
  if (p.spawnError) return fail('process', { resultUnknown: false });
  if (p.timedOut || p.outputLimit || p.signal || p.aborted) return fail(write && !dryRun ? 'unknown' : 'process', { resultUnknown: write && !dryRun });
  let out, err;
  try { out = JSON.parse(p.stdout); } catch { /* Commands must emit exactly one JSON value. */ }
  try { err = JSON.parse(p.stderr); } catch { /* Human diagnostics are never propagated. */ }
  const envelope = err?.ok === false ? err : out;
  if (envelope?.ok === false && ownObject(envelope.error)) {
    const e = envelope.error;
    const kind = e.subtype === 'rate_limit' ? 'rate_limit' : KINDS[e.type] ?? 'protocol';
    // An upstream server failure/timeout can occur after the write committed.
    // Preserve the API classification for diagnostics; do not infer a rejection.
    const ambiguousApi = e.type === 'api' && ['server_error', 'timeout'].includes(e.subtype);
    const uncertain = write && !dryRun && (['network', 'process', 'protocol'].includes(kind) || e.type === 'policy' || ambiguousApi);
    const extra = { resultUnknown: uncertain };
    if (typeof e.code === 'number' || (typeof e.code === 'string' && /^[0-9]+$/.test(e.code))) extra.code = e.code;
    if (typeof e.subtype === 'string' && /^[a-z_]+$/.test(e.subtype)) extra.subtype = e.subtype;
    if (positiveInt(e.retry_after_seconds, 86400)) extra.retryAfterMs = e.retry_after_seconds * 1000;
    if (Array.isArray(e.missing_scopes)) extra.missingScopes = e.missing_scopes.filter(x => typeof x === 'string' && /^[a-z0-9_:.-]+$/.test(x));
    return fail(kind, extra);
  }
  if (p.exitCode !== 0 || !ownObject(out) || out.ok !== true || out.identity !== 'user' || !ownObject(out.data)) {
    return fail('protocol', { resultUnknown: write && !dryRun });
  }
  if (dryRun && out.dry_run !== true) return fail('protocol', { resultUnknown: false });
  // Never expose arbitrary meta, alerts, stderr, hints, raw credentials or API payloads here.
  return ok(out.data, dryRun ? { dryRun: true } : undefined);
}

export function normalizeMessage(raw, fallbackChatId) {
  if (!ownObject(raw) || !id(raw.message_id, 'om_') || !id(raw.chat_id ?? fallbackChatId, 'oc_')) throw new TypeError('Invalid message identity');
  if ((typeof raw.create_time !== 'string' && typeof raw.create_time !== 'number') || !/^\d+$/.test(String(raw.create_time))) throw new TypeError('Invalid message timestamp');
  const createTimeMs = Number(raw.create_time);
  if (!positiveInt(createTimeMs) || typeof raw.msg_type !== 'string') throw new TypeError('Invalid message fields');
  const isSystem = raw.msg_type === 'system';
  const sender = isSystem && raw.sender == null ? {} : raw.sender;
  if (!ownObject(sender)) throw new TypeError('Invalid message sender');
  if ((sender.id !== undefined && typeof sender.id !== 'string') || (sender.sender_type !== undefined && typeof sender.sender_type !== 'string')) throw new TypeError('Invalid sender field types');
  const senderId = sender.id?.trim() ? sender.id : null;
  const senderType = sender.sender_type?.trim() ? sender.sender_type : 'system';
  if (!isSystem && (senderId === null || !sender.sender_type?.trim())) throw new TypeError('Non-system message requires a sender');
  const message = { messageId: raw.message_id, chatId: raw.chat_id ?? fallbackChatId, sender: { id: senderId, type: senderType }, createTimeMs, msgType: raw.msg_type };
  if (typeof sender.id_type === 'string' && sender.id_type) message.sender.idType = sender.id_type;
  // Names, quoted text and @all cannot establish a personal mention.
  if (Array.isArray(raw.mentions)) {
    const ids = raw.mentions.filter(m => m?.id_type === 'open_id' && id(m.id, 'ou_')).map(m => m.id);
    if (ids.length) message.mentionOpenIds = [...new Set(ids)];
  }
  if (raw.update_time !== undefined && positiveInt(Number(raw.update_time))) message.updateTimeMs = Number(raw.update_time);
  if (typeof raw.deleted === 'boolean') message.deleted = raw.deleted;
  for (const [from, to] of [['parent_id', 'parentId'], ['root_id', 'rootId'], ['thread_id', 'threadId']]) if (typeof raw[from] === 'string' && raw[from]) message[to] = raw[from];
  if (raw.msg_type === 'text' && typeof raw.body?.content === 'string') {
    const body = JSON.parse(raw.body.content);
    if (typeof body.text !== 'string') throw new TypeError('Invalid text body');
    message.text = body.text;
  }
  return message;
}

export class FeishuCli {
  constructor({ binaryPath, configDir, configInstance, timeoutMs = 20000, maxOutputBytes = 8 * 1024 * 1024, runner = runProcess, environment = process.env }) {
    if (!isAbsolute(binaryPath ?? '') || !isAbsolute(configDir ?? '') || typeof configInstance !== 'string' || !configInstance.trim() || !positiveInt(timeoutMs, 120000) || timeoutMs < 1 || !positiveInt(maxOutputBytes) || maxOutputBytes < 1) throw new TypeError('Absolute binary/config paths and a configuration instance are required');
    Object.assign(this, { binaryPath, configDir, configInstance, timeoutMs, maxOutputBytes, runner, environment });
  }

  async #invoke(args, input, options = {}) {
    let env;try{env=cliEnvironment(this.configDir,this.environment);}catch{return fail('unsupported',{resultUnknown:false});}
    try {
      const result = await this.runner({ binaryPath: this.binaryPath, args, env, cwd: join(dirname(this.configDir),'cwd'), input, timeoutMs: this.timeoutMs, maxOutputBytes: this.maxOutputBytes, signal: options.signal });
      return options.status ? this.#parseStatus(result) : parseEnvelope(result, options);
    } catch {
      return fail(options.write && !options.dryRun ? 'unknown' : 'process', { resultUnknown: !!options.write && !options.dryRun });
    }
  }

  // No caller supplied method, HTTP path, command name or arbitrary CLI flags are accepted.
  #api(method, path, { params, body, dryRun = false, write = false, signal } = {}) {
    const args = ['api', method, path, '--as', 'user', '--format', 'json'];
    if (params) args.push('--params', JSON.stringify(params));
    if (body) args.push('--data', '-');
    if (dryRun) args.push('--dry-run');
    return this.#invoke(args, body ? JSON.stringify(body) : undefined, { dryRun, write, signal });
  }

  #parseStatus(p) {
    if (p.exitCode !== 0 || p.spawnError || p.timedOut || p.signal || p.outputLimit || p.aborted) return parseEnvelope(p);
    let raw;
    try { raw = JSON.parse(p.stdout); } catch { return fail('protocol'); }
    // auth status --json is an explicit exception: bare camelCase object, not ok/data.
    const u = raw.identities?.user;
    if (!ownObject(u) || typeof raw.appId !== 'string' || !['feishu', 'lark'].includes(raw.brand)) return fail('protocol');
    if (!u.available) {
      if (u.error) return parseEnvelope({ ...p, exitCode: 3, stderr: JSON.stringify({ ok: false, error: u.error }) });
      return fail('auth', { status: typeof u.status === 'string' ? u.status : 'missing' });
    }
    if (!id(u.openId, 'ou_') || raw.brand !== 'feishu') return fail('auth');
    return ok({ appId: raw.appId, brand: raw.brand, userOpenId: u.openId, status: u.status, scopes: typeof u.scope === 'string' ? u.scope.split(/\s+/).filter(Boolean) : [], expiresAt: u.expiresAt ?? null, refreshExpiresAt: u.refreshExpiresAt ?? null, refreshTokenPresent: typeof u.refreshExpiresAt === 'string' && !!u.refreshExpiresAt, tokenType: raw.tokenType ?? null, configInstance: this.configInstance,
      ...Object.fromEntries(['dpopKeyStatus','dpopKeyProvider','dpopKeySecurityLevel'].filter(k=>typeof raw[k]==='string'&&/^[A-Za-z0-9_.-]{1,64}$/.test(raw[k])).map(k=>[k,raw[k]])) });
  }

  authStatus({ signal } = {}) { return this.#invoke(['auth', 'status', '--json'], undefined, { status: true, signal }); }

  async identify({ signal } = {}) {
    let status = await this.authStatus({ signal });
    if (!status.ok) return status;
    const info = await this.#api('GET', '/open-apis/authen/v1/user_info', { signal });
    if (!info.ok) return info;
    if (info.data.open_id !== status.data.userOpenId || typeof info.data.tenant_key !== 'string' || !info.data.tenant_key) return fail('protocol');
    // The pinned CLI renews a refreshable token on the user_info call. Bind
    // the resulting scopes, key and deadlines to the same app and user.
    if (status.data.status === 'needs_refresh') {
      const renewed = await this.authStatus({ signal });
      if (!renewed.ok) return renewed;
      if (renewed.data.appId !== status.data.appId || renewed.data.userOpenId !== status.data.userOpenId) return fail('protocol');
      if (renewed.data.status !== 'ready') return fail('auth');
      status = renewed;
    }
    return ok({ userOpenId: info.data.open_id, tenantId: info.data.tenant_key, appId: status.data.appId, configInstance: this.configInstance, brand: 'feishu', refreshTokenPresent: status.data.refreshTokenPresent, refreshExpiresAt: status.data.refreshExpiresAt, scopes: status.data.scopes,
      ...(typeof info.data.name === 'string' ? { displayName: info.data.name.slice(0, 100) } : {}),
      accessExpiresAt: status.data.expiresAt, tokenType: status.data.tokenType,
      ...Object.fromEntries(['dpopKeyStatus','dpopKeyProvider','dpopKeySecurityLevel'].filter(k=>typeof status.data[k]==='string').map(k=>[k,status.data[k]])) });
  }

  async listChats({ chatType, pageSize = 50, pageToken, recent = false, signal } = {}) {
    const mixed = chatType === 'all' && recent === true;
    if ((!mixed && !['p2p', 'group'].includes(chatType)) || !positiveInt(pageSize, 100) || pageSize < 1 || (pageToken !== undefined && typeof pageToken !== 'string')) return fail('validation');
    const params = { types: mixed ? 'p2p,group' : chatType, page_size: pageSize, sort_type: recent ? 'ByActiveTimeDesc' : 'ByCreateTimeAsc', user_id_type: 'open_id' };
    if (pageToken) params.page_token = pageToken;
    const result = await this.#api('GET', '/open-apis/im/v1/chats', { params, signal });
    return this.#page(result, 'items', raw => {
      const chatMode = raw.chat_mode;
      if (!id(raw.chat_id, 'oc_') || !['p2p', 'group', 'topic'].includes(chatMode) || (!mixed && (chatMode === 'p2p') !== (chatType === 'p2p'))) throw new TypeError('Invalid chat mode');
      const chat = { chatId: raw.chat_id, chatType: chatMode === 'p2p' ? 'p2p' : 'group', chatMode, ...(typeof raw.name === 'string' ? { name: raw.name } : {}) };
      // The pinned CLI reference describes these peer fields as optional strings;
      // it does not define a closed peer-type enum. Preserve what was returned,
      // never infer a human user from the requested p2p type or a display name.
      for (const [from, to] of [['p2p_target_type', 'p2pTargetType'], ['p2p_target_id', 'p2pTargetId']]) {
        if (raw[from] === undefined || raw[from] === null || raw[from] === '') continue;
        if (typeof raw[from] !== 'string') throw new TypeError('Invalid p2p peer metadata');
        chat[to] = raw[from];
      }
      return chat;
    });
  }

  // Feishu returns notification preferences separately from the chat directory.
  // This user-only POST reads metadata. Unknown entries must not unmute a chat.
  async groupMuteStatus({ chatIds, signal } = {}) {
    if (!Array.isArray(chatIds) || chatIds.length > 100 || !chatIds.every(value => id(value, 'oc_'))) return fail('validation');
    const requested = new Set(chatIds);
    if (!requested.size) return ok(new Map());
    const result = await this.#api('POST', '/open-apis/im/v1/chat_user_setting/batch_get_mute_status',
      { body: { chat_ids: [...requested] }, signal });
    if (!result.ok) return result;
    const { items, invalid_id_list: invalid = [] } = result.data;
    if (!Array.isArray(items) || !Array.isArray(invalid)) return fail('protocol');
    const muted = new Map();
    for (const item of items) {
      if (!requested.has(item?.chat_id)) continue;
      if (typeof item.is_muted !== 'boolean' || muted.has(item.chat_id)) return fail('protocol');
      muted.set(item.chat_id, item.is_muted);
    }
    for (const item of invalid) muted.delete(item?.id);
    return ok(muted);
  }

  async listMessages({ chatId, startTimeSec, endTimeSec, pageSize = 50, pageToken, signal } = {}) {
    if (!id(chatId, 'oc_') || !positiveInt(startTimeSec) || !positiveInt(endTimeSec) || endTimeSec <= startTimeSec || !positiveInt(pageSize, 50) || pageSize < 1 || (pageToken !== undefined && typeof pageToken !== 'string')) return fail('validation');
    const params = { container_id_type: 'chat', container_id: chatId, start_time: String(startTimeSec), end_time: String(endTimeSec), sort_type: 'ByCreateTimeAsc', page_size: pageSize };
    if (pageToken) params.page_token = pageToken;
    const result = await this.#api('GET', '/open-apis/im/v1/messages', { params, signal });
    return this.#page(result, 'items', raw => {
      const message = normalizeMessage(raw, chatId);
      if (message.chatId !== chatId) throw new TypeError('Message belongs to another chat');
      return message;
    });
  }

  #page(result, field, convert) {
    if (!result.ok) return result;
    try {
      const d = result.data;
      if (!Array.isArray(d[field]) || typeof d.has_more !== 'boolean' || (d.has_more && (typeof d.page_token !== 'string' || !d.page_token))) return fail('protocol');
      return ok({ items: d[field].map(convert), hasMore: d.has_more, nextPageToken: d.has_more ? d.page_token : null });
    } catch { return fail('protocol'); }
  }

  async getMessage({ messageId, signal } = {}) {
    if (!id(messageId, 'om_')) return fail('validation');
    const result = await this.#api('GET', `/open-apis/im/v1/messages/${messageId}`, { params: { user_id_type: 'open_id' }, signal });
    if (!result.ok) return result;
    try {
      const raw = result.data.items?.find(x => x.message_id === messageId);
      return ok({ message: normalizeMessage(raw) });
    } catch { return fail('protocol'); }
  }

  async sendText({ chatId, text, uuid, dryRun = false, signal } = {}) {
    if (!id(chatId, 'oc_') || !this.#validText(text, uuid) || typeof dryRun !== 'boolean') return fail('validation');
    return this.#write('POST', '/open-apis/im/v1/messages', { params: { receive_id_type: 'chat_id' }, body: { receive_id: chatId, msg_type: 'text', content: JSON.stringify({ text }), uuid }, dryRun, signal });
  }

  async replyText({ messageId, text, uuid, dryRun = false, replyInThread = false, signal } = {}) {
    if (!id(messageId, 'om_') || !this.#validText(text, uuid) || replyInThread !== false || typeof dryRun !== 'boolean') return fail('validation');
    return this.#write('POST', `/open-apis/im/v1/messages/${messageId}/reply`, { body: { msg_type: 'text', content: JSON.stringify({ text }), uuid, reply_in_thread: false }, dryRun, signal });
  }

  #validText(text, uuid) {
    return typeof text === 'string' && text.length > 0 && Buffer.byteLength(text) <= 10000 && typeof uuid === 'string' && /^[A-Za-z0-9_-]{1,50}$/.test(uuid);
  }

  async #write(method, path, options) {
    const result = await this.#api(method, path, { ...options, write: true });
    if (!result.ok) return result;
    if (options.dryRun) return ok({ preview: result.data }, { dryRun: true });
    try { return ok({ message: normalizeMessage(result.data) }); }
    catch {
      // The success envelope may already contain a real receipt ID even when
      // other message fields changed. Preserve only the validated ID for a
      // later strict getMessage reconciliation; never infer it from an error.
      const receipt = id(result.data.message_id, 'om_') ? { platformMessageId: result.data.message_id } : {};
      return fail('protocol', { resultUnknown: true, ...receipt });
    }
  }
}
