export const binding = { platform: 'feishu', tenantId: 'tenant-fixture', appId: 'app-fixture', userOpenId: 'user-self', configInstance: 'fixture' };
export const message = (messageId, createTimeMs, extra = {}) => ({ messageId, createTimeMs, chatId: 'chat-p2p', sender: { id: 'peer', type: 'user' }, msgType: 'text', text: `fixture ${messageId}`, ...extra });
export const success = data => ({ ok: true, kind: 'success', identity: 'user', data });
export const page = (items, nextPageToken = null) => success({ items, hasMore: nextPageToken !== null, nextPageToken });
export function grant(store, extra = {}) {
  return { approvalId: 'fixture-approval', approvedBy: 'user', source: 'user_config', approvedAt: '2026-01-01T00:00:00.000Z',
    accountKey: store.accountKey, identity: 'user', chatId: 'chat-p2p', text: 'exact\n"quoted" $(fixture) `never-shell`', parentMessageId: null, maxUses: 1, ...extra };
}
