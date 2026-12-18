// Pre-45 installations may have these SQLite records. They are no longer
// creatable via product IPC. Exercise upgrades using the persisted format.
import { randomUUID } from 'node:crypto';

export function legacyGrant(service, params) {
  const old = service.globalRead(), key = service.activeKey;
  const g = { ...params, grantId: randomUUID(), revision: service.revision,
    approvedAtMs: service.now(), source: 'user_settings' };
  service.persistence.transaction(() => {
    if (old) service.db.prepare("UPDATE grants SET decision='revoked' WHERE grant_id=?").run(old.grantId);
    service.db.prepare("INSERT INTO grants VALUES (?,?,?,'allowed')").run(g.grantId, key, JSON.stringify(g));
    if (old) service.db.prepare('INSERT INTO usage SELECT ?,chat_id,windows_used,requests_used,last_started_ms FROM usage WHERE grant_id=?').run(g.grantId, old.grantId);
    service.agent.syncReadPolicies();
  });
  service.changed();
  return g;
}

export function legacyPolicy(service, params) {
  const key = service.activeKey, old = service.agent.defaultPolicy(key);
  service.persistence.transaction(() => {
    service.agent.storage.set('defaultPolicy:' + key, {
      ...params, accountKey: key, source:'owner_gui', revoked:false,
      policyId:old?.policyId ?? randomUUID(), version:(old?.version ?? 0) + 1,
      createdAtMs:old?.createdAtMs ?? service.now(), activatedAtMs:service.now(),
      modelFingerprint:service.modelMetadata.fingerprint,
    });
    service.agent.syncReadPolicies();
  });
  service.changed();
}
