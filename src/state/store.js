import { DatabaseSync } from 'node:sqlite';
import { mkdirSync, chmodSync, openSync, closeSync, writeFileSync, readFileSync, unlinkSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { randomUUID, createHash } from 'node:crypto';
import { bindingKey } from '../contracts.js';

const clone = value => JSON.parse(JSON.stringify(value));
const bodyDigest = text => createHash('sha256').update(text).digest('hex');
const integer = value => Number.isSafeInteger(value) && value >= 0;
const required = (value, label) => {
  if (typeof value !== 'string' || !value.trim()) throw new TypeError(`${label} required`);
  return value;
};

export function validateMessage(message, chatId) {
  required(message?.messageId, 'messageId');
  if (message.chatId !== chatId) throw new TypeError('Message does not belong to selected chat');
  if (!(message.msgType === 'system' && message.sender?.id === null)) required(message.sender?.id, 'sender.id');
  required(message.sender?.type, 'sender.type');
  required(message.msgType, 'msgType');
  if (!integer(message.createTimeMs)) throw new TypeError('createTimeMs must be integer Unix milliseconds');
  if (message.text !== undefined && typeof message.text !== 'string') throw new TypeError('Message text must be a string');
  return message;
}

/** Private local SQLite state. One live owner per database, including during network calls. */
export class StateStore {
  constructor({ dbPath, binding, now = Date.now }) {
    this.binding = Object.freeze(clone(binding));
    this.accountKey = bindingKey(binding);
    this.now = now;
    this.dbPath = dbPath === ':memory:' ? dbPath : resolve(required(dbPath, 'dbPath'));
    this.lockToken = randomUUID();
    if (this.dbPath !== ':memory:') {
      mkdirSync(dirname(this.dbPath), { recursive: true, mode: 0o700 });
      this.lockPath = `${this.dbPath}.lock`;
      this.#lock();
    }
    try {
      this.db = new DatabaseSync(this.dbPath);
      const version = this.db.prepare('PRAGMA user_version').get().user_version;
      if (version > 1) throw new Error('Newer messages database schema is unsupported');
      if (this.dbPath !== ':memory:') chmodSync(this.dbPath, 0o600);
      this.db.exec('PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA busy_timeout=5000;');
      this.transaction(() => {
      this.db.exec(`
        CREATE TABLE IF NOT EXISTS bindings (account_key TEXT PRIMARY KEY, binding_json TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS chats (
          account_key TEXT NOT NULL, chat_id TEXT NOT NULL, chat_type TEXT NOT NULL,
          history_start_sec INTEGER NOT NULL, checkpoint_sec INTEGER, baseline_done INTEGER NOT NULL DEFAULT 0,
          PRIMARY KEY(account_key, chat_id));
        CREATE TABLE IF NOT EXISTS messages (
          account_key TEXT NOT NULL, message_id TEXT NOT NULL, chat_id TEXT NOT NULL,
          message_json TEXT NOT NULL, first_seen_ms INTEGER NOT NULL,
          baseline INTEGER NOT NULL, eligible_for_reply INTEGER NOT NULL,
          PRIMARY KEY(account_key, message_id));
        CREATE INDEX IF NOT EXISTS messages_chat ON messages(account_key,chat_id);
        CREATE TABLE IF NOT EXISTS operations (
          account_key TEXT NOT NULL, operation_id TEXT NOT NULL, approval_id TEXT NOT NULL,
          operation_json TEXT NOT NULL, uuid TEXT NOT NULL, status TEXT NOT NULL,
          platform_message_id TEXT, last_result_json TEXT, created_at_ms INTEGER NOT NULL, updated_at_ms INTEGER NOT NULL,
          PRIMARY KEY(account_key, operation_id), UNIQUE(account_key, approval_id), UNIQUE(account_key, uuid));
        CREATE INDEX IF NOT EXISTS operations_platform_id ON operations(account_key,platform_message_id);
        CREATE TABLE IF NOT EXISTS sync_runs (
          id INTEGER PRIMARY KEY AUTOINCREMENT, account_key TEXT NOT NULL, chat_id TEXT NOT NULL,
          summary_json TEXT NOT NULL);`);
      this.db.prepare('INSERT OR IGNORE INTO bindings VALUES (?,?)').run(this.accountKey, JSON.stringify(this.binding));
      // Lock ownership guarantees that these were interrupted by a previous process.
      this.db.prepare("UPDATE operations SET status='unknown',updated_at_ms=? WHERE account_key=? AND status='sending'")
        .run(this.now(), this.accountKey);
      // Historical 0.3.0 message databases have user_version=0. Their tables,
      // operation UUIDs and cursors stay in place; only the protocol is versioned.
      this.db.exec('PRAGMA user_version=1;');
      });
    } catch (error) {
      this.db?.close();
      this.#unlock();
      throw error;
    }
  }

  #lock() {
    for (let attempt = 0; attempt < 2; attempt++) {
      try {
        const fd = openSync(this.lockPath, 'wx', 0o600);
        try { writeFileSync(fd, JSON.stringify({ pid: process.pid, token: this.lockToken })); } finally { closeSync(fd); }
        return;
      } catch (error) {
        if (error.code !== 'EEXIST') throw error;
        const owner = JSON.parse(readFileSync(this.lockPath, 'utf8'));
        if (!integer(owner.pid) || owner.pid === 0) throw new Error('State database lock has invalid ownership');
        try { process.kill(owner.pid, 0); } catch (probe) {
          if (probe.code === 'ESRCH') {
            unlinkSync(this.lockPath);
            continue;
          }
          throw new Error('Cannot confirm database lock ownership');
        }
        throw new Error('State database is already open in another session');
      }
    }
    throw new Error('Could not acquire state database lock');
  }

  #unlock() {
    if (!this.lockPath) return;
    try {
      const lock = JSON.parse(readFileSync(this.lockPath, 'utf8'));
      if (lock.token === this.lockToken) unlinkSync(this.lockPath);
    } catch (error) { if (error.code !== 'ENOENT') throw error; }
  }

  transaction(callback) {
    this.db.exec('BEGIN IMMEDIATE');
    try { const result = callback(); this.db.exec('COMMIT'); return result; }
    catch (error) { this.db.exec('ROLLBACK'); throw error; }
  }

  selectChat(chat, { historyStartSec }) {
    required(chat?.chatId, 'chatId');
    if (!['p2p', 'group'].includes(chat.chatType) || !integer(historyStartSec)) throw new TypeError('Chat type and bounded history start required');
    const existing = this.getChat(chat.chatId);
    if (existing && (existing.chatType !== chat.chatType || existing.historyStartSec !== historyStartSec)) {
      throw new Error('Selected chat baseline is immutable; use a separate state instance for a different history boundary');
    }
    this.db.prepare('INSERT OR IGNORE INTO chats(account_key,chat_id,chat_type,history_start_sec) VALUES (?,?,?,?)')
      .run(this.accountKey, chat.chatId, chat.chatType, historyStartSec);
    return this.getChat(chat.chatId);
  }

  getChat(chatId) {
    const row = this.db.prepare('SELECT * FROM chats WHERE account_key=? AND chat_id=?').get(this.accountKey, chatId);
    return row ? { chatId: row.chat_id, chatType: row.chat_type, historyStartSec: row.history_start_sec,
      checkpointSec: row.checkpoint_sec, baselineDone: Boolean(row.baseline_done) } : null;
  }

  listChats() {
    return this.db.prepare('SELECT chat_id FROM chats WHERE account_key=? ORDER BY chat_id').all(this.accountKey).map(row => this.getChat(row.chat_id));
  }

  commitWindow({ chatId, messages, endTimeSec, baseline, summary }) {
    const chat = this.getChat(chatId);
    if (!chat || !integer(endTimeSec) || endTimeSec < (chat.checkpointSec ?? chat.historyStartSec)) throw new TypeError('Invalid or regressing selected-chat window');
    if (baseline !== !chat.baselineDone) throw new Error('Baseline state changed during sync');
    messages.forEach(message => validateMessage(message, chatId));
    return this.transaction(() => {
      const inserted = [];
      const statement = this.db.prepare('INSERT OR IGNORE INTO messages VALUES (?,?,?,?,?,?,?)');
      for (const message of messages) {
        const existing = this.db.prepare('SELECT chat_id FROM messages WHERE account_key=? AND message_id=?').get(this.accountKey, message.messageId);
        if (existing && existing.chat_id !== chatId) throw new Error('Message ID already belongs to another chat');
        const eligibleForReply = !baseline && message.msgType !== 'system';
        const result = statement.run(this.accountKey, message.messageId, chatId, JSON.stringify(message), this.now(), baseline ? 1 : 0, eligibleForReply ? 1 : 0);
        if (result.changes) inserted.push(message.messageId);
      }
      this.db.prepare('UPDATE chats SET checkpoint_sec=?,baseline_done=1 WHERE account_key=? AND chat_id=?').run(endTimeSec, this.accountKey, chatId);
      this.db.prepare('INSERT INTO sync_runs(account_key,chat_id,summary_json) VALUES (?,?,?)').run(this.accountKey, chatId, JSON.stringify(summary));
      return inserted;
    });
  }

  classifyMessage(message) {
    if (message.msgType === 'system') return 'system';
    const known = this.db.prepare("SELECT operation_json FROM operations WHERE account_key=? AND platform_message_id=? AND status IN ('accepted','verified')").get(this.accountKey, message.messageId);
    const expected = known ? JSON.parse(known.operation_json) : null;
    if (expected && message.sender.id === this.binding.userOpenId && message.sender.type === 'user' &&
      message.chatId === expected.chatId && message.msgType === 'text' &&
      (expected.bodyDeleted ? expected.contentSha256 === (message.bodyDeleted ? message.contentSha256 : typeof message.text === 'string' ? bodyDigest(message.text) : null) : message.text === expected.text) &&
      (message.parentId || null) === expected.parentMessageId) return 'agent_echo';
    return message.sender.id === this.binding.userOpenId && message.sender.type === 'user' ? 'self_unattributed' : 'peer';
  }

  listMessages(chatId, messageIds) {
    const filter = messageIds ? ' AND message_id IN (SELECT value FROM json_each(?))' : '';
    const args = messageIds ? [this.accountKey, chatId, JSON.stringify(messageIds)] : [this.accountKey, chatId];
    return this.db.prepare('SELECT * FROM messages WHERE account_key=? AND chat_id=?' + filter + ' ORDER BY first_seen_ms,message_id').all(...args).map(row => {
      const message = JSON.parse(row.message_json);
      const source = this.classifyMessage(message);
      // Source attribution may change after a late send receipt is reconciled.
      // Keep the stored baseline flag, but never project a self/agent/system event
      // as a reply candidate solely because it was first seen during an increment.
      return { ...message, baseline: Boolean(row.baseline), eligibleForReply: !message.bodyDeleted && Boolean(row.eligible_for_reply) && source === 'peer', firstSeenMs: row.first_seen_ms, source };
    });
  }

  listSyncRuns(chatId) {
    return this.db.prepare('SELECT summary_json FROM sync_runs WHERE account_key=? AND chat_id=? ORDER BY id').all(this.accountKey, chatId).map(row => JSON.parse(row.summary_json));
  }

  getOperation(operationId) {
    const row = this.db.prepare('SELECT * FROM operations WHERE account_key=? AND operation_id=?').get(this.accountKey, operationId);
    return row ? { ...JSON.parse(row.operation_json), uuid: row.uuid, status: row.status, platformMessageId: row.platform_message_id,
      lastResult: row.last_result_json ? JSON.parse(row.last_result_json) : null, createdAtMs: row.created_at_ms, updatedAtMs: row.updated_at_ms } : null;
  }

  listOperations() {
    return this.db.prepare('SELECT operation_id FROM operations WHERE account_key=? ORDER BY created_at_ms,operation_id').all(this.accountKey).map(row => this.getOperation(row.operation_id));
  }

  prepareOperation(operation) {
    const existing = this.getOperation(operation.operationId);
    if (existing) {
      const fields = ['operationId', 'chatId', 'text', 'parentMessageId', 'authorization'];
      if (JSON.stringify(fields.map(k => existing[k])) !== JSON.stringify(fields.map(k => operation[k]))) throw new Error('Logical operation is immutable');
      return existing;
    }
    const timestamp = this.now();
    this.db.prepare('INSERT INTO operations VALUES (?,?,?,?,?,?,?,?,?,?)').run(
      this.accountKey, operation.operationId, operation.authorization.approvalId, JSON.stringify(operation), randomUUID(), 'prepared', null, null, timestamp, timestamp);
    return this.getOperation(operation.operationId);
  }

  beginSend(operationId) {
    return this.db.prepare("UPDATE operations SET status='sending',updated_at_ms=? WHERE account_key=? AND operation_id=? AND status='prepared'")
      .run(this.now(), this.accountKey, operationId).changes === 1;
  }

  finishSend(operationId, { status, platformMessageId = null, result = null }) {
    if (!['accepted', 'verified', 'rejected', 'unknown'].includes(status)) throw new TypeError('Invalid send state');
    this.db.prepare('UPDATE operations SET status=?,platform_message_id=COALESCE(?,platform_message_id),last_result_json=?,updated_at_ms=? WHERE account_key=? AND operation_id=?')
      .run(status, platformMessageId, result === null ? null : JSON.stringify(result), this.now(), this.accountKey, operationId);
    return this.getOperation(operationId);
  }

  close() {
    this.db?.close();
    this.db = null;
    this.#unlock();
  }
}
