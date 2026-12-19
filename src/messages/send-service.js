import { createHash } from 'node:crypto';
const failure = (kind, message, extra = {}) => ({ ok: false, kind, message, ...extra });
const bodyDigest = text => createHash('sha256').update(text).digest('hex');
const present = value => typeof value === 'string' && value.trim().length > 0;
const platformMessageId = value => typeof value === 'string' && /^om_[A-Za-z0-9_-]+$/.test(value) ? value : null;

/** Exact, single-use authorizations only. There is deliberately no automatic write retry. */
export class SendService {
  constructor({ adapter, store, now = Date.now, validateDelegation }) { Object.assign(this, { adapter, store, now, validateDelegation }); }

  #authorization(operation) {
    if (operation.bodyDeleted || typeof operation.text !== 'string') throw new TypeError('Deleted message bodies cannot authorize a write');
    const auth = operation.authorization;
    const exact = auth?.approvedBy === 'user' && auth?.source === 'user_config';
    const automatic = auth?.delegationType === 'automatic_reply' && present(auth.replyRuleId) &&
      present(operation.parentMessageId) && present(auth.expiresAt);
    const delegated = auth?.approvedBy === 'policy' && auth?.source === 'policy_delegation' &&
      (auth.delegationType === 'owner_exception' || automatic) && present(auth.policyId) && Number.isSafeInteger(auth.policyVersion) &&
      /^[a-f0-9]{64}$/.test(auth.parametersSha256 ?? '') && typeof this.validateDelegation === 'function';
    if (!auth || !present(auth.approvalId) || (!exact && !delegated) || auth.identity !== 'user' ||
      auth.accountKey !== this.store.accountKey || auth.chatId !== operation.chatId || auth.text !== operation.text ||
      (auth.parentMessageId ?? null) !== operation.parentMessageId || auth.maxUses !== 1 || !Number.isFinite(Date.parse(auth.approvedAt)) ||
      Date.parse(auth.approvedAt) > this.now() || (auth.expiresAt !== undefined && (!Number.isFinite(Date.parse(auth.expiresAt)) || Date.parse(auth.expiresAt) <= this.now()))) {
      throw new TypeError('Exact, current, single-use user authorization required');
    }
    if (delegated && this.validateDelegation(operation) !== true) throw new TypeError('Current delegated policy verification required');
  }

  prepare({ operationId, chatId, text, parentMessageId = null, authorization }) {
    if (!present(operationId) || !present(chatId) || typeof text !== 'string' || !text.length || (parentMessageId !== null && !present(parentMessageId))) {
      throw new TypeError('Stable operation, chat, exact text and optional parent ID required');
    }
    if (!this.store.getChat(chatId)) throw new TypeError('Sending requires an explicitly selected chat');
    const operation = { operationId, chatId, text, parentMessageId, authorization };
    this.#authorization(operation);
    return this.store.prepareOperation(operation);
  }

  async dryRun(operationId) {
    const operation = this.store.getOperation(operationId);
    if (!operation) return failure('validation', 'Unknown logical operation');
    try { this.#authorization(operation); }
    catch { return failure('permission', 'Exact send authorization is missing or expired'); }
    return this.#call(operation, true);
  }

  async #call(operation, dryRun, signal) {
    try {
      return operation.parentMessageId
        ? await this.adapter.replyText({ messageId: operation.parentMessageId, text: operation.text, uuid: operation.uuid, dryRun, replyInThread: false, signal })
        : await this.adapter.sendText({ chatId: operation.chatId, text: operation.text, uuid: operation.uuid, dryRun, signal });
    } catch { return failure('process', 'Write adapter threw an exception', { resultUnknown: !dryRun }); }
  }

  async dispatch(operationId, { signal } = {}) {
    const operation = this.store.getOperation(operationId);
    if (!operation) return failure('validation', 'Unknown logical operation');
    if (operation.status !== 'prepared') return failure('validation', 'Operation already dispatched or finalized; inspect and reconcile instead of resending', { data: operation, resultUnknown: ['sending', 'unknown'].includes(operation.status) });
    try { this.#authorization(operation); }
    catch { return failure('permission', 'Exact send authorization is missing or expired'); }
    // A reply API routes by parent ID, not by the separately approved chat ID.
    // Verify that routing before consuming the one permitted send attempt.
    if (operation.parentMessageId) {
      let parent;
      try { parent = await this.adapter.getMessage({ messageId: operation.parentMessageId, signal }); }
      catch { return failure('network', 'Could not verify reply target; no send attempted'); }
      if (!parent?.ok) return parent ?? failure('protocol', 'No reply target verification response');
      if (parent.identity !== 'user' || parent.data?.message?.messageId !== operation.parentMessageId ||
        parent.data.message.chatId !== operation.chatId || parent.data.message.deleted) {
        return failure('permission', 'Reply parent does not belong to the approved original chat; no send attempted');
      }
    }
    // The awaited parent lookup may outlive the approved send window.
    try { this.#authorization(operation); }
    catch { return failure('permission', 'Exact send authorization is missing or expired'); }
    if (signal?.aborted) return failure('process', 'Send was cancelled before dispatch');
    if (!this.store.beginSend(operationId)) return failure('validation', 'Operation is already being sent');
    const result = await this.#call(operation, false, signal);
    if (!result?.ok) {
      // An accepted CLI envelope can return an ID while lacking enough fields to
      // normalize/verify the complete message. Preserve that receipt privately;
      // the operation stays unknown until exact readback, and is never resent.
      const receiptMessageId = platformMessageId(result?.platformMessageId);
      const uncertain = !result || result.resultUnknown || receiptMessageId !== null || ['network', 'process', 'protocol', 'unknown'].includes(result.kind);
      const status = uncertain ? 'unknown' : 'rejected';
      const saved = this.store.finishSend(operationId, { status, platformMessageId: receiptMessageId,
        result: { ok: false, kind: result?.kind ?? 'protocol', code: result?.code ?? null, resultUnknown: uncertain } });
      return { ...failure(result?.kind ?? 'protocol', uncertain ? 'Send outcome unknown; reconcile before any further write' : 'Platform rejected the send', { resultUnknown: uncertain }), data: saved };
    }
    const messageId = result.data?.message?.messageId;
    if (result.identity !== 'user' || !present(messageId)) {
      const saved = this.store.finishSend(operationId, { status: 'unknown', result: { ok: false, kind: 'protocol', resultUnknown: true } });
      return { ...failure('protocol', 'Send response did not establish user identity and platform message ID', { resultUnknown: true }), data: saved };
    }
    const saved = this.store.finishSend(operationId, { status: 'accepted', platformMessageId: messageId,
      result: { ok: true, kind: 'success', level: 'platform_accepted' } });
    return { ok: true, kind: 'success', identity: 'user', data: saved };
  }

  async reconcile(operationId, { candidateMessageId, candidateApprovedByUser = false, signal } = {}) {
    const operation = this.store.getOperation(operationId);
    if (!operation) return failure('validation', 'Unknown logical operation');
    if (!['accepted', 'verified', 'unknown'].includes(operation.status)) return failure('validation', 'Operation is not eligible for reconciliation');
    let messageId = operation.platformMessageId;
    if (!messageId) {
      if (!present(candidateMessageId) || candidateApprovedByUser !== true) return failure('unknown', 'No platform ID available; user must associate a candidate ID, no automatic body matching', { resultUnknown: true });
      messageId = candidateMessageId;
    } else if (candidateMessageId && candidateMessageId !== messageId) return failure('validation', 'Candidate differs from the recorded platform message ID');
    let result;
    try { result = await this.adapter.getMessage({ messageId, signal }); }
    catch { return failure('network', 'Message verification could not complete', { resultUnknown: true }); }
    if (!result?.ok) return result ?? failure('protocol', 'No verification response', { resultUnknown: true });
    const message = result.data?.message;
    const matches = result.identity === 'user' && message?.messageId === messageId && message.chatId === operation.chatId &&
      message.sender?.type === 'user' && message.sender.id === this.store.binding.userOpenId && message.msgType === 'text' &&
      (operation.bodyDeleted ? typeof message.text === 'string' && bodyDigest(message.text) === operation.contentSha256 : message.text === operation.text) &&
      (message.parentId || null) === operation.parentMessageId && !message.deleted;
    if (!matches) return failure('protocol', 'Message ID, chat, sender, text, or reply relation did not match the prepared operation', { resultUnknown: operation.status === 'unknown' });
    const saved = this.store.finishSend(operationId, { status: 'verified', platformMessageId: messageId,
      result: { ok: true, kind: 'success', level: 'platform_readback', candidateAssociatedByUser: !operation.platformMessageId } });
    return { ok: true, kind: 'success', identity: 'user', data: saved };
  }
}
